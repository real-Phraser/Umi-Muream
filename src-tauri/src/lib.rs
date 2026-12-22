use blowfish::Blowfish;
use cbc::cipher::{block_padding::NoPadding, BlockDecryptMut, KeyIvInit};
use id3::{Tag, TagLike, Version};
use md5::{Digest, Md5};
use reqwest::header::{HeaderMap, HeaderValue, USER_AGENT};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use tauri::{Emitter, Manager, State};

type BfCbc = cbc::Decryptor<Blowfish>;

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";
const BF_SECRET: &[u8] = b"g4el58wc0zvf9na1";

struct AppState {
    pause_flag: Arc<AtomicBool>,
    active_downloads: Arc<AtomicUsize>,
    http: reqwest::Client,
}

impl Default for AppState {
    fn default() -> Self {
        let mut headers = HeaderMap::new();
        headers.insert(USER_AGENT, HeaderValue::from_static(UA));
        let http = reqwest::Client::builder()
            .default_headers(headers)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            pause_flag: Arc::new(AtomicBool::new(false)),
            active_downloads: Arc::new(AtomicUsize::new(0)),
            http,
        }
    }
}

struct DownloadFlagGuard {
    app: tauri::AppHandle,
    counter: Arc<AtomicUsize>,
}

impl DownloadFlagGuard {
    fn new(app: &tauri::AppHandle, counter: &Arc<AtomicUsize>) -> Self {
        let prev = counter.fetch_add(1, Ordering::SeqCst);
        if prev == 0 {
            set_downloading_flag(app, true);
        }
        Self {
            app: app.clone(),
            counter: counter.clone(),
        }
    }
}

impl Drop for DownloadFlagGuard {
    fn drop(&mut self) {
        if self.counter.fetch_sub(1, Ordering::SeqCst) == 1 {
            set_downloading_flag(&self.app, false);
        }
    }
}

fn set_downloading_flag(app: &tauri::AppHandle, active: bool) {
    let dirs_to_mark = [app.path().app_data_dir().ok(), app.path().app_cache_dir().ok()];
    for maybe_dir in dirs_to_mark.into_iter().flatten() {
        let flag = maybe_dir.join("downloading.flag");
        if active {
            let _ = fs::create_dir_all(&maybe_dir);
            let _ = fs::write(&flag, b"1");
        } else {
            let _ = fs::remove_file(&flag);
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct TrackItem {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub image_url: String,
    pub track_type: String,
}

#[derive(Clone, Serialize)]
struct ProgressPayload {
    track_id: String,
    percent: u32,
    status: String,
    indeterminate: bool,
}

fn sanitize_name(name: &str) -> String {
    let cleaned = name
        .replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "_")
        .trim()
        .trim_end_matches('.')
        .to_string();
    if cleaned.is_empty() { "Unknown".into() } else { cleaned }
}

fn config_file_path(app: &tauri::AppHandle) -> Option<PathBuf> {
    app.path().app_config_dir().ok().map(|d| d.join("storage_dir.txt"))
}

fn default_storage_dir(app: &tauri::AppHandle) -> PathBuf {
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        dirs::audio_dir()
            .unwrap_or_else(|| dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")).join("Music"))
            .join("UmiMuream")
    }
    #[cfg(target_os = "android")]
    {
        app.path()
            .audio_dir()
            .ok()
            .or_else(|| app.path().app_data_dir().ok())
            .unwrap_or_else(|| PathBuf::from("/storage/emulated/0/Music"))
            .join("UmiMuream")
    }
}

fn resolve_storage_dir(app: &tauri::AppHandle) -> PathBuf {
    if let Some(cfg) = config_file_path(app) {
        if let Ok(saved) = fs::read_to_string(cfg) {
            let trimmed = saved.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed);
            }
        }
    }
    default_storage_dir(app)
}

#[cfg(not(target_os = "android"))]
fn save_storage_dir(app: &tauri::AppHandle, path: &PathBuf) -> Result<(), String> {
    let cfg = config_file_path(app).ok_or("Could not resolve config directory")?;
    if let Some(parent) = cfg.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(cfg, path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())
}

fn derive_blowfish_key(track_id: &str) -> [u8; 16] {
    let mut hasher = Md5::new();
    hasher.update(track_id.as_bytes());
    let md5_hex = format!("{:x}", hasher.finalize());
    let md5_bytes = md5_hex.as_bytes();
    let mut key = [0u8; 16];
    for i in 0..16 {
        key[i] = md5_bytes[i] ^ md5_bytes[i + 16] ^ BF_SECRET[i];
    }
    key
}

fn decode_html_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#x27;", "'")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
}

fn extract_tag_between(html: &str, start_marker: &str, end_marker: &str) -> Option<String> {
    let start = html.find(start_marker)? + start_marker.len();
    let rest = &html[start..];
    let end = rest.find(end_marker)?;
    Some(decode_html_entities(rest[..end].trim()))
}

fn extract_id_after(url: &str, segment: &str) -> Option<String> {
    let idx = url.find(segment)? + segment.len();
    let rest = &url[idx..];
    let id: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric())
        .collect();
    if id.is_empty() { None } else { Some(id) }
}

async fn deezer_search_internal(
    client: &reqwest::Client,
    query: &str,
    search_type: &str,
) -> Result<Vec<TrackItem>, String> {
    let enc_q = urlencoding::encode(query);
    let url = format!("https://api.deezer.com/search/{}?q={}", search_type, enc_q);

    let res = client
        .get(&url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json::<serde_json::Value>()
        .await
        .map_err(|e| e.to_string())?;

    let mut items = Vec::new();
    if let Some(data) = res["data"].as_array() {
        for obj in data {
            let id = obj["id"].to_string();
            let title = obj["title"].as_str().unwrap_or("").to_string();
            let artist = obj["artist"]["name"].as_str().unwrap_or("").to_string();
            let img = obj["cover_small"]
                .as_str()
                .or_else(|| obj["cover_medium"].as_str())
                .or_else(|| obj["album"]["cover_small"].as_str())
                .or_else(|| obj["album"]["cover_medium"].as_str())
                .unwrap_or("")
                .to_string();

            if !id.is_empty() && !title.is_empty() {
                items.push(TrackItem {
                    id,
                    title,
                    artist,
                    album: obj["album"]["title"].as_str().map(String::from),
                    image_url: img,
                    track_type: search_type.to_string(),
                });
            }
        }
    }
    Ok(items)
}

async fn download_track_internal(
    app: &tauri::AppHandle,
    pause_flag: &AtomicBool,
    track_id: &str,
    arl: &str,
    subfolder: Option<&str>,
    prefix: Option<&str>,
) -> Result<String, String> {
    let mut storage = resolve_storage_dir(app);
    if let Some(sub) = subfolder {
        let trimmed = sub.trim();
        if !trimmed.is_empty() {
            storage = storage.join(sanitize_name(trimmed));
        }
    }
    fs::create_dir_all(&storage).map_err(|e| e.to_string())?;

    let _ = app.emit("download-progress", ProgressPayload {
        track_id: track_id.to_string(),
        percent: 0,
        status: prefix.map(|p| format!("{} • Connecting...", p)).unwrap_or_else(|| "Connecting...".into()),
        indeterminate: true,
    });

    let jar = reqwest::cookie::Jar::default();
    let deezer_url = "https://www.deezer.com".parse::<reqwest::Url>().unwrap();
    jar.add_cookie_str(&format!("arl={}; Domain=.deezer.com; Path=/", arl.trim()), &deezer_url);

    let mut headers = HeaderMap::new();
    headers.insert(USER_AGENT, HeaderValue::from_static(UA));

    let client = reqwest::Client::builder()
        .cookie_provider(Arc::new(jar))
        .default_headers(headers)
        .build()
        .map_err(|e| e.to_string())?;

    let user_data: serde_json::Value = client
        .get("https://www.deezer.com/ajax/gw-light.php?method=deezer.getUserData&input=3&api_version=1.0&api_token=")
        .send().await.map_err(|e| e.to_string())?
        .json().await.map_err(|e| e.to_string())?;

    let api_token = user_data["results"]["checkForm"].as_str().unwrap_or("");
    let license_token = user_data["results"]["USER"]["OPTIONS"]["license_token"].as_str().unwrap_or("");
    if license_token.is_empty() {
        return Err("Invalid or expired ARL cookie".into());
    }

    let song_url = format!(
        "https://www.deezer.com/ajax/gw-light.php?method=song.getData&input=3&api_version=1.0&api_token={}",
        api_token
    );
    let song_data: serde_json::Value = client
        .post(&song_url)
        .json(&serde_json::json!({ "sng_id": track_id }))
        .send().await.map_err(|e| e.to_string())?
        .json().await.map_err(|e| e.to_string())?;

    let results = &song_data["results"];
    let title = results["SNG_TITLE"].as_str().unwrap_or("Unknown Title");
    let artist_owned: String = results["ARTISTS"]
        .as_array()
        .map(|arr| {
            let mut names: Vec<String> = Vec::new();
            for a in arr {
                if let Some(n) = a["ART_NAME"].as_str() {
                    let t = n.trim();
                    if !t.is_empty() && !names.iter().any(|x| x.eq_ignore_ascii_case(t)) {
                        names.push(t.to_string());
                    }
                }
            }
            names.join(", ")
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| results["ART_NAME"].as_str().unwrap_or("Unknown Artist").to_string());
    let artist = artist_owned.as_str();
    let album = results["ALB_TITLE"].as_str().unwrap_or("Unknown Album");
    let alb_pic = results["ALB_PICTURE"].as_str().unwrap_or("");
    let track_token = results["TRACK_TOKEN"].as_str().unwrap_or("");

    let media_body = serde_json::json!({
        "license_token": license_token,
        "media": [{
            "type": "FULL",
            "formats": [
                { "cipher": "BF_CBC_STRIPE", "format": "MP3_320" },
                { "cipher": "BF_CBC_STRIPE", "format": "MP3_128" }
            ]
        }],
        "track_tokens": [track_token]
    });

    let media_res: serde_json::Value = client
        .post("https://media.deezer.com/v1/get_url")
        .json(&media_body)
        .send().await.map_err(|e| e.to_string())?
        .json().await.map_err(|e| e.to_string())?;

    let download_url = media_res["data"][0]["media"][0]["sources"][0]["url"]
        .as_str()
        .ok_or("Blocked in region or requires Deezer Premium ARL")?;

    let key = derive_blowfish_key(track_id);
    let iv = [0u8, 1, 2, 3, 4, 5, 6, 7];

    let mut stream = client.get(download_url).send().await.map_err(|e| e.to_string())?;
    let total_bytes = stream.content_length().unwrap_or(0);

    let short_artist: String = if artist.chars().count() > 110 {
        artist.chars().take(110).collect::<String>()
    } else {
        artist.to_string()
    };
    let safe_filename = sanitize_name(&format!("{} - {}", short_artist, title)) + ".mp3";
    let final_path = storage.join(&safe_filename);
    let part_path = storage.join(format!("{}.part", safe_filename));

    let mut out_file = File::create(&part_path).map_err(|e| e.to_string())?;
    let mut downloaded = 0u64;
    let mut chunk_idx = 0usize;
    let mut last_pct: i32 = -1;
    let mut pending: Vec<u8> = Vec::new();

    while let Some(chunk) = stream.chunk().await.map_err(|e| e.to_string())? {
        if pause_flag.load(Ordering::SeqCst) {
            drop(out_file);
            let _ = fs::remove_file(&part_path);
            return Err("Download paused".into());
        }
        pending.extend_from_slice(&chunk);

        while pending.len() >= 2048 {
            let block: Vec<u8> = pending.drain(..2048).collect();
            if chunk_idx % 3 == 0 {
                let mut dec_buf = [0u8; 2048];
                dec_buf.copy_from_slice(&block);
                let decryptor = BfCbc::new_from_slices(&key, &iv).map_err(|e| e.to_string())?;
                let _ = decryptor.decrypt_padded_mut::<NoPadding>(&mut dec_buf);
                out_file.write_all(&dec_buf).map_err(|e| e.to_string())?;
            } else {
                out_file.write_all(&block).map_err(|e| e.to_string())?;
            }
            downloaded += 2048;
            chunk_idx += 1;

            if total_bytes > 0 {
                let pct = ((downloaded as f64 / total_bytes as f64) * 100.0).min(99.0) as i32;
                if pct != last_pct {
                    last_pct = pct;
                    let label = match prefix {
                        Some(p) => format!("{} • {}", p, title),
                        None => format!("Downloading {}", title),
                    };
                    let _ = app.emit("download-progress", ProgressPayload {
                        track_id: track_id.to_string(),
                        percent: pct as u32,
                        status: label,
                        indeterminate: false,
                    });
                }
            } else if chunk_idx % 64 == 0 {
                let mb = downloaded as f64 / (1024.0 * 1024.0);
                let label = match prefix {
                    Some(p) => format!("{} • {:.1} MB...", p, mb),
                    None => format!("Downloading {:.1} MB...", mb),
                };
                let _ = app.emit("download-progress", ProgressPayload {
                    track_id: track_id.to_string(),
                    percent: 0,
                    status: label,
                    indeterminate: true,
                });
            }
        }
    }
    if !pending.is_empty() {
        out_file.write_all(&pending).map_err(|e| e.to_string())?;
    }
    drop(out_file);

    let mut tag = Tag::new();
    tag.set_title(title);
    tag.set_artist(artist);
    tag.set_album(album);

    if !alb_pic.is_empty() {
        let pic_url = format!("https://e-cdns-images.dzcdn.net/images/cover/{}/500x500-000000-80-0-0.jpg", alb_pic);
        if let Ok(pic_res) = client.get(pic_url).send().await {
            if let Ok(bytes) = pic_res.bytes().await {
                tag.add_frame(id3::frame::Picture {
                    mime_type: "image/jpeg".into(),
                    picture_type: id3::frame::PictureType::CoverFront,
                    description: "Cover".into(),
                    data: bytes.to_vec(),
                });
            }
        }
    }
    let _ = tag.write_to_path(&part_path, Version::Id3v23);
    fs::rename(&part_path, &final_path).map_err(|e| e.to_string())?;

    let _ = app.emit("download-progress", ProgressPayload {
        track_id: track_id.to_string(),
        percent: 100,
        status: format!("Saved: {}", title),
        indeterminate: false,
    });

    Ok(safe_filename)
}

#[tauri::command]
fn set_window_theme(window: tauri::Window, dark: bool) {
    #[cfg(not(target_os = "android"))]
    {
        let _ = window.set_theme(if dark {
            Some(tauri::Theme::Dark)
        } else {
            Some(tauri::Theme::Light)
        });
    }
    #[cfg(target_os = "android")]
    {
        let _ = (window, dark);
    }
}

#[tauri::command]
fn get_storage_dir(app: tauri::AppHandle) -> String {
    resolve_storage_dir(&app).to_string_lossy().to_string()
}

#[tauri::command]
fn pick_storage_folder(app: tauri::AppHandle) -> Result<String, String> {
    #[cfg(not(target_os = "android"))]
    {
        let current = resolve_storage_dir(&app);
        let _ = fs::create_dir_all(&current);
        let picked = rfd::FileDialog::new()
            .set_title("Choose Music Storage Folder")
            .set_directory(&current)
            .pick_folder()
            .ok_or("Cancelled")?;
        fs::create_dir_all(&picked).map_err(|e| e.to_string())?;
        save_storage_dir(&app, &picked)?;
        Ok(picked.to_string_lossy().to_string())
    }
    #[cfg(target_os = "android")]
    {
        let _ = app;
        Err("Folder picker is desktop-only.".into())
    }
}

#[tauri::command]
fn open_storage_folder(app: tauri::AppHandle) {
    let dir = resolve_storage_dir(&app);
    let _ = fs::create_dir_all(&dir);
    #[cfg(not(target_os = "android"))]
    {
        let _ = opener::open(dir);
    }
}

#[tauri::command]
async fn search_deezer(
    state: State<'_, AppState>,
    query: String,
    search_type: String,
) -> Result<Vec<TrackItem>, String> {
    deezer_search_internal(&state.http, &query, &search_type).await
}

#[tauri::command]
async fn resolve_music_link(
    state: State<'_, AppState>,
    url: String,
) -> Result<Vec<TrackItem>, String> {
    let raw = url.trim().to_string();
    if raw.is_empty() {
        return Err("Please paste a Deezer or Spotify link.".into());
    }

    let mut final_url = raw.clone();
    if raw.contains("spotify.link") || raw.contains("deezer.page.link") || raw.contains("link.deezer.com") {
        if let Ok(resp) = state.http.get(&raw).send().await {
            final_url = resp.url().to_string();
        }
    }

    if final_url.contains("deezer.com") {
        if let Some(id) = extract_id_after(&final_url, "/track/") {
            let api_url = format!("https://api.deezer.com/track/{}", id);
            let obj: serde_json::Value = state
                .http.get(&api_url).send().await.map_err(|e| e.to_string())?
                .json().await.map_err(|e| e.to_string())?;
            if let Some(title) = obj["title"].as_str() {
                let img = obj["album"]["cover_small"].as_str()
                    .or_else(|| obj["album"]["cover_medium"].as_str()).unwrap_or("").to_string();
                return Ok(vec![TrackItem {
                    id, title: title.to_string(),
                    artist: obj["artist"]["name"].as_str().unwrap_or("").to_string(),
                    album: obj["album"]["title"].as_str().map(String::from),
                    image_url: img, track_type: "track".into(),
                }]);
            }
            return Err("Deezer track not found.".into());
        }
        if let Some(id) = extract_id_after(&final_url, "/album/") {
            let api_url = format!("https://api.deezer.com/album/{}", id);
            let obj: serde_json::Value = state
                .http.get(&api_url).send().await.map_err(|e| e.to_string())?
                .json().await.map_err(|e| e.to_string())?;
            if let Some(title) = obj["title"].as_str() {
                let img = obj["cover_small"].as_str()
                    .or_else(|| obj["cover_medium"].as_str()).unwrap_or("").to_string();
                return Ok(vec![TrackItem {
                    id, title: title.to_string(),
                    artist: obj["artist"]["name"].as_str().unwrap_or("").to_string(),
                    album: Some(title.to_string()),
                    image_url: img, track_type: "album".into(),
                }]);
            }
            return Err("Deezer album not found.".into());
        }
        return Err("Unsupported Deezer link. Use a track or album link.".into());
    }

    if final_url.contains("spotify.com") {
        let is_album = final_url.contains("/album/");
        let search_type = if is_album { "album" } else { "track" };
        let id = if is_album { extract_id_after(&final_url, "/album/") } else { extract_id_after(&final_url, "/track/") }
            .ok_or("Unsupported Spotify link. Use a track or album link.")?;

        let canonical = format!("https://open.spotify.com/{}/{}", search_type, id);
        let mut title = String::new();
        let mut artist = String::new();

        if let Ok(resp) = state.http.get(&canonical).header(USER_AGENT, "facebookexternalhit/1.1").send().await {
            if let Ok(html) = resp.text().await {
                if let Some(raw_title) = extract_tag_between(&html, "<title>", "</title>") {
                    let base = raw_title.split(" | Spotify").next().unwrap_or(&raw_title).trim();
                    for sep in [" - song and lyrics by ", " - song by ", " - Single by ", " - Album by ", " - EP by "] {
                        if let Some((t, a)) = base.split_once(sep) {
                            title = t.trim().to_string();
                            artist = a.trim().to_string();
                            break;
                        }
                    }
                    if title.is_empty() { title = base.to_string(); }
                }
                if artist.is_empty() {
                    if let Some(desc) = extract_tag_between(&html, "property=\"og:description\" content=\"", "\"") {
                        if let Some(first) = desc.split('\u{00b7}').next() { artist = first.trim().to_string(); }
                    }
                }
            }
        }

        if title.is_empty() {
            let oembed_url = format!("https://open.spotify.com/oembed?url={}", urlencoding::encode(&canonical));
            if let Ok(resp) = state.http.get(&oembed_url).send().await {
                if let Ok(json) = resp.json::<serde_json::Value>().await {
                    title = json["title"].as_str().unwrap_or("").to_string();
                    artist = json["author_name"].as_str().unwrap_or("").to_string();
                }
            }
        }

        if title.is_empty() {
            return Err("Could not read Spotify link details. Try searching by name.".into());
        }
        let query = if artist.is_empty() { title.clone() } else { format!("{} {}", artist, title) };
        let mut matches = deezer_search_internal(&state.http, &query, search_type).await?;
        if matches.is_empty() && !artist.is_empty() {
            matches = deezer_search_internal(&state.http, &title, search_type).await?;
        }
        matches.truncate(6);
        if matches.is_empty() {
            return Err(format!("No Deezer match found for \"{}\".", query));
        }
        return Ok(matches);
    }

    Err("Please paste a valid Deezer or Spotify track/album link.".into())
}

#[tauri::command]
async fn get_album_tracks(
    state: State<'_, AppState>,
    album_id: String,
    cover_url: String,
) -> Result<Vec<TrackItem>, String> {
    let url = format!("https://api.deezer.com/album/{}/tracks", album_id);
    let res = state.http.get(&url).send().await.map_err(|e| e.to_string())?
        .json::<serde_json::Value>().await.map_err(|e| e.to_string())?;

    let mut tracks = Vec::new();
    if let Some(data) = res["data"].as_array() {
        for obj in data {
            tracks.push(TrackItem {
                id: obj["id"].to_string(),
                title: obj["title"].as_str().unwrap_or("").to_string(),
                artist: obj["artist"]["name"].as_str().unwrap_or("").to_string(),
                album: None,
                image_url: cover_url.clone(),
                track_type: "track".into(),
            });
        }
    }
    Ok(tracks)
}

#[tauri::command]
async fn download_track(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    track_id: String,
    arl: String,
    subfolder: Option<String>,
) -> Result<String, String> {
    state.pause_flag.store(false, Ordering::SeqCst);
    let _guard = DownloadFlagGuard::new(&app, &state.active_downloads);
    download_track_internal(&app, &state.pause_flag, &track_id, &arl, subfolder.as_deref(), None).await
}

#[tauri::command]
async fn download_album(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    album_id: String,
    subfolder: String,
    arl: String,
) -> Result<usize, String> {
    state.pause_flag.store(false, Ordering::SeqCst);
    let _guard = DownloadFlagGuard::new(&app, &state.active_downloads);

    let url = format!("https://api.deezer.com/album/{}/tracks", album_id);
    let res = state.http.get(&url).send().await.map_err(|e| e.to_string())?
        .json::<serde_json::Value>().await.map_err(|e| e.to_string())?;

    let ids: Vec<String> = res["data"]
        .as_array()
        .map(|arr| arr.iter().map(|o| o["id"].to_string()).filter(|s| !s.is_empty()).collect())
        .unwrap_or_default();

    let total = ids.len();
    if total == 0 {
        return Err("Album has no tracks.".into());
    }

    for (idx, tid) in ids.iter().enumerate() {
        if state.pause_flag.load(Ordering::SeqCst) {
            return Err("Download paused".into());
        }
        let prefix = format!("Track {}/{}", idx + 1, total);
        download_track_internal(&app, &state.pause_flag, tid, &arl, Some(&subfolder), Some(&prefix)).await?;
    }
    Ok(total)
}

#[tauri::command]
fn pause_download(state: State<'_, AppState>) {
    state.pause_flag.store(true, Ordering::SeqCst);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            search_deezer,
            resolve_music_link,
            get_album_tracks,
            download_track,
            download_album,
            pause_download,
            set_window_theme,
            get_storage_dir,
            pick_storage_folder,
            open_storage_folder
        ])
        .run(tauri::generate_context!())
        .expect("error while running Umi Muream");
}
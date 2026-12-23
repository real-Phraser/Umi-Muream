use blowfish::Blowfish;
use cbc::cipher::{block_padding::NoPadding, BlockDecryptMut, KeyIvInit};
use id3::{Tag, TagLike, Version};
use md5::{Digest, Md5};
use reqwest::header::{HeaderMap, HeaderValue, RANGE, USER_AGENT};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{Emitter, Manager, State};

type BfCbc = cbc::Decryptor<Blowfish>;

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";
const BF_SECRET: &[u8] = b"g4el58wc0zvf9na1";

struct AppState {
    pause_all: Arc<AtomicBool>,
    paused_items: Arc<Mutex<HashMap<String, bool>>>,
    active_items: Arc<Mutex<HashSet<String>>>,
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
            pause_all: Arc::new(AtomicBool::new(false)),
            paused_items: Arc::new(Mutex::new(HashMap::new())),
            active_items: Arc::new(Mutex::new(HashSet::new())),
            active_downloads: Arc::new(AtomicUsize::new(0)),
            http,
        }
    }
}

struct ActiveItemGuard {
    set: Arc<Mutex<HashSet<String>>>,
    id: String,
}

impl ActiveItemGuard {
    fn acquire(set: &Arc<Mutex<HashSet<String>>>, id: &str) -> Result<Self, String> {
        let mut guard = set.lock().map_err(|_| "Lock error".to_string())?;
        if !guard.insert(id.to_string()) {
            return Err("Already downloading this item.".into());
        }
        Ok(Self { set: set.clone(), id: id.to_string() })
    }
}

impl Drop for ActiveItemGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.set.lock() {
            guard.remove(&self.id);
        }
    }
}

struct DownloadFlagGuard {
    app: tauri::AppHandle,
    counter: Arc<AtomicUsize>,
}

impl DownloadFlagGuard {
    fn new(app: &tauri::AppHandle, counter: &Arc<AtomicUsize>) -> Self {
        if counter.fetch_add(1, Ordering::SeqCst) == 0 {
            set_downloading_flag(app, true);
        }
        Self { app: app.clone(), counter: counter.clone() }
    }
}

impl Drop for DownloadFlagGuard {
    fn drop(&mut self) {
        if self.counter.fetch_sub(1, Ordering::SeqCst) == 1 {
            set_downloading_flag(&self.app, false);
        }
    }
}

fn is_item_paused(state: &AppState, item_id: &str) -> bool {
    if state.pause_all.load(Ordering::SeqCst) {
        return true;
    }
    state.paused_items.lock().ok().and_then(|m| m.get(item_id).copied()).unwrap_or(false)
}

fn clear_item_pause(state: &AppState, item_id: &str) {
    state.pause_all.store(false, Ordering::SeqCst);
    if let Ok(mut m) = state.paused_items.lock() {
        m.remove(item_id);
    }
}

fn set_downloading_flag(app: &tauri::AppHandle, active: bool) {
    for maybe_dir in [app.path().app_data_dir().ok(), app.path().app_cache_dir().ok()].into_iter().flatten() {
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
    item_id: String,
    track_id: String,
    percent: u32,
    status: String,
    indeterminate: bool,
}

#[derive(Serialize)]
struct FolderListing {
    current: String,
    parent: Option<String>,
    folders: Vec<String>,
}

#[derive(Serialize)]
struct HomeMixesResponse {
    artist_mixes: Vec<TrackItem>,
    genre_mixes: Vec<TrackItem>,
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
        let _ = app;
        PathBuf::from("/storage/emulated/0/Music/UmiMuream")
    }
}

fn resolve_storage_dir(app: &tauri::AppHandle) -> PathBuf {
    if let Some(cfg) = config_file_path(app) {
        if let Ok(saved) = fs::read_to_string(cfg) {
            let trimmed = saved.trim();
            #[cfg(target_os = "android")]
            {
                // Discard any legacy private app directories
                if !trimmed.is_empty() && !trimmed.starts_with("/data/") {
                    return PathBuf::from(trimmed);
                }
            }
            #[cfg(not(target_os = "android"))]
            {
                if !trimmed.is_empty() { return PathBuf::from(trimmed); }
            }
        }
    }
    default_storage_dir(app)
}

fn save_storage_dir(app: &tauri::AppHandle, path: &PathBuf) -> Result<(), String> {
    let cfg = config_file_path(app).ok_or("Could not resolve config directory")?;
    if let Some(parent) = cfg.parent() { fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
    fs::write(cfg, path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())
}

fn derive_blowfish_key(track_id: &str) -> [u8; 16] {
    let mut hasher = Md5::new();
    hasher.update(track_id.as_bytes());
    let md5_hex = format!("{:x}", hasher.finalize());
    let md5_bytes = md5_hex.as_bytes();
    let mut key = [0u8; 16];
    for i in 0..16 { key[i] = md5_bytes[i] ^ md5_bytes[i + 16] ^ BF_SECRET[i]; }
    key
}

fn simple_hash(s: &str) -> u64 {
    let mut h: u64 = 14695981039346656037;
    for b in s.as_bytes() { h ^= *b as u64; h = h.wrapping_mul(1099511628211); }
    h
}

fn decode_html_entities(s: &str) -> String {
    s.replace("&amp;", "&").replace("&quot;", "\"").replace("&#x27;", "'")
        .replace("&#39;", "'").replace("&apos;", "'").replace("&lt;", "<")
        .replace("&gt;", ">").replace("&nbsp;", " ")
}

fn extract_tag_between(html: &str, start_marker: &str, end_marker: &str) -> Option<String> {
    let start = html.find(start_marker)? + start_marker.len();
    let rest = &html[start..];
    let end = rest.find(end_marker)?;
    Some(decode_html_entities(rest[..end].trim()))
}

fn extract_id_after(url: &str, segment: &str) -> Option<String> {
    let idx = url.find(segment)? + segment.len();
    let id: String = url[idx..].chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
    if id.is_empty() { None } else { Some(id) }
}

async fn deezer_search_internal(client: &reqwest::Client, query: &str, search_type: &str) -> Result<Vec<TrackItem>, String> {
    let enc_q = urlencoding::encode(query);
    let url = format!("https://api.deezer.com/search/{}?q={}", search_type, enc_q);
    let res = client.get(&url).send().await.map_err(|e| e.to_string())?
        .json::<serde_json::Value>().await.map_err(|e| e.to_string())?;
    let mut items = Vec::new();
    if let Some(data) = res["data"].as_array() {
        for obj in data {
            let id = obj["id"].to_string();
            let title = obj["title"].as_str().unwrap_or("").to_string();
            let artist = obj["artist"]["name"].as_str()
                .or_else(|| obj["user"]["name"].as_str())
                .unwrap_or("").to_string();
            let img = obj["cover_small"].as_str()
                .or_else(|| obj["cover_medium"].as_str())
                .or_else(|| obj["picture_small"].as_str())
                .or_else(|| obj["picture_medium"].as_str())
                .or_else(|| obj["album"]["cover_small"].as_str())
                .or_else(|| obj["album"]["cover_medium"].as_str())
                .unwrap_or("").to_string();
            if !id.is_empty() && !title.is_empty() {
                items.push(TrackItem {
                    id, title, artist,
                    album: obj["album"]["title"].as_str().map(String::from),
                    image_url: img,
                    track_type: search_type.to_string(),
                });
            }
        }
    }
    Ok(items)
}

async fn resolve_spotify_playlist_tracks(client: &reqwest::Client, sp_id: &str) -> Result<Vec<TrackItem>, String> {
    let embed_url = format!("https://open.spotify.com/embed/playlist/{}", sp_id);
    let html = client.get(&embed_url).send().await.map_err(|e| e.to_string())?.text().await.map_err(|e| e.to_string())?;
    let json_str = extract_tag_between(&html, "<script id=\"__NEXT_DATA__\" type=\"application/json\">", "</script>")
        .ok_or("Could not read Spotify playlist tracks.")?;
    let data: serde_json::Value = serde_json::from_str(&json_str).map_err(|e| e.to_string())?;
    let list = data["props"]["pageProps"]["state"]["data"]["entity"]["trackList"]
        .as_array()
        .ok_or("No tracks found in Spotify playlist.")?;

    let mut set = tokio::task::JoinSet::new();
    for (idx, item) in list.iter().take(60).enumerate() {
        let title = item["title"].as_str().unwrap_or("").to_string();
        let artist = item["subtitle"].as_str().unwrap_or("").to_string();
        if title.is_empty() { continue; }
        let c = client.clone();
        set.spawn(async move {
            let q = if artist.is_empty() { title.clone() } else { format!("{} {}", artist, title) };
            let res = deezer_search_internal(&c, &q, "track").await.unwrap_or_default();
            (idx, res.into_iter().next())
        });
    }
    let mut found: Vec<(usize, TrackItem)> = Vec::new();
    while let Some(Ok((idx, maybe))) = set.join_next().await {
        if let Some(t) = maybe { found.push((idx, t)); }
    }
    found.sort_by_key(|x| x.0);
    Ok(found.into_iter().map(|x| x.1).collect())
}

async fn fetch_playlist_tracks_internal(client: &reqwest::Client, playlist_id: &str, cover_url: &str) -> Result<Vec<TrackItem>, String> {
    if let Some(sp_id) = playlist_id.strip_prefix("sp:") {
        return resolve_spotify_playlist_tracks(client, sp_id).await;
    }
    let url = if let Some(art_id) = playlist_id.strip_prefix("artist:") {
        format!("https://api.deezer.com/artist/{}/top?limit=25", art_id)
    } else {
        format!("https://api.deezer.com/playlist/{}/tracks?limit=100", playlist_id)
    };
    let res = client.get(&url).send().await.map_err(|e| e.to_string())?
        .json::<serde_json::Value>().await.map_err(|e| e.to_string())?;
    let mut tracks = Vec::new();
    if let Some(data) = res["data"].as_array() {
        for obj in data {
            let img = obj["album"]["cover_small"].as_str().unwrap_or(cover_url).to_string();
            tracks.push(TrackItem {
                id: obj["id"].to_string(),
                title: obj["title"].as_str().unwrap_or("").to_string(),
                artist: obj["artist"]["name"].as_str().unwrap_or("").to_string(),
                album: obj["album"]["title"].as_str().map(String::from),
                image_url: img,
                track_type: "track".into(),
            });
        }
    }
    Ok(tracks)
}

async fn download_track_internal(
    app: &tauri::AppHandle,
    state: &AppState,
    item_id: &str,
    track_id: &str,
    arl: &str,
    subfolder: Option<&str>,
    prefix: Option<&str>,
) -> Result<String, String> {
    let mut storage = resolve_storage_dir(app);
    if let Some(sub) = subfolder {
        let trimmed = sub.trim();
        if !trimmed.is_empty() { storage = storage.join(sanitize_name(trimmed)); }
    }
    fs::create_dir_all(&storage).map_err(|e| format!("Cannot access folder ({}): {}", storage.display(), e))?;

    let part_path = storage.join(format!("{}.part", track_id));
    let mut resume_offset: u64 = 0;
    if let Ok(meta) = fs::metadata(&part_path) {
        let aligned = (meta.len() / 2048) * 2048;
        if aligned != meta.len() {
            if let Ok(f) = OpenOptions::new().write(true).open(&part_path) { let _ = f.set_len(aligned); }
        }
        resume_offset = aligned;
    }

    let jar = reqwest::cookie::Jar::default();
    let deezer_url = "https://www.deezer.com".parse::<reqwest::Url>().unwrap();
    jar.add_cookie_str(&format!("arl={}; Domain=.deezer.com; Path=/", arl.trim()), &deezer_url);
    let mut headers = HeaderMap::new();
    headers.insert(USER_AGENT, HeaderValue::from_static(UA));
    let client = reqwest::Client::builder().cookie_provider(Arc::new(jar)).default_headers(headers)
        .build().map_err(|e| e.to_string())?;

    let user_data: serde_json::Value = client
        .get("https://www.deezer.com/ajax/gw-light.php?method=deezer.getUserData&input=3&api_version=1.0&api_token=")
        .send().await.map_err(|e| e.to_string())?.json().await.map_err(|e| e.to_string())?;
    let api_token = user_data["results"]["checkForm"].as_str().unwrap_or("");
    let license_token = user_data["results"]["USER"]["OPTIONS"]["license_token"].as_str().unwrap_or("");
    if license_token.is_empty() { return Err("Invalid or expired ARL cookie".into()); }

    let song_url = format!("https://www.deezer.com/ajax/gw-light.php?method=song.getData&input=3&api_version=1.0&api_token={}", api_token);
    let song_data: serde_json::Value = client.post(&song_url).json(&serde_json::json!({ "sng_id": track_id }))
        .send().await.map_err(|e| e.to_string())?.json().await.map_err(|e| e.to_string())?;

    let results = &song_data["results"];
    let title = results["SNG_TITLE"].as_str().unwrap_or("Unknown Title");
    let artist_owned: String = results["ARTISTS"].as_array().map(|arr| {
        let mut names: Vec<String> = Vec::new();
        for a in arr {
            if let Some(n) = a["ART_NAME"].as_str() {
                let t = n.trim();
                if !t.is_empty() && !names.iter().any(|x| x.eq_ignore_ascii_case(t)) { names.push(t.to_string()); }
            }
        }
        names.join(", ")
    }).filter(|s| !s.is_empty()).unwrap_or_else(|| results["ART_NAME"].as_str().unwrap_or("Unknown Artist").to_string());
    let artist = artist_owned.as_str();
    let album = results["ALB_TITLE"].as_str().unwrap_or("Unknown Album");
    let alb_pic = results["ALB_PICTURE"].as_str().unwrap_or("");
    let track_token = results["TRACK_TOKEN"].as_str().unwrap_or("");

    let media_body = serde_json::json!({
        "license_token": license_token,
        "media": [{ "type": "FULL", "formats": [{ "cipher": "BF_CBC_STRIPE", "format": "MP3_320" }, { "cipher": "BF_CBC_STRIPE", "format": "MP3_128" }] }],
        "track_tokens": [track_token]
    });
    let media_res: serde_json::Value = client.post("https://media.deezer.com/v1/get_url").json(&media_body)
        .send().await.map_err(|e| e.to_string())?.json().await.map_err(|e| e.to_string())?;
    let download_url = media_res["data"][0]["media"][0]["sources"][0]["url"].as_str()
        .ok_or("Blocked in region or requires Deezer Premium ARL")?;

    let mut req_builder = client.get(download_url);
    if resume_offset > 0 { req_builder = req_builder.header(RANGE, format!("bytes={}-", resume_offset)); }
    let mut stream = req_builder.send().await.map_err(|e| e.to_string())?;

    let (mut out_file, mut downloaded, mut chunk_idx, total_bytes) =
        if resume_offset > 0 && stream.status() == StatusCode::PARTIAL_CONTENT {
            let f = OpenOptions::new().write(true).append(true).open(&part_path).map_err(|e| e.to_string())?;
            let rem = stream.content_length().unwrap_or(0);
            (f, resume_offset, (resume_offset / 2048) as usize, if rem > 0 { resume_offset + rem } else { 0 })
        } else {
            (File::create(&part_path).map_err(|e| e.to_string())?, 0u64, 0usize, stream.content_length().unwrap_or(0))
        };

    let key = derive_blowfish_key(track_id);
    let iv = [0u8, 1, 2, 3, 4, 5, 6, 7];
    let mut last_pct: i32 = -1;
    let mut pending: Vec<u8> = Vec::new();

    if total_bytes > 0 && downloaded > 0 {
        let pct = ((downloaded as f64 / total_bytes as f64) * 100.0).min(99.0) as u32;
        last_pct = pct as i32;
        let label = match prefix { Some(p) => format!("{} • Resuming {}", p, title), None => format!("Resuming {}", title) };
        let _ = app.emit("download-progress", ProgressPayload {
            item_id: item_id.to_string(), track_id: track_id.to_string(), percent: pct, status: label, indeterminate: false,
        });
    }

    while let Some(chunk) = stream.chunk().await.map_err(|e| e.to_string())? {
        if is_item_paused(state, item_id) {
            let _ = out_file.flush();
            let pct = if total_bytes > 0 { ((downloaded as f64 / total_bytes as f64) * 100.0).min(99.0) as u32 } else { 0 };
            let status = match prefix { Some(p) => format!("Paused ({} • {}%)", p, pct), None => format!("Paused ({}%)", pct) };
            let _ = app.emit("download-progress", ProgressPayload {
                item_id: item_id.to_string(), track_id: track_id.to_string(), percent: pct, status: status.clone(), indeterminate: false,
            });
            return Err(status);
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
                if pct > last_pct {
                    last_pct = pct;
                    let label = match prefix { Some(p) => format!("{} • {}", p, title), None => format!("Downloading {}", title) };
                    let _ = app.emit("download-progress", ProgressPayload {
                        item_id: item_id.to_string(), track_id: track_id.to_string(), percent: pct as u32, status: label, indeterminate: false,
                    });
                }
            } else if chunk_idx % 64 == 0 {
                let mb = downloaded as f64 / (1024.0 * 1024.0);
                let label = match prefix { Some(p) => format!("{} • {:.1} MB", p, mb), None => format!("Downloading {:.1} MB", mb) };
                let _ = app.emit("download-progress", ProgressPayload {
                    item_id: item_id.to_string(), track_id: track_id.to_string(), percent: 0, status: label, indeterminate: true,
                });
            }
        }
    }
    if !pending.is_empty() { out_file.write_all(&pending).map_err(|e| e.to_string())?; }
    let _ = out_file.flush();
    drop(out_file);

    if is_item_paused(state, item_id) { return Err("Paused (99%)".into()); }
    if !part_path.exists() { return Err("Temporary file missing. Tap Resume to retry.".into()); }

    let mut tag = Tag::new();
    tag.set_title(title); tag.set_artist(artist); tag.set_album(album);
    if !alb_pic.is_empty() {
        let pic_url = format!("https://e-cdns-images.dzcdn.net/images/cover/{}/500x500-000000-80-0-0.jpg", alb_pic);
        if let Ok(pic_res) = client.get(pic_url).send().await {
            if let Ok(bytes) = pic_res.bytes().await {
                tag.add_frame(id3::frame::Picture {
                    mime_type: "image/jpeg".into(), picture_type: id3::frame::PictureType::CoverFront,
                    description: "Cover".into(), data: bytes.to_vec(),
                });
            }
        }
    }
    let _ = tag.write_to_path(&part_path, Version::Id3v23);

    let short_artist: String = if artist.chars().count() > 110 { artist.chars().take(110).collect() } else { artist.to_string() };
    let safe_filename = sanitize_name(&format!("{} - {}", short_artist, title)) + ".mp3";
    let final_path = storage.join(&safe_filename);
    if final_path.exists() { let _ = fs::remove_file(&final_path); }
    fs::rename(&part_path, &final_path).map_err(|e| format!("Save failed: {}", e))?;

    let _ = app.emit("download-progress", ProgressPayload {
        item_id: item_id.to_string(), track_id: track_id.to_string(), percent: 100, status: format!("Saved: {}", title), indeterminate: false,
    });
    Ok(safe_filename)
}

#[tauri::command]
fn open_external_url(url: String) {
    #[cfg(not(target_os = "android"))]
    { let _ = opener::open(url); }
    #[cfg(target_os = "android")]
    { let _ = url; }
}
#[tauri::command]
fn set_window_theme(window: tauri::Window, dark: bool) {
    #[cfg(not(target_os = "android"))]
    { let _ = window.set_theme(if dark { Some(tauri::Theme::Dark) } else { Some(tauri::Theme::Light) }); }
    #[cfg(target_os = "android")]
    { let _ = (window, dark); }
}

#[tauri::command]
fn get_storage_dir(app: tauri::AppHandle) -> String { resolve_storage_dir(&app).to_string_lossy().to_string() }

#[tauri::command]
fn set_storage_dir_cmd(app: tauri::AppHandle, path: String) -> Result<String, String> {
    let trimmed = path.trim();
    #[cfg(target_os = "android")]
    {
        if trimmed.starts_with("/data/") {
            return Err("Cannot select private app storage. Please choose a public folder in your phone storage.".into());
        }
    }
    let p = PathBuf::from(trimmed);
    fs::create_dir_all(&p).map_err(|e| format!("Cannot use this folder: {}", e))?;
    save_storage_dir(&app, &p)?;
    Ok(p.to_string_lossy().to_string())
}

#[tauri::command]
fn list_directories(path: Option<String>) -> Result<FolderListing, String> {
    let base = match path.as_deref().map(str::trim) {
        Some(s) if !s.is_empty() => PathBuf::from(s),
        _ => PathBuf::from("/storage/emulated/0"),
    };
    let mut folders = Vec::new();
    let entries = fs::read_dir(&base).map_err(|e| format!("Cannot open {}: {}", base.display(), e))?;
    for entry in entries.flatten() {
        if let Ok(ft) = entry.file_type() {
            if ft.is_dir() {
                if let Some(name) = entry.file_name().to_str() {
                    if !name.starts_with('.') { folders.push(name.to_string()); }
                }
            }
        }
    }
    folders.sort_by_key(|s| s.to_lowercase());
    let parent = base.parent().and_then(|p| {
        let s = p.to_string_lossy().to_string();
        if s.is_empty() || s == "/" || s == "/storage/emulated" { None } else { Some(s) }
    });
    Ok(FolderListing { current: base.to_string_lossy().to_string(), parent, folders })
}

#[tauri::command]
fn create_folder(parent: String, name: String) -> Result<String, String> {
    let target = PathBuf::from(parent.trim()).join(sanitize_name(&name));
    fs::create_dir_all(&target).map_err(|e| e.to_string())?;
    Ok(target.to_string_lossy().to_string())
}

#[tauri::command]
fn pick_storage_folder(app: tauri::AppHandle) -> Result<String, String> {
    #[cfg(not(target_os = "android"))]
    {
        let current = resolve_storage_dir(&app);
        let _ = fs::create_dir_all(&current);
        let picked = rfd::FileDialog::new().set_title("Choose Music Storage Folder").set_directory(&current)
            .pick_folder().ok_or("Cancelled")?;
        fs::create_dir_all(&picked).map_err(|e| e.to_string())?;
        save_storage_dir(&app, &picked)?;
        Ok(picked.to_string_lossy().to_string())
    }
    #[cfg(target_os = "android")]
    { let _ = app; Err("USE_IN_APP_PICKER".into()) }
}

#[tauri::command]
fn open_storage_folder(app: tauri::AppHandle) {
    let dir = resolve_storage_dir(&app);
    let _ = fs::create_dir_all(&dir);
    #[cfg(not(target_os = "android"))]
    { let _ = opener::open(dir); }
}

#[tauri::command]
async fn search_deezer(state: State<'_, AppState>, query: String, search_type: String) -> Result<Vec<TrackItem>, String> {
    deezer_search_internal(&state.http, &query, &search_type).await
}

#[tauri::command]
async fn resolve_music_link(state: State<'_, AppState>, url: String) -> Result<Vec<TrackItem>, String> {
    let raw = url.trim().to_string();
    if raw.is_empty() { return Err("Please paste a Deezer or Spotify link.".into()); }
    let mut final_url = raw.clone();
    if raw.contains("spotify.link") || raw.contains("deezer.page.link") || raw.contains("link.deezer.com") {
        if let Ok(resp) = state.http.get(&raw).send().await { final_url = resp.url().to_string(); }
    }
    if final_url.contains("deezer.com") {
        if let Some(id) = extract_id_after(&final_url, "/track/") {
            let obj: serde_json::Value = state.http.get(format!("https://api.deezer.com/track/{}", id))
                .send().await.map_err(|e| e.to_string())?.json().await.map_err(|e| e.to_string())?;
            if let Some(title) = obj["title"].as_str() {
                let img = obj["album"]["cover_small"].as_str().or_else(|| obj["album"]["cover_medium"].as_str()).unwrap_or("").to_string();
                return Ok(vec![TrackItem {
                    id, title: title.to_string(), artist: obj["artist"]["name"].as_str().unwrap_or("").to_string(),
                    album: obj["album"]["title"].as_str().map(String::from), image_url: img, track_type: "track".into(),
                }]);
            }
            return Err("Deezer track not found.".into());
        }
        if let Some(id) = extract_id_after(&final_url, "/album/") {
            let obj: serde_json::Value = state.http.get(format!("https://api.deezer.com/album/{}", id))
                .send().await.map_err(|e| e.to_string())?.json().await.map_err(|e| e.to_string())?;
            if let Some(title) = obj["title"].as_str() {
                let img = obj["cover_small"].as_str().or_else(|| obj["cover_medium"].as_str()).unwrap_or("").to_string();
                return Ok(vec![TrackItem {
                    id, title: title.to_string(), artist: obj["artist"]["name"].as_str().unwrap_or("").to_string(),
                    album: Some(title.to_string()), image_url: img, track_type: "album".into(),
                }]);
            }
            return Err("Deezer album not found.".into());
        }
        if let Some(id) = extract_id_after(&final_url, "/playlist/") {
            let obj: serde_json::Value = state.http.get(format!("https://api.deezer.com/playlist/{}", id))
                .send().await.map_err(|e| e.to_string())?.json().await.map_err(|e| e.to_string())?;
            if let Some(title) = obj["title"].as_str() {
                let img = obj["picture_medium"].as_str().or_else(|| obj["picture_small"].as_str()).unwrap_or("").to_string();
                let creator = obj["creator"]["name"].as_str().unwrap_or("Deezer Playlist").to_string();
                return Ok(vec![TrackItem {
                    id, title: title.to_string(), artist: creator,
                    album: Some(title.to_string()), image_url: img, track_type: "playlist".into(),
                }]);
            }
            return Err("Deezer playlist not found.".into());
        }
        return Err("Unsupported Deezer link.".into());
    }
    if final_url.contains("spotify.com") {
        if final_url.contains("/playlist/") {
            let id = extract_id_after(&final_url, "/playlist/").ok_or("Invalid Spotify playlist link.")?;
            let canonical = format!("https://open.spotify.com/playlist/{}", id);
            let (mut title, mut creator, mut img) = (String::from("Spotify Playlist"), String::from("Spotify"), String::new());
            if let Ok(resp) = state.http.get(format!("https://open.spotify.com/oembed?url={}", urlencoding::encode(&canonical))).send().await {
                if let Ok(j) = resp.json::<serde_json::Value>().await {
                    if let Some(t) = j["title"].as_str() { title = t.to_string(); }
                    if let Some(a) = j["author_name"].as_str() { if !a.is_empty() { creator = a.to_string(); } }
                    if let Some(th) = j["thumbnail_url"].as_str() { img = th.to_string(); }
                }
            }
            return Ok(vec![TrackItem { id: format!("sp:{}", id), title, artist: creator, album: None, image_url: img, track_type: "playlist".into() }]);
        }
        let is_album = final_url.contains("/album/");
        let search_type = if is_album { "album" } else { "track" };
        let id = if is_album { extract_id_after(&final_url, "/album/") } else { extract_id_after(&final_url, "/track/") }.ok_or("Unsupported Spotify link.")?;
        let canonical = format!("https://open.spotify.com/{}/{}", search_type, id);
        let (mut title, mut artist) = (String::new(), String::new());
        if let Ok(resp) = state.http.get(&canonical).header(USER_AGENT, "facebookexternalhit/1.1").send().await {
            if let Ok(html) = resp.text().await {
                if let Some(raw_t) = extract_tag_between(&html, "<title>", "</title>") {
                    let base = raw_t.split(" | Spotify").next().unwrap_or(&raw_t).trim();
                    for sep in [" - song and lyrics by ", " - song by ", " - Single by ", " - Album by ", " - EP by "] {
                        if let Some((t, a)) = base.split_once(sep) { title = t.trim().into(); artist = a.trim().into(); break; }
                    }
                    if title.is_empty() { title = base.into(); }
                }
                if artist.is_empty() {
                    if let Some(desc) = extract_tag_between(&html, "property=\"og:description\" content=\"", "\"") {
                        if let Some(first) = desc.split('\u{00b7}').next() { artist = first.trim().into(); }
                    }
                }
            }
        }
        if title.is_empty() {
            if let Ok(resp) = state.http.get(format!("https://open.spotify.com/oembed?url={}", urlencoding::encode(&canonical))).send().await {
                if let Ok(j) = resp.json::<serde_json::Value>().await {
                    title = j["title"].as_str().unwrap_or("").into();
                    artist = j["author_name"].as_str().unwrap_or("").into();
                }
            }
        }
        if title.is_empty() { return Err("Could not read Spotify link.".into()); }
        let query = if artist.is_empty() { title.clone() } else { format!("{} {}", artist, title) };
        let mut matches = deezer_search_internal(&state.http, &query, search_type).await?;
        if matches.is_empty() && !artist.is_empty() { matches = deezer_search_internal(&state.http, &title, search_type).await?; }
        matches.truncate(6);
        if matches.is_empty() { return Err(format!("No Deezer match found for \"{}\".", query)); }
        return Ok(matches);
    }
    Err("Please paste a valid Deezer or Spotify link.".into())
}

#[tauri::command]
async fn get_home_mixes(state: State<'_, AppState>, date_seed: String) -> Result<HomeMixesResponse, String> {
    let mut us_artists: Vec<(u64, String, String)> = Vec::new();
    let mut seen_art = HashSet::new();

    for pl_id in ["1313621735", "3155776842"] {
        if let Ok(resp) = state.http
            .get(format!("https://api.deezer.com/playlist/{}/tracks?limit=50", pl_id))
            .header("Accept-Language", "en-US")
            .timeout(Duration::from_secs(4))
            .send().await
        {
            if let Ok(j) = resp.json::<serde_json::Value>().await {
                if let Some(arr) = j["data"].as_array() {
                    for obj in arr {
                        let aid = obj["artist"]["id"].to_string();
                        let aname = obj["artist"]["name"].as_str().unwrap_or("").trim().to_string();
                        if aid.is_empty() || aname.is_empty() { continue; }
                        let low = aname.to_lowercase();
                        if low.contains("hörbuch") || low.contains("audiobook") || low.contains("schule") || low.contains("teufelskicker") { continue; }
                        if seen_art.insert(aid.clone()) {
                            us_artists.push((simple_hash(&format!("{}:usart:{}", date_seed, aid)), aid, aname));
                        }
                    }
                }
            }
        }
        if us_artists.len() >= 16 { break; }
    }
    us_artists.sort_by_key(|x| x.0);

    let mut artist_mixes: Vec<TrackItem> = Vec::new();
    if !us_artists.is_empty() {
        let mut art_set = tokio::task::JoinSet::new();
        for (idx, (_, aid, aname)) in us_artists.into_iter().take(6).enumerate() {
            let c = state.http.clone();
            art_set.spawn(async move {
                let mut img = String::new();
                if let Ok(resp) = c.get(format!("https://api.deezer.com/artist/{}", aid))
                    .timeout(Duration::from_secs(3))
                    .send().await
                {
                    if let Ok(j) = resp.json::<serde_json::Value>().await {
                        img = j["picture_medium"].as_str().or_else(|| j["picture_small"].as_str()).unwrap_or("").to_string();
                    }
                }
                (idx, TrackItem {
                    id: format!("artist:{}", aid),
                    title: format!("{} Mix", aname),
                    artist: aname,
                    album: None,
                    image_url: img,
                    track_type: "playlist".into(),
                })
            });
        }
        let mut art_res: Vec<(usize, TrackItem)> = Vec::new();
        while let Some(Ok(item)) = art_set.join_next().await { art_res.push(item); }
        art_res.sort_by_key(|x| x.0);
        artist_mixes = art_res.into_iter().map(|x| x.1).collect();
    }

    // Curated fallback if offline or API blocked
    if artist_mixes.is_empty() {
        artist_mixes = vec![
            TrackItem { id: "artist:288166".into(), title: "Taylor Swift Mix".into(), artist: "Taylor Swift".into(), album: None, image_url: "https://e-cdns-images.dzcdn.net/images/artist/194eb84e4f8d9b89694e214d0ad4b7be/250x250-000000-80-0-0.jpg".into(), track_type: "playlist".into() },
            TrackItem { id: "artist:140685".into(), title: "Drake Mix".into(), artist: "Drake".into(), album: None, image_url: "https://e-cdns-images.dzcdn.net/images/artist/5d2ae4a100f91b489efd1e227361a9e5/250x250-000000-80-0-0.jpg".into(), track_type: "playlist".into() },
            TrackItem { id: "artist:13".into(), title: "Eminem Mix".into(), artist: "Eminem".into(), album: None, image_url: "https://e-cdns-images.dzcdn.net/images/artist/1f11e9a7e657c2b5ec1e21b0dc372f87/250x250-000000-80-0-0.jpg".into(), track_type: "playlist".into() },
            TrackItem { id: "artist:9635624".into(), title: "The Weeknd Mix".into(), artist: "The Weeknd".into(), album: None, image_url: "https://e-cdns-images.dzcdn.net/images/artist/6e5f3f038f28f09dfd306b9b23b1298c/250x250-000000-80-0-0.jpg".into(), track_type: "playlist".into() },
            TrackItem { id: "artist:8706544".into(), title: "Billie Eilish Mix".into(), artist: "Billie Eilish".into(), album: None, image_url: "https://e-cdns-images.dzcdn.net/images/artist/e0892095f9e9d6d3968fa3d6668ce0e2/250x250-000000-80-0-0.jpg".into(), track_type: "playlist".into() },
            TrackItem { id: "artist:384236".into(), title: "Bruno Mars Mix".into(), artist: "Bruno Mars".into(), album: None, image_url: "https://e-cdns-images.dzcdn.net/images/artist/d1f93931215b22b6ae0bf5ec28e4695b/250x250-000000-80-0-0.jpg".into(), track_type: "playlist".into() },
        ];
    }

    let allowed_genres = ["Pop", "Hip-Hop", "Rap/Hip Hop", "Rock", "R&B", "Electronic", "Dance", "Alternative", "Indie", "Soul & Funk", "Jazz", "Metal"];
    let mut picked: Vec<(u64, String)> = allowed_genres.iter()
        .map(|g| (simple_hash(&format!("{}:usgen:{}", date_seed, g)), g.to_string()))
        .collect();
    picked.sort_by_key(|x| x.0);

    let mut gen_set = tokio::task::JoinSet::new();
    for (idx, (_, gname)) in picked.into_iter().take(6).enumerate() {
        let c = state.http.clone();
        gen_set.spawn(async move {
            let url = format!("https://api.deezer.com/search/playlist?q={}&limit=3", urlencoding::encode(&gname));
            if let Ok(resp) = c.get(&url).header("Accept-Language", "en-US").timeout(Duration::from_secs(3)).send().await {
                if let Ok(j) = resp.json::<serde_json::Value>().await {
                    if let Some(pl) = j["data"].as_array().and_then(|a| a.first()) {
                        let pid = pl["id"].to_string();
                        let pimg = pl["picture_medium"].as_str().or_else(|| pl["picture_small"].as_str()).unwrap_or("").to_string();
                        if !pid.is_empty() {
                            return Some((idx, TrackItem {
                                id: pid,
                                title: format!("{} Mix", gname),
                                artist: pl["title"].as_str().unwrap_or("Genre Mix").to_string(),
                                album: None,
                                image_url: pimg,
                                track_type: "playlist".into(),
                            }));
                        }
                    }
                }
            }
            None
        });
    }
    let mut g_found: Vec<(usize, TrackItem)> = Vec::new();
    while let Some(Ok(Some(item))) = gen_set.join_next().await { g_found.push(item); }
    g_found.sort_by_key(|x| x.0);
    let mut genre_mixes: Vec<TrackItem> = g_found.into_iter().map(|x| x.1).collect();

    if genre_mixes.is_empty() {
        genre_mixes = vec![
            TrackItem { id: "3155776842".into(), title: "Pop Mix".into(), artist: "Top Hits".into(), album: None, image_url: "https://e-cdns-images.dzcdn.net/images/playlist/7d9e4a8b7c6d5e4f3a2b1c0d9e8f7a6b/250x250-000000-80-0-0.jpg".into(), track_type: "playlist".into() },
            TrackItem { id: "1313621735".into(), title: "Hip-Hop Mix".into(), artist: "Urban Beats".into(), album: None, image_url: "https://e-cdns-images.dzcdn.net/images/playlist/4a5b6c7d8e9f0a1b2c3d4e5f6a7b8c9d/250x250-000000-80-0-0.jpg".into(), track_type: "playlist".into() },
            TrackItem { id: "11161893".into(), title: "Rock Mix".into(), artist: "Guitar Anthems".into(), album: None, image_url: "https://e-cdns-images.dzcdn.net/images/playlist/1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d/250x250-000000-80-0-0.jpg".into(), track_type: "playlist".into() },
            TrackItem { id: "1963205762".into(), title: "R&B Mix".into(), artist: "Smooth R&B".into(), album: None, image_url: "https://e-cdns-images.dzcdn.net/images/playlist/9f8e7d6c5b4a3f2e1d0c9b8a7f6e5d4c/250x250-000000-80-0-0.jpg".into(), track_type: "playlist".into() },
            TrackItem { id: "11161903".into(), title: "Electronic Mix".into(), artist: "Club Dance".into(), album: None, image_url: "https://e-cdns-images.dzcdn.net/images/playlist/5c6d7e8f9a0b1c2d3e4f5a6b7c8d9e0f/250x250-000000-80-0-0.jpg".into(), track_type: "playlist".into() },
            TrackItem { id: "11161913".into(), title: "Jazz Mix".into(), artist: "Classic Jazz".into(), album: None, image_url: "https://e-cdns-images.dzcdn.net/images/playlist/3d4e5f6a7b8c9d0e1f2a3b4c5d6e7f8a/250x250-000000-80-0-0.jpg".into(), track_type: "playlist".into() },
        ];
    }

    Ok(HomeMixesResponse { artist_mixes, genre_mixes })
}

#[tauri::command]
async fn get_album_tracks(state: State<'_, AppState>, album_id: String, cover_url: String) -> Result<Vec<TrackItem>, String> {
    let res = state.http.get(format!("https://api.deezer.com/album/{}/tracks", album_id))
        .send().await.map_err(|e| e.to_string())?.json::<serde_json::Value>().await.map_err(|e| e.to_string())?;
    let mut tracks = Vec::new();
    if let Some(data) = res["data"].as_array() {
        for obj in data {
            tracks.push(TrackItem {
                id: obj["id"].to_string(), title: obj["title"].as_str().unwrap_or("").to_string(),
                artist: obj["artist"]["name"].as_str().unwrap_or("").to_string(),
                album: None, image_url: cover_url.clone(), track_type: "track".into(),
            });
        }
    }
    Ok(tracks)
}

#[tauri::command]
async fn get_playlist_tracks(state: State<'_, AppState>, playlist_id: String, cover_url: String) -> Result<Vec<TrackItem>, String> {
    fetch_playlist_tracks_internal(&state.http, &playlist_id, &cover_url).await
}

#[tauri::command]
async fn download_track(
    app: tauri::AppHandle, state: State<'_, AppState>, track_id: String, arl: String, subfolder: Option<String>,
) -> Result<String, String> {
    let _item_guard = ActiveItemGuard::acquire(&state.active_items, &track_id)?;
    clear_item_pause(&state, &track_id);
    let _guard = DownloadFlagGuard::new(&app, &state.active_downloads);
    download_track_internal(&app, &state, &track_id, &track_id, &arl, subfolder.as_deref(), None).await
}

#[tauri::command]
async fn download_album(
    app: tauri::AppHandle, state: State<'_, AppState>, album_id: String, subfolder: String, arl: String,
) -> Result<usize, String> {
    let _item_guard = ActiveItemGuard::acquire(&state.active_items, &album_id)?;
    clear_item_pause(&state, &album_id);
    let _guard = DownloadFlagGuard::new(&app, &state.active_downloads);

    let album_dir = resolve_storage_dir(&app).join(sanitize_name(&subfolder));
    fs::create_dir_all(&album_dir).map_err(|e| format!("Cannot access folder ({}): {}", album_dir.display(), e))?;
    let resume_file = album_dir.join(".umi_progress.json");
    let mut completed: HashSet<String> = fs::read_to_string(&resume_file).ok()
        .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
        .map(|v| v.into_iter().collect()).unwrap_or_default();

    let res = state.http.get(format!("https://api.deezer.com/album/{}/tracks", album_id))
        .send().await.map_err(|e| e.to_string())?.json::<serde_json::Value>().await.map_err(|e| e.to_string())?;
    let ids: Vec<String> = res["data"].as_array()
        .map(|arr| arr.iter().map(|o| o["id"].to_string()).filter(|s| !s.is_empty()).collect()).unwrap_or_default();
    let total = ids.len();
    if total == 0 { return Err("Album has no tracks.".into()); }

    for (idx, tid) in ids.iter().enumerate() {
        if completed.contains(tid) { continue; }
        if is_item_paused(&state, &album_id) {
            let msg = format!("Paused ({}/{})", completed.len(), total);
            let _ = app.emit("download-progress", ProgressPayload {
                item_id: album_id.clone(), track_id: tid.clone(),
                percent: ((completed.len() as f64 / total as f64) * 100.0) as u32,
                status: msg.clone(), indeterminate: false,
            });
            return Err(msg);
        }
        let prefix = format!("Track {}/{}", idx + 1, total);
        download_track_internal(&app, &state, &album_id, tid, &arl, Some(&subfolder), Some(&prefix)).await?;
        completed.insert(tid.clone());
        if let Ok(json) = serde_json::to_string(&completed.iter().collect::<Vec<_>>()) { let _ = fs::write(&resume_file, json); }
    }
    let _ = fs::remove_file(&resume_file);
    Ok(total)
}

#[tauri::command]
async fn download_playlist(
    app: tauri::AppHandle, state: State<'_, AppState>, playlist_id: String, subfolder: String, arl: String,
) -> Result<usize, String> {
    let _item_guard = ActiveItemGuard::acquire(&state.active_items, &playlist_id)?;
    clear_item_pause(&state, &playlist_id);
    let _guard = DownloadFlagGuard::new(&app, &state.active_downloads);

    let folder_dir = resolve_storage_dir(&app).join(sanitize_name(&subfolder));
    fs::create_dir_all(&folder_dir).map_err(|e| format!("Cannot access folder ({}): {}", folder_dir.display(), e))?;
    let resume_file = folder_dir.join(".umi_progress.json");
    let mut completed: HashSet<String> = fs::read_to_string(&resume_file).ok()
        .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
        .map(|v| v.into_iter().collect()).unwrap_or_default();

    let tracks = fetch_playlist_tracks_internal(&state.http, &playlist_id, "").await?;
    let ids: Vec<String> = tracks.into_iter().map(|t| t.id).filter(|s| !s.is_empty()).collect();
    let total = ids.len();
    if total == 0 { return Err("Playlist has no tracks.".into()); }

    for (idx, tid) in ids.iter().enumerate() {
        if completed.contains(tid) { continue; }
        if is_item_paused(&state, &playlist_id) {
            let msg = format!("Paused ({}/{})", completed.len(), total);
            let _ = app.emit("download-progress", ProgressPayload {
                item_id: playlist_id.clone(), track_id: tid.clone(),
                percent: ((completed.len() as f64 / total as f64) * 100.0) as u32,
                status: msg.clone(), indeterminate: false,
            });
            return Err(msg);
        }
        let prefix = format!("Track {}/{}", idx + 1, total);
        download_track_internal(&app, &state, &playlist_id, tid, &arl, Some(&subfolder), Some(&prefix)).await?;
        completed.insert(tid.clone());
        if let Ok(json) = serde_json::to_string(&completed.iter().collect::<Vec<_>>()) { let _ = fs::write(&resume_file, json); }
    }
    let _ = fs::remove_file(&resume_file);
    Ok(total)
}

#[tauri::command]
fn pause_download(state: State<'_, AppState>) { state.pause_all.store(true, Ordering::SeqCst); }

#[tauri::command]
fn pause_item(state: State<'_, AppState>, item_id: String) {
    if let Ok(mut m) = state.paused_items.lock() { m.insert(item_id, true); }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            search_deezer,
            resolve_music_link,
            get_home_mixes,
            get_album_tracks,
            get_playlist_tracks,
            download_track,
            download_album,
            download_playlist,
            pause_download,
            pause_item,
            set_window_theme,
            get_storage_dir,
            set_storage_dir_cmd,
            list_directories,
            create_folder,
            pick_storage_folder,
            open_storage_folder,
            open_external_url
        ])
        .run(tauri::generate_context!())
        .expect("error while running Umi Muream");
}
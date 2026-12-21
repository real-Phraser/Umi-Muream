use blowfish::Blowfish;
use cbc::cipher::{block_padding::NoPadding, BlockDecryptMut, KeyIvInit};
use id3::{Tag, TagLike, Version};
use md5::{Digest, Md5};
use reqwest::header::{HeaderMap, HeaderValue, USER_AGENT};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::{Emitter, Manager, State};

type BfCbc = cbc::Decryptor<Blowfish>;

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";
const BF_SECRET: &[u8] = b"g4el58wc0zvf9na1";

#[derive(Default)]
struct AppState {
    pause_flag: Arc<AtomicBool>,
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
async fn search_deezer(query: String, search_type: String) -> Result<Vec<TrackItem>, String> {
    let client = reqwest::Client::new();
    let enc_q = urlencoding::encode(&query);
    let url = format!("https://api.deezer.com/search/{}?q={}", search_type, enc_q);

    let res = client
        .get(&url)
        .header(USER_AGENT, UA)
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
                    track_type: search_type.clone(),
                });
            }
        }
    }
    Ok(items)
}

#[tauri::command]
async fn get_album_tracks(album_id: String, cover_url: String) -> Result<Vec<TrackItem>, String> {
    let client = reqwest::Client::new();
    let url = format!("https://api.deezer.com/album/{}/tracks", album_id);

    let res = client
        .get(&url)
        .header(USER_AGENT, UA)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json::<serde_json::Value>()
        .await
        .map_err(|e| e.to_string())?;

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
) -> Result<String, String> {
    state.pause_flag.store(false, Ordering::SeqCst);
    let storage = resolve_storage_dir(&app);
    fs::create_dir_all(&storage).map_err(|e| e.to_string())?;

    let _ = app.emit("download-progress", ProgressPayload {
        track_id: track_id.clone(),
        percent: 0,
        status: "Connecting...".into(),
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
    let artist = results["ART_NAME"].as_str().unwrap_or("Unknown Artist");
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

    let key = derive_blowfish_key(&track_id);
    let iv = [0u8, 1, 2, 3, 4, 5, 6, 7];

    let mut stream = client.get(download_url).send().await.map_err(|e| e.to_string())?;
    let total_bytes = stream.content_length().unwrap_or(0);

    let safe_filename = format!("{} - {}.mp3", artist, title)
        .replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "_");
    let final_path = storage.join(&safe_filename);
    let part_path = storage.join(format!("{}.part", safe_filename));

    let mut out_file = File::create(&part_path).map_err(|e| e.to_string())?;
    let mut downloaded = 0u64;
    let mut chunk_idx = 0usize;
    let mut last_pct: i32 = -1;
    let mut pending: Vec<u8> = Vec::new();

    while let Some(chunk) = stream.chunk().await.map_err(|e| e.to_string())? {
        if state.pause_flag.load(Ordering::SeqCst) {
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
                    let _ = app.emit("download-progress", ProgressPayload {
                        track_id: track_id.clone(),
                        percent: pct as u32,
                        status: format!("Downloading {}", title),
                        indeterminate: false,
                    });
                }
            } else if chunk_idx % 48 == 0 {
                let mb = downloaded as f64 / (1024.0 * 1024.0);
                let _ = app.emit("download-progress", ProgressPayload {
                    track_id: track_id.clone(),
                    percent: 0,
                    status: format!("Downloading {:.1} MB...", mb),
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
        track_id: track_id.clone(),
        percent: 100,
        status: format!("Saved: {}", title),
        indeterminate: false,
    });

    Ok(safe_filename)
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
            get_album_tracks,
            download_track,
            pause_download,
            set_window_theme,
            get_storage_dir,
            pick_storage_folder,
            open_storage_folder
        ])
        .run(tauri::generate_context!())
        .expect("error while running Umi Muream");
}
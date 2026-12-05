mod auth;
mod curseforge;
mod spotify;

use chrono::Utc;
use discord_rich_presence::{activity, DiscordIpc, DiscordIpcClient};
use futures_util::{stream, StreamExt};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use sha2::Sha256;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::mpsc,
    fs,
    io::{self, Cursor, Read},
    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};
use tauri::{AppHandle, Emitter, Manager};
use uuid::Uuid;
use zip::ZipArchive;

const VERSION_MANIFEST_URL: &str =
    "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const USER_AGENT: &str = "OppaX2/Shadxw/0.7.0 (https://github.com/OppaX2/Shadxw)";
const DOWNLOAD_CONCURRENCY: usize = 8;

fn default_profile_memory_mb() -> u32 { 4096 }
fn default_profile_game_width() -> u32 { 1280 }
fn default_profile_game_height() -> u32 { 720 }

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Profile {
    id: String,
    name: String,
    version: String,
    loader: String,
    #[serde(default = "default_profile_memory_mb")]
    memory_mb: u32,
    #[serde(default = "default_profile_game_width")]
    game_width: u32,
    #[serde(default = "default_profile_game_height")]
    game_height: u32,
    #[serde(default)]
    fullscreen: bool,
    created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Settings {
    accent_color: String,
    language: String,
    motion_blur_enabled: bool,
    motion_blur_quality: String,
    motion_blur_intensity: u8,
    #[serde(default)]
    microsoft_client_id: String,
    #[serde(default)]
    spotify_client_id: String,
    #[serde(default)]
    discord_application_id: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            accent_color: "#e8e8e8".to_string(),
            language: "de".to_string(),
            motion_blur_enabled: false,
            motion_blur_quality: "performance".to_string(),
            motion_blur_intensity: 22,
            microsoft_client_id: String::new(),
            spotify_client_id: String::new(),
            discord_application_id: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct AppState {
    profiles: Vec<Profile>,
    active_profile_id: String,
    settings: Settings,
}

impl Default for AppState {
    fn default() -> Self {
        let id = "default".to_string();
        Self {
            profiles: vec![Profile {
                id: id.clone(),
                name: "Default".to_string(),
                version: "latest-release".to_string(),
                loader: "Vanilla".to_string(),
                memory_mb: default_profile_memory_mb(),
                game_width: default_profile_game_width(),
                game_height: default_profile_game_height(),
                fullscreen: false,
                created_at: Utc::now().to_rfc3339(),
            }],
            active_profile_id: id,
            settings: Settings::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct MinecraftVersion {
    id: String,
    #[serde(rename = "type")]
    version_type: String,
    url: String,
    release_time: String,
    #[serde(default)]
    sha1: Option<String>,
    #[serde(default)]
    time: Option<String>,
    #[serde(default)]
    compliance_level: Option<u8>,
}

#[derive(Debug, Deserialize)]
struct VersionManifest {
    versions: Vec<MinecraftVersion>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct InstallProgress {
    version_id: String,
    stage: String,
    message: String,
    current_file: String,
    completed_files: u64,
    total_files: u64,
    bytes_downloaded: u64,
    total_bytes: u64,
    percent: u8,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct InstallResult {
    version_id: String,
    downloaded_files: u64,
    cached_files: u64,
    java_major_version: Option<u64>,
    game_directory: String,
}

#[derive(Debug, Clone)]
struct DownloadJob {
    url: String,
    target: PathBuf,
    sha1: Option<String>,
    size: Option<u64>,
}

fn state_file(app: &AppHandle) -> Result<PathBuf, String> {
    let mut path = app.path().app_config_dir().map_err(|e| e.to_string())?;
    fs::create_dir_all(&path)
        .map_err(|e| format!("Config-Verzeichnis konnte nicht erstellt werden: {e}"))?;
    path.push("state.json");
    Ok(path)
}

fn game_root(app: &AppHandle) -> Result<PathBuf, String> {
    let path = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("Shadxw-Datenordner konnte nicht ermittelt werden: {e}"))?
        .join("game");
    fs::create_dir_all(&path)
        .map_err(|e| format!("Minecraft-Datenordner konnte nicht erstellt werden: {e}"))?;
    Ok(path)
}

fn read_state(app: &AppHandle) -> Result<AppState, String> {
    let path = state_file(app)?;
    if !path.exists() {
        let state = AppState::default();
        write_state(app, &state)?;
        return Ok(state);
    }

    let raw = fs::read_to_string(path)
        .map_err(|e| format!("Shadxw-Konfiguration konnte nicht gelesen werden: {e}"))?;
    let mut state: AppState = serde_json::from_str(&raw)
        .map_err(|e| format!("Shadxw-Konfiguration ist beschädigt: {e}"))?;

    if state.profiles.is_empty() {
        state = AppState::default();
        write_state(app, &state)?;
    }
    if !state
        .profiles
        .iter()
        .any(|profile| profile.id == state.active_profile_id)
    {
        state.active_profile_id = state.profiles[0].id.clone();
    }
    Ok(state)
}

fn write_state(app: &AppHandle, state: &AppState) -> Result<(), String> {
    let path = state_file(app)?;
    let temporary = path.with_extension("json.tmp");
    let data = serde_json::to_vec_pretty(state).map_err(|e| e.to_string())?;
    fs::write(&temporary, data)
        .map_err(|e| format!("Konfiguration konnte nicht gespeichert werden: {e}"))?;

    // Windows cannot reliably replace an existing destination with rename.
    let backup = path.with_extension("json.bak");
    if path.exists() {
        if backup.exists() {
            fs::remove_file(&backup).map_err(|e| e.to_string())?;
        }
        fs::rename(&path, &backup)
            .map_err(|e| format!("Alte Konfiguration konnte nicht gesichert werden: {e}"))?;
    }
    if let Err(error) = fs::rename(&temporary, &path) {
        if backup.exists() {
            let _ = fs::rename(&backup, &path);
        }
        return Err(format!("Konfiguration konnte nicht finalisiert werden: {error}"));
    }
    if backup.exists() {
        let _ = fs::remove_file(backup);
    }
    Ok(())
}

#[tauri::command]
fn get_app_state(app: AppHandle) -> Result<AppState, String> {
    read_state(&app)
}

#[tauri::command]
fn create_profile(
    app: AppHandle,
    name: String,
    version: String,
    loader: String,
) -> Result<AppState, String> {
    let clean_name = name.trim();
    if clean_name.is_empty() || clean_name.chars().count() > 32 {
        return Err("Der Profilname muss zwischen 1 und 32 Zeichen lang sein.".to_string());
    }
    let mut state = read_state(&app)?;
    if state
        .profiles
        .iter()
        .any(|profile| profile.name.eq_ignore_ascii_case(clean_name))
    {
        return Err("Ein Profil mit diesem Namen existiert bereits.".to_string());
    }
    let allowed_loaders = ["Vanilla", "Fabric", "Forge", "NeoForge", "Quilt"];
    if !allowed_loaders.contains(&loader.as_str()) {
        return Err("Unbekannter Modloader.".to_string());
    }

    let profile = Profile {
        id: Uuid::new_v4().to_string(),
        name: clean_name.to_string(),
        version: if version.trim().is_empty() {
            "latest-release".to_string()
        } else {
            version
        },
        loader,
        memory_mb: default_profile_memory_mb(),
        game_width: default_profile_game_width(),
        game_height: default_profile_game_height(),
        fullscreen: false,
        created_at: Utc::now().to_rfc3339(),
    };
    state.active_profile_id = profile.id.clone();
    state.profiles.push(profile);
    write_state(&app, &state)?;
    Ok(state)
}


#[tauri::command]
fn update_profile(
    app: AppHandle,
    profile_id: String,
    name: String,
    version: String,
    loader: String,
    memory_mb: u32,
    game_width: u32,
    game_height: u32,
    fullscreen: bool,
) -> Result<AppState, String> {
    let clean_name = name.trim();
    if clean_name.is_empty() || clean_name.chars().count() > 32 {
        return Err("Der Profilname muss zwischen 1 und 32 Zeichen lang sein.".to_string());
    }
    if version.trim().is_empty()
        || version.len() > 80
        || (version != "latest-release" && !version.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')))
    {
        return Err("Ungültige Minecraft-Version.".to_string());
    }
    let allowed_loaders = ["Vanilla", "Fabric", "Forge", "NeoForge", "Quilt"];
    if !allowed_loaders.contains(&loader.as_str()) {
        return Err("Unbekannter Modloader.".to_string());
    }
    if !(1024..=32768).contains(&memory_mb) {
        return Err("Der RAM-Wert muss zwischen 1024 und 32768 MB liegen.".to_string());
    }
    if !(640..=3840).contains(&game_width) || !(360..=2160).contains(&game_height) {
        return Err("Die Auflösung muss zwischen 640×360 und 3840×2160 liegen.".to_string());
    }

    let mut state = read_state(&app)?;
    if state.profiles.iter().any(|profile| profile.id != profile_id && profile.name.eq_ignore_ascii_case(clean_name)) {
        return Err("Ein Profil mit diesem Namen existiert bereits.".to_string());
    }
    let profile = state.profiles.iter_mut()
        .find(|profile| profile.id == profile_id)
        .ok_or_else(|| "Profil wurde nicht gefunden.".to_string())?;
    profile.name = clean_name.to_string();
    profile.version = version;
    profile.loader = loader;
    profile.memory_mb = memory_mb;
    profile.game_width = game_width;
    profile.game_height = game_height;
    profile.fullscreen = fullscreen;
    write_state(&app, &state)?;
    Ok(state)
}

#[tauri::command]
fn delete_profile(app: AppHandle, profile_id: String) -> Result<AppState, String> {
    let mut state = read_state(&app)?;
    if state.profiles.len() <= 1 {
        return Err("Das letzte Profil kann nicht gelöscht werden.".to_string());
    }
    let before = state.profiles.len();
    state.profiles.retain(|profile| profile.id != profile_id);
    if state.profiles.len() == before {
        return Err("Profil wurde nicht gefunden.".to_string());
    }
    if state.active_profile_id == profile_id {
        state.active_profile_id = state.profiles[0].id.clone();
    }
    write_state(&app, &state)?;
    Ok(state)
}

#[tauri::command]
fn set_active_profile(app: AppHandle, profile_id: String) -> Result<AppState, String> {
    let mut state = read_state(&app)?;
    if !state.profiles.iter().any(|profile| profile.id == profile_id) {
        return Err("Profil wurde nicht gefunden.".to_string());
    }
    state.active_profile_id = profile_id;
    write_state(&app, &state)?;
    Ok(state)
}

#[tauri::command]
fn set_profile_version(
    app: AppHandle,
    profile_id: String,
    version: String,
) -> Result<AppState, String> {
    let mut state = read_state(&app)?;
    let profile = state
        .profiles
        .iter_mut()
        .find(|profile| profile.id == profile_id)
        .ok_or_else(|| "Profil wurde nicht gefunden.".to_string())?;
    if version.trim().is_empty() || version.len() > 80 {
        return Err("Ungültige Minecraft-Version.".to_string());
    }
    profile.version = version;
    write_state(&app, &state)?;
    Ok(state)
}

#[tauri::command]
fn save_settings(app: AppHandle, mut settings: Settings) -> Result<AppState, String> {
    if settings.accent_color.len() != 7
        || !settings.accent_color.starts_with('#')
        || !settings.accent_color[1..]
            .chars()
            .all(|character| character.is_ascii_hexdigit())
    {
        return Err("Ungültige Akzentfarbe.".to_string());
    }
    if !["de", "en"].contains(&settings.language.as_str()) {
        settings.language = "de".to_string();
    }
    if !["performance", "balanced", "quality"].contains(&settings.motion_blur_quality.as_str()) {
        settings.motion_blur_quality = "performance".to_string();
    }
    settings.motion_blur_intensity = settings.motion_blur_intensity.clamp(5, 55);
    if !settings.spotify_client_id.is_empty()
        && (settings.spotify_client_id.len() != 32 || !settings.spotify_client_id.chars().all(|c| c.is_ascii_alphanumeric()))
    {
        return Err("Ungültige Spotify-Client-ID.".to_string());
    }
    if !settings.discord_application_id.is_empty()
        && (!(17..=20).contains(&settings.discord_application_id.len())
            || !settings.discord_application_id.chars().all(|c| c.is_ascii_digit()))
    {
        return Err("Die Discord Application ID muss aus 17 bis 20 Ziffern bestehen.".to_string());
    }
    let mut state = read_state(&app)?;
    state.settings = settings;
    write_state(&app, &state)?;
    Ok(state)
}

fn http_client() -> Result<Client, String> {
    Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|e| format!("HTTP-Client konnte nicht erstellt werden: {e}"))
}

async fn get_bytes(client: &Client, url: &str) -> Result<Vec<u8>, String> {
    if !url.starts_with("https://") {
        return Err("Unsichere Download-Adresse abgelehnt (HTTPS erforderlich).".to_string());
    }
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Download fehlgeschlagen: {e}"))?;
    if !response.status().is_success() {
        return Err(format!("Download-Server antwortete mit HTTP {} ({url}).", response.status()));
    }
    response
        .bytes()
        .await
        .map(|bytes| bytes.to_vec())
        .map_err(|e| format!("Download-Daten konnten nicht gelesen werden: {e}"))
}

fn sha1_hex(bytes: &[u8]) -> String {
    let digest = Sha1::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn verify_sha1(bytes: &[u8], expected: Option<&str>, label: &str) -> Result<(), String> {
    if let Some(expected_hash) = expected {
        let actual = sha1_hex(bytes);
        if !actual.eq_ignore_ascii_case(expected_hash) {
            return Err(format!("SHA-1-Prüfung für {label} fehlgeschlagen. Datei wurde nicht übernommen."));
        }
    }
    Ok(())
}

fn safe_relative_path(raw: &str) -> Result<PathBuf, String> {
    let path = Path::new(raw);
    if raw.trim().is_empty()
        || raw.contains('\\')
        || raw.contains(':')
        || path.is_absolute()
        || path.components().any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(format!("Ungültiger relativer Download-Pfad: {raw}"));
    }
    Ok(path.to_path_buf())
}

fn path_is_cached(job: &DownloadJob) -> bool {
    let Ok(metadata) = fs::metadata(&job.target) else {
        return false;
    };
    if let Some(size) = job.size {
        if metadata.len() != size {
            return false;
        }
    }
    if let Some(expected_hash) = job.sha1.as_deref() {
        let Ok(bytes) = fs::read(&job.target) else {
            return false;
        };
        return sha1_hex(&bytes).eq_ignore_ascii_case(expected_hash);
    }
    true
}

async fn download_job(client: &Client, job: &DownloadJob) -> Result<u64, String> {
    if path_is_cached(job) {
        return Ok(0);
    }
    if !job.url.starts_with("https://") {
        return Err(format!("Unsichere Download-Adresse abgelehnt: {}", job.url));
    }
    if let Some(parent) = job.target.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Download-Ordner konnte nicht erstellt werden: {e}"))?;
    }

    let response = client
        .get(&job.url)
        .send()
        .await
        .map_err(|e| format!("Datei konnte nicht geladen werden ({}): {e}", job.url))?;
    if !response.status().is_success() {
        return Err(format!("Download-Server antwortete mit HTTP {} für {}.", response.status(), job.url));
    }
    let bytes = response
        .bytes()
        .await
        .map_err(|e| format!("Download-Daten konnten nicht gelesen werden: {e}"))?;

    if let Some(expected_size) = job.size {
        if bytes.len() as u64 != expected_size {
            return Err(format!("Dateigröße stimmt nicht: {} (erwartet {expected_size}, erhalten {}).", job.url, bytes.len()));
        }
    }
    verify_sha1(&bytes, job.sha1.as_deref(), &job.url)?;

    let temporary = job.target.with_extension("shadxw-download");
    fs::write(&temporary, &bytes)
        .map_err(|e| format!("Datei konnte nicht gespeichert werden: {e}"))?;
    if job.target.exists() {
        fs::remove_file(&job.target)
            .map_err(|e| format!("Alte Datei konnte nicht ersetzt werden: {e}"))?;
    }
    fs::rename(&temporary, &job.target)
        .map_err(|e| format!("Download konnte nicht finalisiert werden: {e}"))?;
    Ok(bytes.len() as u64)
}

fn library_rules_allow(library: &serde_json::Value) -> bool {
    let Some(rules) = library.get("rules").and_then(|value| value.as_array()) else {
        return true;
    };

    let mut allowed = false;
    for rule in rules {
        let mut matches = true;
        if let Some(os) = rule.get("os") {
            if let Some(name) = os.get("name").and_then(|value| value.as_str()) {
                if name != "windows" {
                    matches = false;
                }
            }
            if let Some(arch) = os.get("arch").and_then(|value| value.as_str()) {
                let current_arch = std::env::consts::ARCH;
                let is_32_bit = current_arch == "x86";
                if (arch == "x86" && !is_32_bit) || (arch != "x86" && is_32_bit) {
                    matches = false;
                }
            }
        }
        if let Some(features) = rule.get("features").and_then(|value| value.as_object()) {
            // Shadxw currently launches without demo/custom-resolution quick-play flags.
            if features.values().any(|value| value.as_bool() == Some(true)) {
                matches = false;
            }
        }
        if matches {
            allowed = rule.get("action").and_then(|value| value.as_str()) == Some("allow");
        }
    }
    allowed
}

fn maven_fallback(library: &serde_json::Value) -> Option<(String, String)> {
    let coordinate = library.get("name")?.as_str()?;
    let (coordinate, extension) = coordinate.split_once('@').unwrap_or((coordinate, "jar"));
    let parts: Vec<&str> = coordinate.split(':').collect();
    if parts.len() < 3 {
        return None;
    }
    let group_path = parts[0].replace('.', "/");
    let artifact = parts[1];
    let version = parts[2];
    let classifier = parts.get(3).copied();
    let file = match classifier {
        Some(classifier) => format!("{artifact}-{version}-{classifier}.{extension}"),
        None => format!("{artifact}-{version}.{extension}"),
    };
    let path = format!("{group_path}/{artifact}/{version}/{file}");
    let base = library
        .get("url")
        .and_then(|value| value.as_str())
        .unwrap_or("https://libraries.minecraft.net/")
        .trim_end_matches('/');
    Some((format!("{base}/{path}"), path))
}

fn add_library_jobs(libraries: &[serde_json::Value], root: &Path, jobs: &mut HashMap<PathBuf, DownloadJob>) -> Result<(), String> {
    for library in libraries {
        if !library_rules_allow(library) {
            continue;
        }

        if let Some(artifact) = library
            .get("downloads")
            .and_then(|value| value.get("artifact"))
        {
            if let (Some(url), Some(path)) = (
                artifact.get("url").and_then(|value| value.as_str()),
                artifact.get("path").and_then(|value| value.as_str()),
            ) {
                let relative = safe_relative_path(path)?;
                let job = DownloadJob {
                    url: url.to_string(),
                    target: root.join("libraries").join(relative),
                    sha1: artifact.get("sha1").and_then(|value| value.as_str()).map(str::to_string),
                    size: artifact.get("size").and_then(|value| value.as_u64()),
                };
                jobs.insert(job.target.clone(), job);
            }
        } else if let Some((url, path)) = maven_fallback(library) {
            // Older metadata may describe libraries only through Maven coordinates.
            let relative = safe_relative_path(&path)?;
            let job = DownloadJob {
                url,
                target: root.join("libraries").join(relative),
                sha1: None,
                size: None,
            };
            jobs.insert(job.target.clone(), job);
        }

        let native_classifier = library
            .get("natives")
            .and_then(|value| value.get("windows"))
            .and_then(|value| value.as_str())
            .map(|value| value.replace("${arch}", if std::env::consts::ARCH == "x86" { "32" } else { "64" }));
        if let (Some(classifier), Some(classifiers)) = (
            native_classifier,
            library.get("downloads").and_then(|value| value.get("classifiers")),
        ) {
            let mut selected = classifiers.get(&classifier);
            if selected.is_none() && !classifier.ends_with("-64") && std::env::consts::ARCH != "x86" {
                selected = classifiers.get(&format!("{classifier}-64"));
            }
            if let Some(native) = selected {
                if let (Some(url), Some(path)) = (
                    native.get("url").and_then(|value| value.as_str()),
                    native.get("path").and_then(|value| value.as_str()),
                ) {
                    let relative = safe_relative_path(path)?;
                    let job = DownloadJob {
                        url: url.to_string(),
                        target: root.join("libraries").join(relative),
                        sha1: native.get("sha1").and_then(|value| value.as_str()).map(str::to_string),
                        size: native.get("size").and_then(|value| value.as_u64()),
                    };
                    jobs.insert(job.target.clone(), job);
                }
            }
        }
    }
    Ok(())
}

fn emit_progress(app: &AppHandle, progress: InstallProgress) {
    let _ = app.emit("minecraft-install-progress", progress);
}

#[tauri::command]
async fn get_minecraft_versions() -> Result<Vec<MinecraftVersion>, String> {
    let client = http_client()?;
    let bytes = get_bytes(&client, VERSION_MANIFEST_URL).await
        .map_err(|e| format!("Mojang-Manifest konnte nicht erreicht werden: {e}"))?;
    let manifest: VersionManifest = serde_json::from_slice(&bytes)
        .map_err(|e| format!("Mojang-Manifest hat ein unerwartetes Format: {e}"))?;
    Ok(manifest.versions)
}

#[tauri::command]
fn get_installed_minecraft_versions(app: AppHandle) -> Result<Vec<String>, String> {
    let versions_dir = game_root(&app)?.join("versions");
    if !versions_dir.exists() {
        return Ok(Vec::new());
    }
    let mut installed = Vec::new();
    for entry in fs::read_dir(versions_dir).map_err(|e| format!("Installationen konnten nicht gelesen werden: {e}"))? {
        let entry = entry.map_err(|e| e.to_string())?;
        if !entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            continue;
        }
        let id = entry.file_name().to_string_lossy().to_string();
        let folder = entry.path();
        let marker = folder.join("shadxw-install.json");
        let client_jar = folder.join(format!("{id}.jar"));
        let version_json = folder.join(format!("{id}.json"));
        if marker.is_file() && client_jar.is_file() && version_json.is_file() {
            installed.push(id);
        }
    }
    installed.sort();
    Ok(installed)
}

#[tauri::command]
async fn install_minecraft_version(app: AppHandle, version_id: String) -> Result<InstallResult, String> {
    if version_id.is_empty()
        || version_id.len() > 64
        || !version_id.chars().all(|character| character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-'))
    {
        return Err("Ungültige Minecraft-Versions-ID.".to_string());
    }

    let client = http_client()?;
    let root = game_root(&app)?;
    emit_progress(&app, InstallProgress {
        version_id: version_id.clone(), stage: "preparing".to_string(),
        message: "Mojang-Version wird geprüft …".to_string(), current_file: String::new(),
        completed_files: 0, total_files: 0, bytes_downloaded: 0, total_bytes: 0, percent: 0,
    });

    let manifest_bytes = get_bytes(&client, VERSION_MANIFEST_URL).await?;
    let manifest: VersionManifest = serde_json::from_slice(&manifest_bytes)
        .map_err(|e| format!("Mojang-Manifest konnte nicht gelesen werden: {e}"))?;
    let version = manifest.versions.iter().find(|version| version.id == version_id)
        .ok_or_else(|| format!("Minecraft-Version {version_id} ist nicht im offiziellen Manifest enthalten."))?;

    let metadata_bytes = get_bytes(&client, &version.url).await?;
    verify_sha1(&metadata_bytes, version.sha1.as_deref(), &format!("Versionsmetadaten {version_id}"))?;
    let metadata: serde_json::Value = serde_json::from_slice(&metadata_bytes)
        .map_err(|e| format!("Versionsmetadaten für {version_id} sind ungültig: {e}"))?;

    let version_dir = root.join("versions").join(&version_id);
    fs::create_dir_all(&version_dir).map_err(|e| format!("Versionsordner konnte nicht erstellt werden: {e}"))?;
    let install_marker = version_dir.join("shadxw-install.json");
    if install_marker.exists() {
        fs::remove_file(&install_marker).map_err(|e| format!("Alter Installationsstatus konnte nicht entfernt werden: {e}"))?;
    }
    fs::write(version_dir.join(format!("{version_id}.json")), &metadata_bytes)
        .map_err(|e| format!("Versionsmetadaten konnten nicht gespeichert werden: {e}"))?;

    let mut jobs: HashMap<PathBuf, DownloadJob> = HashMap::new();
    let client_download = metadata.get("downloads").and_then(|value| value.get("client"))
        .ok_or_else(|| format!("Mojang stellt für {version_id} keine Client-JAR bereit."))?;
    let client_url = client_download.get("url").and_then(|value| value.as_str())
        .ok_or_else(|| format!("Client-Download-URL fehlt für {version_id}."))?;
    let client_job = DownloadJob {
        url: client_url.to_string(),
        target: version_dir.join(format!("{version_id}.jar")),
        sha1: client_download.get("sha1").and_then(|value| value.as_str()).map(str::to_string),
        size: client_download.get("size").and_then(|value| value.as_u64()),
    };
    jobs.insert(client_job.target.clone(), client_job);

    if let Some(libraries) = metadata.get("libraries").and_then(|value| value.as_array()) {
        add_library_jobs(libraries, &root, &mut jobs)?;
    }

    let mut asset_index_id = String::new();
    let mut asset_aliases: Vec<(PathBuf, PathBuf)> = Vec::new();
    if let Some(asset_index) = metadata.get("assetIndex").filter(|value| !value.is_null()) {
        let asset_url = asset_index.get("url").and_then(|value| value.as_str())
            .ok_or_else(|| format!("Asset-Index-URL fehlt für {version_id}."))?;
        asset_index_id = asset_index.get("id").and_then(|value| value.as_str())
            .unwrap_or_else(|| metadata.get("assets").and_then(|value| value.as_str()).unwrap_or("legacy"))
            .to_string();
        let index_bytes = get_bytes(&client, asset_url).await?;
        verify_sha1(&index_bytes, asset_index.get("sha1").and_then(|value| value.as_str()), "Asset-Index")?;
        let index_path = root.join("assets").join("indexes").join(format!("{asset_index_id}.json"));
        fs::create_dir_all(index_path.parent().ok_or_else(|| "Asset-Index-Pfad ist ungültig.".to_string())?)
            .map_err(|e| format!("Asset-Index-Ordner konnte nicht erstellt werden: {e}"))?;
        fs::write(index_path, &index_bytes).map_err(|e| format!("Asset-Index konnte nicht gespeichert werden: {e}"))?;

        let index: serde_json::Value = serde_json::from_slice(&index_bytes)
            .map_err(|e| format!("Asset-Index ist ungültig: {e}"))?;
        let is_virtual_index = index.get("virtual").and_then(|value| value.as_bool()).unwrap_or(false);
        let map_to_resources = metadata.get("map_to_resources").and_then(|value| value.as_bool()).unwrap_or(false);
        if let Some(objects) = index.get("objects").and_then(|value| value.as_object()) {
            for (asset_key, object) in objects {
                let Some(hash) = object.get("hash").and_then(|value| value.as_str()) else { continue; };
                if hash.len() != 40 || !hash.chars().all(|character| character.is_ascii_hexdigit()) {
                    continue;
                }
                let prefix = &hash[..2];
                let url = format!("https://resources.download.minecraft.net/{prefix}/{hash}");
                let target = root.join("assets").join("objects").join(prefix).join(hash);
                let job = DownloadJob {
                    url,
                    target: target.clone(),
                    sha1: Some(hash.to_ascii_lowercase()),
                    size: object.get("size").and_then(|value| value.as_u64()),
                };
                jobs.insert(target.clone(), job);
                if is_virtual_index && object.get("virtual").and_then(|value| value.as_bool()).unwrap_or(true) {
                    let relative_key = safe_relative_path(asset_key)?;
                    asset_aliases.push((target.clone(), root.join("assets").join("virtual").join(&asset_index_id).join(relative_key)));
                }
                if map_to_resources {
                    let relative_key = safe_relative_path(asset_key)?;
                    asset_aliases.push((target, root.join("resources").join(relative_key)));
                }
            }
        }
    }

    if let Some(logging_file) = metadata.get("logging").and_then(|value| value.get("client"))
        .and_then(|value| value.get("file"))
    {
        if let (Some(url), Some(id)) = (
            logging_file.get("url").and_then(|value| value.as_str()),
            logging_file.get("id").and_then(|value| value.as_str()),
        ) {
            let path = safe_relative_path(&format!("assets/log_configs/{id}"))?;
            let job = DownloadJob {
                url: url.to_string(),
                target: root.join(path),
                sha1: logging_file.get("sha1").and_then(|value| value.as_str()).map(str::to_string),
                size: logging_file.get("size").and_then(|value| value.as_u64()),
            };
            jobs.insert(job.target.clone(), job);
        }
    }

    let java_major_version = metadata.get("javaVersion").and_then(|value| value.get("majorVersion")).and_then(|value| value.as_u64());
    let all_jobs: Vec<DownloadJob> = jobs.into_values().collect();
    let cached_files = all_jobs.iter().filter(|job| path_is_cached(job)).count() as u64;
    let pending_jobs: Vec<DownloadJob> = all_jobs.into_iter().filter(|job| !path_is_cached(job)).collect();
    let total_files = pending_jobs.len() as u64;
    let total_bytes = pending_jobs.iter().fold(0u64, |total, job| total.saturating_add(job.size.unwrap_or(0)));

    emit_progress(&app, InstallProgress {
        version_id: version_id.clone(), stage: "downloading".to_string(),
        message: format!("Lade Minecraft-Dateien für {version_id} …"), current_file: String::new(),
        completed_files: 0, total_files, bytes_downloaded: 0, total_bytes, percent: if total_files == 0 { 100 } else { 0 },
    });

    let download_stream = stream::iter(pending_jobs.into_iter().map(|job| {
        let client = client.clone();
        async move {
            let label = job.target.file_name().and_then(|value| value.to_str()).unwrap_or("Datei").to_string();
            let bytes = download_job(&client, &job).await?;
            Ok::<(String, u64), String>((label, bytes))
        }
    })).buffer_unordered(DOWNLOAD_CONCURRENCY);
    futures_util::pin_mut!(download_stream);

    let mut completed_files = 0u64;
    let mut bytes_downloaded = 0u64;
    while let Some(result) = download_stream.next().await {
        let (current_file, bytes) = result?;
        completed_files += 1;
        bytes_downloaded = bytes_downloaded.saturating_add(bytes);
        let percent = if total_files == 0 { 100 } else { ((completed_files * 100) / total_files).min(100) as u8 };
        emit_progress(&app, InstallProgress {
            version_id: version_id.clone(), stage: "downloading".to_string(),
            message: format!("{completed_files} von {total_files} Dateien abgeschlossen"), current_file,
            completed_files, total_files, bytes_downloaded, total_bytes, percent,
        });
    }

    // Older versions use virtual legacy assets or a direct resources directory.
    for (source, destination) in &asset_aliases {
        if !source.is_file() {
            return Err(format!("Asset-Datei fehlt nach dem Download: {}", source.display()));
        }
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("Legacy-Asset-Ordner konnte nicht erstellt werden: {e}"))?;
        }
        if !destination.exists() {
            fs::copy(source, destination).map_err(|e| format!("Legacy-Asset konnte nicht vorbereitet werden: {e}"))?;
        }
    }

    let marker = serde_json::json!({
        "versionId": version_id.clone(),
        "installedAt": Utc::now().to_rfc3339(),
        "javaMajorVersion": java_major_version,
        "assetIndex": asset_index_id.clone(),
        "files": total_files + cached_files
    });
    fs::write(version_dir.join("shadxw-install.json"), serde_json::to_vec_pretty(&marker).map_err(|e| e.to_string())?)
        .map_err(|e| format!("Installationsstatus konnte nicht gespeichert werden: {e}"))?;

    emit_progress(&app, InstallProgress {
        version_id: version_id.clone(), stage: "complete".to_string(),
        message: format!("Minecraft {version_id} ist installiert."), current_file: String::new(),
        completed_files: total_files, total_files, bytes_downloaded, total_bytes, percent: 100,
    });

    Ok(InstallResult {
        version_id,
        downloaded_files: total_files,
        cached_files,
        java_major_version,
        game_directory: root.to_string_lossy().to_string(),
    })
}



#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct InstalledMod {
    file_name: String,
    size_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ModInstallResult {
    file_name: String,
    size_bytes: u64,
    required_dependencies: Vec<String>,
}

fn modrinth_loader_name(loader: &str) -> Result<&'static str, String> {
    match loader {
        "Fabric" => Ok("fabric"),
        "Quilt" => Ok("quilt"),
        "Forge" => Ok("forge"),
        "NeoForge" => Ok("neoforge"),
        _ => Err("Modrinth-Mods benötigen ein Fabric-, Quilt-, Forge- oder NeoForge-Profil.".to_string()),
    }
}

fn validate_modrinth_project_id(project_id: &str) -> Result<(), String> {
    if project_id.is_empty() || project_id.len() > 64
        || !project_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("Ungültige Modrinth-Projekt-ID.".to_string());
    }
    Ok(())
}

#[tauri::command]
async fn search_modrinth_projects(query: String, game_version: String, loader: String) -> Result<serde_json::Value, String> {
    let query = query.trim();
    if query.chars().count() < 2 || query.chars().count() > 80 {
        return Err("Die Mod-Suche benötigt 2 bis 80 Zeichen.".to_string());
    }
    if game_version.is_empty() || game_version.len() > 32
        || !game_version.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err("Ungültige Minecraft-Version für die Mod-Suche.".to_string());
    }
    let loader_name = modrinth_loader_name(&loader)?;
    let facets = serde_json::json!([
        ["project_type:mod"],
        [format!("versions:{game_version}")],
        [format!("categories:{loader_name}")]
    ]).to_string();
    let client = http_client()?;
    let response = client.get("https://api.modrinth.com/v2/search")
        .query(&[
            ("query", query),
            ("facets", facets.as_str()),
            ("limit", "20"),
            ("index", "relevance"),
        ])
        .send().await
        .map_err(|error| format!("Modrinth konnte nicht erreicht werden: {error}"))?;
    let status = response.status();
    let body = response.bytes().await.map_err(|error| format!("Modrinth-Antwort konnte nicht gelesen werden: {error}"))?;
    if !status.is_success() {
        let detail = String::from_utf8_lossy(&body);
        return Err(format!("Modrinth antwortete mit HTTP {status}: {}", detail.chars().take(240).collect::<String>()));
    }
    serde_json::from_slice(&body).map_err(|error| format!("Modrinth-Suchergebnis ist ungültig: {error}"))
}

#[tauri::command]
fn list_profile_mods(app: AppHandle, profile_id: String) -> Result<Vec<InstalledMod>, String> {
    let state = read_state(&app)?;
    if !state.profiles.iter().any(|profile| profile.id == profile_id) {
        return Err("Profil wurde nicht gefunden.".to_string());
    }
    let mods_dir = game_root(&app)?.join("instances").join(profile_id).join("mods");
    if !mods_dir.exists() {
        return Ok(Vec::new());
    }
    let mut mods = Vec::new();
    for entry in fs::read_dir(&mods_dir).map_err(|error| format!("Mod-Ordner konnte nicht gelesen werden: {error}"))? {
        let entry = entry.map_err(|error| error.to_string())?;
        let file_type = entry.file_type().map_err(|error| error.to_string())?;
        if !file_type.is_file() {
            continue;
        }
        let path = entry.path();
        if path.extension().and_then(|value| value.to_str()).map(|value| value.eq_ignore_ascii_case("jar")) != Some(true) {
            continue;
        }
        let metadata = entry.metadata().map_err(|error| error.to_string())?;
        mods.push(InstalledMod {
            file_name: entry.file_name().to_string_lossy().to_string(),
            size_bytes: metadata.len(),
        });
    }
    mods.sort_by(|a, b| a.file_name.to_lowercase().cmp(&b.file_name.to_lowercase()));
    Ok(mods)
}

#[tauri::command]
fn remove_profile_mod(app: AppHandle, profile_id: String, file_name: String) -> Result<(), String> {
    let state = read_state(&app)?;
    if !state.profiles.iter().any(|profile| profile.id == profile_id) {
        return Err("Profil wurde nicht gefunden.".to_string());
    }
    if file_name.is_empty() || file_name.len() > 180 || file_name.contains('/') || file_name.contains('\\')
        || Path::new(&file_name).file_name().and_then(|value| value.to_str()) != Some(file_name.as_str())
        || Path::new(&file_name).extension().and_then(|value| value.to_str()).map(|value| value.eq_ignore_ascii_case("jar")) != Some(true)
    {
        return Err("Ungültiger Mod-Dateiname.".to_string());
    }
    let mods_dir = game_root(&app)?.join("instances").join(profile_id).join("mods");
    let target = mods_dir.join(&file_name);
    let metadata = fs::symlink_metadata(&target).map_err(|error| format!("Mod-Datei wurde nicht gefunden: {error}"))?;
    if !metadata.file_type().is_file() {
        return Err("Es können nur reguläre JAR-Dateien entfernt werden.".to_string());
    }
    fs::remove_file(&target).map_err(|error| format!("Mod konnte nicht entfernt werden: {error}"))
}

async fn fetch_modrinth_compatible_version(
    client: &Client,
    project_id: &str,
    version_id: Option<&str>,
    game_version: &str,
    loader: &str,
) -> Result<serde_json::Value, String> {
    validate_modrinth_project_id(project_id)?;
    if let Some(version_id) = version_id {
        if version_id.is_empty() || version_id.len() > 64
            || !version_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err("Ungültige Modrinth-Versions-ID in einer Abhängigkeit.".to_string());
        }
        let response = client.get(format!("https://api.modrinth.com/v2/version/{version_id}"))
            .send().await
            .map_err(|error| format!("Modrinth-Version {version_id} konnte nicht geladen werden: {error}"))?;
        let status = response.status();
        let body = response.bytes().await.map_err(|error| error.to_string())?;
        if !status.is_success() {
            return Err(format!("Modrinth-Version {version_id}: HTTP {status}."));
        }
        let version: serde_json::Value = serde_json::from_slice(&body)
            .map_err(|error| format!("Modrinth-Version {version_id} ist ungültig: {error}"))?;
        let matches_game = version.get("game_versions").and_then(serde_json::Value::as_array)
            .map(|values| values.iter().any(|value| value.as_str() == Some(game_version)))
            .unwrap_or(false);
        let matches_loader = version.get("loaders").and_then(serde_json::Value::as_array)
            .map(|values| values.iter().any(|value| value.as_str() == Some(loader)))
            .unwrap_or(false);
        if !matches_game || !matches_loader {
            return Err(format!("Die festgelegte Modrinth-Abhängigkeit passt nicht zu Minecraft {game_version} und {loader}."));
        }
        return Ok(version);
    }

    let game_versions = serde_json::json!([game_version]).to_string();
    let loaders = serde_json::json!([loader]).to_string();
    let response = client.get(format!("https://api.modrinth.com/v2/project/{project_id}/version"))
        .query(&[("game_versions", game_versions.as_str()), ("loaders", loaders.as_str())])
        .send().await
        .map_err(|error| format!("Modrinth-Abhängigkeit {project_id} konnte nicht geladen werden: {error}"))?;
    let status = response.status();
    let body = response.bytes().await.map_err(|error| error.to_string())?;
    if !status.is_success() {
        return Err(format!("Modrinth-Abhängigkeit {project_id}: HTTP {status}."));
    }
    let versions: Vec<serde_json::Value> = serde_json::from_slice(&body)
        .map_err(|error| format!("Modrinth-Abhängigkeit {project_id} lieferte ungültige Versionsdaten: {error}"))?;
    versions.into_iter().next()
        .ok_or_else(|| format!("Für erforderliche Modrinth-Abhängigkeit {project_id} gibt es keine passende Version."))
}

#[tauri::command]
async fn install_modrinth_project(app: AppHandle, profile_id: String, project_id: String) -> Result<ModInstallResult, String> {
    validate_modrinth_project_id(&project_id)?;
    let state = read_state(&app)?;
    let profile = state.profiles.iter()
        .find(|profile| profile.id == profile_id)
        .ok_or_else(|| "Profil wurde nicht gefunden.".to_string())?
        .clone();
    let loader = modrinth_loader_name(&profile.loader)?;
    let root = game_root(&app)?;

    let game_version = if profile.version == "latest-release" {
        let client = http_client()?;
        let manifest_bytes = get_bytes(&client, VERSION_MANIFEST_URL).await?;
        let manifest: VersionManifest = serde_json::from_slice(&manifest_bytes)
            .map_err(|error| format!("Mojang-Versionsmanifest ist ungültig: {error}"))?;
        manifest.versions.iter().find(|version| version.version_type == "release")
            .map(|version| version.id.clone())
            .ok_or_else(|| "Aktuelle Minecraft-Version konnte nicht gefunden werden.".to_string())?
    } else {
        profile.version.clone()
    };
    let mods_dir = root.join("instances").join(&profile.id).join("mods");
    fs::create_dir_all(&mods_dir)
        .map_err(|error| format!("Mod-Ordner konnte nicht erstellt werden: {error}"))?;
    let staging_dir = mods_dir.join(format!(".shadxw-modrinth-{}", Uuid::new_v4()));
    fs::create_dir_all(&staging_dir)
        .map_err(|error| format!("Temporärer Mod-Ordner konnte nicht erstellt werden: {error}"))?;

    let client = http_client()?;
    let mut queue = VecDeque::<(String, Option<String>)>::new();
    queue.push_back((project_id.clone(), None));
    let mut seen = HashSet::<String>::new();
    let mut staged = Vec::<(String, PathBuf, u64)>::new();
    let mut required_dependencies = Vec::<String>::new();
    let mut root_file: Option<(String, u64)> = None;

    let install_result = async {
        while let Some((current_project_id, fixed_version_id)) = queue.pop_front() {
            let visit_key = fixed_version_id.as_ref()
                .map(|id| format!("version:{id}"))
                .unwrap_or_else(|| format!("project:{current_project_id}"));
            if !seen.insert(visit_key) {
                continue;
            }
            if seen.len() > 32 {
                return Err("Der Mod-Abhängigkeitsbaum überschreitet das Limit von 32 Projekten.".to_string());
            }

            let version = fetch_modrinth_compatible_version(
                &client,
                &current_project_id,
                fixed_version_id.as_deref(),
                &game_version,
                loader,
            ).await?;

            let dependencies = version.get("dependencies").and_then(|value| value.as_array())
                .cloned().unwrap_or_default();
            for dependency in dependencies {
                if dependency.get("dependency_type").and_then(|value| value.as_str()) != Some("required") {
                    continue;
                }
                let dependency_project = dependency.get("project_id").and_then(|value| value.as_str()).map(str::to_string);
                let dependency_version = dependency.get("version_id").and_then(|value| value.as_str()).map(str::to_string);
                if let Some(project_id) = dependency_project {
                    validate_modrinth_project_id(&project_id)?;
                    required_dependencies.push(project_id.clone());
                    queue.push_back((project_id, dependency_version));
                } else if let Some(version_id) = dependency_version {
                    queue.push_back((format!("version-{version_id}"), Some(version_id)));
                }
            }

            let files = version.get("files").and_then(|value| value.as_array())
                .ok_or_else(|| format!("Modrinth-Version für {current_project_id} enthält keine Dateien."))?;
            let selected_file = files.iter()
                .find(|file| file.get("primary").and_then(|value| value.as_bool()) == Some(true)
                    && file.get("filename").and_then(|value| value.as_str()).map(|name| name.to_ascii_lowercase().ends_with(".jar")) == Some(true))
                .or_else(|| files.iter().find(|file|
                    file.get("filename").and_then(|value| value.as_str()).map(|name| name.to_ascii_lowercase().ends_with(".jar")) == Some(true)))
                .ok_or_else(|| format!("Modrinth-Version für {current_project_id} stellt keine installierbare JAR-Datei bereit."))?;

            let file_name = selected_file.get("filename").and_then(|value| value.as_str())
                .ok_or_else(|| "Modrinth-Dateiname fehlt.".to_string())?.to_string();
            if file_name.len() > 180 || file_name.contains('/') || file_name.contains('\\')
                || Path::new(&file_name).file_name().and_then(|value| value.to_str()) != Some(file_name.as_str())
            {
                return Err("Modrinth lieferte einen ungültigen Dateinamen.".to_string());
            }
            let download_url = selected_file.get("url").and_then(|value| value.as_str())
                .ok_or_else(|| "Modrinth-Downloadadresse fehlt.".to_string())?;
            let parsed_url = reqwest::Url::parse(download_url)
                .map_err(|_| "Modrinth-Downloadadresse ist ungültig.".to_string())?;
            if parsed_url.scheme() != "https" || parsed_url.host_str() != Some("cdn.modrinth.com") || parsed_url.port().is_some() {
                return Err("Modrinth-Download wurde wegen einer nicht erlaubten Download-Domain blockiert.".to_string());
            }
            let sha1 = selected_file.pointer("/hashes/sha1").and_then(|value| value.as_str())
                .ok_or_else(|| "Modrinth-Datei enthält keinen SHA-1-Prüfwert.".to_string())?.to_string();
            let size = selected_file.get("size").and_then(|value| value.as_u64())
                .ok_or_else(|| "Modrinth-Dateigröße fehlt.".to_string())?;
            if size == 0 || size > 200 * 1024 * 1024 {
                return Err("Eine Mod-Datei ist leer oder überschreitet das 200-MB-Limit.".to_string());
            }

            let target = mods_dir.join(&file_name);
            let staged_path = staging_dir.join(&file_name);
            let job = DownloadJob {
                url: download_url.to_string(),
                target: staged_path.clone(),
                sha1: Some(sha1.clone()),
                size: Some(size),
            };
            if target.exists() {
                let existing_job = DownloadJob {
                    url: download_url.to_string(),
                    target: target.clone(),
                    sha1: Some(sha1),
                    size: Some(size),
                };
                if !path_is_cached(&existing_job) {
                    return Err(format!("Eine andere Datei namens {file_name} ist bereits installiert. Sie wurde nicht überschrieben."));
                }
            } else if !staged.iter().any(|(name, _, _)| name == &file_name) {
                download_job(&client, &job).await?;
                staged.push((file_name.clone(), staged_path, size));
            }

            if current_project_id == project_id {
                root_file = Some((file_name, size));
            }
        }

        let mut committed = Vec::<PathBuf>::new();
        for (file_name, staged_path, _) in &staged {
            let target = mods_dir.join(file_name);
            if target.exists() {
                continue;
            }
            if let Err(error) = fs::rename(staged_path, &target) {
                for committed_path in &committed {
                    let _ = fs::remove_file(committed_path);
                }
                return Err(format!("Mod-Datei {file_name} konnte nicht übernommen werden: {error}"));
            }
            committed.push(target);
        }
        Ok(())
    }.await;

    let _ = fs::remove_dir_all(&staging_dir);
    if let Err(error) = install_result {
        return Err(error);
    }

    let (file_name, size_bytes) = root_file
        .ok_or_else(|| "Die ausgewählte Mod wurde nicht in den Abhängigkeiten gefunden.".to_string())?;
    required_dependencies.sort();
    required_dependencies.dedup();
    Ok(ModInstallResult {
        file_name,
        size_bytes,
        required_dependencies,
    })
}

fn rotate_minecraft_log_if_needed(path: &Path) -> Result<(), String> {
    let Ok(metadata) = fs::metadata(path) else { return Ok(()); };
    if metadata.len() < 10 * 1024 * 1024 {
        return Ok(());
    }
    let previous = path.with_file_name("shadxw-launch.previous.log");
    if previous.exists() {
        fs::remove_file(&previous)
            .map_err(|error| format!("Vorheriges Minecraft-Log konnte nicht rotiert werden: {error}"))?;
    }
    fs::rename(path, &previous)
        .map_err(|error| format!("Minecraft-Log konnte nicht rotiert werden: {error}"))
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct MinecraftProcessExit {
    process_id: u32,
    success: bool,
    exit_code: Option<i32>,
    log_path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct LaunchResult {
    version_id: String,
    profile_name: String,
    java_path: String,
    process_id: u32,
}

fn find_java_executable(root: &Path, major: u64) -> Option<PathBuf> {
    let runtime_root = root.join("java-runtime").join(format!("temurin-{major}"));
    let mut pending = vec![(runtime_root.clone(), 0usize)];
    while let Some((directory, depth)) = pending.pop() {
        if depth > 5 { continue; }
        let Ok(entries) = fs::read_dir(&directory) else { continue; };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                let file_name = path.file_name().and_then(|value| value.to_str()).unwrap_or_default();
                if file_name.eq_ignore_ascii_case("javaw.exe") || file_name.eq_ignore_ascii_case("java.exe") {
                    return Some(path);
                }
            } else if path.is_dir() {
                pending.push((path, depth + 1));
            }
        }
    }
    None
}

async fn ensure_java_runtime(app: &AppHandle, root: &Path, major: u64, version_id: &str) -> Result<PathBuf, String> {
    if let Some(java) = find_java_executable(root, major) {
        return Ok(java);
    }
    let client = http_client()?;
    emit_progress(app, InstallProgress {
        version_id: version_id.to_string(), stage: "java".to_string(),
        message: format!("Java {major} Runtime wird vorbereitet …"), current_file: "Adoptium Runtime".to_string(),
        completed_files: 0, total_files: 1, bytes_downloaded: 0, total_bytes: 0, percent: 0,
    });

    let metadata_url = format!(
        "https://api.adoptium.net/v3/assets/latest/{major}/hotspot?architecture=x64&image_type=jre&os=windows&vendor=eclipse&page_size=1"
    );
    let response = client.get(&metadata_url).send().await
        .map_err(|error| format!("Java-Runtime-Metadaten konnten nicht geladen werden: {error}"))?;
    let status = response.status();
    let body = response.text().await.map_err(|error| error.to_string())?;
    if !status.is_success() {
        return Err(format!("Java-Runtime-Server antwortete mit HTTP {status}: {body}"));
    }
    let releases: serde_json::Value = serde_json::from_str(&body)
        .map_err(|error| format!("Java-Runtime-Metadaten sind ungültig: {error}"))?;
    let package = releases.get(0).and_then(|item| item.get("binary"))
        .and_then(|binary| binary.get("package"))
        .ok_or_else(|| format!("Adoptium hat keine Java-{major}-JRE für Windows x64 geliefert."))?;
    let download_url = package.get("link").and_then(|value| value.as_str())
        .ok_or_else(|| "Java-Downloadlink fehlt in den Runtime-Metadaten.".to_string())?;
    let expected_sha256 = package.get("checksum").and_then(|value| value.as_str());
    if !download_url.starts_with("https://") {
        return Err("Unsichere Java-Download-Adresse abgelehnt.".to_string());
    }

    let archive_bytes = get_bytes(&client, download_url).await
        .map_err(|error| format!("Java {major} konnte nicht heruntergeladen werden: {error}"))?;
    if let Some(expected) = expected_sha256 {
        let actual = format!("{:x}", Sha256::digest(&archive_bytes));
        if !actual.eq_ignore_ascii_case(expected) {
            return Err("SHA-256-Prüfung der Java-Runtime fehlgeschlagen. Download wurde verworfen.".to_string());
        }
    }

    let runtime_dir = root.join("java-runtime").join(format!("temurin-{major}"));
    fs::create_dir_all(&runtime_dir)
        .map_err(|error| format!("Java-Runtime-Ordner konnte nicht erstellt werden: {error}"))?;
    let mut archive = ZipArchive::new(Cursor::new(archive_bytes))
        .map_err(|error| format!("Java-Runtime-Archiv ist beschädigt: {error}"))?;
    for index in 0..archive.len() {
        let mut file = archive.by_index(index)
            .map_err(|error| format!("Java-Runtime-Datei konnte nicht gelesen werden: {error}"))?;
        let Some(relative) = file.enclosed_name() else {
            continue;
        };
        // Ignore symlink entries and never allow archive paths to escape the runtime directory.
        if file.unix_mode().is_some_and(|mode| (mode & 0o170000) == 0o120000) {
            continue;
        }
        let output = runtime_dir.join(relative);
        if !output.starts_with(&runtime_dir) {
            return Err("Java-Runtime-Archiv enthält einen ungültigen Pfad.".to_string());
        }
        if file.is_dir() {
            fs::create_dir_all(&output).map_err(|error| error.to_string())?;
        } else {
            if let Some(parent) = output.parent() {
                fs::create_dir_all(parent).map_err(|error| error.to_string())?;
            }
            let mut destination = fs::File::create(&output)
                .map_err(|error| format!("Java-Datei konnte nicht geschrieben werden: {error}"))?;
            io::copy(&mut file, &mut destination)
                .map_err(|error| format!("Java-Datei konnte nicht entpackt werden: {error}"))?;
        }
    }

    let java = find_java_executable(root, major)
        .ok_or_else(|| format!("Java {major} wurde entpackt, aber javaw.exe wurde nicht gefunden."))?;
    emit_progress(app, InstallProgress {
        version_id: version_id.to_string(), stage: "java-complete".to_string(),
        message: format!("Java {major} Runtime ist bereit."), current_file: String::new(),
        completed_files: 1, total_files: 1, bytes_downloaded: 0, total_bytes: 0, percent: 100,
    });
    Ok(java)
}

fn extract_native_libraries(metadata: &serde_json::Value, root: &Path, version_id: &str) -> Result<PathBuf, String> {
    let natives_dir = root.join("natives").join(version_id);
    fs::create_dir_all(&natives_dir)
        .map_err(|error| format!("Natives-Ordner konnte nicht erstellt werden: {error}"))?;
    let Some(libraries) = metadata.get("libraries").and_then(|value| value.as_array()) else {
        return Ok(natives_dir);
    };

    for library in libraries {
        if !library_rules_allow(library) { continue; }
        let classifier = library.get("natives").and_then(|value| value.get("windows"))
            .and_then(|value| value.as_str())
            .map(|value| value.replace("${arch}", if std::env::consts::ARCH == "x86" { "32" } else { "64" }));
        let Some(classifier) = classifier else { continue; };
        let classifiers = library.pointer("/downloads/classifiers");
        let mut native = classifiers.and_then(|items| items.get(classifier.as_str()));
        if native.is_none() && !classifier.ends_with("-64") && std::env::consts::ARCH != "x86" {
            native = classifiers.and_then(|items| items.get(format!("{classifier}-64").as_str()));
        }
        let Some(native) = native else { continue; };
        let Some(relative) = native.get("path").and_then(|value| value.as_str()) else { continue; };
        let relative = safe_relative_path(relative)?;
        let jar_path = root.join("libraries").join(relative);
        if !jar_path.is_file() {
            return Err(format!("Native-Bibliothek fehlt: {}. Bitte Version erneut installieren.", jar_path.display()));
        }
        let jar_file = fs::File::open(&jar_path)
            .map_err(|error| format!("Native-Bibliothek konnte nicht geöffnet werden: {error}"))?;
        let mut archive = ZipArchive::new(jar_file)
            .map_err(|error| format!("Native-Bibliothek ist beschädigt: {error}"))?;
        let excludes = library.pointer("/extract/exclude").and_then(|value| value.as_array());
        for index in 0..archive.len() {
            let mut file = archive.by_index(index)
                .map_err(|error| format!("Native-Datei konnte nicht gelesen werden: {error}"))?;
            let Some(relative) = file.enclosed_name() else { continue; };
            let relative_text = relative.to_string_lossy().replace('\\', "/");
            if excludes.is_some_and(|items| items.iter().filter_map(|item| item.as_str()).any(|prefix| relative_text.starts_with(prefix))) {
                continue;
            }
            if file.is_dir() { continue; }
            if file.unix_mode().is_some_and(|mode| (mode & 0o170000) == 0o120000) { continue; }
            let output = natives_dir.join(&relative);
            if !output.starts_with(&natives_dir) { continue; }
            if let Some(parent) = output.parent() { fs::create_dir_all(parent).map_err(|error| error.to_string())?; }
            let mut destination = fs::File::create(&output)
                .map_err(|error| format!("Native-Datei konnte nicht geschrieben werden: {error}"))?;
            io::copy(&mut file, &mut destination)
                .map_err(|error| format!("Native-Datei konnte nicht entpackt werden: {error}"))?;
        }
    }
    Ok(natives_dir)
}

fn client_jar_version_id<'a>(metadata: &'a serde_json::Value, fallback: &'a str) -> &'a str {
    metadata.get("jar").and_then(serde_json::Value::as_str)
        .filter(|value| !value.is_empty()
            && value.len() <= 80
            && value.chars().all(|character| character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-')))
        .unwrap_or(fallback)
}

fn build_classpath(metadata: &serde_json::Value, root: &Path, version_id: &str) -> Result<String, String> {
    let mut entries = Vec::<String>::new();
    if let Some(libraries) = metadata.get("libraries").and_then(|value| value.as_array()) {
        for library in libraries {
            if !library_rules_allow(library) { continue; }
            let relative = if let Some(path) = library.pointer("/downloads/artifact/path").and_then(|value| value.as_str()) {
                Some(path.to_string())
            } else {
                maven_fallback(library).map(|(_, path)| path)
            };
            if let Some(relative) = relative {
                let safe = safe_relative_path(&relative)?;
                let path = root.join("libraries").join(safe);
                if path.is_file() { entries.push(path.to_string_lossy().to_string()); }
            }
        }
    }
    let client_version = client_jar_version_id(metadata, version_id);
    let client_jar = root.join("versions").join(client_version).join(format!("{client_version}.jar"));
    if !client_jar.is_file() {
        return Err(format!("Minecraft-Client-JAR für Version {client_version} fehlt. Installiere die Version erneut."));
    }
    entries.push(client_jar.to_string_lossy().to_string());
    if entries.is_empty() { return Err("Der Minecraft-Classpath ist leer.".to_string()); }
    Ok(entries.join(";"))
}

fn argument_rules_allow(argument: &serde_json::Value) -> bool {
    if !argument.get("rules").is_some_and(serde_json::Value::is_array) {
        return true;
    }
    library_rules_allow(argument)
}

fn expand_argument_list(items: Option<&serde_json::Value>) -> Vec<String> {
    let Some(items) = items.and_then(|value| value.as_array()) else { return Vec::new(); };
    let mut result = Vec::new();
    for item in items {
        if let Some(value) = item.as_str() {
            result.push(value.to_string());
        } else if item.is_object() && argument_rules_allow(item) {
            match item.get("value") {
                Some(serde_json::Value::String(value)) => result.push(value.clone()),
                Some(serde_json::Value::Array(values)) => {
                    result.extend(values.iter().filter_map(|value| value.as_str().map(str::to_string)));
                }
                _ => {}
            }
        }
    }
    result
}

fn substitute_argument(argument: &str, values: &HashMap<String, String>) -> String {
    let mut expanded = argument.to_string();
    for (key, value) in values {
        expanded = expanded.replace(&format!("${{{key}}}"), value);
    }
    expanded
}

fn encode_path_segment(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

fn compare_installer_versions(left: &str, right: &str) -> std::cmp::Ordering {
    let left_parts: Vec<&str> = left.split(|character| character == '.' || character == '-').collect();
    let right_parts: Vec<&str> = right.split(|character| character == '.' || character == '-').collect();
    for index in 0..left_parts.len().max(right_parts.len()) {
        let left_part = left_parts.get(index).copied().unwrap_or("0");
        let right_part = right_parts.get(index).copied().unwrap_or("0");
        let left_number = left_part.chars().take_while(|character| character.is_ascii_digit())
            .collect::<String>().parse::<u64>().unwrap_or(0);
        let right_number = right_part.chars().take_while(|character| character.is_ascii_digit())
            .collect::<String>().parse::<u64>().unwrap_or(0);
        match left_number.cmp(&right_number) {
            std::cmp::Ordering::Equal => {}
            ordering => return ordering,
        }
    }
    let left_stable = !left.contains("beta") && !left.contains("alpha") && !left.contains("rc");
    let right_stable = !right.contains("beta") && !right.contains("alpha") && !right.contains("rc");
    left_stable.cmp(&right_stable)
}

fn parse_maven_versions(xml: &[u8]) -> Vec<String> {
    let Ok(xml) = std::str::from_utf8(xml) else { return Vec::new(); };
    xml.split("<version>").skip(1)
        .filter_map(|part| part.split("</version>").next())
        .map(str::trim)
        .filter(|value| !value.is_empty() && value.len() <= 80
            && value.chars().all(|character| character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '+')))
        .map(str::to_string)
        .collect()
}

async fn resolve_official_installer(
    client: &Client,
    loader: &str,
    minecraft_version: &str,
) -> Result<(String, String, String), String> {
    match loader {
        "Forge" => {
            if let Some(minor) = minecraft_version.strip_prefix("1.")
                .and_then(|value| value.split('.').next())
                .and_then(|value| value.parse::<u64>().ok())
            {
                if minor < 13 {
                    return Err("Diese alte Forge-Version besitzt keinen unterstützten Headless-Client-Installer. Forge 1.13 und neuer werden über den offiziellen Installer vorbereitet.".to_string());
                }
            }
            let promotions_bytes = get_bytes(client, "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json").await?;
            let promotions: serde_json::Value = serde_json::from_slice(&promotions_bytes)
                .map_err(|error| format!("Forge-Promotionsdaten sind ungültig: {error}"))?;
            let promos = promotions.get("promos")
                .ok_or_else(|| "Forge-Promotionsdaten enthalten keine Versionsliste.".to_string())?;
            let recommended_key = format!("{minecraft_version}-recommended");
            let latest_key = format!("{minecraft_version}-latest");
            let forge_version = promos.get(recommended_key.as_str()).and_then(serde_json::Value::as_str)
                .or_else(|| promos.get(latest_key.as_str()).and_then(serde_json::Value::as_str))
                .map(str::to_string);

            let forge_version = match forge_version {
                Some(version) => version,
                None => {
                    let metadata = get_bytes(client, "https://maven.minecraftforge.net/net/minecraftforge/forge/maven-metadata.xml").await
                        .map_err(|error| format!("Keine Forge-Promotion für Minecraft {minecraft_version} und Maven-Metadaten nicht verfügbar: {error}"))?;
                    let prefix = format!("{minecraft_version}-");
                    let mut matching: Vec<String> = parse_maven_versions(&metadata).into_iter()
                        .filter_map(|value| value.strip_prefix(&prefix).map(str::to_string))
                        .collect();
                    matching.sort_by(|left, right| compare_installer_versions(left, right));
                    matching.pop().ok_or_else(|| format!("Forge bietet keine Installer-Version für Minecraft {minecraft_version} an."))?
                }
            };
            let installer_id = format!("{minecraft_version}-{forge_version}");
            let base = format!("https://maven.minecraftforge.net/net/minecraftforge/forge/{installer_id}/forge-{installer_id}-installer.jar");
            let hash = format!("{base}.sha1");
            Ok((installer_id, base, hash))
        }
        "NeoForge" => {
            let metadata = get_bytes(client, "https://maven.neoforged.net/releases/net/neoforged/neoforge/maven-metadata.xml").await
                .map_err(|error| format!("NeoForge-Maven-Metadaten konnten nicht geladen werden: {error}"))?;
            let version_prefix = minecraft_version.strip_prefix("1.")
                .unwrap_or(minecraft_version);
            let mut matching: Vec<String> = parse_maven_versions(&metadata).into_iter()
                .filter(|value| value == version_prefix || value.starts_with(&format!("{version_prefix}.")))
                .collect();
            matching.sort_by(|left, right| compare_installer_versions(left, right));
            let installer_version = matching.pop()
                .ok_or_else(|| format!("NeoForge bietet keine Installer-Version für Minecraft {minecraft_version} an."))?;
            let base = format!("https://maven.neoforged.net/releases/net/neoforged/neoforge/{installer_version}/neoforge-{installer_version}-installer.jar");
            let hash = format!("{base}.sha1");
            Ok((installer_version, base, hash))
        }
        _ => Err(format!("Kein offizieller Installer für {loader} verfügbar.")),
    }
}

fn find_installed_installer_profile(
    root: &Path,
    minecraft_version: &str,
    loader: &str,
) -> Result<serde_json::Value, String> {
    let versions_dir = root.join("versions");
    let loader_lower = loader.to_ascii_lowercase();
    let mut candidates = Vec::<(std::time::SystemTime, serde_json::Value)>::new();
    for entry in fs::read_dir(&versions_dir)
        .map_err(|error| format!("Installierte Minecraft-Versionen konnten nicht gelesen werden: {error}"))?
    {
        let entry = entry.map_err(|error| error.to_string())?;
        if !entry.file_type().map_err(|error| error.to_string())?.is_dir() {
            continue;
        }
        let id = entry.file_name().to_string_lossy().to_string();
        let lower = id.to_ascii_lowercase();
        if !id.starts_with(minecraft_version) || !lower.contains(&loader_lower) {
            continue;
        }
        let metadata_path = entry.path().join(format!("{id}.json"));
        let Ok(raw) = fs::read(&metadata_path) else { continue; };
        let Ok(metadata) = serde_json::from_slice::<serde_json::Value>(&raw) else { continue; };
        if metadata.get("mainClass").and_then(serde_json::Value::as_str).is_none() {
            continue;
        }
        if metadata.get("inheritsFrom").and_then(serde_json::Value::as_str)
            .map(|parent| parent != minecraft_version).unwrap_or(false)
        {
            continue;
        }
        let modified = fs::metadata(&metadata_path).and_then(|metadata| metadata.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        candidates.push((modified, metadata));
    }
    candidates.sort_by(|left, right| left.0.cmp(&right.0));
    candidates.pop().map(|(_, metadata)| metadata)
        .ok_or_else(|| format!("{loader}-Installer hat kein passendes Startprofil für Minecraft {minecraft_version} erzeugt."))
}

async fn prepare_installer_modloader_profile(
    app: &AppHandle,
    root: &Path,
    profile_id: &str,
    loader: &str,
    minecraft_version: &str,
) -> Result<serde_json::Value, String> {
    let client = http_client()?;
    let profile_dir = root.join("instances").join(profile_id).join(".shadxw").join("loaders");
    fs::create_dir_all(&profile_dir)
        .map_err(|error| format!("Modloader-Profilordner konnte nicht erstellt werden: {error}"))?;
    let safe_loader = loader.to_ascii_lowercase();
    let metadata_path = profile_dir.join(format!("{safe_loader}-{minecraft_version}.json"));
    if metadata_path.is_file() {
        if let Ok(raw) = fs::read(&metadata_path) {
            if let Ok(metadata) = serde_json::from_slice::<serde_json::Value>(&raw) {
                if metadata.get("mainClass").and_then(serde_json::Value::as_str).is_some() {
                    return Ok(metadata);
                }
            }
        }
    }

    let vanilla_metadata_path = root.join("versions").join(minecraft_version).join(format!("{minecraft_version}.json"));
    let vanilla_bytes = fs::read(&vanilla_metadata_path)
        .map_err(|error| format!("Vanilla-Metadaten für den {loader}-Installer fehlen: {error}"))?;
    let vanilla_metadata: serde_json::Value = serde_json::from_slice(&vanilla_bytes)
        .map_err(|error| format!("Vanilla-Metadaten für den {loader}-Installer sind ungültig: {error}"))?;
    let java_major = vanilla_metadata.pointer("/javaVersion/majorVersion")
        .and_then(serde_json::Value::as_u64).unwrap_or(8);
    let java_path = ensure_java_runtime(app, root, java_major, minecraft_version).await?;

    emit_progress(app, InstallProgress {
        version_id: minecraft_version.to_string(),
        stage: "modloader-installer".to_string(),
        message: format!("{loader}-Client-Installer wird vorbereitet …"),
        current_file: String::new(),
        completed_files: 0,
        total_files: 1,
        bytes_downloaded: 0,
        total_bytes: 0,
        percent: 5,
    });

    let (installer_version, installer_url, hash_url) =
        resolve_official_installer(&client, loader, minecraft_version).await?;
    let installer_bytes = get_bytes(&client, &installer_url).await
        .map_err(|error| format!("{loader}-Installer konnte nicht geladen werden: {error}"))?;
    let hash_bytes = get_bytes(&client, &hash_url).await
        .map_err(|error| format!("{loader}-Installer-Prüfsumme konnte nicht geladen werden: {error}"))?;
    let expected_hash = std::str::from_utf8(&hash_bytes).ok()
        .and_then(|value| value.split_whitespace().next())
        .filter(|value| value.len() == 40 && value.chars().all(|character| character.is_ascii_hexdigit()))
        .ok_or_else(|| format!("{loader}-Installer hat keine gültige SHA-1-Prüfsumme geliefert."))?;
    verify_sha1(&installer_bytes, Some(expected_hash), &format!("{loader}-Installer {installer_version}"))?;

    let installers_dir = root.join("installers");
    fs::create_dir_all(&installers_dir)
        .map_err(|error| format!("Installer-Ordner konnte nicht erstellt werden: {error}"))?;
    let installer_path = installers_dir.join(format!("{safe_loader}-{installer_version}-installer.jar"));
    fs::write(&installer_path, &installer_bytes)
        .map_err(|error| format!("{loader}-Installer konnte nicht gespeichert werden: {error}"))?;

    // Forge's official client installer requires a launcher profile file in its target root.
    // Shadxw owns an isolated game root, so create a minimal temporary one only when needed.
    let launcher_profiles_path = root.join("launcher_profiles.json");
    let store_profiles_path = root.join("launcher_profiles_microsoft_store.json");
    let created_temporary_profiles = if !launcher_profiles_path.exists() && !store_profiles_path.exists() {
        fs::write(&launcher_profiles_path, br#"{"profiles":{},"settings":{}}"#)
            .map_err(|error| format!("Temporäres Minecraft-Launcher-Profil konnte nicht angelegt werden: {error}"))?;
        true
    } else {
        false
    };

    let install_target = root.to_path_buf();
    let installer_path_for_thread = installer_path.clone();
    let java_path_for_thread = java_path.parent()
        .map(|directory| directory.join("java.exe"))
        .filter(|candidate| candidate.is_file())
        .unwrap_or_else(|| java_path.clone());
    let loader_arg = if loader == "NeoForge" { "--install-client".to_string() } else { "--installClient".to_string() };
    let output_result = tauri::async_runtime::spawn_blocking(move || {
        Command::new(java_path_for_thread)
            .arg("-Djava.awt.headless=true")
            .arg("-jar")
            .arg(installer_path_for_thread)
            .arg(loader_arg)
            .arg(install_target)
            .output()
    }).await;

    // Remove only the temporary profile created by Shadxw; never touch a user's existing profile file.
    if created_temporary_profiles {
        let _ = fs::remove_file(&launcher_profiles_path);
    }
    let output = output_result
        .map_err(|error| format!("{loader}-Installer-Thread ist fehlgeschlagen: {error}"))?
        .map_err(|error| format!("{loader}-Installer konnte nicht gestartet werden: {error}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let detail = if !stderr.trim().is_empty() { stderr.trim() } else { stdout.trim() };
        return Err(format!("{loader}-Client-Installation fehlgeschlagen (Exit {}). {}",
            output.status.code().map(|code| code.to_string()).unwrap_or_else(|| "unbekannt".to_string()),
            detail.chars().take(1200).collect::<String>()));
    }

    emit_progress(app, InstallProgress {
        version_id: minecraft_version.to_string(),
        stage: "modloader-installer".to_string(),
        message: format!("{loader}-Dateien werden geprüft …"),
        current_file: installer_version,
        completed_files: 1,
        total_files: 1,
        bytes_downloaded: installer_bytes.len() as u64,
        total_bytes: installer_bytes.len() as u64,
        percent: 90,
    });

    let loader_profile = find_installed_installer_profile(root, minecraft_version, loader)?;
    let metadata_bytes = serde_json::to_vec_pretty(&loader_profile).map_err(|error| error.to_string())?;
    let temporary_path = metadata_path.with_extension("json.tmp");
    fs::write(&temporary_path, metadata_bytes)
        .map_err(|error| format!("{loader}-Startprofil konnte nicht gespeichert werden: {error}"))?;
    if metadata_path.exists() {
        fs::remove_file(&metadata_path).map_err(|error| error.to_string())?;
    }
    fs::rename(&temporary_path, &metadata_path)
        .map_err(|error| format!("{loader}-Startprofil konnte nicht finalisiert werden: {error}"))?;

    emit_progress(app, InstallProgress {
        version_id: minecraft_version.to_string(),
        stage: "modloader-complete".to_string(),
        message: format!("{loader} ist für Minecraft {minecraft_version} bereit."),
        current_file: String::new(),
        completed_files: 1,
        total_files: 1,
        bytes_downloaded: installer_bytes.len() as u64,
        total_bytes: installer_bytes.len() as u64,
        percent: 100,
    });
    Ok(loader_profile)
}

async fn fetch_modloader_profile(
    client: &Client,
    loader: &str,
    minecraft_version: &str,
) -> Result<serde_json::Value, String> {
    let (api_base, api_version) = match loader {
        "Fabric" => ("https://meta.fabricmc.net", "v2"),
        "Quilt" => ("https://meta.quiltmc.org", "v3"),
        "Vanilla" => return Err("Vanilla benötigt kein Modloader-Profil.".to_string()),
        "Forge" | "NeoForge" => return Err(format!("{loader} wird über den offiziellen Client-Installer eingerichtet.")),
        _ => return Err(format!("Unbekannter Modloader: {loader}")),
    };

    let game_segment = encode_path_segment(minecraft_version);
    let versions_url = format!("{api_base}/{api_version}/versions/loader/{game_segment}");
    let versions_bytes = get_bytes(client, &versions_url).await
        .map_err(|error| format!("{loader}-Versionen für Minecraft {minecraft_version} konnten nicht geladen werden: {error}"))?;
    let versions: serde_json::Value = serde_json::from_slice(&versions_bytes)
        .map_err(|error| format!("{loader}-Versionsliste ist ungültig: {error}"))?;
    let entries = versions.as_array()
        .ok_or_else(|| format!("{loader} hat keine gültige Versionsliste geliefert."))?;

    let selected = entries.iter()
        .find(|entry| entry.pointer("/loader/stable").and_then(serde_json::Value::as_bool) == Some(true))
        .or_else(|| entries.first())
        .ok_or_else(|| format!("{loader} unterstützt Minecraft {minecraft_version} derzeit nicht."))?;
    let loader_version = selected.pointer("/loader/version")
        .and_then(serde_json::Value::as_str)
        .or_else(|| selected.get("version").and_then(serde_json::Value::as_str))
        .ok_or_else(|| format!("{loader} hat keine Loader-Versionsnummer geliefert."))?;

    let loader_segment = encode_path_segment(loader_version);
    let profile_url = format!("{api_base}/{api_version}/versions/loader/{game_segment}/{loader_segment}/profile/json");
    let profile_bytes = get_bytes(client, &profile_url).await
        .map_err(|error| format!("{loader}-Startprofil konnte nicht geladen werden: {error}"))?;
    let profile: serde_json::Value = serde_json::from_slice(&profile_bytes)
        .map_err(|error| format!("{loader}-Startprofil ist ungültiges JSON: {error}"))?;

    if let Some(inherits_from) = profile.get("inheritsFrom").and_then(serde_json::Value::as_str) {
        if inherits_from != minecraft_version {
            return Err(format!("Das {loader}-Startprofil gehört zu Minecraft {inherits_from}, ausgewählt ist aber {minecraft_version}."));
        }
    }
    if profile.get("mainClass").and_then(serde_json::Value::as_str).is_none() {
        return Err(format!("Das {loader}-Startprofil enthält keine mainClass."));
    }
    Ok(profile)
}

async fn prepare_modloader_profile(
    app: &AppHandle,
    root: &Path,
    profile_id: &str,
    loader: &str,
    minecraft_version: &str,
) -> Result<serde_json::Value, String> {
    if loader == "Forge" || loader == "NeoForge" {
        return prepare_installer_modloader_profile(app, root, profile_id, loader, minecraft_version).await;
    }

    let client = http_client()?;
    let loader_profile = fetch_modloader_profile(&client, loader, minecraft_version).await?;
    let loader_id = loader_profile.get("id").and_then(serde_json::Value::as_str)
        .unwrap_or("loader-profile").to_string();

    let mut jobs: HashMap<PathBuf, DownloadJob> = HashMap::new();
    if let Some(libraries) = loader_profile.get("libraries").and_then(serde_json::Value::as_array) {
        add_library_jobs(libraries, root, &mut jobs)?;
    }
    let all_jobs: Vec<DownloadJob> = jobs.into_values().collect();
    let pending_jobs: Vec<DownloadJob> = all_jobs.into_iter().filter(|job| !path_is_cached(job)).collect();
    let total_files = pending_jobs.len() as u64;
    let total_bytes = pending_jobs.iter().fold(0u64, |total, job| total.saturating_add(job.size.unwrap_or(0)));
    emit_progress(app, InstallProgress {
        version_id: minecraft_version.to_string(), stage: "modloader".to_string(),
        message: format!("Bereite {loader} ({loader_id}) vor …"), current_file: String::new(),
        completed_files: 0, total_files, bytes_downloaded: 0, total_bytes,
        percent: if total_files == 0 { 100 } else { 0 },
    });

    let download_stream = stream::iter(pending_jobs.into_iter().map(|job| {
        let client = client.clone();
        async move {
            let label = job.target.file_name().and_then(|value| value.to_str()).unwrap_or("Bibliothek").to_string();
            let bytes = download_job(&client, &job).await?;
            Ok::<(String, u64), String>((label, bytes))
        }
    })).buffer_unordered(DOWNLOAD_CONCURRENCY);
    futures_util::pin_mut!(download_stream);
    let mut completed_files = 0u64;
    let mut bytes_downloaded = 0u64;
    while let Some(result) = download_stream.next().await {
        let (current_file, bytes) = result?;
        completed_files += 1;
        bytes_downloaded = bytes_downloaded.saturating_add(bytes);
        let percent = if total_files == 0 { 100 } else { ((completed_files * 100) / total_files).min(100) as u8 };
        emit_progress(app, InstallProgress {
            version_id: minecraft_version.to_string(), stage: "modloader".to_string(),
            message: format!("{loader}: {completed_files} von {total_files} Bibliotheken geladen"), current_file,
            completed_files, total_files, bytes_downloaded, total_bytes, percent,
        });
    }

    let profile_dir = root.join("instances").join(profile_id).join(".shadxw").join("loaders");
    fs::create_dir_all(&profile_dir)
        .map_err(|error| format!("{loader}-Profilordner konnte nicht erstellt werden: {error}"))?;
    let safe_loader = loader.to_ascii_lowercase();
    let metadata_path = profile_dir.join(format!("{safe_loader}-{minecraft_version}.json"));
    let temporary_path = metadata_path.with_extension("json.tmp");
    let metadata_bytes = serde_json::to_vec_pretty(&loader_profile).map_err(|error| error.to_string())?;
    fs::write(&temporary_path, metadata_bytes)
        .map_err(|error| format!("{loader}-Startprofil konnte nicht gespeichert werden: {error}"))?;
    if metadata_path.exists() {
        fs::remove_file(&metadata_path).map_err(|error| error.to_string())?;
    }
    fs::rename(&temporary_path, &metadata_path)
        .map_err(|error| format!("{loader}-Startprofil konnte nicht finalisiert werden: {error}"))?;

    emit_progress(app, InstallProgress {
        version_id: minecraft_version.to_string(), stage: "modloader-complete".to_string(),
        message: format!("{loader} ist für Minecraft {minecraft_version} bereit."), current_file: String::new(),
        completed_files: total_files, total_files, bytes_downloaded, total_bytes, percent: 100,
    });
    Ok(loader_profile)
}

fn run_discord_activity(
    application_id: &str,
    profile_name: &str,
    version: &str,
    stop: mpsc::Receiver<()>,
) {
    if application_id.is_empty() {
        return;
    }
    let mut client = DiscordIpcClient::new(application_id);
    if client.connect().is_err() {
        return;
    }
    let payload = activity::Activity::new()
        .details(format!("Minecraft Java {version}"))
        .state(format!("Profil: {profile_name}"));
    let _ = client.set_activity(payload);
    // Keep the IPC connection alive for the lifetime of the Minecraft process.
    let _ = stop.recv();
    let _ = client.clear_activity();
    let _ = client.close();
}

fn merge_modloader_metadata(
    vanilla_metadata: &mut serde_json::Value,
    loader_profile: &serde_json::Value,
) -> Result<(), String> {
    let vanilla_object = vanilla_metadata.as_object_mut()
        .ok_or_else(|| "Minecraft-Versionsmetadaten sind kein JSON-Objekt.".to_string())?;

    if let Some(loader_id) = loader_profile.get("id") {
        vanilla_object.insert("id".to_string(), loader_id.clone());
    }
    if let Some(main_class) = loader_profile.get("mainClass") {
        vanilla_object.insert("mainClass".to_string(), main_class.clone());
    }

    let vanilla_libraries = vanilla_object.entry("libraries".to_string())
        .or_insert_with(|| serde_json::Value::Array(Vec::new()));
    let vanilla_libraries = vanilla_libraries.as_array_mut()
        .ok_or_else(|| "Minecraft-Bibliotheken haben ein ungültiges Format.".to_string())?;
    if let Some(loader_libraries) = loader_profile.get("libraries").and_then(serde_json::Value::as_array) {
        let mut known_names: std::collections::HashSet<String> = vanilla_libraries.iter()
            .filter_map(|library| library.get("name").and_then(serde_json::Value::as_str).map(str::to_string))
            .collect();
        for library in loader_libraries {
            let name = library.get("name").and_then(serde_json::Value::as_str).unwrap_or_default();
            if name.is_empty() || known_names.insert(name.to_string()) {
                vanilla_libraries.push(library.clone());
            }
        }
    }

    if let Some(legacy_arguments) = loader_profile.get("minecraftArguments").and_then(serde_json::Value::as_str) {
        if let Some(arguments) = vanilla_object.get_mut("arguments").and_then(serde_json::Value::as_object_mut) {
            arguments.remove("game");
        }
        vanilla_object.insert("minecraftArguments".to_string(), serde_json::Value::String(legacy_arguments.to_string()));
    }

    if let Some(loader_arguments) = loader_profile.get("arguments").and_then(serde_json::Value::as_object) {
        let arguments = vanilla_object.entry("arguments".to_string())
            .or_insert_with(|| serde_json::json!({}));
        let arguments = arguments.as_object_mut()
            .ok_or_else(|| "Startargumente haben ein ungültiges Format.".to_string())?;
        for key in ["jvm", "game"] {
            if let Some(loader_values) = loader_arguments.get(key).and_then(serde_json::Value::as_array) {
                let target = arguments.entry(key.to_string())
                    .or_insert_with(|| serde_json::Value::Array(Vec::new()));
                let target = target.as_array_mut()
                    .ok_or_else(|| format!("{key}-Startargumente haben ein ungültiges Format."))?;
                target.extend(loader_values.iter().cloned());
            }
        }
    }
    Ok(())
}

#[tauri::command]
fn open_active_profile_logs(app: AppHandle) -> Result<String, String> {
    let state = read_state(&app)?;
    let profile = state.profiles.iter()
        .find(|profile| profile.id == state.active_profile_id)
        .ok_or_else(|| "Aktives Profil wurde nicht gefunden.".to_string())?;
    let logs_dir = game_root(&app)?.join("instances").join(&profile.id).join("logs");
    fs::create_dir_all(&logs_dir).map_err(|error| format!("Log-Ordner konnte nicht erstellt werden: {error}"))?;
    if !cfg!(target_os = "windows") {
        return Err("Das Öffnen des Explorer-Ordners wird derzeit nur unter Windows unterstützt.".to_string());
    }
    Command::new("explorer.exe").arg(&logs_dir).spawn()
        .map_err(|error| format!("Windows-Explorer konnte nicht geöffnet werden: {error}"))?;
    Ok(logs_dir.to_string_lossy().to_string())
}

#[tauri::command]
async fn launch_minecraft(app: AppHandle) -> Result<LaunchResult, String> {
    let state = read_state(&app)?;
    let profile = state.profiles.iter()
        .find(|profile| profile.id == state.active_profile_id)
        .ok_or_else(|| "Aktives Profil wurde nicht gefunden.".to_string())?;
    let root = game_root(&app)?;
    let version_id = if profile.version == "latest-release" {
        let client = http_client()?;
        let bytes = get_bytes(&client, VERSION_MANIFEST_URL).await?;
        let manifest: VersionManifest = serde_json::from_slice(&bytes)
            .map_err(|error| format!("Mojang-Versionsmanifest ist ungültig: {error}"))?;
        manifest.versions.iter().find(|version| version.version_type == "release")
            .map(|version| version.id.clone())
            .ok_or_else(|| "Aktuelle Release-Version konnte nicht gefunden werden.".to_string())?
    } else {
        profile.version.clone()
    };
    let version_dir = root.join("versions").join(&version_id);
    if !version_dir.join("shadxw-install.json").is_file() {
        return Err(format!("Minecraft {version_id} ist noch nicht installiert. Installiere die Version zuerst."));
    }
    let metadata_path = version_dir.join(format!("{version_id}.json"));
    let metadata_bytes = fs::read(&metadata_path)
        .map_err(|error| format!("Minecraft-Metadaten konnten nicht gelesen werden: {error}"))?;
    let mut metadata: serde_json::Value = serde_json::from_slice(&metadata_bytes)
        .map_err(|error| format!("Minecraft-Metadaten sind ungültig: {error}"))?;

    let session = auth::get_fresh_minecraft_session().await?;
    if matches!(profile.loader.as_str(), "Fabric" | "Quilt" | "Forge" | "NeoForge") {
        let loader_profile = prepare_modloader_profile(
            &app, &root, &profile.id, &profile.loader, &version_id
        ).await?;
        merge_modloader_metadata(&mut metadata, &loader_profile)?;
    } else if profile.loader != "Vanilla" {
        return Err(format!("Unbekannter Modloader: {}", profile.loader));
    }

    let launch_version_name = metadata.get("id").and_then(serde_json::Value::as_str)
        .unwrap_or(&version_id).to_string();
    let java_major = metadata.pointer("/javaVersion/majorVersion").and_then(|value| value.as_u64()).unwrap_or(8);
    let java_path = ensure_java_runtime(&app, &root, java_major, &version_id).await?;
    let natives_dir = extract_native_libraries(&metadata, &root, &launch_version_name)?;
    let classpath = build_classpath(&metadata, &root, &version_id)?;
    let game_dir = root.join("instances").join(&profile.id);
    fs::create_dir_all(&game_dir)
        .map_err(|error| format!("Profil-Spielordner konnte nicht erstellt werden: {error}"))?;
    for folder in ["mods", "config", "shaderpacks", "resourcepacks", "screenshots", "logs", "saves"] {
        fs::create_dir_all(game_dir.join(folder)).map_err(|error| error.to_string())?;
    }

    let assets_root = root.join("assets");
    let assets_index = metadata.pointer("/assetIndex/id").and_then(|value| value.as_str())
        .or_else(|| metadata.get("assets").and_then(|value| value.as_str())).unwrap_or("legacy").to_string();
    let version_type = metadata.get("type").and_then(|value| value.as_str()).unwrap_or("release").to_string();
    let logging_path = metadata.pointer("/logging/client/file/id").and_then(|value| value.as_str())
        .map(|id| root.join("assets").join("log_configs").join(id));
    let mut replacements = HashMap::<String, String>::new();
    replacements.insert("auth_player_name".into(), session.account.username.clone());
    replacements.insert("version_name".into(), launch_version_name.clone());
    replacements.insert("game_directory".into(), game_dir.to_string_lossy().to_string());
    replacements.insert("assets_root".into(), assets_root.to_string_lossy().to_string());
    replacements.insert("assets_index_name".into(), assets_index.clone());
    replacements.insert("auth_uuid".into(), session.account.uuid.clone());
    replacements.insert("auth_access_token".into(), session.access_token.clone());
    replacements.insert("user_type".into(), "msa".into());
    replacements.insert("version_type".into(), version_type);
    replacements.insert("natives_directory".into(), natives_dir.to_string_lossy().to_string());
    replacements.insert("launcher_name".into(), "Shadxw".into());
    replacements.insert("launcher_version".into(), "0.7.0".into());
    replacements.insert("classpath".into(), classpath.clone());
    replacements.insert("classpath_separator".into(), ";".into());
    replacements.insert("library_directory".into(), root.join("libraries").to_string_lossy().to_string());
    replacements.insert("clientid".into(), session.client_id.clone());
    replacements.insert("auth_xuid".into(), session.account.xuid.clone().unwrap_or_default());
    replacements.insert("user_properties".into(), "{}".into());
    replacements.insert("resolution_width".into(), profile.game_width.to_string());
    replacements.insert("resolution_height".into(), profile.game_height.to_string());
    if let Some(path) = logging_path {
        replacements.insert("path".into(), path.to_string_lossy().to_string());
    }

    let mut jvm_arguments = expand_argument_list(metadata.pointer("/arguments/jvm"));
    if let Some(logging_argument) = metadata.pointer("/logging/client/argument").and_then(|value| value.as_str()) {
        if !jvm_arguments.iter().any(|argument| argument == logging_argument) {
            jvm_arguments.push(logging_argument.to_string());
        }
    }
    if jvm_arguments.is_empty() {
        jvm_arguments = vec!["-Djava.library.path=${natives_directory}".into(), "-cp".into(), "${classpath}".into()];
    } else if !jvm_arguments.iter().any(|argument| argument == "-cp" || argument == "-classpath") {
        jvm_arguments.push("-cp".into());
        jvm_arguments.push("${classpath}".into());
    }
    jvm_arguments.retain(|argument| !argument.starts_with("-Xmx"));
    jvm_arguments.push(format!("-Xmx{}M", profile.memory_mb.clamp(1024, 32768)));
    let mut args: Vec<String> = jvm_arguments.iter().map(|arg| substitute_argument(arg, &replacements)).collect();

    let main_class = metadata.get("mainClass").and_then(|value| value.as_str())
        .ok_or_else(|| "Minecraft-Metadaten enthalten keine mainClass.".to_string())?;
    args.push(main_class.to_string());

    let mut game_arguments = if metadata.pointer("/arguments/game").is_some() {
        expand_argument_list(metadata.pointer("/arguments/game"))
    } else {
        metadata.get("minecraftArguments").and_then(|value| value.as_str())
            .unwrap_or_default().split_whitespace().map(str::to_string).collect()
    };
    if game_arguments.is_empty() {
        return Err("Minecraft-Metadaten enthalten keine Startargumente.".to_string());
    }

    // Ensure profile resolution is applied even when Mojang's version metadata
    // does not include optional --width/--height placeholders.
    fn set_game_option(arguments: &mut Vec<String>, option: &str, value: String) {
        if let Some(index) = arguments.iter().position(|argument| argument == option) {
            if index + 1 < arguments.len() {
                arguments[index + 1] = value;
            } else {
                arguments.push(value);
            }
        } else {
            arguments.push(option.to_string());
            arguments.push(value);
        }
    }
    set_game_option(&mut game_arguments, "--width", profile.game_width.to_string());
    set_game_option(&mut game_arguments, "--height", profile.game_height.to_string());
    if profile.fullscreen && !game_arguments.iter().any(|argument| argument == "--fullscreen") {
        game_arguments.push("--fullscreen".to_string());
    } else if !profile.fullscreen {
        game_arguments.retain(|argument| argument != "--fullscreen");
    }
    args.extend(game_arguments.drain(..).map(|arg| substitute_argument(&arg, &replacements)));

    let logs_dir = game_dir.join("logs");
    fs::create_dir_all(&logs_dir).map_err(|error| error.to_string())?;
    let log_path = logs_dir.join("shadxw-launch.log");
    rotate_minecraft_log_if_needed(&log_path)?;
    let log_file = fs::OpenOptions::new().create(true).append(true).open(&log_path)
        .map_err(|error| format!("Minecraft-Logdatei konnte nicht geöffnet werden: {error}"))?;
    let stderr_file = log_file.try_clone().map_err(|error| error.to_string())?;
    let mut command = Command::new(&java_path);
    command.args(&args)
        .current_dir(&game_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log_file))
        .stderr(Stdio::from(stderr_file));
    let mut child = command.spawn()
        .map_err(|error| format!("Minecraft konnte nicht gestartet werden: {error}. Logdatei: {}", log_path.display()))?;
    let process_id = child.id();
    let app_for_exit = app.clone();
    let log_path_for_exit = log_path.to_string_lossy().to_string();
    let discord_application_id = state.settings.discord_application_id.clone();
    let discord_stop_sender = if discord_application_id.is_empty() {
        None
    } else {
        let (stop_sender, stop_receiver) = mpsc::channel();
        let discord_id = discord_application_id.clone();
        let profile_name = profile.name.clone();
        let version_name = version_id.clone();
        std::thread::spawn(move || run_discord_activity(&discord_id, &profile_name, &version_name, stop_receiver));
        Some(stop_sender)
    };
    std::thread::spawn(move || {
        let event = match child.wait() {
            Ok(status) => MinecraftProcessExit {
                process_id,
                success: status.success(),
                exit_code: status.code(),
                log_path: log_path_for_exit,
            },
            Err(_) => MinecraftProcessExit {
                process_id,
                success: false,
                exit_code: None,
                log_path: log_path_for_exit,
            },
        };
        let _ = app_for_exit.emit("minecraft-process-exited", event);
        if let Some(stop_sender) = discord_stop_sender {
            let _ = stop_sender.send(());
        }
    });

    Ok(LaunchResult {
        version_id,
        profile_name: profile.name.clone(),
        java_path: java_path.to_string_lossy().to_string(),
        process_id,
    })
}

pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_app_state,
            create_profile,
            update_profile,
            delete_profile,
            set_active_profile,
            set_profile_version,
            save_settings,
            get_minecraft_versions,
            get_installed_minecraft_versions,
            install_minecraft_version,
            search_modrinth_projects,
            curseforge::curseforge_has_api_key,
            curseforge::curseforge_set_api_key,
            curseforge::curseforge_clear_api_key,
            curseforge::search_curseforge_mods,
            curseforge::install_curseforge_mod,
            spotify::spotify_is_connected,
            spotify::spotify_begin_login,
            spotify::spotify_disconnect,
            spotify::spotify_current_track,
            list_profile_mods,
            remove_profile_mod,
            install_modrinth_project,
            open_active_profile_logs,
            auth::begin_login,
            auth::poll_login,
            auth::cancel_login,
            auth::get_account_status,
            auth::get_auth_diagnostics_path,
            auth::logout,
            launch_minecraft
        ])
        .run(tauri::generate_context!())
        .expect("error while running Shadxw");
}

#[cfg(test)]
mod tests {
    use super::{safe_relative_path, sha1_hex, VersionManifest};

    #[test]
    fn parses_mojang_version_manifest_entries() {
        let payload = r#"{
            "latest": {"release": "1.21.4", "snapshot": "24w10a"},
            "versions": [{
                "id": "1.21.4",
                "type": "release",
                "url": "https://piston-meta.mojang.com/v1/packages/example/1.21.4.json",
                "time": "2024-12-03T12:00:00+00:00",
                "releaseTime": "2024-12-03T12:00:00+00:00",
                "sha1": "0123456789abcdef0123456789abcdef01234567",
                "complianceLevel": 1
            }]
        }"#;
        let manifest: VersionManifest = serde_json::from_str(payload)
            .expect("Mojang version manifest entry should deserialize");
        assert_eq!(manifest.versions.len(), 1);
        assert_eq!(manifest.versions[0].id, "1.21.4");
        assert_eq!(manifest.versions[0].version_type, "release");
        assert_eq!(manifest.versions[0].sha1.as_deref(), Some("0123456789abcdef0123456789abcdef01234567"));
    }

    #[test]
    fn rejects_paths_that_escape_the_game_directory() {
        assert!(safe_relative_path("libraries/com/example/file.jar").is_ok());
        assert!(safe_relative_path("../../outside.exe").is_err());
        assert!(safe_relative_path("C:\\outside.exe").is_err());
    }

    #[test]
    fn encodes_modloader_url_path_segments() {
        assert_eq!(super::encode_path_segment("0.15.11+build.2"), "0.15.11%2Bbuild.2");
        assert_eq!(super::encode_path_segment("1.21.4"), "1.21.4");
    }

    #[test]
    fn merges_fabric_profile_into_vanilla_launch_metadata() {
        let mut vanilla = serde_json::json!({
            "id": "1.21.4",
            "mainClass": "net.minecraft.client.main.Main",
            "libraries": [{ "name": "org.example:base:1.0" }],
            "arguments": { "jvm": ["-Xmx2G"], "game": ["--username", "${auth_player_name}"] }
        });
        let loader = serde_json::json!({
            "id": "fabric-loader-0.16.9-1.21.4",
            "mainClass": "net.fabricmc.loader.impl.launch.knot.KnotClient",
            "libraries": [{ "name": "net.fabricmc:fabric-loader:0.16.9" }],
            "arguments": { "jvm": ["-Dfabric.test=true"], "game": ["--fabric-loader"] }
        });
        super::merge_modloader_metadata(&mut vanilla, &loader).expect("loader metadata should merge");
        assert_eq!(vanilla.get("id").and_then(serde_json::Value::as_str), Some("fabric-loader-0.16.9-1.21.4"));
        assert_eq!(vanilla.get("mainClass").and_then(serde_json::Value::as_str), Some("net.fabricmc.loader.impl.launch.knot.KnotClient"));
        assert_eq!(vanilla.pointer("/libraries").and_then(serde_json::Value::as_array).map(Vec::len), Some(2));
        assert_eq!(vanilla.pointer("/arguments/jvm").and_then(serde_json::Value::as_array).map(Vec::len), Some(2));
        assert_eq!(vanilla.pointer("/arguments/game").and_then(serde_json::Value::as_array).map(Vec::len), Some(3));
    }

    #[test]
    fn uses_declared_inherited_client_jar() {
        let metadata = serde_json::json!({"jar": "1.20.1"});
        assert_eq!(super::client_jar_version_id(&metadata, "1.20.1-forge-47.4.0"), "1.20.1");
    }

    #[test]
    fn falls_back_to_selected_version_when_no_jar_is_declared() {
        let metadata = serde_json::json!({"id": "fabric-loader-0.16.0-1.21"});
        assert_eq!(super::client_jar_version_id(&metadata, "1.21"), "1.21");
    }

    #[test]
    fn rejects_unsafe_inherited_client_jar_names() {
        let metadata = serde_json::json!({"jar": "../outside"});
        assert_eq!(super::client_jar_version_id(&metadata, "1.21"), "1.21");
    }

    #[test]
    fn computes_sha1_hashes() {
        assert_eq!(sha1_hex(b"abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
    }
}

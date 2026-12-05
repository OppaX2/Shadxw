//! CurseForge mod search and installation.
//! API keys are stored in the Windows Credential Manager and never in state.json.

use keyring::Entry;
use reqwest::{Client, Url};
use serde_json::Value;
use sha1::{Digest, Sha1};
use std::{fs, path::Path};
use tauri::{AppHandle, Manager};

const KEYRING_SERVICE: &str = "dev.shadxw.launcher";
const KEYRING_USER: &str = "curseforge-api-key";
const API_BASE: &str = "https://api.curseforge.com/v1";

fn keyring_entry() -> Result<Entry, String> {
    Entry::new(KEYRING_SERVICE, KEYRING_USER)
        .map_err(|error| format!("Windows Credential Manager ist nicht verfügbar: {error}"))
}

fn read_api_key() -> Result<String, String> {
    keyring_entry()?.get_password()
        .map_err(|_| "Es ist noch kein CurseForge-API-Key gespeichert. Hinterlege ihn in Einstellungen.".to_string())
}

#[tauri::command]
pub fn curseforge_has_api_key() -> bool {
    read_api_key().map(|value| !value.is_empty()).unwrap_or(false)
}

#[tauri::command]
pub fn curseforge_set_api_key(api_key: String) -> Result<(), String> {
    let value = api_key.trim();
    if value.len() < 20 || value.len() > 256 || !value.is_ascii() {
        return Err("Der CurseForge-API-Key hat ein ungültiges Format.".to_string());
    }
    keyring_entry()?.set_password(value)
        .map_err(|error| format!("CurseForge-Key konnte nicht sicher gespeichert werden: {error}"))
}

#[tauri::command]
pub fn curseforge_clear_api_key() -> Result<(), String> {
    match keyring_entry()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(format!("CurseForge-Key konnte nicht gelöscht werden: {error}")),
    }
}

fn client() -> Result<Client, String> {
    Client::builder()
        .user_agent("OppaX2/Shadxw/0.7.0 (https://github.com/OppaX2/Shadxw)")
        .connect_timeout(std::time::Duration::from_secs(20))
        .timeout(std::time::Duration::from_secs(90))
        .build()
        .map_err(|error| format!("HTTP-Client konnte nicht erstellt werden: {error}"))
}

fn loader_type(loader: &str) -> Result<u8, String> {
    match loader {
        "Vanilla" => Ok(0),
        "Forge" => Ok(1),
        "Fabric" => Ok(4),
        "Quilt" => Ok(5),
        "NeoForge" => Ok(6),
        _ => Err("Unbekannter Modloader.".to_string()),
    }
}

#[tauri::command]
pub async fn search_curseforge_mods(
    query: String,
    game_version: String,
    loader: String,
) -> Result<Value, String> {
    let query = query.trim();
    if query.chars().count() < 2 || query.chars().count() > 80 {
        return Err("Die CurseForge-Suche benötigt 2 bis 80 Zeichen.".to_string());
    }
    if game_version.is_empty() || game_version.len() > 32
        || !game_version.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err("Ungültige Minecraft-Version für die CurseForge-Suche.".to_string());
    }

    let api_key = read_api_key()?;
    let loader_id = loader_type(&loader)?;
    let http = client()?;
    let mut request = http.get(format!("{API_BASE}/mods/search"))
        .header("x-api-key", api_key)
        .query(&[
            ("gameId", "432"),
            ("classId", "6"),
            ("searchFilter", query),
            ("gameVersion", game_version.as_str()),
            ("sortField", "2"),
            ("sortOrder", "desc"),
            ("pageSize", "20"),
            ("index", "0"),
        ]);
    if loader_id != 0 {
        request = request.query(&[("modLoaderType", loader_id.to_string())]);
    }

    let response = request.send().await
        .map_err(|error| format!("CurseForge konnte nicht erreicht werden: {error}"))?;
    let status = response.status();
    let body = response.bytes().await.map_err(|error| error.to_string())?;
    if !status.is_success() {
        let detail = String::from_utf8_lossy(&body);
        return Err(format!("CurseForge antwortete mit HTTP {status}: {}", detail.chars().take(200).collect::<String>()));
    }
    serde_json::from_slice(&body)
        .map_err(|error| format!("CurseForge-Suchergebnis ist ungültig: {error}"))
}

fn profile_mods_dir(app: &AppHandle, profile_id: &str) -> Result<std::path::PathBuf, String> {
    if profile_id.is_empty() || profile_id.len() > 80
        || !profile_id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        return Err("Ungültige Profil-ID.".to_string());
    }

    // Validate the profile against the actual launcher state before using it as a path.
    let mut state_path = app.path().app_config_dir()
        .map_err(|error| error.to_string())?;
    state_path.push("state.json");
    let raw = fs::read_to_string(&state_path)
        .map_err(|error| format!("Launcher-Konfiguration konnte nicht gelesen werden: {error}"))?;
    let state: Value = serde_json::from_str(&raw)
        .map_err(|error| format!("Launcher-Konfiguration ist ungültig: {error}"))?;
    let exists = state.get("profiles").and_then(Value::as_array)
        .map(|profiles| profiles.iter().any(|profile| profile.get("id").and_then(Value::as_str) == Some(profile_id)))
        .unwrap_or(false);
    if !exists {
        return Err("Profil wurde nicht gefunden.".to_string());
    }

    let root = app.path().app_data_dir()
        .map_err(|error| error.to_string())?
        .join("game")
        .join("instances")
        .join(profile_id)
        .join("mods");
    fs::create_dir_all(&root)
        .map_err(|error| format!("Mod-Ordner konnte nicht erstellt werden: {error}"))?;
    Ok(root)
}

fn sha1_hex(bytes: &[u8]) -> String {
    Sha1::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

#[tauri::command]
pub async fn install_curseforge_mod(
    app: AppHandle,
    profile_id: String,
    mod_id: u64,
    file_id: u64,
) -> Result<String, String> {
    let api_key = read_api_key()?;
    let http = client()?;
    let response = http.get(format!("{API_BASE}/mods/{mod_id}/files/{file_id}"))
        .header("x-api-key", api_key)
        .send().await
        .map_err(|error| format!("CurseForge-Dateiinformationen konnten nicht geladen werden: {error}"))?;
    let status = response.status();
    let body = response.bytes().await.map_err(|error| error.to_string())?;
    if !status.is_success() {
        let detail = String::from_utf8_lossy(&body);
        return Err(format!("CurseForge-Datei: HTTP {status}: {}", detail.chars().take(200).collect::<String>()));
    }
    let payload: Value = serde_json::from_slice(&body)
        .map_err(|error| format!("CurseForge-Dateiantwort ist ungültig: {error}"))?;
    let file = payload.get("data").ok_or_else(|| "CurseForge lieferte keine Dateidaten.".to_string())?;
    let file_name = file.get("fileName").and_then(Value::as_str)
        .ok_or_else(|| "CurseForge-Dateiname fehlt.".to_string())?;
    if file_name.len() > 180 || file_name.contains('/') || file_name.contains('\\')
        || Path::new(file_name).file_name().and_then(|value| value.to_str()) != Some(file_name)
        || !file_name.to_ascii_lowercase().ends_with(".jar")
    {
        return Err("Nur sichere JAR-Moddateien können direkt installiert werden.".to_string());
    }

    let download_url = file.get("downloadUrl").and_then(Value::as_str)
        .ok_or_else(|| "CurseForge stellt für diese Datei keinen direkten Download bereit.".to_string())?;
    let parsed = Url::parse(download_url)
        .map_err(|_| "CurseForge-Downloadadresse ist ungültig.".to_string())?;
    let host = parsed.host_str().unwrap_or_default();
    if parsed.scheme() != "https" || !(host == "forgecdn.net" || host.ends_with(".forgecdn.net")) || parsed.port().is_some() {
        return Err("CurseForge-Download wurde wegen einer nicht erlaubten CDN-Adresse blockiert.".to_string());
    }

    let expected_size = file.get("fileLength").and_then(Value::as_u64)
        .ok_or_else(|| "CurseForge-Dateigröße fehlt.".to_string())?;
    if expected_size == 0 || expected_size > 200 * 1024 * 1024 {
        return Err("Die Mod-Datei ist leer oder überschreitet das 200-MB-Limit.".to_string());
    }
    let expected_sha1 = file.get("hashes").and_then(Value::as_array)
        .and_then(|hashes| hashes.iter().find(|hash| hash.get("algo").and_then(Value::as_u64) == Some(1)))
        .and_then(|hash| hash.get("value").and_then(Value::as_str))
        .ok_or_else(|| "CurseForge-Datei enthält keinen SHA-1-Prüfwert.".to_string())?;

    let download = http.get(download_url).send().await
        .map_err(|error| format!("CurseForge-Mod konnte nicht geladen werden: {error}"))?;
    if !download.status().is_success() {
        return Err(format!("CurseForge-CDN antwortete mit HTTP {}.", download.status()));
    }
    let bytes = download.bytes().await.map_err(|error| error.to_string())?;
    if bytes.len() as u64 != expected_size {
        return Err(format!("Dateigröße stimmt nicht (erwartet {expected_size}, erhalten {}).", bytes.len()));
    }
    if !sha1_hex(&bytes).eq_ignore_ascii_case(expected_sha1) {
        return Err("SHA-1-Prüfung der CurseForge-Mod fehlgeschlagen. Datei wurde nicht gespeichert.".to_string());
    }

    let mods_dir = profile_mods_dir(&app, &profile_id)?;
    let target = mods_dir.join(file_name);
    if target.exists() {
        return Err("Diese Mod-Datei ist bereits installiert.".to_string());
    }
    let temporary = target.with_extension("shadxw-download");
    fs::write(&temporary, &bytes)
        .map_err(|error| format!("Moddatei konnte nicht gespeichert werden: {error}"))?;
    fs::rename(&temporary, &target)
        .map_err(|error| format!("Moddatei konnte nicht finalisiert werden: {error}"))?;
    Ok(file_name.to_string())
}

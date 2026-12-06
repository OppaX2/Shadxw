//! Spotify desktop authorization with PKCE and current-track lookup.
//! Refresh tokens are stored in the Windows Credential Manager only.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use keyring::Entry;
use reqwest::{blocking::Client as BlockingClient, Client, Url};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    io::{Read, Write},
    net::TcpListener,
    process::Command,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Emitter};
use uuid::Uuid;

const KEYRING_SERVICE: &str = "dev.shadxw.launcher";
const KEYRING_USER: &str = "spotify-session";
const AUTHORIZE_ENDPOINT: &str = "https://accounts.spotify.com/authorize";
const TOKEN_ENDPOINT: &str = "https://accounts.spotify.com/api/token";
const API_CURRENTLY_PLAYING: &str = "https://api.spotify.com/v1/me/player/currently-playing";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredToken {
    client_id: String,
    access_token: String,
    refresh_token: String,
    expires_at: u64,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NowPlaying {
    pub track_name: String,
    pub artists: String,
    pub album: String,
    pub is_playing: bool,
    pub progress_ms: u64,
    pub duration_ms: u64,
}

fn keyring_entry() -> Result<Entry, String> {
    Entry::new(KEYRING_SERVICE, KEYRING_USER)
        .map_err(|error| format!("Windows Credential Manager ist nicht verfügbar: {error}"))
}

fn load_token() -> Result<StoredToken, String> {
    let raw = keyring_entry()?.get_password()
        .map_err(|_| "Spotify ist noch nicht verbunden.".to_string())?;
    serde_json::from_str(&raw)
        .map_err(|_| "Die gespeicherte Spotify-Sitzung ist beschädigt. Bitte erneut verbinden.".to_string())
}

fn save_token(token: &StoredToken) -> Result<(), String> {
    let raw = serde_json::to_string(token).map_err(|error| error.to_string())?;
    keyring_entry()?.set_password(&raw)
        .map_err(|error| format!("Spotify-Sitzung konnte nicht sicher gespeichert werden: {error}"))
}

fn current_unix_time() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn validate_client_id(client_id: &str) -> Result<(), String> {
    if client_id.len() != 32 || !client_id.chars().all(|character| character.is_ascii_alphanumeric()) {
        return Err("Bitte trage eine gültige Spotify-Client-ID (32 Zeichen) ein.".to_string());
    }
    Ok(())
}

#[tauri::command]
pub fn spotify_is_connected() -> bool {
    load_token().is_ok()
}

#[tauri::command]
pub fn spotify_disconnect() -> Result<(), String> {
    match keyring_entry()?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(format!("Spotify-Sitzung konnte nicht entfernt werden: {error}")),
    }
}

#[tauri::command]
pub fn spotify_begin_login(app: AppHandle, client_id: String) -> Result<(), String> {
    let client_id = client_id.trim().to_string();
    validate_client_id(&client_id)?;
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|error| format!("Spotify-Callback konnte nicht gestartet werden: {error}"))?;
    listener.set_nonblocking(true)
        .map_err(|error| format!("Spotify-Callback konnte nicht vorbereitet werden: {error}"))?;
    let port = listener.local_addr().map_err(|error| error.to_string())?.port();
    let redirect_uri = format!("http://127.0.0.1:{port}/callback");

    // PKCE verifier has 96 URL-safe characters. Only the SHA-256 challenge is sent to Spotify.
    let verifier = format!(
        "{}{}{}",
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple()
    );
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let state = Uuid::new_v4().simple().to_string();

    let mut authorize_url = Url::parse(AUTHORIZE_ENDPOINT).map_err(|error| error.to_string())?;
    authorize_url.query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &client_id)
        .append_pair("redirect_uri", &redirect_uri)
        .append_pair("scope", "user-read-currently-playing user-read-playback-state")
        .append_pair("code_challenge_method", "S256")
        .append_pair("code_challenge", &challenge)
        .append_pair("state", &state);

    let app_for_thread = app.clone();
    thread::spawn(move || {
        let finish = |ok: bool, message: &str| {
            let _ = app_for_thread.emit("spotify-auth-complete", serde_json::json!({
                "success": ok,
                "message": message
            }));
        };

        let started = Instant::now();
        let callback = loop {
            if started.elapsed() > Duration::from_secs(180) {
                finish(false, "Spotify-Anmeldung ist abgelaufen. Bitte erneut versuchen.");
                return;
            }
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let mut request = [0u8; 8192];
                    let count = match stream.read(&mut request) {
                        Ok(count) if count > 0 => count,
                        _ => {
                            let _ = stream.write_all("HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\nUngültige Anfrage.".as_bytes());
                            continue;
                        }
                    };
                    let request_text = String::from_utf8_lossy(&request[..count]);
                    let target = request_text.lines().next()
                        .and_then(|line| line.split_whitespace().nth(1))
                        .unwrap_or("/");
                    let callback_url = match Url::parse(&format!("http://127.0.0.1:{port}{target}")) {
                        Ok(url) => url,
                        Err(_) => {
                            let _ = stream.write_all("HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\nUngültige Rückgabe.".as_bytes());
                            continue;
                        }
                    };
                    let returned_state = callback_url.query_pairs().find(|(key, _)| key == "state")
                        .map(|(_, value)| value.to_string()).unwrap_or_default();
                    if callback_url.path() != "/callback" || returned_state != state {
                        let _ = stream.write_all("HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\nAnmeldestatus stimmt nicht überein. Du kannst dieses Fenster schließen.".as_bytes());
                        finish(false, "Spotify-Anmeldung konnte nicht sicher bestätigt werden.");
                        return;
                    }
                    if let Some(error) = callback_url.query_pairs().find(|(key, _)| key == "error")
                        .map(|(_, value)| value.to_string())
                    {
                        let _ = stream.write_all("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\nSpotify-Anmeldung wurde abgebrochen. Du kannst dieses Fenster schließen.".as_bytes());
                        finish(false, &format!("Spotify hat die Anmeldung abgelehnt: {error}"));
                        return;
                    }
                    let code = callback_url.query_pairs().find(|(key, _)| key == "code")
                        .map(|(_, value)| value.to_string());
                    let _ = stream.write_all("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nConnection: close\r\n\r\nSpotify ist verbunden. Du kannst dieses Browserfenster schließen und zu Shadxw zurückkehren.".as_bytes());
                    break code;
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(150)),
                Err(error) => {
                    finish(false, &format!("Spotify-Callback fehlgeschlagen: {error}"));
                    return;
                }
            }
        };

        let Some(code) = callback else {
            finish(false, "Spotify hat keinen Autorisierungscode zurückgegeben.");
            return;
        };
        let http = match BlockingClient::builder().timeout(Duration::from_secs(30)).build() {
            Ok(client) => client,
            Err(error) => {
                finish(false, &format!("Spotify-HTTP-Client konnte nicht erstellt werden: {error}"));
                return;
            }
        };
        let response = match http.post(TOKEN_ENDPOINT).form(&[
            ("client_id", client_id.as_str()),
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", redirect_uri.as_str()),
            ("code_verifier", verifier.as_str()),
        ]).send() {
            Ok(response) => response,
            Err(error) => {
                finish(false, &format!("Spotify-Token konnte nicht angefordert werden: {error}"));
                return;
            }
        };
        if !response.status().is_success() {
            finish(false, &format!("Spotify hat den Token-Austausch mit HTTP {} abgelehnt.", response.status()));
            return;
        }
        let token_response: TokenResponse = match response.json() {
            Ok(response) => response,
            Err(error) => {
                finish(false, &format!("Spotify-Tokenantwort ist ungültig: {error}"));
                return;
            }
        };
        let Some(refresh_token) = token_response.refresh_token else {
            finish(false, "Spotify hat kein Refresh-Token geliefert. Bitte die Anmeldung erneut starten.");
            return;
        };
        let token = StoredToken {
            client_id,
            access_token: token_response.access_token,
            refresh_token,
            expires_at: current_unix_time().saturating_add(token_response.expires_in),
        };
        match save_token(&token) {
            Ok(()) => finish(true, "Spotify wurde verbunden."),
            Err(error) => finish(false, &error),
        }
    });

    #[cfg(windows)]
    Command::new("explorer.exe").arg(authorize_url.as_str()).spawn()
        .map_err(|error| format!("Spotify-Anmeldeseite konnte nicht geöffnet werden: {error}"))?;
    #[cfg(not(windows))]
    Command::new("xdg-open").arg(authorize_url.as_str()).spawn()
        .map_err(|error| format!("Spotify-Anmeldeseite konnte nicht geöffnet werden: {error}"))?;
    Ok(())
}

async fn access_token() -> Result<String, String> {
    let mut stored = load_token()?;
    if stored.expires_at > current_unix_time().saturating_add(45) {
        return Ok(stored.access_token);
    }

    let http = Client::builder().timeout(Duration::from_secs(30)).build()
        .map_err(|error| error.to_string())?;
    let response = http.post(TOKEN_ENDPOINT).form(&[
        ("client_id", stored.client_id.as_str()),
        ("grant_type", "refresh_token"),
        ("refresh_token", stored.refresh_token.as_str()),
    ]).send().await.map_err(|error| format!("Spotify-Token konnte nicht erneuert werden: {error}"))?;
    if !response.status().is_success() {
        return Err(format!("Spotify-Token konnte nicht erneuert werden (HTTP {}). Bitte erneut verbinden.", response.status()));
    }
    let refreshed: TokenResponse = response.json().await
        .map_err(|error| format!("Spotify-Refresh-Antwort ist ungültig: {error}"))?;
    stored.access_token = refreshed.access_token;
    if let Some(refresh_token) = refreshed.refresh_token {
        stored.refresh_token = refresh_token;
    }
    stored.expires_at = current_unix_time().saturating_add(refreshed.expires_in);
    save_token(&stored)?;
    Ok(stored.access_token)
}

#[tauri::command]
pub async fn spotify_current_track() -> Result<Option<NowPlaying>, String> {
    let token = access_token().await?;
    let http = Client::builder().timeout(Duration::from_secs(20)).build()
        .map_err(|error| error.to_string())?;
    let response = http.get(API_CURRENTLY_PLAYING).bearer_auth(token).send().await
        .map_err(|error| format!("Spotify-Wiedergabe konnte nicht geladen werden: {error}"))?;
    if response.status() == reqwest::StatusCode::NO_CONTENT {
        return Ok(None);
    }
    if !response.status().is_success() {
        return Err(format!("Spotify API antwortete mit HTTP {}.", response.status()));
    }
    let body: Value = response.json().await
        .map_err(|error| format!("Spotify-Wiedergabeantwort ist ungültig: {error}"))?;
    let Some(item) = body.get("item") else { return Ok(None); };
    let track_name = item.get("name").and_then(Value::as_str).unwrap_or("Unbekannter Titel").to_string();
    let artists = item.get("artists").and_then(Value::as_array)
        .map(|items| items.iter().filter_map(|artist| artist.get("name").and_then(Value::as_str)).collect::<Vec<_>>().join(", "))
        .unwrap_or_default();
    let album = item.pointer("/album/name").and_then(Value::as_str).unwrap_or_default().to_string();
    Ok(Some(NowPlaying {
        track_name,
        artists,
        album,
        is_playing: body.get("is_playing").and_then(Value::as_bool).unwrap_or(false),
        progress_ms: body.get("progress_ms").and_then(Value::as_u64).unwrap_or(0),
        duration_ms: item.get("duration_ms").and_then(Value::as_u64).unwrap_or(0),
    }))
}

//! Microsoft -> Xbox Live -> XSTS -> Minecraft authentication.
//! Tokens are stored only in the Windows Credential Manager via `keyring`.

use keyring::Entry;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager};

const DEVICE_CODE_ENDPOINT: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode";
const TOKEN_ENDPOINT: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
const TOKEN_SCOPE: &str = "XboxLive.signin offline_access";
const KEYRING_SERVICE: &str = "dev.shadxw.launcher";
const KEYRING_USER: &str = "minecraft-primary-account";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginChallenge {
    pub user_code: String,
    pub verification_uri: String,
    pub message: String,
    pub expires_in: u64,
    pub interval: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountSummary {
    pub username: String,
    pub uuid: String,
    #[serde(default)]
    pub xuid: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginPollResult {
    pub status: String,
    pub account: Option<AccountSummary>,
    pub interval: Option<u64>,
}

#[derive(Debug, Clone)]
struct DeviceAttempt {
    device_code: String,
    client_id: String,
    expires_at: Instant,
    interval: Duration,
    next_poll_at: Instant,
}

static LOGIN_ATTEMPT: OnceLock<Mutex<Option<DeviceAttempt>>> = OnceLock::new();

fn attempt_store() -> &'static Mutex<Option<DeviceAttempt>> {
    LOGIN_ATTEMPT.get_or_init(|| Mutex::new(None))
}


/// Writes minimal authentication diagnostics. Device codes, user codes, OAuth
/// tokens, refresh tokens, account names and raw response bodies are never logged.
fn write_auth_diagnostic(app: &AppHandle, event: &str) {
    let Ok(mut directory) = app.path().app_data_dir() else {
        return;
    };
    directory.push("logs");
    if fs::create_dir_all(&directory).is_err() {
        return;
    }
    directory.push("auth.log");
    let Ok(mut file) = OpenOptions::new().create(true).append(true).open(directory) else {
        return;
    };
    let timestamp = chrono::Utc::now().to_rfc3339();
    let _ = writeln!(file, "[{timestamp}] {event}");
}

fn validate_verification_uri(uri: &str) -> Result<(), String> {
    let parsed = reqwest::Url::parse(uri)
        .map_err(|_| "Microsoft hat eine ungültige Verifizierungsadresse geliefert.".to_string())?;
    let host = parsed.host_str().unwrap_or_default();
    let trusted_host = matches!(
        host,
        "microsoft.com" | "www.microsoft.com" | "aka.ms" | "login.microsoftonline.com"
    );
    if parsed.scheme() != "https" || !trusted_host {
        return Err("Microsoft hat eine nicht vertrauenswürdige Verifizierungsadresse geliefert. Anmeldung wurde aus Sicherheitsgründen abgebrochen.".to_string());
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredSession {
    client_id: String,
    refresh_token: String,
    account: AccountSummary,
}

#[derive(Debug, Deserialize)]
struct DeviceCodeResponse {
    device_code: String,
    user_code: String,
    verification_uri: String,
    message: Option<String>,
    expires_in: u64,
    interval: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct OAuthTokenResponse {
    access_token: Option<String>,
    refresh_token: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

#[derive(Debug, Clone)]
pub struct MinecraftSession {
    pub access_token: String,
    pub client_id: String,
    pub account: AccountSummary,
}

fn keyring_entry() -> Result<Entry, String> {
    Entry::new(KEYRING_SERVICE, KEYRING_USER)
        .map_err(|error| format!("Windows Credential Manager konnte nicht geöffnet werden: {error}"))
}

fn read_stored_session() -> Result<StoredSession, String> {
    let entry = keyring_entry()?;
    let raw = entry.get_password().map_err(|_| {
        "Kein Minecraft-Konto verbunden. Verbinde zuerst dein Microsoft-Konto in Shadxw.".to_string()
    })?;
    serde_json::from_str(&raw)
        .map_err(|_| "Die gespeicherte Shadxw-Anmeldesitzung ist beschädigt. Bitte melde dich erneut an.".to_string())
}

fn save_stored_session(session: &StoredSession) -> Result<(), String> {
    let entry = keyring_entry()?;
    let serialized = serde_json::to_string(session)
        .map_err(|error| format!("Anmeldesitzung konnte nicht serialisiert werden: {error}"))?;
    entry.set_password(&serialized).map_err(|error| {
        format!("Sitzung konnte nicht sicher im Windows Credential Manager gespeichert werden: {error}")
    })
}

#[tauri::command]
pub fn get_account_status() -> Option<AccountSummary> {
    read_stored_session().ok().map(|session| session.account)
}

#[tauri::command]
pub fn logout() -> Result<(), String> {
    {
        let mut attempt = attempt_store().lock().map_err(|_| "Login-Zustand ist nicht verfügbar.".to_string())?;
        *attempt = None;
    }
    let entry = keyring_entry()?;
    match entry.delete_credential() {
        Ok(()) => Ok(()),
        Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(format!("Gespeichertes Konto konnte nicht entfernt werden: {error}")),
    }
}

fn http_client() -> Result<Client, String> {
    Client::builder()
        .user_agent("ShadxwLauncher/0.5.5 (Minecraft Java launcher)")
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(45))
        .build()
        .map_err(|error| format!("HTTP-Client konnte nicht erstellt werden: {error}"))
}

fn response_error(status: reqwest::StatusCode, body: &str, service: &str) -> String {
    let parsed: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let message = parsed
        .get("error_description")
        .or_else(|| parsed.get("errorMessage"))
        .or_else(|| parsed.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or(body);
    format!("{service} antwortete mit HTTP {status}: {message}")
}

fn validate_client_id(client_id: &str) -> Result<(), String> {
    let id = client_id.trim();
    if id.len() != 36
        || !id.chars().enumerate().all(|(index, ch)| {
            if [8, 13, 18, 23].contains(&index) {
                ch == '-'
            } else {
                ch.is_ascii_hexdigit()
            }
        })
    {
        return Err("Bitte trage in Einstellungen eine gültige Microsoft Application (Client) ID ein. Sie ist eine öffentliche Kennung, kein Passwort.".to_string());
    }
    Ok(())
}

#[tauri::command]
pub async fn begin_login(app: AppHandle, client_id: String) -> Result<LoginChallenge, String> {
    validate_client_id(&client_id)?;
    // Do not silently overwrite an active challenge if the button is clicked twice.
    if attempt_store().lock().map_err(|_| "Login-Zustand ist nicht verfügbar.".to_string())?.is_some() {
        return Err("Eine Microsoft-Anmeldung läuft bereits. Schließe zuerst das vorhandene Anmeldefenster.".to_string());
    }
    let client = http_client()?;
    let response = client
        .post(DEVICE_CODE_ENDPOINT)
        .form(&[("client_id", client_id.trim()), ("scope", TOKEN_SCOPE)])
        .send()
        .await
        .map_err(|error| format!("Microsoft-Anmeldung konnte nicht gestartet werden: {error}"))?;
    let status = response.status();
    let body = response.text().await.map_err(|error| error.to_string())?;
    if !status.is_success() {
        let parsed: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
        let oauth_error = parsed.get("error").and_then(Value::as_str).unwrap_or("unknown");
        write_auth_diagnostic(&app, &format!("device_code_request_failed http={} oauth_error={oauth_error}", status.as_u16()));
        return Err(response_error(status, &body, "Microsoft-Anmeldung"));
    }
    let device: DeviceCodeResponse = serde_json::from_str(&body)
        .map_err(|error| format!("Microsoft hat eine ungültige Gerätecode-Antwort gesendet: {error}"))?;
    validate_verification_uri(&device.verification_uri)?;
    if device.device_code.trim().is_empty() || device.user_code.trim().is_empty() || device.expires_in == 0 {
        write_auth_diagnostic(&app, "device_code_request_failed invalid_response_fields");
        return Err("Microsoft hat unvollständige Gerätecode-Daten zurückgegeben. Bitte starte die Anmeldung erneut.".to_string());
    }
    let interval = device.interval.unwrap_or(5).max(5);
    let challenge = LoginChallenge {
        user_code: device.user_code.trim().to_string(),
        verification_uri: device.verification_uri.clone(),
        message: device.message.unwrap_or_else(|| "Melde dich bei Microsoft an und bestätige den Code.".to_string()),
        expires_in: device.expires_in,
        interval,
    };

    let mut attempt = attempt_store().lock().map_err(|_| "Login-Zustand ist nicht verfügbar.".to_string())?;
    *attempt = Some(DeviceAttempt {
        device_code: device.device_code,
        client_id: client_id.trim().to_string(),
        expires_at: Instant::now() + Duration::from_secs(device.expires_in),
        interval: Duration::from_secs(interval),
        next_poll_at: Instant::now() + Duration::from_secs(interval),
    });
    drop(attempt);
    let verification_host = reqwest::Url::parse(&device.verification_uri)
        .ok()
        .and_then(|url| url.host_str().map(str::to_string))
        .unwrap_or_else(|| "unknown".to_string());
    write_auth_diagnostic(
        &app,
        &format!("device_code_issued expires_in={} interval={} verification_uri_host={verification_host}", device.expires_in, interval),
    );

    // Open the exact HTTPS verification URI returned by Microsoft.
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("cmd.exe")
            .args(["/C", "start", "", device.verification_uri.as_str()])
            .spawn();
    }

    Ok(challenge)
}

#[tauri::command]
pub async fn poll_login(app: AppHandle) -> Result<LoginPollResult, String> {
    let attempt = {
        let mut guard = attempt_store().lock().map_err(|_| "Login-Zustand ist nicht verfügbar.".to_string())?;
        let now = Instant::now();
        let is_expired = guard
            .as_ref()
            .map(|current| now >= current.expires_at)
            .unwrap_or(false);
        if is_expired {
            *guard = None;
            write_auth_diagnostic(&app, "device_code_expired");
            return Err("Der Microsoft-Anmeldecode ist abgelaufen. Bitte starte die Anmeldung erneut.".to_string());
        }
        let current = guard.as_mut().ok_or_else(|| "Es läuft keine Microsoft-Anmeldung. Bitte starte sie erneut.".to_string())?;
        if now < current.next_poll_at {
            return Ok(LoginPollResult {
                status: "pending".to_string(),
                account: None,
                interval: Some(current.interval.as_secs()),
            });
        }
        current.next_poll_at = now + current.interval;
        current.clone()
    };

    let client = http_client()?;
    let response = client
        .post(TOKEN_ENDPOINT)
        .form(&[
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("client_id", attempt.client_id.as_str()),
            ("device_code", attempt.device_code.as_str()),
        ])
        .send()
        .await
        .map_err(|error| format!("Microsoft-Status konnte nicht abgefragt werden: {error}"))?;
    let status = response.status();
    let body = response.text().await.map_err(|error| error.to_string())?;
    let token_result: OAuthTokenResponse = serde_json::from_str(&body)
        .map_err(|error| format!("Microsoft hat eine ungültige Token-Antwort gesendet: {error}"))?;

    if !status.is_success() {
        match token_result.error.as_deref() {
            Some("authorization_pending") => {
                return Ok(LoginPollResult { status: "pending".to_string(), account: None, interval: Some(attempt.interval.as_secs()) });
            }
            Some("slow_down") => {
                if let Ok(mut guard) = attempt_store().lock() {
                    if let Some(current) = guard.as_mut() {
                        current.interval += Duration::from_secs(5);
                        current.next_poll_at = Instant::now() + current.interval;
                    }
                }
                write_auth_diagnostic(&app, "device_code_poll=slow_down");
                let interval = attempt_store().lock().ok().and_then(|guard| guard.as_ref().map(|current| current.interval.as_secs())).unwrap_or(attempt.interval.as_secs());
                return Ok(LoginPollResult { status: "pending".to_string(), account: None, interval: Some(interval) });
            }
            Some("authorization_declined") | Some("access_denied") => {
                let _ = cancel_login();
                write_auth_diagnostic(&app, "device_code_poll=authorization_declined");
                return Err("Die Microsoft-Anmeldung wurde abgelehnt.".to_string());
            }
            Some("expired_token") => {
                let _ = cancel_login();
                write_auth_diagnostic(&app, "device_code_poll=expired_token");
                return Err("Der Microsoft-Anmeldecode ist abgelaufen. Bitte starte die Anmeldung erneut.".to_string());
            }
            Some("bad_verification_code") => {
                let _ = cancel_login();
                write_auth_diagnostic(&app, "device_code_poll=bad_verification_code");
                return Err("Microsoft hat den Gerätecode nicht erkannt. Bitte starte eine komplett neue Anmeldung und verwende ausschließlich die von Microsoft zurückgegebene Verifizierungsadresse. Falls es erneut passiert, prüfe die Entra-Einstellung „Öffentliche Clientflows zulassen“.".to_string());
            }
            Some("invalid_client") | Some("unauthorized_client") => {
                let _ = cancel_login();
                let error_code = token_result.error.as_deref().unwrap_or("unknown");
                write_auth_diagnostic(&app, &format!("device_code_poll oauth_error={error_code}"));
                return Err("Microsoft lehnt diese App-Registrierung für den Gerätecode-Flow ab. Prüfe Client-ID, Kontotyp „Nur persönliche Konten“ und „Öffentliche Clientflows zulassen = Ja“.".to_string());
            }
            _ => {
                let error_code = token_result.error.as_deref().unwrap_or("unknown");
                write_auth_diagnostic(&app, &format!("device_code_poll_failed http={} oauth_error={error_code}", status.as_u16()));
                let detail = token_result.error_description.unwrap_or(body);
                return Err(format!("Microsoft-Anmeldung fehlgeschlagen ({error_code}): {detail}"));
            }
        }
    }

    let msa_access_token = token_result.access_token
        .ok_or_else(|| "Microsoft hat kein Zugriffstoken zurückgegeben.".to_string())?;
    let refresh_token = token_result.refresh_token
        .ok_or_else(|| "Microsoft hat kein Refresh-Token zurückgegeben. Bitte prüfe die App-Freigaben.".to_string())?;
    // The device code is single-use once Microsoft returns tokens. Clear it before
    // downstream Xbox/Minecraft checks, even if those checks later fail.
    let _ = cancel_login();
    write_auth_diagnostic(&app, "microsoft_oauth_token_received");
    let minecraft_session = match authenticate_minecraft(&client, &msa_access_token, &attempt.client_id).await {
        Ok(session) => session,
        Err(error) => {
            let category = if error.contains("Invalid app registration") || error.contains("lehnt diese App-ID ab") {
                "minecraft_services_app_registration_rejected"
            } else if error.contains("Xbox XSTS") {
                "xsts_authentication_failed"
            } else if error.contains("Xbox Live") {
                "xbox_live_authentication_failed"
            } else {
                "minecraft_authentication_failed"
            };
            write_auth_diagnostic(&app, category);
            return Err(error);
        }
    };
    write_auth_diagnostic(&app, "minecraft_authentication_complete");
    let account = minecraft_session.account;
    let session = StoredSession {
        client_id: attempt.client_id,
        refresh_token,
        account: account.clone(),
    };
    save_stored_session(&session)?;
    Ok(LoginPollResult { status: "complete".to_string(), account: Some(account), interval: None })
}

#[tauri::command]
pub fn cancel_login() -> Result<(), String> {
    let mut attempt = attempt_store().lock().map_err(|_| "Login-Zustand ist nicht verfügbar.".to_string())?;
    *attempt = None;
    Ok(())
}

async fn authenticate_minecraft(client: &Client, msa_access_token: &str, client_id: &str) -> Result<MinecraftSession, String> {
    let xbl_response = client
        .post("https://user.auth.xboxlive.com/user/authenticate")
        .header("x-xbl-contract-version", "1")
        .json(&json!({
            "Properties": {
                "AuthMethod": "RPS",
                "SiteName": "user.auth.xboxlive.com",
                "RpsTicket": format!("d={msa_access_token}")
            },
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT"
        }))
        .send()
        .await
        .map_err(|error| format!("Xbox Live konnte nicht erreicht werden: {error}"))?;
    let status = xbl_response.status();
    let xbl_body = xbl_response.text().await.map_err(|error| error.to_string())?;
    if !status.is_success() {
        return Err(response_error(status, &xbl_body, "Xbox Live"));
    }
    let xbl: Value = serde_json::from_str(&xbl_body)
        .map_err(|error| format!("Xbox-Live-Antwort ist ungültig: {error}"))?;
    let xbl_token = xbl.get("Token").and_then(Value::as_str)
        .ok_or_else(|| "Xbox Live hat kein Token zurückgegeben.".to_string())?;
    let user_hash = xbl.pointer("/DisplayClaims/xui/0/uhs").and_then(Value::as_str)
        .ok_or_else(|| "Xbox Live hat keinen User-Hash zurückgegeben.".to_string())?;

    let xsts_response = client
        .post("https://xsts.auth.xboxlive.com/xsts/authorize")
        .header("x-xbl-contract-version", "1")
        .json(&json!({
            "Properties": { "SandboxId": "RETAIL", "UserTokens": [xbl_token] },
            "RelyingParty": "rp://api.minecraftservices.com/",
            "TokenType": "JWT"
        }))
        .send()
        .await
        .map_err(|error| format!("Xbox XSTS konnte nicht erreicht werden: {error}"))?;
    let status = xsts_response.status();
    let xsts_body = xsts_response.text().await.map_err(|error| error.to_string())?;
    if !status.is_success() {
        let parsed: Value = serde_json::from_str(&xsts_body).unwrap_or(Value::Null);
        let xerr = parsed.get("XErr").and_then(Value::as_u64).unwrap_or_default();
        if xerr == 2_148_916_238 {
            return Err("Microsoft meldet eine Family-/Kinderkonto-Beschränkung für Xbox. Ein Elternteil muss die Kontoeinstellungen prüfen; Shadxw kann diese Vorgabe nicht umgehen.".to_string());
        }
        if xerr == 2_148_916_233 {
            return Err("Für dieses Microsoft-Konto ist noch kein Xbox-Profil eingerichtet. Bitte prüfe die Xbox-Kontoeinrichtung.".to_string());
        }
        return Err(response_error(status, &xsts_body, "Xbox XSTS"));
    }
    let xsts: Value = serde_json::from_str(&xsts_body)
        .map_err(|error| format!("Xbox-XSTS-Antwort ist ungültig: {error}"))?;
    let xsts_token = xsts.get("Token").and_then(Value::as_str)
        .ok_or_else(|| "Xbox XSTS hat kein Token zurückgegeben.".to_string())?;
    let xuid = xsts.pointer("/DisplayClaims/xui/0/xid").and_then(Value::as_str).map(str::to_string);

    let minecraft_response = client
        .post("https://api.minecraftservices.com/authentication/login_with_xbox")
        .json(&json!({ "identityToken": format!("XBL3.0 x={user_hash};{xsts_token}") }))
        .send()
        .await
        .map_err(|error| format!("Minecraft Services konnten nicht erreicht werden: {error}"))?;
    let status = minecraft_response.status();
    let minecraft_body = minecraft_response.text().await.map_err(|error| error.to_string())?;
    if !status.is_success() {
        if status == reqwest::StatusCode::FORBIDDEN
            && minecraft_body.to_ascii_lowercase().contains("invalid app registration")
        {
            return Err(
                "Minecraft Services lehnt diese App-ID ab (HTTP 403: Invalid app registration). Eine normale Microsoft-Entra-App-Registrierung allein reicht nicht: Minecraft Services muss die Client-ID für Drittanbieter-Launcher akzeptieren. Shadxw verwendet absichtlich keine fremde Client-ID und kann diese Freigabe nicht umgehen.".to_string(),
            );
        }
        return Err(response_error(status, &minecraft_body, "Minecraft Services"));
    }
    let minecraft: Value = serde_json::from_str(&minecraft_body)
        .map_err(|error| format!("Minecraft-Token-Antwort ist ungültig: {error}"))?;
    let minecraft_access_token = minecraft.get("access_token").and_then(Value::as_str)
        .ok_or_else(|| "Minecraft Services hat kein Zugriffstoken zurückgegeben.".to_string())?;

    let entitlement_response = client
        .get("https://api.minecraftservices.com/entitlements/mcstore")
        .bearer_auth(minecraft_access_token)
        .send()
        .await
        .map_err(|error| format!("Minecraft-Berechtigung konnte nicht geprüft werden: {error}"))?;
    let status = entitlement_response.status();
    let entitlement_body = entitlement_response.text().await.map_err(|error| error.to_string())?;
    if !status.is_success() {
        return Err(response_error(status, &entitlement_body, "Minecraft-Berechtigungsprüfung"));
    }
    let entitlements: Value = serde_json::from_str(&entitlement_body).unwrap_or(Value::Null);
    let has_game = entitlements.get("items").and_then(Value::as_array).is_some_and(|items| !items.is_empty());
    if !has_game {
        return Err("Für dieses Konto wurde keine Minecraft-Java-Edition-Berechtigung gefunden.".to_string());
    }

    let profile_response = client
        .get("https://api.minecraftservices.com/minecraft/profile")
        .bearer_auth(minecraft_access_token)
        .send()
        .await
        .map_err(|error| format!("Minecraft-Profil konnte nicht geladen werden: {error}"))?;
    let status = profile_response.status();
    let profile_body = profile_response.text().await.map_err(|error| error.to_string())?;
    if !status.is_success() {
        return Err(response_error(status, &profile_body, "Minecraft-Profil"));
    }
    let profile: Value = serde_json::from_str(&profile_body)
        .map_err(|error| format!("Minecraft-Profil ist ungültig: {error}"))?;
    let username = profile.get("name").and_then(Value::as_str)
        .ok_or_else(|| "Minecraft-Profil enthält keinen Spielernamen.".to_string())?;
    let uuid = profile.get("id").and_then(Value::as_str)
        .ok_or_else(|| "Minecraft-Profil enthält keine UUID.".to_string())?;

    Ok(MinecraftSession {
        access_token: minecraft_access_token.to_string(),
        client_id: client_id.to_string(),
        account: AccountSummary { username: username.to_string(), uuid: uuid.to_string(), xuid },
    })
}

pub async fn get_fresh_minecraft_session() -> Result<MinecraftSession, String> {
    let mut stored = read_stored_session()?;
    let client = http_client()?;
    let response = client
        .post(TOKEN_ENDPOINT)
        .form(&[
            ("grant_type", "refresh_token"),
            ("client_id", stored.client_id.as_str()),
            ("refresh_token", stored.refresh_token.as_str()),
            ("scope", TOKEN_SCOPE),
        ])
        .send()
        .await
        .map_err(|error| format!("Microsoft-Sitzung konnte nicht erneuert werden: {error}"))?;
    let status = response.status();
    let body = response.text().await.map_err(|error| error.to_string())?;
    if !status.is_success() {
        let _ = logout();
        return Err("Deine Microsoft-Sitzung ist abgelaufen oder wurde widerrufen. Bitte verbinde dein Konto erneut.".to_string());
    }
    let refreshed: OAuthTokenResponse = serde_json::from_str(&body)
        .map_err(|error| format!("Microsoft-Refresh-Antwort ist ungültig: {error}"))?;
    let msa_access_token = refreshed.access_token
        .ok_or_else(|| "Microsoft hat beim Erneuern kein Zugriffstoken zurückgegeben.".to_string())?;
    if let Some(new_refresh_token) = refreshed.refresh_token {
        stored.refresh_token = new_refresh_token;
        // Microsoft may rotate refresh tokens. Persist the replacement before
        // attempting downstream Xbox/Minecraft calls so it is not lost on error.
        save_stored_session(&stored)?;
    }

    let minecraft_session = authenticate_minecraft(&client, &msa_access_token, &stored.client_id).await?;
    stored.account = minecraft_session.account.clone();
    save_stored_session(&stored)?;
    Ok(minecraft_session)
}

#[tauri::command]
pub fn get_auth_diagnostics_path(app: AppHandle) -> Result<String, String> {
    let mut directory = app.path().app_data_dir()
        .map_err(|error| format!("Shadxw-Datenordner konnte nicht ermittelt werden: {error}"))?;
    directory.push("logs");
    fs::create_dir_all(&directory)
        .map_err(|error| format!("Diagnoseordner konnte nicht erstellt werden: {error}"))?;
    directory.push("auth.log");
    Ok(directory.to_string_lossy().to_string())
}


#[cfg(test)]
mod tests {
    use super::{validate_verification_uri, DeviceCodeResponse};

    #[test]
    fn parses_microsoft_device_code_response_with_returned_verification_uri() {
        let payload = r#"{
            "device_code": "opaque-device-value",
            "user_code": "ABCD-EFGH",
            "verification_uri": "https://microsoft.com/devicelogin",
            "expires_in": 900,
            "interval": 5,
            "message": "Open the verification page and enter the code."
        }"#;
        let response: DeviceCodeResponse = serde_json::from_str(payload)
            .expect("Microsoft device-code response must deserialize");
        assert_eq!(response.user_code, "ABCD-EFGH");
        assert_eq!(response.verification_uri, "https://microsoft.com/devicelogin");
        assert_eq!(response.expires_in, 900);
    }

    #[test]
    fn rejects_non_microsoft_or_non_https_verification_addresses() {
        assert!(validate_verification_uri("https://microsoft.com/devicelogin").is_ok());
        assert!(validate_verification_uri("http://microsoft.com/devicelogin").is_err());
        assert!(validate_verification_uri("https://example.com/devicelogin").is_err());
    }
}

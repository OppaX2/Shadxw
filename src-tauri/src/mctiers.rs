//! Public MCTiers API v2 client.
//!
//! This module intentionally contains no Minecraft authentication. MCTiers
//! public leaderboard/profile data can be loaded while the Microsoft AppID
//! review is pending. The Java companion mod will use the same documented
//! HTTP endpoints through its own client implementation.

use reqwest::{Client, StatusCode, Url};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;
use uuid::Uuid;

const API_BASE: &str = "https://mctiers.net/api/v2";
const USER_AGENT: &str = "Shadxw/0.6.0 (+https://github.com/OppaX2/Shadxw)";
const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const MAX_OFFSET: u32 = 100_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub struct GameModeInfo {
    pub title: Option<String>,
    pub info_text: Option<String>,
    pub kit_url: Option<String>,
    pub discord_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverallPlayer {
    pub uuid: String,
    pub name: String,
    pub region: Option<String>,
    pub points: Option<u32>,
    #[serde(default)]
    pub rankings: serde_json::Map<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GameModePlayer {
    pub uuid: String,
    pub name: String,
    pub region: Option<String>,
    pub pos: Option<u32>,
}

fn api_client() -> Result<Client, String> {
    Client::builder()
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|error| format!("MCTiers-HTTP-Client konnte nicht erstellt werden: {error}"))
}

fn validate_pagination(count: u8, offset: u32) -> Result<(), String> {
    if !(1..=50).contains(&count) {
        return Err("MCTiers: count muss zwischen 1 und 50 liegen.".to_string());
    }
    if offset > MAX_OFFSET {
        return Err(format!("MCTiers: offset darf höchstens {MAX_OFFSET} sein."));
    }
    Ok(())
}

fn validate_gamemode_slug(slug: &str) -> Result<(), String> {
    if slug.is_empty()
        || slug.len() > 32
        || !slug
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return Err("Ungültiger MCTiers-Spielmodus. Verwende einen Slug aus Kleinbuchstaben, Zahlen und Bindestrichen.".to_string());
    }
    Ok(())
}

fn validate_player_name(name: &str) -> Result<(), String> {
    if !(3..=16).contains(&name.len())
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    {
        return Err("Ungültiger Minecraft-Spielername.".to_string());
    }
    Ok(())
}

fn parse_uuid(raw: &str) -> Result<String, String> {
    Uuid::parse_str(raw)
        .map(|uuid| uuid.hyphenated().to_string())
        .map_err(|_| "Ungültige Spieler-UUID.".to_string())
}

async fn get_json(url: Url) -> Result<Value, String> {
    if url.scheme() != "https" || url.host_str() != Some("mctiers.net") {
        return Err("Unsichere MCTiers-Adresse wurde abgelehnt.".to_string());
    }

    let response = api_client()?
        .get(url)
        .send()
        .await
        .map_err(|error| format!("MCTiers konnte nicht erreicht werden: {error}"))?;

    let status = response.status();
    if !status.is_success() {
        return Err(match status {
            StatusCode::NOT_FOUND => "MCTiers: Der angeforderte Spieler oder Spielmodus wurde nicht gefunden.".to_string(),
            StatusCode::TOO_MANY_REQUESTS => "MCTiers: Zu viele Anfragen. Bitte warte kurz und versuche es erneut.".to_string(),
            StatusCode::BAD_REQUEST => "MCTiers: Die Anfrage wurde abgelehnt. Bitte prüfe Spielmodus und Seitenparameter.".to_string(),
            _ => format!("MCTiers antwortete mit HTTP {}.", status.as_u16()),
        });
    }

    if response.content_length().is_some_and(|length| length > MAX_RESPONSE_BYTES as u64) {
        return Err("MCTiers-Antwort ist größer als das erlaubte Limit.".to_string());
    }

    let bytes = response
        .bytes()
        .await
        .map_err(|error| format!("MCTiers-Antwort konnte nicht gelesen werden: {error}"))?;
    if bytes.len() > MAX_RESPONSE_BYTES {
        return Err("MCTiers-Antwort ist größer als das erlaubte Limit.".to_string());
    }

    serde_json::from_slice(&bytes)
        .map_err(|error| format!("MCTiers hat ungültiges JSON zurückgegeben: {error}"))
}

fn endpoint(path: &str) -> Result<Url, String> {
    Url::parse(&format!("{API_BASE}/{path}"))
        .map_err(|error| format!("MCTiers-Endpunkt ist ungültig: {error}"))
}

/// Returns all currently available gamemodes, keyed by their API slug.
#[tauri::command]
pub async fn get_gamemodes() -> Result<Value, String> {
    get_json(endpoint("mode/list")?).await
}

/// Returns the overall leaderboard. The public API permits at most 50 entries
/// per request; callers can request further pages using offset.
#[tauri::command]
pub async fn get_overall(count: u8, offset: u32) -> Result<Value, String> {
    validate_pagination(count, offset)?;
    let mut url = endpoint("mode/overall")?;
    url.query_pairs_mut()
        .append_pair("count", &count.to_string())
        .append_pair("from", &offset.to_string());
    get_json(url).await
}

/// Returns a gamemode leaderboard grouped by tier. The API can return up to
/// five tier buckets, each containing up to count players.
#[tauri::command]
pub async fn get_gamemode(
    gamemode: String,
    count: u8,
    offset: u32,
) -> Result<Value, String> {
    validate_gamemode_slug(&gamemode)?;
    validate_pagination(count, offset)?;
    let mut url = endpoint(&format!("mode/{gamemode}"))?;
    url.query_pairs_mut()
        .append_pair("count", &count.to_string())
        .append_pair("from", &offset.to_string());
    get_json(url).await
}

/// Looks up a player by Minecraft UUID.
#[tauri::command]
pub async fn get_profile(uuid: String) -> Result<Value, String> {
    let uuid = parse_uuid(&uuid)?;
    get_json(endpoint(&format!("profile/{uuid}"))?).await
}

/// Looks up a player by Minecraft username.
#[tauri::command]
pub async fn get_profile_by_name(name: String) -> Result<Value, String> {
    validate_player_name(&name)?;
    get_json(endpoint(&format!("profile/by-name/{name}"))?).await
}

/// Returns a player's rankings across MCTiers gamemodes.
#[tauri::command]
pub async fn get_profile_rankings(uuid: String) -> Result<Value, String> {
    let uuid = parse_uuid(&uuid)?;
    get_json(endpoint(&format!("profile/{uuid}/rankings"))?).await
}

#[cfg(test)]
mod tests {
    use super::{endpoint, parse_uuid, validate_gamemode_slug, validate_pagination, validate_player_name};

    #[test]
    fn builds_https_api_endpoints() {
        let url = endpoint("mode/overall").expect("endpoint should parse");
        assert_eq!(url.as_str(), "https://mctiers.net/api/v2/mode/overall");
    }

    #[test]
    fn rejects_invalid_gamemode_slugs() {
        assert!(validate_gamemode_slug("sword").is_ok());
        assert!(validate_gamemode_slug("nethop").is_ok());
        assert!(validate_gamemode_slug("../profile").is_err());
        assert!(validate_gamemode_slug("Sword").is_err());
        assert!(validate_gamemode_slug("").is_err());
    }

    #[test]
    fn constrains_api_pagination_to_documented_limits() {
        assert!(validate_pagination(50, 0).is_ok());
        assert!(validate_pagination(1, 100).is_ok());
        assert!(validate_pagination(0, 0).is_err());
        assert!(validate_pagination(51, 0).is_err());
        assert!(validate_pagination(10, 100_001).is_err());
    }

    #[test]
    fn validates_player_names_and_uuids() {
        assert!(validate_player_name("Player_123").is_ok());
        assert!(validate_player_name("bad/name").is_err());
        assert!(validate_player_name("x").is_err());
        assert_eq!(
            parse_uuid("6553509f-66d3-4041-875f-164236e42e84").unwrap(),
            "6553509f-66d3-4041-875f-164236e42e84"
        );
        assert!(parse_uuid("not-a-uuid").is_err());
    }
}

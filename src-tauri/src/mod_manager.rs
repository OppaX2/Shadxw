use super::*;
use std::collections::{HashMap as StdHashMap, HashSet, VecDeque};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkippedMod {
    file_name: String,
    reason: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModConversionResult {
    source_profile: String,
    target_profile: String,
    minecraft_version: String,
    loader: String,
    converted: Vec<String>,
    skipped: Vec<SkippedMod>,
    backup_path: Option<String>,
}

#[derive(Debug, Clone)]
struct ModrinthFile {
    project_id: String,
    file_name: String,
    download_url: String,
    sha1: String,
    size: Option<u64>,
}

async fn get_json_optional(client: &Client, url: &str) -> Result<Option<serde_json::Value>, String> {
    if !url.starts_with("https://api.modrinth.com/") {
        return Err("Unsichere Modrinth-API-Adresse abgelehnt.".to_string());
    }
    let response = client.get(url).send().await
        .map_err(|error| format!("Modrinth-Anfrage fehlgeschlagen: {error}"))?;
    let status = response.status();
    if status.as_u16() == 404 {
        return Ok(None);
    }
    if !status.is_success() {
        return Err(format!("Modrinth antwortete mit HTTP {status}."));
    }
    let bytes = response.bytes().await.map_err(|error| error.to_string())?;
    let json = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Modrinth-Antwort ist ungültiges JSON: {error}"))?;
    Ok(Some(json))
}

fn modrinth_loader(loader: &str) -> Result<&'static str, String> {
    match loader {
        "Fabric" => Ok("fabric"),
        "Quilt" => Ok("quilt"),
        "Forge" => Ok("forge"),
        "NeoForge" => Ok("neoforge"),
        _ => Err("Mod-Konvertierung benötigt Fabric, Quilt, Forge oder NeoForge.".to_string()),
    }
}

fn version_matches_target(
    version: &serde_json::Value,
    minecraft_version: &str,
    loader: &str,
) -> bool {
    let has_game_version = version.get("game_versions")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|items| items.iter().any(|item| item.as_str() == Some(minecraft_version)));
    let has_loader = version.get("loaders")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|items| items.iter().any(|item| item.as_str() == Some(loader)));
    has_game_version && has_loader
}

fn compatible_release<'a>(
    versions: &'a [serde_json::Value],
    minecraft_version: &str,
    loader: &str,
) -> Option<&'a serde_json::Value> {
    versions.iter()
        .find(|version| {
            version_matches_target(version, minecraft_version, loader)
                && version.get("version_type").and_then(serde_json::Value::as_str) == Some("release")
        })
        .or_else(|| versions.iter().find(|version| version_matches_target(version, minecraft_version, loader)))
}

fn choose_modrinth_file(project_id: &str, version: &serde_json::Value) -> Result<ModrinthFile, String> {
    let files = version.get("files").and_then(serde_json::Value::as_array)
        .ok_or_else(|| format!("Modrinth-Version von {project_id} enthält keine Dateien."))?;
    let file = files.iter()
        .filter(|file| file.get("filename").and_then(serde_json::Value::as_str)
            .is_some_and(|name| name.to_ascii_lowercase().ends_with(".jar")))
        .find(|file| file.get("primary").and_then(serde_json::Value::as_bool) == Some(true))
        .or_else(|| files.iter().find(|file| file.get("filename").and_then(serde_json::Value::as_str)
            .is_some_and(|name| name.to_ascii_lowercase().ends_with(".jar"))))
        .ok_or_else(|| format!("Modrinth-Version von {project_id} enthält keine JAR-Datei."))?;

    let raw_name = file.get("filename").and_then(serde_json::Value::as_str)
        .ok_or_else(|| format!("Dateiname der Mod {project_id} fehlt."))?;
    let file_name = Path::new(raw_name).file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty() && *name != "." && *name != "..")
        .ok_or_else(|| format!("Dateiname der Mod {project_id} ist ungültig."))?
        .to_string();
    let download_url = file.get("url").and_then(serde_json::Value::as_str)
        .filter(|url| url.starts_with("https://"))
        .ok_or_else(|| format!("Download-Adresse der Mod {project_id} fehlt oder ist unsicher."))?
        .to_string();
    let sha1 = file.pointer("/hashes/sha1").and_then(serde_json::Value::as_str)
        .filter(|hash| hash.len() == 40 && hash.chars().all(|c| c.is_ascii_hexdigit()))
        .ok_or_else(|| format!("Modrinth liefert keine gültige SHA-1-Prüfsumme für {file_name}."))?
        .to_string();

    Ok(ModrinthFile {
        project_id: project_id.to_string(),
        file_name,
        download_url,
        sha1,
        size: file.get("size").and_then(serde_json::Value::as_u64),
    })
}

async fn resolve_project_for_target(
    client: &Client,
    root_project_id: &str,
    minecraft_version: &str,
    loader: &str,
) -> Result<Vec<ModrinthFile>, String> {
    let mut queue = VecDeque::new();
    queue.push_back(root_project_id.to_string());
    let mut visited = HashSet::<String>::new();
    let mut files_by_project = StdHashMap::<String, ModrinthFile>::new();

    while let Some(project_id) = queue.pop_front() {
        if !visited.insert(project_id.clone()) {
            continue;
        }
        if visited.len() > 64 {
            return Err("Die erforderliche Mod-Abhängigkeitskette ist ungewöhnlich groß; Konvertierung wurde abgebrochen.".to_string());
        }

        let project_url = format!(
            "https://api.modrinth.com/v2/project/{}/version?loaders={}&game_versions={}",
            super::encode_path_segment(&project_id),
            super::encode_path_segment(&serde_json::json!([loader]).to_string()),
            super::encode_path_segment(&serde_json::json!([minecraft_version]).to_string())
        );
        let value = get_json_optional(client, &project_url).await?
            .ok_or_else(|| format!("Modrinth-Projekt {project_id} wurde nicht gefunden."))?;
        let versions = value.as_array()
            .ok_or_else(|| format!("Modrinth-Versionen für {project_id} haben ein ungültiges Format."))?;
        let version = compatible_release(versions, minecraft_version, loader)
            .ok_or_else(|| format!("Keine kompatible Version für {project_id} auf Minecraft {minecraft_version} / {loader} gefunden."))?;

        let file = choose_modrinth_file(&project_id, version)?;
        files_by_project.insert(project_id.clone(), file);

        if let Some(dependencies) = version.get("dependencies").and_then(serde_json::Value::as_array) {
            for dependency in dependencies {
                if dependency.get("dependency_type").and_then(serde_json::Value::as_str) != Some("required") {
                    continue;
                }

                if let Some(required_project) = dependency.get("project_id").and_then(serde_json::Value::as_str) {
                    if !visited.contains(required_project) {
                        queue.push_back(required_project.to_string());
                    }
                    continue;
                }

                if let Some(required_version) = dependency.get("version_id").and_then(serde_json::Value::as_str) {
                    let version_url = format!("https://api.modrinth.com/v2/version/{}", super::encode_path_segment(required_version));
                    let required = get_json_optional(client, &version_url).await?
                        .ok_or_else(|| format!("Erforderliche Mod-Abhängigkeit {required_version} wurde bei Modrinth nicht gefunden."))?;
                    let required_project = required.get("project_id").and_then(serde_json::Value::as_str)
                        .ok_or_else(|| format!("Modrinth-Abhängigkeit {required_version} enthält keine Projekt-ID."))?;
                    if !visited.contains(required_project) {
                        queue.push_back(required_project.to_string());
                    }
                }
            }
        }
    }

    Ok(files_by_project.into_values().collect())
}

async fn resolve_latest_release() -> Result<String, String> {
    let versions = super::get_minecraft_versions().await?;
    versions.into_iter()
        .find(|version| version.version_type == "release")
        .map(|version| version.id)
        .ok_or_else(|| "Aktuelle Minecraft-Release-Version konnte nicht ermittelt werden.".to_string())
}

#[tauri::command]
pub async fn convert_profile_mods(
    app: AppHandle,
    source_profile_id: String,
    target_profile_id: String,
) -> Result<ModConversionResult, String> {
    if source_profile_id == target_profile_id {
        return Err("Quell- und Zielprofil müssen unterschiedlich sein.".to_string());
    }

    let state = super::read_state(&app)?;
    let source = state.profiles.iter().find(|profile| profile.id == source_profile_id)
        .ok_or_else(|| "Quellprofil wurde nicht gefunden.".to_string())?;
    let target = state.profiles.iter().find(|profile| profile.id == target_profile_id)
        .ok_or_else(|| "Zielprofil wurde nicht gefunden.".to_string())?;
    let loader = modrinth_loader(&target.loader)?;
    let minecraft_version = if target.version == "latest-release" {
        resolve_latest_release().await?
    } else {
        target.version.clone()
    };

    let root = super::game_root(&app)?;
    let source_mods = root.join("instances").join(&source.id).join("mods");
    if !source_mods.is_dir() {
        return Err(format!("Im Quellprofil „{}“ wurde kein mods-Ordner gefunden.", source.name));
    }

    let mut source_jars = Vec::new();
    for entry in fs::read_dir(&source_mods).map_err(|error| format!("Quell-Mods konnten nicht gelesen werden: {error}"))? {
        let entry = entry.map_err(|error| error.to_string())?;
        if !entry.file_type().map_err(|error| error.to_string())?.is_file() {
            continue;
        }
        let path = entry.path();
        if path.extension().and_then(|value| value.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("jar")) {
            source_jars.push(path);
        }
    }
    source_jars.sort();
    if source_jars.is_empty() {
        return Err(format!("Im mods-Ordner von „{}“ wurden keine JAR-Mods gefunden.", source.name));
    }

    let client = super::http_client()?;
    let mut skipped = Vec::<SkippedMod>::new();
    let mut resolved = StdHashMap::<String, ModrinthFile>::new();

    for source_jar in &source_jars {
        let file_name = source_jar.file_name().and_then(|value| value.to_str()).unwrap_or("Unbekannte Mod").to_string();
        let bytes = fs::read(source_jar)
            .map_err(|error| format!("{file_name} konnte nicht gelesen werden: {error}"))?;
        let source_hash = super::sha1_hex(&bytes);
        let lookup_url = format!("https://api.modrinth.com/v2/version_file/{source_hash}?algorithm=sha1");
        let Some(source_version) = get_json_optional(&client, &lookup_url).await? else {
            skipped.push(SkippedMod {
                file_name,
                reason: "Nicht über den Modrinth-Datei-Hash erkannt. CurseForge- und manuell gebaute Mods benötigen eine separate Prüfung.".to_string(),
            });
            continue;
        };
        let Some(project_id) = source_version.get("project_id").and_then(serde_json::Value::as_str) else {
            skipped.push(SkippedMod { file_name, reason: "Modrinth hat keine Projekt-ID für diese Datei geliefert.".to_string() });
            continue;
        };

        match resolve_project_for_target(&client, project_id, &minecraft_version, loader).await {
            Ok(files) => {
                for file in files {
                    resolved.entry(file.project_id.clone()).or_insert(file);
                }
            }
            Err(reason) => skipped.push(SkippedMod { file_name, reason }),
        }
    }

    if resolved.is_empty() {
        return Ok(ModConversionResult {
            source_profile: source.name.clone(),
            target_profile: target.name.clone(),
            minecraft_version,
            loader: target.loader.clone(),
            converted: Vec::new(),
            skipped,
            backup_path: None,
        });
    }

    let target_game_dir = root.join("instances").join(&target.id);
    let shadxw_dir = target_game_dir.join(".shadxw");
    fs::create_dir_all(&shadxw_dir).map_err(|error| error.to_string())?;
    let staging = shadxw_dir.join(format!("mod-conversion-staging-{}", Uuid::new_v4()));
    fs::create_dir_all(&staging).map_err(|error| format!("Temporärer Mod-Ordner konnte nicht erstellt werden: {error}"))?;

    let mut converted = Vec::new();
    let mut used_names = HashSet::<String>::new();
    let mut project_files: Vec<ModrinthFile> = resolved.into_values().collect();
    project_files.sort_by(|a, b| a.project_id.cmp(&b.project_id));

    for file in project_files {
        let mut output_name = file.file_name.clone();
        if !used_names.insert(output_name.to_ascii_lowercase()) {
            output_name = format!("{}-{}", file.project_id, file.file_name);
            if !used_names.insert(output_name.to_ascii_lowercase()) {
                let _ = fs::remove_dir_all(&staging);
                return Err(format!("Dateinamenskollision beim Konvertieren von {}.", file.project_id));
            }
        }

        let bytes = match super::get_bytes(&client, &file.download_url).await {
            Ok(bytes) => bytes,
            Err(error) => {
                let _ = fs::remove_dir_all(&staging);
                return Err(format!("{} konnte nicht heruntergeladen werden: {error}", file.file_name));
            }
        };
        if let Err(error) = super::verify_sha1(&bytes, Some(&file.sha1), &file.file_name) {
            let _ = fs::remove_dir_all(&staging);
            return Err(error);
        }
        if let Some(size) = file.size {
            if bytes.len() as u64 != size {
                let _ = fs::remove_dir_all(&staging);
                return Err(format!("Dateigröße von {} stimmt nicht mit Modrinth überein.", file.file_name));
            }
        }

        let output_path = staging.join(&output_name);
        if let Err(error) = fs::write(&output_path, &bytes) {
            let _ = fs::remove_dir_all(&staging);
            return Err(format!("{} konnte nicht gespeichert werden: {error}", output_name));
        }
        converted.push(output_name);
    }

    let target_mods = target_game_dir.join("mods");
    let timestamp = format!("{}-{}", Utc::now().format("%Y%m%d-%H%M%S"), Uuid::new_v4().simple());
    let backup_dir = shadxw_dir.join("mod-backups").join(&timestamp);
    let mut had_backup = false;
    if target_mods.exists() {
        let backup_parent = backup_dir.parent().ok_or_else(|| "Backup-Pfad ist ungültig.".to_string())?;
        fs::create_dir_all(backup_parent).map_err(|error| {
            let _ = fs::remove_dir_all(&staging);
            format!("Backup-Ordner konnte nicht erstellt werden: {error}")
        })?;
        if let Err(error) = fs::rename(&target_mods, &backup_dir) {
            let _ = fs::remove_dir_all(&staging);
            return Err(format!("Vorhandene Ziel-Mods konnten nicht gesichert werden: {error}"));
        }
        had_backup = true;
    }

    if let Err(error) = fs::rename(&staging, &target_mods) {
        if had_backup {
            let _ = fs::rename(&backup_dir, &target_mods);
        }
        let _ = fs::remove_dir_all(&staging);
        return Err(format!("Konvertierte Mods konnten nicht aktiviert werden: {error}"));
    }

    Ok(ModConversionResult {
        source_profile: source.name.clone(),
        target_profile: target.name.clone(),
        minecraft_version,
        loader: target.loader.clone(),
        converted,
        skipped,
        backup_path: if had_backup { Some(backup_dir.to_string_lossy().to_string()) } else { None },
    })
}


#[cfg(test)]
mod tests {
    use super::{compatible_release, version_matches_target};

    #[test]
    fn resolves_only_exact_game_version_and_loader() {
        let versions = vec![
            serde_json::json!({
                "version_type": "release",
                "game_versions": ["1.8.9"],
                "loaders": ["forge"]
            }),
            serde_json::json!({
                "version_type": "release",
                "game_versions": ["1.21.11"],
                "loaders": ["neoforge"]
            }),
        ];

        assert!(version_matches_target(&versions[0], "1.8.9", "forge"));
        assert!(!version_matches_target(&versions[0], "1.8.9", "fabric"));
        assert_eq!(compatible_release(&versions, "1.21.11", "neoforge"), Some(&versions[1]));
        assert!(compatible_release(&versions, "1.21.11", "forge").is_none());
    }
}

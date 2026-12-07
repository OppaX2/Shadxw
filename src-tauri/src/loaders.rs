use super::*;
use std::process::Command as ProcessCommand;
use std::time::{SystemTime, UNIX_EPOCH};

async fn get_text(client: &Client, url: &str) -> Result<String, String> {
    if !url.starts_with("https://") {
        return Err("Unsichere Loader-Metadaten-URL abgelehnt.".to_string());
    }
    let response = client.get(url).send().await
        .map_err(|error| format!("Loader-Metadaten konnten nicht geladen werden: {error}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("Loader-Server antwortete mit HTTP {status} ({url})."));
    }
    response.text().await.map_err(|error| format!("Loader-Metadaten konnten nicht gelesen werden: {error}"))
}

fn neoforge_series(minecraft_version: &str) -> Result<String, String> {
    let normalized = minecraft_version.strip_prefix("1.").unwrap_or(minecraft_version);
    let parts: Vec<&str> = normalized.split('.').collect();
    if parts.is_empty() || parts.iter().any(|part| part.is_empty() || !part.chars().all(|c| c.is_ascii_digit())) {
        return Err(format!("Minecraft-Version {minecraft_version} hat kein unterstütztes NeoForge-Versionsformat."));
    }
    if parts.len() >= 2 {
        Ok(format!("{}.{}", parts[0], parts[1]))
    } else {
        Ok(format!("{}.0", parts[0]))
    }
}

async fn resolve_installer_version(
    client: &Client,
    loader: &str,
    minecraft_version: &str,
) -> Result<String, String> {
    match loader {
        "Forge" => {
            let url = "https://files.minecraftforge.net/net/minecraftforge/forge/promotions_slim.json";
            let bytes = super::get_bytes(client, url).await
                .map_err(|error| format!("Forge-Versionsliste konnte nicht geladen werden: {error}"))?;
            let document: serde_json::Value = serde_json::from_slice(&bytes)
                .map_err(|error| format!("Forge-Versionsliste ist ungültig: {error}"))?;
            let promos = document.get("promos").and_then(serde_json::Value::as_object)
                .ok_or_else(|| "Forge-Versionsliste enthält keine Promotions.".to_string())?;
            promos.get(&format!("{minecraft_version}-recommended"))
                .or_else(|| promos.get(&format!("{minecraft_version}-latest")))
                .and_then(serde_json::Value::as_str)
                .map(str::to_string)
                .ok_or_else(|| format!("Forge bietet für Minecraft {minecraft_version} keine Installer-Version an."))
        }
        "NeoForge" => {
            let series = neoforge_series(minecraft_version)?;
            let url = "https://maven.neoforged.net/releases/net/neoforged/neoforge/maven-metadata.xml";
            let xml = get_text(client, url).await
                .map_err(|error| format!("NeoForge-Versionsliste konnte nicht geladen werden: {error}"))?;
            let mut versions = Vec::new();
            let mut remaining = xml.as_str();
            while let Some((_, tail)) = remaining.split_once("<version>") {
                let Some((version, rest)) = tail.split_once("</version>") else { break; };
                if version.starts_with(&format!("{series}.")) && !version.contains("-beta") && !version.contains("-rc") {
                    versions.push(version.to_string());
                }
                remaining = rest;
            }
            versions.last().cloned()
                .ok_or_else(|| format!("NeoForge bietet für Minecraft {minecraft_version} keine stabile Version an (Versionsreihe {series}). Ältere Minecraft-Versionen können Forge statt NeoForge benötigen."))
        }
        _ => Err(format!("{loader} ist kein Installer-basierter Modloader.")),
    }
}

fn loader_version_json(root: &Path, minecraft_version: &str, loader: &str, loader_version: &str) -> Result<(String, serde_json::Value), String> {
    let versions_dir = root.join("versions");
    let entries = fs::read_dir(&versions_dir)
        .map_err(|error| format!("Minecraft-Versionsordner konnte nicht gelesen werden: {error}"))?;
    let loader_key = if loader == "Forge" { "forge" } else { "neoforge" };
    let mut candidates: Vec<(SystemTime, String, PathBuf)> = Vec::new();

    for entry in entries.flatten() {
        if !entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
            continue;
        }
        let id = entry.file_name().to_string_lossy().to_string();
        let lower = id.to_ascii_lowercase();
        if !id.starts_with(minecraft_version)
            || !lower.contains(loader_key)
            || (loader == "Forge" && lower.contains("neoforge"))
            || !id.contains(loader_version)
        {
            continue;
        }
        let json_path = entry.path().join(format!("{id}.json"));
        if !json_path.is_file() {
            continue;
        }
        let modified = fs::metadata(&json_path).and_then(|metadata| metadata.modified()).unwrap_or(UNIX_EPOCH);
        candidates.push((modified, id, json_path));
    }

    candidates.sort_by_key(|candidate| candidate.0);
    let (_, id, json_path) = candidates.pop().ok_or_else(|| {
        format!("{loader}-Installer meldete Erfolg, hat aber kein passendes Startprofil für Minecraft {minecraft_version} / {loader_version} erzeugt.")
    })?;
    let bytes = fs::read(&json_path).map_err(|error| format!("{} konnte nicht gelesen werden: {error}", json_path.display()))?;
    let metadata: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Das {loader}-Startprofil ist ungültiges JSON: {error}"))?;
    if metadata.get("mainClass").and_then(serde_json::Value::as_str).is_none() {
        return Err(format!("Das {loader}-Startprofil {id} enthält keine mainClass."));
    }
    if let Some(parent) = metadata.get("inheritsFrom").and_then(serde_json::Value::as_str) {
        if parent != minecraft_version {
            return Err(format!("Das {loader}-Profil gehört zu Minecraft {parent}, ausgewählt ist aber {minecraft_version}."));
        }
    }
    Ok((id, metadata))
}

fn console_java_path(java_path: &Path) -> PathBuf {
    let Some(parent) = java_path.parent() else { return java_path.to_path_buf(); };
    let console = parent.join("java.exe");
    if console.is_file() { console } else { java_path.to_path_buf() }
}

fn is_legacy_forge_version(minecraft_version: &str) -> bool {
    let mut parts = minecraft_version.split('.');
    let Some(major) = parts.next().and_then(|part| part.parse::<u32>().ok()) else { return false; };
    let Some(minor) = parts.next().and_then(|part| part.parse::<u32>().ok()) else { return false; };
    major == 1 && minor < 13
}

async fn prepare_legacy_forge_profile(
    app: &AppHandle,
    root: &Path,
    minecraft_version: &str,
    loader_version: &str,
    installer_bytes: &[u8],
    client: &Client,
    cached_profile: &Path,
) -> Result<serde_json::Value, String> {
    let cursor = Cursor::new(installer_bytes);
    let mut archive = ZipArchive::new(cursor)
        .map_err(|error| format!("Forge-Installer-Archiv ist beschädigt: {error}"))?;
    let profile_bytes = {
        let mut entry = archive.by_name("install_profile.json")
            .map_err(|error| format!("Dieser ältere Forge-Installer enthält kein install_profile.json: {error}"))?;
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes)
            .map_err(|error| format!("Forge-install_profile.json konnte nicht gelesen werden: {error}"))?;
        bytes
    };
    let install_profile: serde_json::Value = serde_json::from_slice(&profile_bytes)
        .map_err(|error| format!("Forge-install_profile.json ist ungültig: {error}"))?;
    let mut loader_metadata = install_profile.get("versionInfo")
        .or_else(|| install_profile.pointer("/install_profile/versionInfo"))
        .or_else(|| install_profile.get("version_info"))
        .cloned()
        .ok_or_else(|| format!("Forge {loader_version} enthält kein Legacy-versionInfo-Profil. Der alte Installer benötigt einen anderen Installationsweg."))?;

    if let Some(parent) = loader_metadata.get("inheritsFrom").and_then(serde_json::Value::as_str) {
        if parent != minecraft_version {
            return Err(format!("Das Legacy-Forge-Profil gehört zu Minecraft {parent}, ausgewählt ist aber {minecraft_version}."));
        }
    }
    if loader_metadata.get("mainClass").and_then(serde_json::Value::as_str).is_none() {
        return Err("Das Legacy-Forge-Profil enthält keine mainClass.".to_string());
    }
    if loader_metadata.get("minecraftArguments").and_then(serde_json::Value::as_str).is_none()
        && loader_metadata.pointer("/arguments/game").is_none()
    {
        return Err("Das Legacy-Forge-Profil enthält weder minecraftArguments noch game-Argumente.".to_string());
    }

    let libraries = loader_metadata.get("libraries").and_then(serde_json::Value::as_array)
        .ok_or_else(|| "Das Legacy-Forge-Profil enthält keine Bibliotheksliste.".to_string())?;
    let mut jobs: HashMap<PathBuf, DownloadJob> = HashMap::new();
    add_library_jobs(libraries, root, &mut jobs)?;
    let all_jobs: Vec<DownloadJob> = jobs.into_values().collect();
    let pending_jobs: Vec<DownloadJob> = all_jobs.into_iter().filter(|job| !path_is_cached(job)).collect();
    let total_files = pending_jobs.len() as u64;
    let total_bytes = pending_jobs.iter().fold(0u64, |total, job| total.saturating_add(job.size.unwrap_or(0)));

    emit_progress(app, InstallProgress {
        version_id: minecraft_version.to_string(),
        stage: "modloader".to_string(),
        message: format!("Bereite Legacy-Forge {loader_version} vor …"),
        current_file: String::new(),
        completed_files: 0,
        total_files,
        bytes_downloaded: 0,
        total_bytes,
        percent: if total_files == 0 { 100 } else { 0 },
    });

    let download_stream = stream::iter(pending_jobs.into_iter().map(|job| {
        let client = client.clone();
        async move {
            let name = job.target.file_name().and_then(|value| value.to_str()).unwrap_or("Bibliothek").to_string();
            let bytes = download_job(&client, &job).await?;
            Ok::<(String, u64), String>((name, bytes))
        }
    })).buffer_unordered(DOWNLOAD_CONCURRENCY);
    futures_util::pin_mut!(download_stream);
    let mut completed = 0u64;
    let mut bytes_downloaded = 0u64;
    while let Some(result) = download_stream.next().await {
        let (current_file, bytes) = result?;
        completed += 1;
        bytes_downloaded = bytes_downloaded.saturating_add(bytes);
        let percent = if total_files == 0 { 100 } else { ((completed * 100) / total_files).min(100) as u8 };
        emit_progress(app, InstallProgress {
            version_id: minecraft_version.to_string(),
            stage: "modloader".to_string(),
            message: format!("Legacy-Forge: {completed} von {total_files} Bibliotheken geladen"),
            current_file,
            completed_files: completed,
            total_files,
            bytes_downloaded,
            total_bytes,
            percent,
        });
    }

    if let Some(object) = loader_metadata.as_object_mut() {
        object.insert("shadxwLoader".to_string(), serde_json::Value::String("Forge".to_string()));
        object.insert("shadxwLoaderVersion".to_string(), serde_json::Value::String(loader_version.to_string()));
    }
    let bytes = serde_json::to_vec_pretty(&loader_metadata).map_err(|error| error.to_string())?;
    let temporary = cached_profile.with_extension("json.tmp");
    fs::write(&temporary, bytes).map_err(|error| error.to_string())?;
    if cached_profile.exists() {
        fs::remove_file(cached_profile).map_err(|error| error.to_string())?;
    }
    fs::rename(&temporary, cached_profile).map_err(|error| error.to_string())?;

    emit_progress(app, InstallProgress {
        version_id: minecraft_version.to_string(),
        stage: "modloader-complete".to_string(),
        message: format!("Legacy-Forge {loader_version} ist für Minecraft {minecraft_version} bereit."),
        current_file: String::new(),
        completed_files: total_files,
        total_files,
        bytes_downloaded,
        total_bytes,
        percent: 100,
    });
    Ok(loader_metadata)
}

pub async fn prepare_installer_profile(
    app: &AppHandle,
    root: &Path,
    profile_id: &str,
    loader: &str,
    minecraft_version: &str,
) -> Result<serde_json::Value, String> {
    if !matches!(loader, "Forge" | "NeoForge") {
        return Err(format!("{loader} benötigt keinen Forge-/NeoForge-Installer."));
    }

    let client = super::http_client()?;
    let loader_version = resolve_installer_version(&client, loader, minecraft_version).await?;
    let safe_loader = loader.to_ascii_lowercase();
    let profile_dir = root.join("instances").join(profile_id).join(".shadxw").join("loaders");
    fs::create_dir_all(&profile_dir)
        .map_err(|error| format!("{loader}-Profilordner konnte nicht erstellt werden: {error}"))?;
    let cached_profile = profile_dir.join(format!("{safe_loader}-{minecraft_version}-{loader_version}.json"));

    if cached_profile.is_file() {
        let bytes = fs::read(&cached_profile).map_err(|error| error.to_string())?;
        let cached: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|error| format!("Gespeichertes {loader}-Profil ist ungültig: {error}"))?;
        if cached.get("mainClass").and_then(serde_json::Value::as_str).is_some() {
            return Ok(cached);
        }
    }

    let vanilla_json = root.join("versions").join(minecraft_version).join(format!("{minecraft_version}.json"));
    let vanilla_bytes = fs::read(&vanilla_json)
        .map_err(|error| format!("Minecraft {minecraft_version} ist nicht vollständig installiert: {error}"))?;
    let vanilla_metadata: serde_json::Value = serde_json::from_slice(&vanilla_bytes)
        .map_err(|error| format!("Vanilla-Metadaten für {minecraft_version} sind ungültig: {error}"))?;
    let java_major = vanilla_metadata.pointer("/javaVersion/majorVersion")
        .and_then(serde_json::Value::as_u64).unwrap_or(8);
    let java_path = super::ensure_java_runtime(app, root, java_major, minecraft_version).await?;
    let java_path = console_java_path(&java_path);

    let (installer_url, installer_name) = match loader {
        "Forge" => (
            format!("https://maven.minecraftforge.net/net/minecraftforge/forge/{minecraft_version}-{loader_version}/forge-{minecraft_version}-{loader_version}-installer.jar"),
            format!("forge-{minecraft_version}-{loader_version}-installer.jar"),
        ),
        "NeoForge" => (
            format!("https://maven.neoforged.net/releases/net/neoforged/neoforge/{loader_version}/neoforge-{loader_version}-installer.jar"),
            format!("neoforge-{loader_version}-installer.jar"),
        ),
        _ => unreachable!(),
    };

    let installer_dir = root.join("downloads").join("shadxw-loaders");
    fs::create_dir_all(&installer_dir).map_err(|error| error.to_string())?;
    let installer_path = installer_dir.join(&installer_name);

    let mut installer_bytes = if installer_path.is_file() {
        fs::read(&installer_path).unwrap_or_default()
    } else {
        Vec::new()
    };
    if installer_bytes.is_empty() {
        super::emit_progress(app, super::InstallProgress {
            version_id: minecraft_version.to_string(),
            stage: "modloader".to_string(),
            message: format!("Lade offiziellen {loader}-Installer {loader_version} …"),
            current_file: installer_name.clone(),
            completed_files: 0,
            total_files: 1,
            bytes_downloaded: 0,
            total_bytes: 0,
            percent: 5,
        });
        installer_bytes = super::get_bytes(&client, &installer_url).await
            .map_err(|error| format!("{loader}-Installer konnte nicht geladen werden: {error}"))?;
        let checksum_text = get_text(&client, &format!("{installer_url}.sha1")).await
            .map_err(|error| format!("{loader}-Installer-Prüfsumme konnte nicht geladen werden: {error}"))?;
        let expected = checksum_text.split_whitespace().next()
            .ok_or_else(|| format!("{loader}-Installer hat eine leere SHA-1-Prüfsumme geliefert."))?;
        super::verify_sha1(&installer_bytes, Some(expected), &installer_name)?;
        let temporary = installer_path.with_extension("jar.tmp");
        fs::write(&temporary, &installer_bytes).map_err(|error| error.to_string())?;
        if installer_path.exists() {
            fs::remove_file(&installer_path).map_err(|error| error.to_string())?;
        }
        fs::rename(&temporary, &installer_path).map_err(|error| error.to_string())?;
    } else {
        let checksum_text = get_text(&client, &format!("{installer_url}.sha1")).await
            .map_err(|error| format!("{loader}-Installer-Prüfsumme konnte nicht geladen werden: {error}"))?;
        let expected = checksum_text.split_whitespace().next()
            .ok_or_else(|| format!("{loader}-Installer hat eine leere SHA-1-Prüfsumme geliefert."))?;
        super::verify_sha1(&installer_bytes, Some(expected), &installer_name)?;
    }

    if loader == "Forge" && is_legacy_forge_version(minecraft_version) {
        return prepare_legacy_forge_profile(
            app, root, minecraft_version, &loader_version, &installer_bytes, &client, &cached_profile
        ).await;
    }

    let install_started = SystemTime::now();
    super::emit_progress(app, super::InstallProgress {
        version_id: minecraft_version.to_string(),
        stage: "modloader".to_string(),
        message: format!("Installiere {loader} {loader_version} …"),
        current_file: installer_name.clone(),
        completed_files: 0,
        total_files: 1,
        bytes_downloaded: 0,
        total_bytes: installer_bytes.len() as u64,
        percent: 15,
    });

    let output = ProcessCommand::new(&java_path)
        .arg("-Djava.awt.headless=true")
        .arg("-jar")
        .arg(&installer_path)
        .arg("--installClient")
        .arg(root)
        .output()
        .map_err(|error| format!("{loader}-Installer konnte nicht gestartet werden: {error}"))?;

    if !output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let details = format!("{stdout}\n{stderr}");
        let tail = details.lines().rev().take(18).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
        return Err(format!("{loader} {loader_version} konnte Minecraft {minecraft_version} nicht installieren (Exit-Code {:?}).\n{tail}", output.status.code()));
    }

    let (installed_id, mut loader_metadata) = loader_version_json(root, minecraft_version, loader, &loader_version)
        .map_err(|error| {
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            format!("{error}\nInstaller-Ausgabe:\n{}\n{}", stdout.lines().rev().take(8).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n"), stderr.lines().rev().take(8).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n"))
        })?;

    if let Some(object) = loader_metadata.as_object_mut() {
        object.insert("shadxwLoader".to_string(), serde_json::Value::String(loader.to_string()));
        object.insert("shadxwLoaderVersion".to_string(), serde_json::Value::String(loader_version.clone()));
        object.insert("shadxwInstallId".to_string(), serde_json::Value::String(installed_id));
    }

    let bytes = serde_json::to_vec_pretty(&loader_metadata).map_err(|error| error.to_string())?;
    let temporary = cached_profile.with_extension("json.tmp");
    fs::write(&temporary, bytes).map_err(|error| error.to_string())?;
    if cached_profile.exists() {
        fs::remove_file(&cached_profile).map_err(|error| error.to_string())?;
    }
    fs::rename(&temporary, &cached_profile).map_err(|error| error.to_string())?;

    super::emit_progress(app, super::InstallProgress {
        version_id: minecraft_version.to_string(),
        stage: "modloader-complete".to_string(),
        message: format!("{loader} {loader_version} ist für Minecraft {minecraft_version} bereit."),
        current_file: String::new(),
        completed_files: 1,
        total_files: 1,
        bytes_downloaded: installer_bytes.len() as u64,
        total_bytes: installer_bytes.len() as u64,
        percent: 100,
    });

    let _ = install_started; // reserved for installer diagnostics and cache validation
    Ok(loader_metadata)
}


#[cfg(test)]
mod tests {
    use super::{is_legacy_forge_version, neoforge_series};

    #[test]
    fn maps_minecraft_versions_to_neoforge_series() {
        assert_eq!(neoforge_series("1.21.11").as_deref(), Ok("21.11"));
        assert_eq!(neoforge_series("1.21").as_deref(), Ok("21.0"));
        assert_eq!(neoforge_series("1.20.4").as_deref(), Ok("20.4"));
        assert_eq!(neoforge_series("26.1").as_deref(), Ok("26.1"));
    }

    #[test]
    fn chooses_legacy_forge_profile_for_pre_113_versions() {
        assert!(is_legacy_forge_version("1.8.9"));
        assert!(is_legacy_forge_version("1.12.2"));
        assert!(!is_legacy_forge_version("1.13.2"));
        assert!(!is_legacy_forge_version("1.21.11"));
    }
}

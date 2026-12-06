# Shadxw 0.7 Preview

Shadxw is an independent Minecraft Java launcher for Windows 11 x64. The desktop app uses Tauri 2, Vite and Rust. It installs Minecraft into an app-managed game directory and launches Java directly; it does not open the official Minecraft Launcher.

This branch is a preview and is not merged into `main`.

## Included

- Dark launcher UI and per-profile instances.
- Profile editor: Minecraft version, loader, RAM allocation, resolution and fullscreen.
- Vanilla launch plus Fabric and Quilt profile preparation.
- Forge (Minecraft 1.13+) and NeoForge client setup through their official headless installers. Installer JARs are SHA-1 checked before execution.
- Minecraft version, libraries, assets and Java runtime installation with integrity checks.
- Modrinth search and JAR installation, including required project/version dependencies. Dependency traversal is bounded to 32 projects and stages files before placing them in the profile.
- CurseForge single-mod search and JAR installation. An API key is required and is stored in the Windows Credential Manager, not in `state.json`.
- Discord Rich Presence while a Minecraft process is running. Shadxw connects to the local Discord Desktop IPC and clears the activity when Minecraft exits.
- Spotify current-track display through OAuth Authorization Code with PKCE. Refresh tokens are stored in the Windows Credential Manager.
- Profile-specific logs, process exit reporting and log rotation.

## Required account configuration

### Microsoft / Minecraft

A Minecraft Java Edition entitlement and a Microsoft account are required for online play. Shadxw uses a public-client Device Code Flow and requires your own Microsoft Entra application ID. Minecraft Services may separately reject an application that has not been approved for third-party launcher access. Shadxw does not embed someone else's client ID, bypass authentication, or bypass account/family restrictions.

### CurseForge

Create and provide your own CurseForge API key in **Settings → Integrations**. The key is stored using Windows Credential Manager. This preview installs individual JAR mods only; CurseForge modpack import/export is not included.

### Spotify

Create your own Spotify Developer application and enter its Client ID in **Settings → Integrations**. Do not enter a client secret. Register this redirect URI in the Spotify dashboard:

```
http://127.0.0.1/callback
```

Shadxw requests a free loopback port and adds it to the authorization request. Spotify's current Development Mode eligibility, user limits and endpoint rules apply. This integration reads the currently playing track; it does not control Spotify playback.

### Discord Rich Presence

Create a Discord application and enter its Application ID in **Settings → Integrations**. Discord Desktop must be running for local IPC presence to appear. The activity contains the Minecraft version and selected profile name.

## Modloader and mod limitations

- Vanilla, Fabric and Quilt use Shadxw's existing launch-profile handling.
- Forge is handled through the official installer command line for Minecraft 1.13 and newer. Older Forge installer workflows are not supported by this preview.
- NeoForge is handled through its official installer. Availability depends on a published installer version for the selected Minecraft version.
- Modrinth required dependencies are installed automatically when Modrinth provides the required project or version identifiers. The resolver is limited to 32 projects and fails rather than silently ignoring an incompatible pinned dependency.
- Modrinth and CurseForge install JARs into the selected profile's isolated `mods` directory. Modpacks, pack overrides and automatic configuration import are not included yet.

## Not included in this launcher repository

**Motion Blur:** the launcher stores the existing Motion Blur preferences, but this repository does not contain the in-game Fabric client renderer. The actual rendering implementation and its FPS/compatibility tests must be completed in the separate Shadxw in-game client project. The launcher settings do not activate an in-game effect.

## Build and validation

Requirements:

- Windows 11 x64
- Node.js 22
- Rust stable with `x86_64-pc-windows-msvc`
- Visual Studio C++ Build Tools
- WebView2 Runtime

From the repository root:

```powershell
npm ci
npm run build
cargo test --manifest-path src-tauri/Cargo.toml
npm run tauri build
```

The GitHub Actions validation workflow builds the frontend and runs Rust tests on Windows. The installer workflow builds an NSIS `.exe` preview artifact. A passing build is not the same as a complete Minecraft end-to-end test: login, first-time installation, each modloader installer, game launch, mod dependency combinations, Discord, Spotify and clean uninstall still need testing on a real Windows machine.

## Data locations

- Launcher state: Tauri app config directory, `state.json`.
- Minecraft versions, libraries, assets, Java and installer files: Tauri app data directory under `game/`.
- Isolated profile game directory: `game/instances/<profile-id>/`.
- Profile logs: `game/instances/<profile-id>/logs/shadxw-launch.log`.
- Microsoft and Spotify refresh credentials, plus the CurseForge API key: Windows Credential Manager.
- Discord presence: local Discord Desktop IPC; no Discord access token is stored by Shadxw.

## Security notes

- No Microsoft, Spotify or CurseForge secrets are embedded in the repository.
- Spotify and CurseForge credentials are stored in Windows Credential Manager.
- Mod downloads are restricted to the expected HTTPS CDN hosts and checked against provider-provided hashes and file sizes.
- Minecraft tokens are not written to launcher log files. Minecraft's normal Java process arguments still contain the access token required by the game protocol, so only run trusted software under the same Windows account.
- Shadxw does not provide offline-authentication or account-entitlement bypasses.

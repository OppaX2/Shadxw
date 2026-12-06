# Shadxw Native Launcher (0.8.0 preview)

This is the separate native Windows UI track for Shadxw. Its source of truth is this GitHub branch; generated build artifacts are secondary and expire.

## Goal

Replace the current Tauri + Wry + WebView2 window with a native Rust desktop UI.

The native preview uses Slint 1.19.1, Winit, Slint's software renderer, and Rust. This crate does not depend on Tauri, Wry, WebView2, HTML, CSS, JavaScript, Node.js, or Vite.

## Design reference

The native Slint UI is being ported against the actual Shadxw 0.7 interface in `feature/launcher-0.7-integrations`:

- monochrome black / grey visual system from `src/blackout.css`
- original 218 px sidebar and compact 61 px top bar
- original Play launch-console hierarchy, account row, portal panel, instance strip, and installed-version list
- matching Profile, Versions, Mods, and Settings page hierarchy

The native implementation is a visual port, not a WebView screenshot or a second HTML renderer. Changes to the reference UI should be deliberately mirrored into `ui/main.slint`.

## Build on Windows

Install the stable Rust toolchain and the MSVC C++ build tools, then run:

    cd native-launcher
    cargo build --release

The executable is:

    native-launcher\target\release\shadxw-native.exe

## Current scope and known limitations

The native app has a real native window, navigation, and the 0.7-inspired visual structure. Page actions currently report that the native backend port is pending. The UI is not yet a feature-complete launcher.

Not ported yet:

- profile persistence and profile editor actions
- Mojang version manifest, downloads, installation and loader setup
- Microsoft device-code login and secure token storage
- Minecraft process launch, logs and crash diagnostics
- Modrinth / CurseForge search and installation
- Discord Rich Presence and Spotify integration
- settings persistence and native installer

The existing 0.7 Tauri launcher remains untouched on its own branch while the backend is extracted into a UI-independent Rust core.

## Migration order

1. Extract portable configuration, filesystem paths, profile data, and Minecraft metadata into a launcher-core crate.
2. Port installation, Java discovery, Minecraft launch, and process/log monitoring.
3. Port Microsoft device-code authentication and retain tokens in Windows Credential Manager.
4. Port Modrinth, CurseForge, Forge, NeoForge, Discord Rich Presence, and other supported integrations.
5. Connect every native UI action to the core and add end-to-end Windows tests.
6. Build and test a standalone NSIS installer for the native executable.

Do not distribute this preview as a feature-complete replacement for Shadxw 0.7.


The native Slint view uses the monochrome 0.7 visual hierarchy. The current native build is a UI preview only; backend functionality is tracked separately.

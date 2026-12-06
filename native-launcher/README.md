# Shadxw Native Launcher (0.8.0 preview)

This is the separate native Windows UI track for Shadxw.

## Goal

Replace the current Tauri + Wry + WebView2 window with a native Rust desktop UI.

The native preview uses Slint 1.19.1, Winit, Slint's software renderer, and Rust. This crate does not depend on Tauri, Wry, WebView2, HTML, CSS, JavaScript, Node.js, or Vite.

## Build on Windows

Install the stable Rust toolchain and the MSVC C++ build tools, then run:

    cd native-launcher
    cargo build --release

The executable is:

    native-launcher\target\release\shadxw-native.exe

## Current scope

This first native milestone is a working UI shell with navigation and a dark Shadxw layout. It deliberately does not pretend the old backend has already been ported: the Play, Profile, Version, Mod, and Settings panels show the integration points that still need to be connected.

The existing 0.7 Tauri launcher remains untouched on its own branch while the backend is extracted into a UI-independent Rust core.

## Migration order

1. Extract portable configuration, filesystem paths, profile data, and Minecraft metadata into a launcher-core crate.
2. Port installation, Java discovery, Minecraft launch, and process/log monitoring.
3. Port Microsoft device-code authentication and retain tokens in Windows Credential Manager.
4. Port Modrinth, CurseForge, Forge, NeoForge, Discord Rich Presence, and Spotify.
5. Connect every native UI action to the core and add end-to-end Windows tests.
6. Build and test a standalone NSIS installer for the native executable.

Do not distribute this preview as a feature-complete replacement for Shadxw 0.7.

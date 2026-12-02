# Shadxw

**An independent Windows desktop launcher for Minecraft: Java Edition.**

Shadxw is an early-stage desktop launcher project focused on a minimal, monochrome interface, separate game profiles, Minecraft version management, and direct Java-based game launching.

> **Development status: pre-release / active development.** The source code is currently maintained locally and has not yet been published to this repository. A safe publishing helper is included: [Publish-Shadxw-ToGitHub.ps1](./Publish-Shadxw-ToGitHub.ps1). The local authentication implementation has successfully obtained a Microsoft OAuth token, but Minecraft Services currently rejects the app registration with `403 Invalid app registration`. Authenticated direct launch is therefore not yet confirmed.

## Project goals

- A self-contained Windows launcher with a clean, dark interface.
- Separate game profiles with individual Minecraft version and modloader settings.
- Official Minecraft Java version metadata and game-file downloads.
- Direct Java process launch from Shadxw after valid authentication is available.
- Performance-conscious UI and optional visual effects.
- Mod and client integrations added incrementally with clear compatibility status.

## Current development status

The following reflects local development notes and test results. It is not a claim that the code has already been published in this repository.

| Area | Status |
|---|---|
| Tauri 2 + Rust desktop application | Local Windows build succeeded in development testing |
| Minecraft Java version manifest | Implemented locally |
| Vanilla version installation | Implemented locally; broader version testing remains |
| Download caching and SHA-1 verification | Implemented locally |
| Separate local profiles and settings | Implemented locally |
| Java runtime download and extraction | Implemented in the launch path; end-to-end testing remains |
| Native library extraction and JVM process construction | Implemented in the launch path; end-to-end testing remains |
| Microsoft Device Code OAuth | Local test obtained a Microsoft OAuth token |
| Xbox Live / XSTS / Minecraft Services | Minecraft Services currently returns `403 Invalid app registration` |
| Windows Credential Manager token storage | Implemented in local source; security review/testing remains |
| Fabric and Quilt metadata integration | Implemented locally; compatibility testing remains |
| Forge and NeoForge | Not implemented yet |
| Modrinth and CurseForge | Planned |
| Modpack import/export and dependency resolution | Planned |
| Shader and resource-pack management | Planned |
| In-game HUD / ClickGUI | Planned |
| Discord Rich Presence | Planned |
| Spotify integration | Planned |
| In-game motion blur | Planned; do not assume the setting is a working in-game effect yet |
| External UI plugin system | Planned |

## Technology

- Tauri 2
- Rust
- Vite
- JavaScript, HTML and CSS
- Reqwest and Serde
- Windows Credential Manager
- Mojang version metadata
- Eclipse Adoptium Temurin JRE
- Fabric Meta and Quilt Meta APIs

## Development environment

The project targets Windows 11 x64.

Expected development prerequisites:

1. Node.js and npm.
2. Rust via rustup, including the MSVC Windows target/toolchain.
3. Visual Studio C++ Build Tools with **Desktop development with C++** and a Windows SDK.
4. Microsoft Edge WebView2 Runtime.
5. Git.

See the [official Tauri v2 Windows prerequisites](https://v2.tauri.app/start/prerequisites/).

## Run locally

Once the source code is published, clone the repository:

```powershell
git clone https://github.com/OppaX2/Shadxw.git
cd Shadxw
npm install
```

Start the development launcher when the project scripts are present:

```powershell
Set-ExecutionPolicy -Scope Process Bypass
.\\Start-Shadxw.ps1
```

For startup diagnostics, use `Start-Shadxw-Debug.cmd` if included in the published source.

> Keep `package-lock.json` and `src-tauri/Cargo.lock` in version control. Do not remove `node_modules` or `src-tauri/target` during ordinary source updates unless you intentionally want to rebuild dependency caches.

## Publish the local source to this repository

The repository includes [Publish-Shadxw-ToGitHub.ps1](./Publish-Shadxw-ToGitHub.ps1) for the project owner. Place that script in the root of the local Shadxw project folder and run:

```powershell
Set-ExecutionPolicy -Scope Process Bypass
.\\Publish-Shadxw-ToGitHub.ps1
```

The script creates a separate clone under `Downloads\\Shadxw-GitHub-Publish`, copies source/configuration files, excludes dependency caches, generated build output, local Minecraft data, logs and common credential files, then commits and pushes to `main`. It does not run `npm install` or rebuild the project. Git for Windows and a working GitHub sign-in/credential helper are required. The original project folder and its `node_modules` / Cargo build cache are left untouched.

## Authentication status

Shadxw's intended account flow uses Microsoft's OAuth 2.0 Device Code flow, followed by Xbox Live, XSTS, and Minecraft Services authentication.

The local diagnostic log recorded:
- Microsoft device code successfully issued.
- Microsoft OAuth token successfully received.
- Minecraft Services rejected the app registration.

The current observed blocker is **Minecraft Services: HTTP 403, `Invalid app registration`**. A Microsoft Entra app registration alone does not guarantee that Minecraft Services will accept a third-party launcher application. An app-ID review/approval has been initiated; approval is not guaranteed.

Shadxw does not collect Microsoft passwords and must not use another launcher's client ID, tokens, or credentials. Authentication tokens are intended to be stored locally using Windows Credential Manager.

Until Minecraft Services accepts the app registration and the complete flow is tested, authenticated direct launch must be considered **not working / not yet verified**.

## Security and repository hygiene

Never commit:
- Microsoft access tokens, refresh tokens, device codes, passwords, or client secrets.
- `.env` files or local configuration containing credentials.
- Authentication logs, crash dumps, or personal diagnostic logs.
- `node_modules/`, `src-tauri/target/`, generated `dist/` output.
- Downloaded Minecraft versions, assets, libraries, or Java runtimes.

The Microsoft Application (Client) ID is a public identifier, but do not publish secrets or user-specific tokens with it.

## Roadmap

- [ ] Publish the current local source tree to this repository.
- [ ] Resolve Minecraft Services app-ID review and verify the full authentication flow.
- [ ] Complete end-to-end authenticated Vanilla launch tests.
- [ ] Complete Fabric and Quilt launch compatibility tests.
- [ ] Add Forge and NeoForge installer/processor support.
- [ ] Add Modrinth and CurseForge integration.
- [ ] Add mod dependency resolution, updates, and per-profile enable/disable.
- [ ] Add modpack import/export.
- [ ] Add shader and resource-pack management.
- [ ] Build the in-game HUD, ClickGUI, and configurable modules.
- [ ] Add Discord Rich Presence.
- [ ] Investigate a compliant Spotify integration.
- [ ] Implement and benchmark optional in-game motion blur for low-end systems.
- [ ] Add an external UI extension system.
- [ ] Package and test a stable Windows installer.

## Contributing

Shadxw is in an early development stage. Please open an issue before proposing large changes. Keep pull requests focused and do not include generated build folders, downloaded Minecraft files, local credentials, or personal logs.

## License

No open-source license has been selected yet. Until a license is added, all rights remain with the copyright holder. Public repository visibility does not grant permission to reuse, modify, or redistribute the code.

## Disclaimer

Shadxw is an independent community project and is not affiliated with, endorsed by, or sponsored by Microsoft, Mojang Studios, Minecraft, Fabric, Quilt, CurseForge, or Modrinth. Minecraft is a trademark of Mojang Synergies AB.

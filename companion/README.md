# Shadxw Companion

Client-side Fabric mod for Shadxw. This project is separate from the desktop launcher and does not use a browser or WebView inside Minecraft.

## Development target

- Minecraft Java Edition 1.21.11
- Minecraft runtime: Java 21
- Build toolchain: Java 25 (required by the current Fabric Loom plugin)
- Fabric Loader 0.20.1
- Fabric API 0.141.6+1.21.11
- Fabric Loom 1.19-SNAPSHOT
- Gradle 9.8.2

These versions follow the official Fabric example project for Minecraft 1.21.11.

## Current prototype

- Press **Right Shift** to open the MCTiers screen.
- **Overall Top 100** loads the public overall leaderboard in two API pages of 50 entries.
- **My Stats** resolves the local Minecraft username through the public MCTiers profile endpoint and then requests its ranking data.
- **Save Position** stores a local board profile for the current server (or singleplayer) and dimension, including player coordinates and facing direction.
- The local configuration is stored at `config/shadxw-companion.json`.

## Important boundaries

- The mod is client-only. It does not need a server plugin.
- A saved world-board profile is configuration only at this stage. The actual 3D world renderer is not implemented yet.
- The first configurable HUD renderer is implemented for saved server/dimension profiles. The profile button currently activates an overall leaderboard panel.
- The world-board profile model and in-game coordinate saving are implemented; the 3D billboard renderer and editor are not implemented yet.
- Gamemode UI selection and detailed tier rendering remain future work.
- MCTiers requests use public API v2 endpoints over HTTPS.
- No Microsoft, Xbox, or Minecraft access token is sent to MCTiers.
- Network work runs asynchronously and does not block the render/tick thread.
- API errors and HTTP 429 responses are surfaced in the screen; the mod does not run an automatic retry loop.

## Build on Windows

Install JDK 25 for building (the mod itself targets Java 21), then open PowerShell in this directory:

```powershell
java -version
.\gradlew.bat build
```

The remapped release JAR will be in:

```
build\libs\shadxw-companion-0.1.0.jar
```

Copy it into the `mods` folder of a Fabric instance that uses Minecraft 1.21.11 and Fabric API.

## Next steps

1. Confirm a successful Windows build.
2. Verify live MCTiers response handling on an actual account.
3. Add a profile editor for per-server and per-world settings.
4. Implement the ESC menu tabs and player-stat details.
5. Add the client-side HUD.
6. Implement the 3D board renderer, filtering it by server address and dimension.
7. Add Quilt compatibility testing.

This is an early development prototype, not a finished release.

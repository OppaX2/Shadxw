# MCTiers integration plan

Status: API client foundation and early Fabric companion prototype added. The world-board renderer remains unfinished.

## Goals

Shadxw will provide three optional ways to view public MCTiers data:

1. ESC menu: an entry in the Minecraft pause screen opens the MCTiers panel.
2. HUD: a compact, movable overlay while playing.
3. World board: a client-rendered leaderboard placed at custom coordinates.

The world board is rendered only by the local client. It is not automatically visible to other players and does not require a server plugin. It must not send commands, packets, or world modifications to make the board appear to the server.

## Data views

- Overall Top 100: use `GET /mode/overall?count=50&from=0` and `GET /mode/overall?count=50&from=50`; concatenate the two pages in API order.
- Gamemode rankings: use `GET /mode/{gamemode}?count=20&from=0` for up to 100 entries across five tier buckets. Preserve the tier buckets and each entry's `pos`; do not flatten away tier context.
- Personal rankings: resolve the local player's Minecraft UUID after a valid game session, then call `GET /profile/{uuid}/rankings`.
- Profile lookup: `GET /profile/by-name/{name}` for a manual username search, or `GET /profile/{uuid}` when the UUID is known.
- Gamemode discovery: `GET /mode/list`; use the returned keys as API slugs rather than maintaining a hard-coded list.

The API's per-request `count` is limited to 50. For gamemode rankings, the API returns up to `count` players per tier bucket, with up to five buckets. The API server is `https://mctiers.net/api/v2`.

## Display configuration model

Each saved display profile should contain:

- display type: `pause_menu`, `hud`, or `world_board`
- data view: `overall_top`, `gamemode`, `personal`, or `combined`
- gamemode slug when data view is `gamemode`
- server matcher: normalized server address and port, or a stable singleplayer-world identifier
- dimension filter: overworld, nether, end, or any
- world-board position: X, Y, Z and rotation
- UI position, scale, opacity, row count and refresh preference
- enabled/disabled state

Server profiles must match by normalized address and port, not by the label the player gives the server. Singleplayer profiles should use a stable identifier for the local world rather than only its display name. Coordinates and server addresses stay in local configuration and are never sent to MCTiers.

## Runtime and privacy requirements

- All network requests run off the Minecraft render and tick threads.
- Cache public leaderboard/profile responses locally and avoid repeated requests while a panel is merely being rendered.
- Handle HTTP 429 and server errors with a visible stale-data state; do not spin retry loops.
- Never send Microsoft OAuth tokens, Xbox tokens, Minecraft access tokens, or refresh tokens to MCTiers.
- No MCTiers API key is embedded or requested by the current public v2 endpoints.
- The world board is local-only rendering; no server-side entities or commands are created.
- Do not display a user's personal rankings until the player profile has been resolved. Manual name lookup remains optional.
- The companion mod should not require the desktop application to remain open while Minecraft is running.

## Current companion implementation

The current Fabric prototype includes:

- Right Shift opens the MCTiers screen.
- Overall Top 100 is loaded from two 50-entry API pages.
- A personal-stats view resolves the local Minecraft name to a public profile and then requests rankings.
- A local HUD profile can be saved for the exact current server and dimension. A HUD renderer displays cached overall rankings only when that profile matches.
- A world-board profile can be saved at the player's current coordinates, but no 3D world-board renderer exists yet.
- Overall leaderboard responses are cached for two minutes and concurrent refreshes are deduplicated.

The live Fabric build and Rust test workflows are still required before treating this prototype as build-verified.

## Current Rust API commands

The launcher branch exposes these Tauri commands:

- `mctiers::get_gamemodes`
- `mctiers::get_overall`
- `mctiers::get_gamemode`
- `mctiers::get_profile`
- `mctiers::get_profile_by_name`
- `mctiers::get_profile_rankings`

The current Rust module uses typed input validation and returns JSON for the API response. Profile payloads remain JSON values until the exact live response model is verified.

## Next implementation steps

1. Build and test the Rust API module on Windows.
2. Add a small MCTiers page to the launcher for validating mode discovery, Top 100 pagination and profile lookups.
3. Define the shared JSON config format for the companion.
4. Create the Fabric/Quilt companion project and implement its own Java API client.
5. Add ESC panel first, then HUD, then per-server world boards.
6. Verify API attribution/usage requirements and current service terms before release.

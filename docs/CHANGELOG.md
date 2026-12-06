# Changelog

All notable changes to **Tidyfi** are documented here.

## [0.1.0] - 2026-12-06

### Added
- **Browser Extension (`extension/`):**
  - Chrome/Edge Manifest V3 connector for `https://listen.tidal.com/` communicating over `http://127.0.0.1:41627/exchange` with Bearer pairing authentication.
  - Reads Track Title, Artist, Album Art (MediaSession + DOM fallback), Play/Pause state, Shuffle state, active playlist ID, and existing TIDAL account playlists.
  - Executes Play/Pause, Previous, Next, idempotent Shuffle toggle, Play Playlist (including SPA route navigation + auto-start), and Refresh Playlists commands.
  - Offline Node unit test suite (`tests/extension/tidal.test.mjs`).
- **Rust / Tauri v2 Desktop Overlay (`desktop/`):**
  - Compact frameless always-on-top overlay with Album Art, transport controls (Shuffle, Previous, Play/Pause, Next), searchable Playlists drawer, and Zones & Setup drawer.
  - Embedded Rust loopback HTTP bridge (`127.0.0.1:41627`) with constant-time Bearer auth, 256 KB body limit, staleness expiry, and `https://`-only URL sanitization.
  - Live `Logs/WoWCombatLog*.txt` zone watcher (`ZONE_CHANGE` / `MAP_CHANGE`) with priority matching (`instance` > `map` > `subzone` > `zone`), 5s + active-playlist debouncing, and a Simulate Zone tester.
  - Safe `Tidyfi.lua` SavedVariables parser/writer to import in-game zone rules and sync TIDAL playlists back to WoW.
  - Zero-console-flash Windows GUI compliance (`windows_subsystem = "windows"`, zero runtime subprocess spawns) and `cargo test` suite.
- **WoW Forever Addon (`addon/Tidyfi/`, `## Interface: 16001`):**
  - Build `1.60.1.71139` verified zone tracker (`PLAYER_ENTERING_WORLD`, `ZONE_CHANGED_NEW_AREA`, `ZONE_CHANGED`, `ZONE_CHANGED_INDOORS`) with secret-value guards and zero Blizzard frame mutation.
  - Non-intrusive Auto Combat Log helper (enables `LoggingCombat(true)` only when off; never turns off an existing raid log).
  - Draggable/lockable HUD Dock Anchor frame (`TidyfiDockFrame`) guarded by `InCombatLockdown()`.
  - Blizzard AddOns Settings canvas panel + standalone `/tidyfi` configuration & zone-binding window + full `/tidyfi` slash command suite.
  - Offline `lupa` Lua test suite (`tests/lua/run_lua_tests.py`).
- **Tooling & Documentation:**
  - Unified validator (`tools/validate.py`), release packager (`tools/build.py`), and `docs/BLIZZARD_COMPATIBILITY.md`.

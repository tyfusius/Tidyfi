# Blizzard Compatibility & Client Verification — Tidyfi

Target client: **WoW Forever 1.60.1.71139** (`## Interface: 16001`)
Blizzard UI source snapshot: `Gethe/wow-ui-source` commit `d9c22e32cb240afb82bb2ecefbb78ef935333f59`.

This document strictly separates:
1. **Verified API Contracts** (checked directly against build `1.60.1.71139` Blizzard API docs / shipped UI source)
2. **Source-Based Inferences** (behavior inferred from WoW engine conventions and shipped UI code)
3. **Live-Client Verification Needed** (items that offline tests cannot prove and must be checked in WoW Forever / TIDAL Web / Windows)

---

## 1. Verified Build `1.60.1.71139` API Contracts

### Zone & Instance Detection
| API / Event | Source File in `d9c22e32...` | Restrictions / Secret Rules | Notes |
| --- | --- | --- | --- |
| `GetZoneText()` | `Blizzard_APIDocumentationGenerated/ZoneScriptDocumentation.lua` | None listed | Returns `cstring` |
| `GetRealZoneText(mapID?)` | `ZoneScriptDocumentation.lua` | `SecretArguments = "AllowedWhenUntainted"` | Returns `cstring` |
| `GetSubZoneText()` | `ZoneScriptDocumentation.lua` | None listed | Returns `cstring` |
| `GetMinimapZoneText()` | `ZoneScriptDocumentation.lua` | None listed | Returns `cstring` |
| `GetAreaText()` | `ZoneScriptDocumentation.lua` | None listed | Returns `cstring` |
| `GetInstanceInfo()` | `InstanceDocumentation.lua` | None listed | Returns `name, instanceType, difficultyID, difficultyName, maxPlayers, dynamicDifficulty, isDynamic, instanceID, instanceGroupSize, lfgDungeonID, hasWorldTier` |
| `IsInInstance()` | `InstanceDocumentation.lua` | None listed | Returns `isInInstance, instanceType` |
| `C_Map.GetBestMapForUnit(unitToken)` | `MapDocumentation.lua` | `SecretArguments = "AllowedWhenUntainted"` | Player/party only; returns `uiMapID` (`number?`) |
| `C_Map.GetMapInfo(uiMapID)` | `MapDocumentation.lua` | `SecretArguments = "AllowedWhenUntainted"`, `MayReturnNothing = true` | Guard return value before indexing |
| `PLAYER_ENTERING_WORLD`, `ZONE_CHANGED`, `ZONE_CHANGED_INDOORS`, `ZONE_CHANGED_NEW_AREA` | `Blizzard_Minimap/Mainline/Minimap.lua` (shipped call sites) | Standard non-combat UI events | Registered on addon event frame only (never called at file load time) |

### Settings Registration & Slash Commands
| API | Source File in `d9c22e32...` | Notes |
| --- | --- | --- |
| `Settings.RegisterCanvasLayoutCategory(frame, name)` | `Blizzard_Settings_Shared/Blizzard_Settings.lua` | Returns canvas settings category |
| `Settings.RegisterAddOnCategory(category)` | `Blizzard_Settings_Shared/Blizzard_Settings.lua` | Registers category under AddOns |
| `Settings.OpenToCategory(categoryID)` | `Blizzard_Settings_Shared/Blizzard_Settings.lua` | Calls `C_SettingsUtil.OpenSettingsPanel(categoryID)` |
| `LoggingCombat([enable])` | `Blizzard_ChatFrameBase/Shared/SlashCommands.lua` (lines 858–863) | Shipped `/combatlog` handler toggles `LoggingCombat(true/false)` directly without combat-only restriction |
| `LoggingChat([enable])` | `Blizzard_ChatFrameBase/Shared/SlashCommands.lua` (lines 847–852) | Shipped `/chatlog` handler toggles `LoggingChat(true/false)` |

### Restricted / Avoided APIs
- `COMBAT_LOG_EVENT` and `COMBAT_LOG_EVENT_UNFILTERED` carry `HasRestrictions = true` in `CombatLogDocumentation.lua` — **Tidyfi does NOT register either event in Lua**.
- `MINIMAP_PING` carries `SecretPayloads = true`, `HasRestrictions = true` — **not used**.
- All API return values read in `addon/Tidyfi/` pass through a secret-value guard (`issecretvalue` / `issecrettable` / `canaccesstable` when defined in client).
- No custom properties are written onto Blizzard frames (weak-keyed side tables only if needed); `InCombatLockdown()` guards frame movement/show/hide mutations.

---

## 2. Source-Based Inferences

1. **Live Open-World & Subzone Detection via Zone Beacon (`addon/Tidyfi/ZoneBeacon.lua` + `desktop/src-tauri/src/zone_beacon.rs`):**
   - `WoWCombatLog*.txt` only records `ZONE_CHANGE` on instance/loading-screen transitions (and buffers disk writes) — it does **not** record seamless open-world zone/subzone walks (e.g. `Westfall` -> `Duskwood` -> `The Hushed Bank`).
   - To support instant open-world and subzone playlist switching without `/reload`, `ZoneBeacon.lua` renders a tiny non-interactive `112×4` px binary RGB strip (`TidyfiZoneBeaconFrame`, `TOPLEFT` of `UIParent`, `EnableMouse(false)`, `SetIgnoreParentScale(true)`) using standard `CreateTexture:SetColorTexture(0|1, 0|1, 0|1, 1)`.
   - On Windows, `zone_beacon.rs` polls a `448×24` px strip from the top-left of the WoW client viewport (`GxWindowClass` via pure Win32 `user32`/`gdi32`, zero subprocesses, zero console flashes), self-calibrates cell width across DPI/UI scales using a 4-color preamble, validates a 6-bit checksum, and matches `instance` > `map` > `subzone` > `zone (subzone match)` > `zone`.
   - `Logs/WoWCombatLog*.txt` tailing remains active as a complementary instance-transition watcher (and for non-Windows platforms).
2. **SavedVariables (`TidyfiDB.lua`) Sync:**
   - WoW reads `WTF/Account/<Account>/SavedVariables/Tidyfi.lua` on login and `/reload`, and flushes it on `/reload` or logout.
   - The Rust desktop companion can read `TidyfiDB` (to import zone rules created via `/tidyfi bind`) and update the `syncedPlaylists` block in `Tidyfi.lua` cleanly when WoW is not writing (or before `/reload`) without clobbering user rules.
3. **Overlay Focus & Fullscreen Layering:**
   - Tauri `alwaysOnTop` windows work cleanly over **Windowed** and **Windowed (Fullscreen)** WoW Forever. Exclusive fullscreen games may occlude desktop overlays depending on OS/GPU driver.
   - On macOS, `set_visible_on_all_workspaces(true)` keeps the overlay visible over full-screen Spaces.
   - On Windows, no background console helper processes are spawned during GUI usage (`rust-windows-desktop` zero-console-flash rule).

---

## 3. Pending Live-Client Verification

Offline tests (Lua `lupa`, Rust `cargo test`, extension unit tests) do **not** prove the following live behaviors — verify these after first launch:

- [ ] **WoW Forever `/reload` & Settings:** Load `addon/Tidyfi/` in WoW Forever `1.60.1.71139`, confirm zero Lua errors/taint, open Blizzard Settings -> AddOns -> **Tidyfi**, and test `/tidyfi`, `/tidyfi dock`, `/tidyfi bind`, and `/tidyfi status`.
- [ ] **Live `WoWCombatLog*.txt` Zone Flushing:** Enable Tidyfi Auto Combat Log (or `/combatlog`), zone between an open-world zone and a dungeon/continent, and confirm exact `ZONE_CHANGE` / `MAP_CHANGE` line format and flush latency in WoW Forever's `Logs/WoWCombatLog*.txt`.
- [ ] **TIDAL Web DOM Selectors (`https://listen.tidal.com/`):** Load unpacked `extension/` in Chrome/Edge, pair with the Tauri overlay, verify:
  - Album art URL loads cleanly in the overlay
  - Play/Pause, Previous, Next, and Shuffle toggle work reliably
  - Existing account playlists appear in the overlay's Playlists drawer and clicking a playlist starts playback on `listen.tidal.com`
- [ ] **Windows & macOS Overlay Behavior:** Launch the Tauri overlay over Windowed Fullscreen WoW Forever, verify dragging, always-on-top layering, playlist drawer expansion, and zero console window flashes on Windows.

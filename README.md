# Tidyfi

**Tidyfi** is a World of Warcraft Forever (`1.60.1.71139` / `## Interface: 16001`) music companion and addon suite for **TIDAL**.

It combines three lightweight pieces so you get **live album art, instant playback controls, existing TIDAL playlists, and automatic playlist switching when you zone in WoW**:

1. **`extension/`** — Chrome/Edge Manifest V3 connector for `https://listen.tidal.com/` (no TIDAL Developer API keys required).
2. **`desktop/`** — Native **Rust / Tauri v2** always-on-top compact overlay with embedded loopback bridge (`127.0.0.1:41627`), Playlists drawer, live `WoWCombatLog*.txt` zone watcher, and `TidyfiDB` SavedVariables sync.
3. **`addon/Tidyfi/`** — Zero-taint **WoW Forever** addon with live zone tracking, non-intrusive Auto Combat Log toggle, draggable HUD dock anchor, Blizzard Settings panel, and `/tidyfi` zone-binding commands.

---

## Quick Start

### 1. Run the Rust/Tauri Desktop Overlay
Requires Rust (`cargo`) and Node.js 22+:
```bash
cd desktop
npm install
npm run dev
```
*(Or run `cargo run` inside `desktop/src-tauri` after installing Tauri dependencies; use `npm run build` to produce native macOS/Windows installers.)*

### 2. Load the Browser Extension (Chrome / Edge)
1. Open `chrome://extensions` (or `edge://extensions`), enable **Developer mode**, click **Load unpacked**, and select `extension/`.
2. In the Tidyfi overlay header, click **Pair** to copy the 48-hex pairing code.
3. Click the **Tidyfi Connector** extension icon, paste the pairing code, and click **Save & Pair**.
4. Open [listen.tidal.com](https://listen.tidal.com/) and log in. Refresh the tab once if it was already open. Your existing playlists, album art, and Play/Pause/Prev/Next/Shuffle controls will appear automatically.

### 3. Install the WoW Forever Addon & Zone-Triggered Playlists
1. Copy `addon/Tidyfi` into `<WoW Forever>/Interface/AddOns/Tidyfi`.
2. In-game, run `/tidyfi` (or open **Options -> AddOns -> Tidyfi**) to configure Auto Combat Log, toggle the HUD Dock Anchor, or bind your current zone to a playlist (`/tidyfi bind <playlist>`).
3. In the Tidyfi desktop overlay, open **Zones** and set:
   - **WoW Logs Folder:** `<WoW Forever>/Logs` (watches `WoWCombatLog*.txt` live for `ZONE_CHANGE` / `MAP_CHANGE`).
   - **SavedVariables File (optional):** `<WoW Forever>/WTF/Account/<ACCOUNT>/SavedVariables/Tidyfi.lua` (imports your in-game `/tidyfi bind` rules and syncs your TIDAL playlist list back into WoW for the next `/reload`).
4. Add or import Zone → Playlist rules (supports Zone Name, Subzone, UI Map ID, or Instance ID) and test immediately with **Simulate Zone**!

---

## Slash Commands (WoW Forever)

- `/tidyfi` or `/tidyfi config` — Open the Tidyfi configuration & zone-binding window
- `/tidyfi settings` — Open Blizzard Options -> AddOns -> Tidyfi
- `/tidyfi status` — Show current zone, combat log state, synced playlists, and matched rule
- `/tidyfi bind <playlist or #index> [zone|instance|map|subzone] [shuffle]` — Bind current zone to a playlist
- `/tidyfi unbind [ruleKey]` — Remove a zone rule
- `/tidyfi rules` — List configured zone rules
- `/tidyfi playlists` — List synced TIDAL playlists
- `/tidyfi dock [show|hide|lock|unlock|reset]` — Control the HUD overlay dock anchor
- `/tidyfi log [on|off]` — Toggle Auto Combat Log for live zoning

---

## Development & Validation

Run the full validation suite (WoW addon TOC/syntax/taint/lupa tests + extension MV3/Node tests + Rust/Tauri check/tests/Windows console-flash audit):

```bash
uv run --with lupa==2.8 --with Pillow==13.0.0 python tools/validate.py
```

See [docs/BLIZZARD_COMPATIBILITY.md](docs/BLIZZARD_COMPATIBILITY.md) for verified WoW Forever `1.60.1.71139` API contracts and live-client verification items.

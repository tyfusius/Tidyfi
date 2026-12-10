# AGENTS.md — Tidyfi (WoW Forever Music Companion & Addon)

Project rules and working instructions for **Tidyfi**, a personal solo World of Warcraft music companion and addon project for the **WoW Forever** client.

- **GitHub Repository:** `https://github.com/tyfusius/Tidyfi.git` (personal solo repo; never use corporate/work git identity).
- **Target WoW Client:** WoW Forever **1.60.1.71139** (`## Interface: 16001`), matching Blizzard UI source commit `d9c22e32cb240afb82bb2ecefbb78ef935333f59` (`https://github.com/Gethe/wow-ui-source/tree/d9c22e32cb240afb82bb2ecefbb78ef935333f59`).

---

## 1. Repository Structure & Tooling Conventions

- `addon/Tidyfi/` — Lua/XML WoW Forever addon source (`Tidyfi.toc`, modules, settings UI, HUD dock anchor, zone-rule bindings, `TidyfiDB` saved variables).
- `desktop/` — Rust/Tauri desktop overlay app:
  - Loopback HTTP bridge (`127.0.0.1:41627`, bearer-token authenticated) communicating with the browser extension.
  - Always-on-top compact overlay UI (Album Art, Track/Artist, Prev/Play-Pause/Next/Shuffle, Existing Playlists drawer, Zone-to-Playlist rules).
  - Live WoW `Logs/WoWCombatLog*.txt` zone watcher (`ZONE_CHANGE` / `MAP_CHANGE`) + optional `TidyfiDB.lua` SavedVariables sync.
  - **Windows GUI rule:** Zero Command Prompt / PowerShell window flashes (`CREATE_NO_WINDOW` on any unavoidable helper process; prefer native Rust/Win32 APIs).
- `extension/` — Chrome/Edge Manifest V3 browser extension bridging `https://listen.tidal.com/` (and future providers via a clean provider adapter contract) to the local Tauri bridge.
- `tests/` — Offline Lua unit/integration test suites for `addon/Tidyfi/` (run via `lupa` with synthetic WoW API stubs) and extension/bridge tests.
- `tools/` — Python development & release scripts:
  - `tools/validate.py` — Runs addon Lua syntax/TOC/load-order/branding/settings/restricted-event checks, Lua `lupa` tests, extension manifest/JS checks, and Rust `cargo test` / `cargo check`.
  - `tools/build.py` — Runs validation, packages `dist/Tidyfi-X.Y.Z.zip` + `.sha256`, and delivers to the configured Dropbox release folder.
- `docs/` — `CHANGELOG.md`, `BLIZZARD_COMPATIBILITY.md`, and user documentation.
- `dist/` — Local release archives (ignored in Git; always preserve local archives).
- `private/` — Ignored local-only config & reference material (e.g., `private/release-delivery.json`, `private/reference/`, personal notes/profiles). Never commit `private/` files, credentials, or account identifiers.

**Python environment:** Always run Python tooling with:
```bash
uv run --with lupa==2.8 --with Pillow==13.0.0 python ...
```
Do not hunt across the computer for Python environments.

---

## 2. Forever Compatibility & Addon Engineering Rules

- **Verify before building:** Before implementing any client API feature, check build `1.60.1.71139` Blizzard API declarations, `SecretArguments`, `HasRestrictions`, and shipped call sites (`Blizzard_APIDocumentationGenerated` / `Camelot` UI). Record documented contracts, source-based inferences, and live-client verification separately in `docs/BLIZZARD_COMPATIBILITY.md`.
- **Zero taint / zero Blizzard frame mutation:**
  - Never write custom fields onto Blizzard frames — use weak-keyed side tables (`setmetatable({}, { __mode = "k" })`).
  - Never call `:Hide()` on Edit Mode or protected Blizzard frames; guard combat actions with `InCombatLockdown()`.
  - Guard against WoW secret values/tables (`issecretvalue`, `issecrettable`, `canaccesstable`) before reading API returns.
  - Never invoke live client APIs at file load time; wire runtime initialization cleanly inside startup/event handlers.
- **First-class settings & UX:** Every user-facing feature must have clear, intuitive in-game settings (in the addon's own Settings UI and/or Blizzard's Interface Options panel) plus clean slash commands. Never hide new controls only inside unrelated sub-tabs.
- **Honest verification:** Offline fixtures and passing unit tests do not prove live in-game behavior. Always state what was verified offline vs. what still needs a live `/reload` check in WoW Forever (and live TIDAL web / Windows overlay checks).

---

## 3. File Discovery & macOS Privacy Rules

- Keep all recursive file searches strictly inside this repository (or an explicitly supplied reference folder).
- **Never** recursively search `~`, `Library`, `Music`, `CloudStorage`, other app data, or shared temporary roots — this triggers macOS privacy prompts.
- Read known external paths (such as installed WoW client files or the configured Dropbox folder) only by their exact path when explicitly needed.

---

## 4. Packaging & Release Delivery

- **Local builds:** `tools/build.py` validates the addon, builds `dist/Tidyfi-X.Y.Z.zip` and `dist/Tidyfi-X.Y.Z.zip.sha256`, and preserves all previous archives in `dist/`.
- **Dropbox delivery:** Configure an ignored `private/release-delivery.json` pointing to this addon's dedicated subfolder under the WoW Forever Dropbox dev directory:
  ```json
  {
    "schema": 1,
    "directory": "/Users/geirmaurtvedt/Library/CloudStorage/Dropbox/Dev/WoW-Forever/Tidyfi"
  }
  ```
  - Access only the configured folder directly (no recursive CloudStorage discovery).
  - Copy the new `Tidyfi-X.Y.Z.zip` and `.sha256` there, verify both files (size + SHA-256 read-back), and only after verification delete older `Tidyfi-*.zip` / `.sha256` files in that directory while preserving unrelated files and subdirectories.
  - If a signed updater feed is added later, keep private signing keys strictly in ignored `private/` paths and overwrite shared stable feed/package files in place to preserve Dropbox shared-file identities.
- **Release checklist:** Bump `## Version:` in `Tidyfi.toc`, update `docs/CHANGELOG.md` and `README.md`, run `tools/validate.py`, commit & push to `origin/main` (only when explicitly asked), then build & deliver via `tools/build.py`.

---

## 5. Solo Workflow, Roles & Approval Gates

- **Roles (responsibilities, not permanent agents):**
  - **Orchestrator:** Main contact; agrees one observable outcome, acceptance criteria, and focused scope; coordinates implementation and delivery evidence; delegates system-developer implementation tasks to subagents running on Gemini 4 Neon (High) when warranted.
  - **System Developer / Engineer:** Owns implementation, meaningful tests, edit/test/fix passes, and affected docs.
  - **Code Reviewer (mandatory after every pass):** After every completed implementation pass or version, run an independent code review via **Codex with GPT Astra 6.2 on Ultra** (`codex review --uncommitted -c 'sandbox_mode="read-only"' -c 'model="gpt-6.2-astra"' -c 'model_reasoning_effort="ultra"'` for working-tree passes including untracked files, or `--base <base>` for committed branch diffs) against acceptance criteria and validation output before shipping/closing the pass.
- **Design & Graphical Assets:** Use **Codex with GPT Sol 6.2** to generate graphical elements and images whenever needed for design going forward.
- Activate only the roles needed; do not spawn workers or worktrees just for setup. Keep automated worker output out of the human-facing terminal (use handoff files if workers are used).
- **Daily loop:** Agree outcome & scope -> inspect/research Forever APIs -> implement & validate (`tools/validate.py`) -> review when warranted -> report concise evidence and remaining live-client limits.
- **Language:** Keep code, tests, commits, and developer documentation in English.
- **Approval gates:** Never commit, push, open PRs, merge, or package/deliver a release until explicitly asked by the user.

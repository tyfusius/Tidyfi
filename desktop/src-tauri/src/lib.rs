pub mod bridge;
pub mod config;
pub mod protocol;
pub mod saved_vars;
pub mod zone_beacon;
pub mod zone_watcher;

use crate::bridge::{start_bridge_server, BridgeCore};
use crate::config::{default_config_path, normalize_optional_path, TidyfiConfig};
use crate::protocol::{
    now_unix_ms, sanitize_https_url, sanitize_text, BridgeAction, LastZoneEvent, OverlaySnapshot,
    PlaylistItem, ZoneMatchType, ZoneRule, BRIDGE_ADDR, MAX_ID_LEN, MAX_NAME_LEN,
};
use crate::saved_vars::{parse_tidyfi_saved_vars, sync_playlists_to_saved_vars};
use crate::zone_beacon::{match_beacon_rule, poll_wow_beacon, BeaconPollResult, BeaconReading};
use crate::zone_watcher::{match_zone_rule, LogFileTailer, TriggerDebouncer, ZoneContext};
use serde::{Deserialize, Serialize};
use std::fs;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, Size, State};
use tauri_plugin_opener::OpenerExt;

const SNAPSHOT_EVENT: &str = "tidyfi://snapshot";
const TIDAL_WEB_URL: &str = "https://listen.tidal.com/";
const MIN_WINDOW_HEIGHT: f64 = 112.0;
const MAX_WINDOW_HEIGHT: f64 = 680.0;

pub struct AppState {
    config: Mutex<TidyfiConfig>,
    config_path: PathBuf,
    bridge: Arc<BridgeCore>,
    bridge_ready: AtomicBool,
    bridge_error: Mutex<Option<String>>,
    last_zone: Mutex<Option<LastZoneEvent>>,
    watcher_file: Mutex<Option<String>>,
    beacon_active: AtomicBool,
    debouncer: Mutex<TriggerDebouncer>,
}

impl AppState {
    fn new(config_path: PathBuf) -> Self {
        let cfg = TidyfiConfig::load_or_create(&config_path);
        let bridge = Arc::new(BridgeCore::new(cfg.pairing_token.clone()));
        Self {
            config: Mutex::new(cfg),
            config_path,
            bridge,
            bridge_ready: AtomicBool::new(false),
            bridge_error: Mutex::new(None),
            last_zone: Mutex::new(None),
            watcher_file: Mutex::new(None),
            beacon_active: AtomicBool::new(false),
            debouncer: Mutex::new(TriggerDebouncer::default()),
        }
    }

    fn build_snapshot(&self) -> OverlaySnapshot {
        let bridge_snap = self.bridge.snapshot();
        let cfg = self.config.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let playlists = if bridge_snap.connected && !bridge_snap.state.playlists.is_empty() {
            bridge_snap.state.playlists.clone()
        } else {
            cfg.last_known_playlists.clone()
        };

        OverlaySnapshot {
            connected: bridge_snap.connected,
            stale: bridge_snap.stale,
            active_tab: bridge_snap.active_tab,
            last_seen_ms: bridge_snap.last_seen_ms,
            state: bridge_snap.state,
            playlists,
            bridge_address: BRIDGE_ADDR.to_string(),
            bridge_ready: self.bridge_ready.load(Ordering::Relaxed),
            bridge_error: self
                .bridge_error
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
            zone_triggers_enabled: cfg.zone_triggers_enabled,
            always_on_top: cfg.always_on_top,
            last_zone: self
                .last_zone
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
            watcher_file: {
                let log_file = self
                    .watcher_file
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                if self.beacon_active.load(Ordering::Relaxed) {
                    match log_file {
                        Some(f) => Some(format!("WoW Live Beacon + {f}")),
                        None => Some("WoW Live Beacon".to_string()),
                    }
                } else {
                    log_file
                }
            },
            zone_rules: cfg.zone_rules,
        }
    }

    fn emit_snapshot(&self, app: &AppHandle) {
        let snap = self.build_snapshot();
        let _ = app.emit(SNAPSHOT_EVENT, snap);
    }

    fn update_cached_playlists_from_bridge(&self) {
        let snap = self.bridge.snapshot();
        if !snap.connected || snap.state.playlists.is_empty() {
            return;
        }
        let mut cfg = self.config.lock().unwrap_or_else(|e| e.into_inner());
        if cfg.last_known_playlists != snap.state.playlists {
            cfg.last_known_playlists = snap.state.playlists;
            let _ = cfg.save(&self.config_path);
        }
    }

    fn evaluate_zone_context(
        &self,
        kind: &str,
        ctx: ZoneContext,
        bypass_debounce: bool,
    ) -> LastZoneEvent {
        let cfg = self.config.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let matched = match_zone_rule(&ctx, &cfg.zone_rules).cloned();
        let mut triggered = false;

        if let Some(rule) = &matched {
            let bridge_connected = self.bridge.snapshot().connected;
            if (cfg.zone_triggers_enabled && bridge_connected) || bypass_debounce {
                let active_pl = self.bridge.active_playlist_id();
                let should_fire = if bypass_debounce {
                    true
                } else {
                    self.debouncer
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .should_trigger(&rule.playlist_id, active_pl.as_deref(), Instant::now())
                };

                if should_fire {
                    let shuffle_opt = if rule.shuffle { Some(true) } else { None };
                    if self
                        .bridge
                        .enqueue_command(
                            BridgeAction::PlayPlaylist,
                            shuffle_opt,
                            Some(rule.playlist_id.clone()),
                            Some(rule.playlist_url.clone()),
                            Some(rule.playlist_name.clone()),
                        )
                        .is_ok()
                    {
                        triggered = true;
                    }
                }
            }
        }

        let event = LastZoneEvent {
            kind: kind.to_string(),
            zone_name: ctx.zone_name,
            instance_id: ctx.instance_id,
            map_id: ctx.map_id,
            subzone_name: ctx.subzone_name,
            matched_rule_id: matched.as_ref().map(|r| r.id.clone()),
            matched_playlist_name: matched.as_ref().map(|r| r.playlist_name.clone()),
            triggered,
            timestamp_ms: now_unix_ms(),
        };

        *self.last_zone.lock().unwrap_or_else(|e| e.into_inner()) = Some(event.clone());
        event
    }

    fn evaluate_beacon_reading(&self, reading: BeaconReading) -> LastZoneEvent {
        let cfg = self.config.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let matched = match_beacon_rule(&reading, &cfg.zone_rules).cloned();
        let mut triggered = false;

        if let Some(rule) = &matched {
            let bridge_connected = self.bridge.snapshot().connected;
            if cfg.zone_triggers_enabled && bridge_connected {
                let active_pl = self.bridge.active_playlist_id();
                let should_fire = self
                    .debouncer
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .should_trigger(&rule.playlist_id, active_pl.as_deref(), Instant::now());

                if should_fire {
                    let shuffle_opt = if rule.shuffle { Some(true) } else { None };
                    if self
                        .bridge
                        .enqueue_command(
                            BridgeAction::PlayPlaylist,
                            shuffle_opt,
                            Some(rule.playlist_id.clone()),
                            Some(rule.playlist_url.clone()),
                            Some(rule.playlist_name.clone()),
                        )
                        .is_ok()
                    {
                        triggered = true;
                    }
                }
            }
        }

        let matched_label = matched.as_ref().map(|r| r.match_value.clone());
        let event = LastZoneEvent {
            kind: "ZONE_BEACON".to_string(),
            zone_name: matched_label,
            instance_id: if reading.instance_id > 0 {
                Some(reading.instance_id.to_string())
            } else {
                None
            },
            map_id: if reading.ui_map_id > 0 {
                Some(reading.ui_map_id.to_string())
            } else {
                None
            },
            subzone_name: None,
            matched_rule_id: matched.as_ref().map(|r| r.id.clone()),
            matched_playlist_name: matched.as_ref().map(|r| r.playlist_name.clone()),
            triggered,
            timestamp_ms: now_unix_ms(),
        };

        *self.last_zone.lock().unwrap_or_else(|e| e.into_inner()) = Some(event.clone());
        event
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpsertZoneRuleInput {
    #[serde(default)]
    previous_rule_id: Option<String>,
    match_type: String,
    match_value: String,
    playlist_id: String,
    playlist_name: String,
    playlist_url: String,
    #[serde(default)]
    shuffle: bool,
    #[serde(default = "default_true")]
    enabled: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ImportRulesResult {
    imported_count: usize,
    total_rules: usize,
    snapshot: OverlaySnapshot,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct SyncSavedVarsResult {
    synced_count: usize,
    path: String,
}

#[tauri::command]
fn get_snapshot(state: State<'_, Arc<AppState>>) -> OverlaySnapshot {
    state.build_snapshot()
}

#[tauri::command]
fn send_command(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    action: String,
    shuffle: Option<bool>,
) -> Result<OverlaySnapshot, String> {
    let parsed = BridgeAction::from_str_name(&action)
        .ok_or_else(|| format!("Unsupported command action: {action}"))?;
    state
        .bridge
        .enqueue_command(parsed, shuffle, None, None, None)?;
    state.emit_snapshot(&app);
    Ok(state.build_snapshot())
}

#[tauri::command]
fn play_playlist(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    playlist_id: String,
    playlist_url: String,
    playlist_name: String,
    shuffle: Option<bool>,
) -> Result<OverlaySnapshot, String> {
    let clean_url = sanitize_https_url(Some(&playlist_url))
        .ok_or_else(|| "Playlist URL must start with https://".to_string())?;
    let clean_id = sanitize_text(&playlist_id, MAX_ID_LEN);
    let clean_name = sanitize_text(&playlist_name, MAX_NAME_LEN);
    state.bridge.enqueue_command(
        BridgeAction::PlayPlaylist,
        shuffle,
        Some(clean_id),
        Some(clean_url),
        Some(clean_name),
    )?;
    state.emit_snapshot(&app);
    Ok(state.build_snapshot())
}

#[tauri::command]
fn refresh_playlists(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<OverlaySnapshot, String> {
    state
        .bridge
        .enqueue_command(BridgeAction::RefreshPlaylists, None, None, None, None)?;
    state.emit_snapshot(&app);
    Ok(state.build_snapshot())
}

#[tauri::command]
fn copy_pairing_code(state: State<'_, Arc<AppState>>) -> Result<String, String> {
    let token = state
        .config
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .pairing_token
        .clone();
    let mut clipboard =
        arboard::Clipboard::new().map_err(|e| format!("Clipboard unavailable: {e}"))?;
    clipboard
        .set_text(token.clone())
        .map_err(|e| format!("Failed to copy pairing code: {e}"))?;
    Ok(token)
}

#[tauri::command]
fn get_pairing_code(state: State<'_, Arc<AppState>>) -> String {
    state
        .config
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .pairing_token
        .clone()
}

#[tauri::command]
fn open_tidal(app: AppHandle) -> Result<(), String> {
    app.opener()
        .open_url(TIDAL_WEB_URL, None::<&str>)
        .map_err(|e| format!("Failed to open TIDAL in browser: {e}"))
}

#[tauri::command]
fn get_config(state: State<'_, Arc<AppState>>) -> TidyfiConfig {
    state
        .config
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

#[tauri::command]
fn save_wow_paths(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    wow_logs_dir: Option<String>,
    wow_saved_vars_path: Option<String>,
) -> Result<TidyfiConfig, String> {
    let updated = {
        let mut cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        cfg.wow_logs_dir = normalize_optional_path(wow_logs_dir.as_deref());
        cfg.wow_saved_vars_path = normalize_optional_path(wow_saved_vars_path.as_deref());
        cfg.save(&state.config_path)?;
        cfg.clone()
    };
    state.emit_snapshot(&app);
    Ok(updated)
}

#[tauri::command]
fn set_zone_triggers_enabled(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    enabled: bool,
) -> Result<OverlaySnapshot, String> {
    {
        let mut cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        cfg.zone_triggers_enabled = enabled;
        cfg.save(&state.config_path)?;
    }
    state.emit_snapshot(&app);
    Ok(state.build_snapshot())
}

#[tauri::command]
fn upsert_zone_rule(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    rule: UpsertZoneRuleInput,
) -> Result<OverlaySnapshot, String> {
    let match_type = ZoneMatchType::from_str_name(&rule.match_type)
        .ok_or_else(|| format!("Invalid matchType: {}", rule.match_type))?;
    let candidate = ZoneRule {
        id: String::new(),
        match_type,
        match_value: rule.match_value,
        playlist_id: rule.playlist_id,
        playlist_name: rule.playlist_name,
        playlist_url: rule.playlist_url,
        shuffle: rule.shuffle,
        enabled: rule.enabled,
    };
    {
        let mut cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        let saved = cfg.upsert_zone_rule(candidate)?;
        if let Some(prev_id) = rule.previous_rule_id.as_deref() {
            let trimmed_prev = prev_id.trim();
            if !trimmed_prev.is_empty() && trimmed_prev != saved.id {
                cfg.delete_zone_rule(trimmed_prev);
            }
        }
        cfg.save(&state.config_path)?;
    }
    state.emit_snapshot(&app);
    Ok(state.build_snapshot())
}

#[tauri::command]
fn delete_zone_rule(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    rule_id: String,
) -> Result<OverlaySnapshot, String> {
    {
        let mut cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        cfg.delete_zone_rule(&rule_id);
        cfg.save(&state.config_path)?;
    }
    state.emit_snapshot(&app);
    Ok(state.build_snapshot())
}

#[tauri::command]
fn import_saved_vars_rules(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<ImportRulesResult, String> {
    let sv_path = state
        .config
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .wow_saved_vars_path
        .clone()
        .ok_or_else(|| "Configure the Tidyfi.lua SavedVariables path first.".to_string())?;

    let lua_text = fs::read_to_string(&sv_path)
        .map_err(|e| format!("Failed to read {}: {e}", sv_path))?;
    let parsed = parse_tidyfi_saved_vars(&lua_text)?;
    let known_playlists = state.build_snapshot().playlists;

    let resolved_rules: Vec<ZoneRule> = parsed
        .zone_rules
        .into_iter()
        .filter_map(|mut rule| {
            if !rule.playlist_url.is_empty() {
                return Some(rule);
            }
            let by_match = known_playlists.iter().find(|p| {
                (!rule.playlist_id.is_empty() && p.id.eq_ignore_ascii_case(&rule.playlist_id))
                    || (!rule.playlist_name.is_empty()
                        && p.name.eq_ignore_ascii_case(&rule.playlist_name))
            });
            if let Some(found) = by_match {
                rule.playlist_id = found.id.clone();
                rule.playlist_name = found.name.clone();
                rule.playlist_url = found.url.clone();
                return Some(rule);
            }
            if !rule.playlist_id.is_empty()
                && rule
                    .playlist_id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
                && rule.playlist_id.len() >= 8
            {
                rule.playlist_url = format!("https://listen.tidal.com/playlist/{}", rule.playlist_id);
                return Some(rule);
            }
            None
        })
        .collect();

    let (imported_count, total_rules) = {
        let mut cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        let imported = cfg.merge_zone_rules(resolved_rules);
        cfg.save(&state.config_path)?;
        (imported, cfg.zone_rules.len())
    };

    state.emit_snapshot(&app);
    Ok(ImportRulesResult {
        imported_count,
        total_rules,
        snapshot: state.build_snapshot(),
    })
}

#[tauri::command]
fn sync_saved_vars_now(state: State<'_, Arc<AppState>>) -> Result<SyncSavedVarsResult, String> {
    let (sv_path, playlists): (String, Vec<PlaylistItem>) = {
        let snap = state.build_snapshot();
        let cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        let path = cfg
            .wow_saved_vars_path
            .clone()
            .ok_or_else(|| "Configure the Tidyfi.lua SavedVariables path first.".to_string())?;
        (path, snap.playlists)
    };

    let synced_count = sync_playlists_to_saved_vars(PathBuf::from(&sv_path).as_path(), &playlists)?;
    Ok(SyncSavedVarsResult {
        synced_count,
        path: sv_path,
    })
}

#[tauri::command]
fn test_zone_trigger(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    match_type: String,
    value: String,
) -> Result<LastZoneEvent, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err("Enter a zone name, subzone, map ID, or instance ID to test.".to_string());
    }
    let parsed_type = ZoneMatchType::from_str_name(&match_type).unwrap_or(ZoneMatchType::Zone);
    let mut ctx = ZoneContext::default();
    match parsed_type {
        ZoneMatchType::Zone => ctx.zone_name = Some(trimmed.to_string()),
        ZoneMatchType::Subzone => ctx.subzone_name = Some(trimmed.to_string()),
        ZoneMatchType::Map => ctx.map_id = Some(trimmed.to_string()),
        ZoneMatchType::Instance => ctx.instance_id = Some(trimmed.to_string()),
    }

    let event = state.evaluate_zone_context("SIMULATED", ctx, true);
    state.emit_snapshot(&app);
    Ok(event)
}

#[tauri::command]
fn set_window_height(app: AppHandle, height: f64) -> Result<(), String> {
    let clamped = height.clamp(MIN_WINDOW_HEIGHT, MAX_WINDOW_HEIGHT);
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "Main window unavailable".to_string())?;
    let scale = window.scale_factor().unwrap_or(1.0);
    let current = window
        .inner_size()
        .map_err(|e| format!("Failed to read window size: {e}"))?;
    let logical_width = (current.width as f64) / scale;
    window
        .set_size(Size::Logical(LogicalSize::new(logical_width, clamped)))
        .map_err(|e| format!("Failed to resize window: {e}"))
}

#[tauri::command]
fn set_always_on_top(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    enabled: bool,
) -> Result<OverlaySnapshot, String> {
    if let Some(window) = app.get_webview_window("main") {
        window
            .set_always_on_top(enabled)
            .map_err(|e| format!("Failed to update always-on-top: {e}"))?;
    }
    {
        let mut cfg = state.config.lock().unwrap_or_else(|e| e.into_inner());
        cfg.always_on_top = enabled;
        cfg.save(&state.config_path)?;
    }
    state.emit_snapshot(&app);
    Ok(state.build_snapshot())
}

#[tauri::command]
fn close_overlay(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("main") {
        window
            .close()
            .map_err(|e| format!("Failed to close overlay: {e}"))?;
    }
    Ok(())
}

#[derive(Debug, Default)]
struct BeaconReconnectTracker {
    last_connected: bool,
    pending_reconnect: bool,
}

impl BeaconReconnectTracker {
    /// Tracks bridge connect/disconnect edges on every poll tick, even while WoW is
    /// minimized or the beacon strip is temporarily unavailable.
    fn observe(&mut self, connected: bool) {
        if connected && !self.last_connected {
            self.pending_reconnect = true;
        } else if !connected {
            self.pending_reconnect = false;
        }
        self.last_connected = connected;
    }

    /// Consumes a pending reconnect trigger once a valid beacon reading is captured.
    fn take_pending(&mut self) -> bool {
        if self.pending_reconnect {
            self.pending_reconnect = false;
            true
        } else {
            false
        }
    }
}

fn spawn_background_services(app: AppHandle, state: Arc<AppState>) {
    // 1. Loopback HTTP bridge server on 127.0.0.1:41627
    {
        let app_for_bridge = app.clone();
        let state_for_bridge = state.clone();
        tauri::async_runtime::spawn(async move {
            let addr: SocketAddr = BRIDGE_ADDR
                .parse()
                .expect("BRIDGE_ADDR constant must parse as SocketAddr");
            let state_cb = state_for_bridge.clone();
            let app_cb = app_for_bridge.clone();
            let on_change = Arc::new(move |playlists_updated: bool| {
                if playlists_updated {
                    state_cb.update_cached_playlists_from_bridge();
                }
                state_cb.emit_snapshot(&app_cb);
            });

            match start_bridge_server(addr, state_for_bridge.bridge.clone(), Some(on_change)).await
            {
                Ok(_) => {
                    state_for_bridge.bridge_ready.store(true, Ordering::Relaxed);
                    *state_for_bridge
                        .bridge_error
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()) = None;
                }
                Err(err) => {
                    state_for_bridge
                        .bridge_ready
                        .store(false, Ordering::Relaxed);
                    *state_for_bridge
                        .bridge_error
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()) = Some(err);
                }
            }
            state_for_bridge.emit_snapshot(&app_for_bridge);
        });
    }

    // 2. Bridge staleness monitor (checks every 1s)
    {
        let app_for_stale = app.clone();
        let state_for_stale = state.clone();
        tauri::async_runtime::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(1));
            loop {
                interval.tick().await;
                if state_for_stale.bridge.check_staleness_transition() {
                    state_for_stale.emit_snapshot(&app_for_stale);
                }
            }
        });
    }

    // 3. WoW Combat Log live zone watcher (polls every 750ms)
    {
        let app_for_watcher = app.clone();
        let state_for_watcher = state.clone();
        tauri::async_runtime::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_millis(750));
            let mut tailer = LogFileTailer::new();
            let mut last_reported_file: Option<String> = None;

            loop {
                interval.tick().await;
                let logs_dir_opt = state_for_watcher
                    .config
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .wow_logs_dir
                    .clone();

                let Some(logs_dir_str) = logs_dir_opt else {
                    tailer.reset();
                    if last_reported_file.is_some() {
                        last_reported_file = None;
                        *state_for_watcher
                            .watcher_file
                            .lock()
                            .unwrap_or_else(|e| e.into_inner()) = None;
                        state_for_watcher.emit_snapshot(&app_for_watcher);
                    }
                    continue;
                };

                let events = tailer.poll_dir(PathBuf::from(&logs_dir_str).as_path());
                let current_file = tailer
                    .current_file()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    .map(str::to_string);

                let mut should_emit = false;
                if current_file != last_reported_file {
                    last_reported_file = current_file.clone();
                    *state_for_watcher
                        .watcher_file
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()) = current_file;
                    should_emit = true;
                }

                for parsed in events {
                    let kind = parsed.kind_name();
                    let ctx = parsed.to_zone_context();
                    state_for_watcher.evaluate_zone_context(kind, ctx, false);
                    should_emit = true;
                }

                if should_emit {
                    state_for_watcher.emit_snapshot(&app_for_watcher);
                }
            }
        });
    }

    // 4. Live WoW Zone Beacon watcher (Windows open-world & subzone real-time detection, 500ms)
    {
        let app_for_beacon = app;
        let state_for_beacon = state;
        tauri::async_runtime::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_millis(500));
            let mut last_reading: Option<BeaconReading> = None;
            let mut last_rules_fingerprint: Option<String> = None;
            let mut reconnect_tracker = BeaconReconnectTracker::default();

            loop {
                interval.tick().await;
                reconnect_tracker.observe(state_for_beacon.bridge.is_connected());

                let poll_res = tokio::task::spawn_blocking(poll_wow_beacon)
                    .await
                    .unwrap_or(BeaconPollResult::NoWowWindow);

                match poll_res {
                    BeaconPollResult::Reading(reading) => {
                        let was_active = state_for_beacon
                            .beacon_active
                            .swap(true, Ordering::Relaxed);
                        let rules_fp = {
                            let cfg = state_for_beacon
                                .config
                                .lock()
                                .unwrap_or_else(|e| e.into_inner());
                            serde_json::to_string(&cfg.zone_rules).ok()
                        };
                        let bridge_reconnected = reconnect_tracker.take_pending();

                        let changed = last_reading != Some(reading)
                            || last_rules_fingerprint != rules_fp
                            || bridge_reconnected;
                        if changed {
                            last_reading = Some(reading);
                            last_rules_fingerprint = rules_fp;
                            state_for_beacon.evaluate_beacon_reading(reading);
                            state_for_beacon.emit_snapshot(&app_for_beacon);
                        } else if !was_active {
                            state_for_beacon.emit_snapshot(&app_for_beacon);
                        }
                    }
                    BeaconPollResult::WindowFoundNoBeacon | BeaconPollResult::NoWowWindow => {
                        if state_for_beacon
                            .beacon_active
                            .swap(false, Ordering::Relaxed)
                        {
                            state_for_beacon.emit_snapshot(&app_for_beacon);
                        }
                    }
                    BeaconPollResult::Unsupported => {
                        // Platform does not support native beacon polling; stop task cleanly.
                        break;
                    }
                }
            }
        });
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app_state = Arc::new(AppState::new(default_config_path()));
    let state_for_setup = app_state.clone();

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(app_state)
        .setup(move |app| {
            if let Some(window) = app.get_webview_window("main") {
                let always_on_top = state_for_setup
                    .config
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .always_on_top;
                let _ = window.set_always_on_top(always_on_top);

                #[cfg(target_os = "macos")]
                {
                    let _ = window.set_visible_on_all_workspaces(true);
                }
            }

            spawn_background_services(app.handle().clone(), state_for_setup.clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_snapshot,
            send_command,
            play_playlist,
            refresh_playlists,
            copy_pairing_code,
            get_pairing_code,
            open_tidal,
            get_config,
            save_wow_paths,
            set_zone_triggers_enabled,
            upsert_zone_rule,
            delete_zone_rule,
            import_saved_vars_rules,
            sync_saved_vars_now,
            test_zone_trigger,
            set_window_height,
            set_always_on_top,
            close_overlay
        ])
        .run(tauri::generate_context!())
        .expect("error while running Tidyfi overlay");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{ExchangeRequest, PlayerState};
    use tempfile::tempdir;

    #[test]
    fn app_state_zone_evaluation_queues_play_playlist_command() {
        let dir = tempdir().unwrap();
        let cfg_path = dir.path().join("config.json");
        let app_state = AppState::new(cfg_path.clone());

        {
            let mut cfg = app_state.config.lock().unwrap();
            cfg.upsert_zone_rule(ZoneRule {
                id: String::new(),
                match_type: ZoneMatchType::Instance,
                match_value: "409".to_string(),
                playlist_id: "pl-mc".to_string(),
                playlist_name: "Molten Core Raid".to_string(),
                playlist_url: "https://listen.tidal.com/playlist/pl-mc".to_string(),
                shuffle: true,
                enabled: true,
            })
            .unwrap();
            cfg.save(&cfg_path).unwrap();
        }

        // When disconnected, automatic zone triggers must NOT pile up stale PlayPlaylist commands.
        let disconnected_event = app_state.evaluate_zone_context(
            "ZONE_CHANGE",
            ZoneContext {
                zone_name: Some("Molten Core".to_string()),
                instance_id: Some("409".to_string()),
                ..Default::default()
            },
            false,
        );
        assert!(!disconnected_event.triggered);
        assert_eq!(
            disconnected_event.matched_rule_id.as_deref(),
            Some("instance:409")
        );

        // Connect bridge first (tab 99).
        let connect_outcome = app_state.bridge.handle_exchange(ExchangeRequest {
            tab: Some(99),
            state: Some(PlayerState {
                provider: "TIDAL".to_string(),
                ..Default::default()
            }),
        });
        assert!(connect_outcome.response.command.is_none());

        // Now zone while connected -> enqueues PlayPlaylist cleanly.
        let event = app_state.evaluate_zone_context(
            "ZONE_CHANGE",
            ZoneContext {
                zone_name: Some("Molten Core".to_string()),
                instance_id: Some("409".to_string()),
                ..Default::default()
            },
            false,
        );

        assert!(event.triggered);
        assert_eq!(event.matched_rule_id.as_deref(), Some("instance:409"));
        assert_eq!(
            event.matched_playlist_name.as_deref(),
            Some("Molten Core Raid")
        );

        let outcome = app_state.bridge.handle_exchange(ExchangeRequest {
            tab: Some(99),
            state: Some(PlayerState {
                provider: "TIDAL".to_string(),
                ..Default::default()
            }),
        });
        let cmd = outcome.response.command.expect("expected play-playlist command");
        assert_eq!(cmd.action, BridgeAction::PlayPlaylist);
        assert_eq!(cmd.playlist_id.as_deref(), Some("pl-mc"));
        assert_eq!(cmd.shuffle, Some(true));
        assert_eq!(cmd.tab, Some(99));
    }

    #[test]
    fn beacon_reconnect_tracker_captures_disconnect_while_wow_minimized() {
        let mut tracker = BeaconReconnectTracker::default();

        // Initial connect observed and consumed on first valid reading.
        tracker.observe(true);
        assert!(tracker.take_pending());
        assert!(!tracker.take_pending());

        // WoW minimized while TIDAL disconnects and later reconnects (no Reading arm runs).
        tracker.observe(false);
        tracker.observe(true);
        tracker.observe(true);

        // Restoring WoW in the same zone must still consume the pending reconnect trigger once.
        assert!(tracker.take_pending());
        assert!(!tracker.take_pending());
    }
}

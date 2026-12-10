use crate::protocol::{
    now_unix_ms, sanitize_https_url, sanitize_text, BridgeAction, BridgeCommand, ExchangeRequest,
    ExchangeResponse, PlayerState, MAX_EXCHANGE_BODY_BYTES, MAX_ID_LEN, MAX_NAME_LEN,
    STALE_AFTER_MS,
};
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use subtle::ConstantTimeEq;
use tokio::net::TcpListener;

const MAX_QUEUED_COMMANDS: usize = 32;

pub type ChangeCallback = Arc<dyn Fn(bool) + Send + Sync>;

pub fn verify_bearer_token(auth_header: Option<&str>, expected_token: &str) -> bool {
    let Some(header_val) = auth_header else {
        return false;
    };
    let trimmed = header_val.trim();
    if trimmed.len() <= 7 {
        return false;
    }
    let Some(prefix) = trimmed.get(0..7) else {
        return false;
    };
    if !prefix.eq_ignore_ascii_case("Bearer ") {
        return false;
    }
    let provided = trimmed[7..].trim();
    if provided.is_empty() || expected_token.is_empty() {
        return false;
    }
    if provided.len() != expected_token.len() {
        return false;
    }
    bool::from(provided.as_bytes().ct_eq(expected_token.as_bytes()))
}

#[derive(Debug)]
struct BridgeInner {
    token: String,
    boot_nonce: String,
    active_tab: Option<i64>,
    last_seen: Option<Instant>,
    last_seen_ms: Option<u64>,
    was_connected: bool,
    state: PlayerState,
    command_queue: VecDeque<BridgeCommand>,
    next_cmd_seq: u64,
}

#[derive(Debug, Clone)]
pub struct ExchangeOutcome {
    pub response: ExchangeResponse,
    pub state_changed: bool,
    pub playlists_updated: bool,
}

fn generate_boot_nonce() -> String {
    let mut bytes = [0u8; 4];
    if getrandom::getrandom(&mut bytes).is_ok() {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    } else {
        format!("{:08x}", now_unix_ms() & 0xffff_ffff)
    }
}

#[derive(Debug, Clone)]
pub struct BridgeSnapshot {
    pub connected: bool,
    pub stale: bool,
    pub active_tab: Option<i64>,
    pub last_seen_ms: Option<u64>,
    pub state: PlayerState,
}

pub struct BridgeCore {
    inner: Mutex<BridgeInner>,
}

impl BridgeCore {
    pub fn new(token: String) -> Self {
        Self {
            inner: Mutex::new(BridgeInner {
                token,
                boot_nonce: generate_boot_nonce(),
                active_tab: None,
                last_seen: None,
                last_seen_ms: None,
                was_connected: false,
                state: PlayerState::default(),
                command_queue: VecDeque::new(),
                next_cmd_seq: 1,
            }),
        }
    }

    pub fn verify_header(&self, auth_header: Option<&str>) -> bool {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        verify_bearer_token(auth_header, &guard.token)
    }

    pub fn handle_exchange_at(
        &self,
        req: ExchangeRequest,
        now: Instant,
        now_ms: u64,
    ) -> ExchangeOutcome {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());

        let (Some(tab), Some(raw_state)) = (req.tab, req.state) else {
            let state_changed = guard.was_connected
                || guard.active_tab.is_some()
                || guard.state != PlayerState::default();
            guard.active_tab = None;
            guard.last_seen = None;
            guard.was_connected = false;
            guard.state = PlayerState::default();
            guard.command_queue.clear();
            return ExchangeOutcome {
                response: ExchangeResponse { command: None },
                state_changed,
                playlists_updated: false,
            };
        };

        let clean_state = raw_state.sanitized();

        let playlists_updated = !clean_state.playlists.is_empty()
            && clean_state.playlists != guard.state.playlists;

        // Preserve previously reported live playlists if a fast poll omits them temporarily.
        let mut next_state = clean_state;
        if next_state.playlists.is_empty() && !guard.state.playlists.is_empty() {
            next_state.playlists = guard.state.playlists.clone();
        }

        let state_changed = !guard.was_connected
            || guard.active_tab != Some(tab)
            || guard.state != next_state;

        guard.active_tab = Some(tab);
        guard.last_seen = Some(now);
        guard.last_seen_ms = Some(now_ms);
        guard.was_connected = true;
        guard.state = next_state;

        let command = guard.command_queue.pop_front().map(|mut cmd| {
            if cmd.tab.is_none() {
                cmd.tab = Some(tab);
            }
            cmd
        });

        ExchangeOutcome {
            response: ExchangeResponse { command },
            state_changed,
            playlists_updated,
        }
    }

    pub fn handle_exchange(&self, req: ExchangeRequest) -> ExchangeOutcome {
        self.handle_exchange_at(req, Instant::now(), now_unix_ms())
    }

    pub fn enqueue_command(
        &self,
        action: BridgeAction,
        shuffle: Option<bool>,
        playlist_id: Option<String>,
        playlist_url: Option<String>,
        playlist_name: Option<String>,
    ) -> Result<BridgeCommand, String> {
        let clean_url = match playlist_url {
            Some(url) => Some(
                sanitize_https_url(Some(&url))
                    .ok_or_else(|| "Playlist URL must be a valid https:// URL".to_string())?,
            ),
            None => None,
        };
        let clean_id = playlist_id.and_then(|s| {
            let v = sanitize_text(&s, MAX_ID_LEN);
            if v.is_empty() {
                None
            } else {
                Some(v)
            }
        });
        let clean_name = playlist_name.and_then(|s| {
            let v = sanitize_text(&s, MAX_NAME_LEN);
            if v.is_empty() {
                None
            } else {
                Some(v)
            }
        });

        if action == BridgeAction::PlayPlaylist && clean_url.is_none() && clean_id.is_none() {
            return Err("play-playlist requires a playlistId or https:// playlistUrl".to_string());
        }

        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let id = format!("cmd-{}-{}", guard.boot_nonce, guard.next_cmd_seq);
        guard.next_cmd_seq = guard.next_cmd_seq.saturating_add(1);

        let now = Instant::now();
        let is_connected = guard
            .last_seen
            .map(|seen| now.saturating_duration_since(seen) <= Duration::from_millis(STALE_AFTER_MS))
            .unwrap_or(false);

        let cmd = BridgeCommand {
            id,
            action,
            tab: if is_connected { guard.active_tab } else { None },
            shuffle,
            playlist_id: clean_id,
            playlist_url: clean_url,
            playlist_name: clean_name,
        };

        // Coalesce pending PlayPlaylist commands so rapid zoning only plays the latest target.
        if action == BridgeAction::PlayPlaylist {
            guard
                .command_queue
                .retain(|existing| existing.action != BridgeAction::PlayPlaylist);
        }

        if guard.command_queue.len() >= MAX_QUEUED_COMMANDS {
            guard.command_queue.pop_front();
        }
        guard.command_queue.push_back(cmd.clone());
        Ok(cmd)
    }

    pub fn snapshot_at(&self, now: Instant) -> BridgeSnapshot {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let connected = guard
            .last_seen
            .map(|seen| now.saturating_duration_since(seen) <= Duration::from_millis(STALE_AFTER_MS))
            .unwrap_or(false);
        let stale = guard.last_seen.is_some() && !connected;

        BridgeSnapshot {
            connected,
            stale,
            active_tab: if connected { guard.active_tab } else { None },
            last_seen_ms: guard.last_seen_ms,
            state: if connected {
                guard.state.clone()
            } else {
                PlayerState::default()
            },
        }
    }

    pub fn snapshot(&self) -> BridgeSnapshot {
        self.snapshot_at(Instant::now())
    }

    pub fn is_connected(&self) -> bool {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .last_seen
            .map(|seen| Instant::now().saturating_duration_since(seen) <= Duration::from_millis(STALE_AFTER_MS))
            .unwrap_or(false)
    }

    pub fn active_playlist_id(&self) -> Option<String> {
        let snap = self.snapshot();
        if snap.connected && snap.state.playing {
            snap.state.active_playlist_id
        } else {
            None
        }
    }

    /// Returns `true` if the bridge just transitioned from connected to stale/disconnected.
    pub fn check_staleness_transition_at(&self, now: Instant) -> bool {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let connected = guard
            .last_seen
            .map(|seen| now.saturating_duration_since(seen) <= Duration::from_millis(STALE_AFTER_MS))
            .unwrap_or(false);
        if guard.was_connected && !connected {
            guard.was_connected = false;
            guard.active_tab = None;
            guard.command_queue.clear();
            true
        } else {
            false
        }
    }

    pub fn check_staleness_transition(&self) -> bool {
        self.check_staleness_transition_at(Instant::now())
    }
}

#[derive(Clone)]
struct HttpState {
    core: Arc<BridgeCore>,
    on_change: Option<ChangeCallback>,
}

fn with_cors_headers(mut resp: Response) -> Response {
    let headers = resp.headers_mut();
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        HeaderValue::from_static("*"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("Authorization, Content-Type"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("POST, GET, OPTIONS"),
    );
    resp
}

async fn health_handler() -> Response {
    with_cors_headers(
        (
            StatusCode::OK,
            Json(serde_json::json!({
                "ok": true,
                "service": "tidyfi-bridge"
            })),
        )
            .into_response(),
    )
}

async fn options_handler() -> Response {
    with_cors_headers(StatusCode::NO_CONTENT.into_response())
}

async fn exchange_handler(
    State(state): State<HttpState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let auth = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok());

    if !state.core.verify_header(auth) {
        return with_cors_headers(
            (
                StatusCode::UNAUTHORIZED,
                Json(serde_json::json!({ "error": "Unauthorized" })),
            )
                .into_response(),
        );
    }

    let req: ExchangeRequest = match serde_json::from_slice(&body) {
        Ok(parsed) => parsed,
        Err(_) => {
            return with_cors_headers(
                (
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({ "error": "Invalid JSON payload" })),
                )
                    .into_response(),
            );
        }
    };

    let outcome = state.core.handle_exchange(req);
    if outcome.state_changed || outcome.playlists_updated {
        if let Some(cb) = &state.on_change {
            cb(outcome.playlists_updated);
        }
    }

    with_cors_headers((StatusCode::OK, Json(outcome.response)).into_response())
}

pub fn build_router(core: Arc<BridgeCore>, on_change: Option<ChangeCallback>) -> Router {
    let http_state = HttpState { core, on_change };
    Router::new()
        .route("/health", get(health_handler))
        .route("/exchange", post(exchange_handler).options(options_handler))
        .layer(DefaultBodyLimit::max(MAX_EXCHANGE_BODY_BYTES))
        .with_state(http_state)
}

pub async fn start_bridge_server(
    addr: SocketAddr,
    core: Arc<BridgeCore>,
    on_change: Option<ChangeCallback>,
) -> Result<SocketAddr, String> {
    let listener = TcpListener::bind(addr)
        .await
        .map_err(|e| format!("Failed to bind Tidyfi bridge on {addr}: {e}"))?;
    let bound_addr = listener
        .local_addr()
        .map_err(|e| format!("Failed to read bound bridge address: {e}"))?;
    let router = build_router(core, on_change);

    tokio::spawn(async move {
        if let Err(err) = axum::serve(listener, router).await {
            eprintln!("Tidyfi bridge server stopped: {err}");
        }
    });

    Ok(bound_addr)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::PlaylistItem;

    #[test]
    fn bearer_auth_constant_time_checks() {
        let token = "0123456789abcdef0123456789abcdef0123456789abcdef";
        assert!(verify_bearer_token(Some(&format!("Bearer {token}")), token));
        assert!(verify_bearer_token(Some(&format!("bearer {token}")), token));
        assert!(!verify_bearer_token(None, token));
        assert!(!verify_bearer_token(Some("Basic abc"), token));
        assert!(!verify_bearer_token(
            Some("Bearer 0123456789abcdef0123456789abcdef0123456789abcdee"),
            token
        ));
        assert!(!verify_bearer_token(Some("Bearer short"), token));
    }

    #[test]
    fn staleness_expires_after_4500ms_and_clears_queue_and_active_tab() {
        let core = BridgeCore::new("a".repeat(48));
        let t0 = Instant::now();
        let req = ExchangeRequest {
            tab: Some(7),
            state: Some(PlayerState {
                provider: "TIDAL".to_string(),
                title: "Elwynn Forest".to_string(),
                playing: true,
                ..Default::default()
            }),
        };
        let first = core.handle_exchange_at(req.clone(), t0, 1000);
        assert!(first.state_changed);
        // Identical poll should not trigger redundant UI change callbacks.
        let second = core.handle_exchange_at(req, t0 + Duration::from_millis(900), 1900);
        assert!(!second.state_changed);
        assert!(!second.playlists_updated);
        assert!(core.snapshot_at(t0 + Duration::from_millis(4000)).connected);

        let cmd = core
            .enqueue_command(BridgeAction::Toggle, None, None, None, None)
            .unwrap();
        // Command IDs include a per-boot nonce to avoid browser session collisions.
        assert!(cmd.id.starts_with("cmd-"));
        assert_eq!(cmd.id.split('-').count(), 3);

        let after = t0 + Duration::from_millis(900 + 4501);
        let snap = core.snapshot_at(after);
        assert!(!snap.connected);
        assert!(snap.stale);
        assert!(core.check_staleness_transition_at(after));
        assert!(core.snapshot_at(after).active_tab.is_none());
        // Second call returns false since transition already occurred.
        assert!(!core.check_staleness_transition_at(after));
    }

    async fn oneshot_post(
        router: &Router,
        auth: Option<&str>,
        body: String,
    ) -> (StatusCode, String) {
        use axum::body::Body;
        use axum::http::Request;
        use http_body_util::BodyExt;
        use tower::ServiceExt;

        let mut builder = Request::builder()
            .method("POST")
            .uri("/exchange")
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(a) = auth {
            builder = builder.header(header::AUTHORIZATION, a);
        }
        let req = builder.body(Body::from(body)).unwrap();
        let resp = router.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        (status, String::from_utf8_lossy(&bytes).into_owned())
    }

    #[tokio::test]
    async fn http_exchange_enforces_auth_and_delivers_queued_command() {
        let token = "fedcba9876543210fedcba9876543210fedcba9876543210".to_string();
        let core = Arc::new(BridgeCore::new(token.clone()));
        let router = build_router(core.clone(), None);

        let payload = serde_json::json!({
            "tab": 123,
            "state": {
                "provider": "TIDAL",
                "title": "Stormwind Theme",
                "artist": "Jason Hayes",
                "albumArt": "https://resources.tidal.com/images/test/320x320.jpg",
                "playing": true,
                "shuffle": false,
                "toggle": true,
                "prev": true,
                "next": true,
                "canShuffle": true,
                "activePlaylistId": "pl-stormwind",
                "playlists": [
                    {
                        "id": "pl-stormwind",
                        "name": "Chill Azeroth",
                        "url": "https://listen.tidal.com/playlist/pl-stormwind",
                        "artwork": "https://resources.tidal.com/images/pl.jpg"
                    }
                ]
            }
        })
        .to_string();

        // Missing auth with malformed/empty payload -> still 401 BEFORE JSON parsing
        let (status, _) = oneshot_post(&router, None, "{not-json".to_string()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);

        // Paired extension with no TIDAL tab open ({"tab":null,"state":null}) -> 200 OK
        let (status, body) = oneshot_post(
            &router,
            Some(&format!("Bearer {token}")),
            r#"{"tab":null,"state":null}"#.to_string(),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let empty_resp: ExchangeResponse = serde_json::from_str(&body).unwrap();
        assert!(empty_resp.command.is_none());
        assert!(!core.snapshot().connected);

        // Missing auth -> 401
        let (status, _) = oneshot_post(&router, None, payload.clone()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);

        // Wrong auth -> 401
        let (status, _) = oneshot_post(&router, Some("Bearer wrong"), payload.clone()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);

        // Enqueue play-playlist command
        core.enqueue_command(
            BridgeAction::PlayPlaylist,
            Some(true),
            Some("pl-raid".to_string()),
            Some("https://listen.tidal.com/playlist/pl-raid".to_string()),
            Some("Molten Core".to_string()),
        )
        .unwrap();

        // Valid auth -> 200 with queued command
        let (status, body) =
            oneshot_post(&router, Some(&format!("Bearer {token}")), payload.clone()).await;
        assert_eq!(status, StatusCode::OK);
        let parsed: ExchangeResponse = serde_json::from_str(&body).unwrap();
        let cmd = parsed.command.expect("expected queued command");
        assert_eq!(cmd.action, BridgeAction::PlayPlaylist);
        assert_eq!(cmd.tab, Some(123));
        assert_eq!(cmd.shuffle, Some(true));
        assert_eq!(cmd.playlist_id.as_deref(), Some("pl-raid"));

        // Next exchange returns null command and snapshot reflects state
        let (status, body) =
            oneshot_post(&router, Some(&format!("Bearer {token}")), payload).await;
        assert_eq!(status, StatusCode::OK);
        let parsed: ExchangeResponse = serde_json::from_str(&body).unwrap();
        assert!(parsed.command.is_none());

        let snap = core.snapshot();
        assert!(snap.connected);
        assert_eq!(snap.state.title, "Stormwind Theme");
        assert_eq!(
            snap.state.playlists,
            vec![PlaylistItem {
                id: "pl-stormwind".to_string(),
                name: "Chill Azeroth".to_string(),
                url: "https://listen.tidal.com/playlist/pl-stormwind".to_string(),
                artwork: Some("https://resources.tidal.com/images/pl.jpg".to_string()),
            }]
        );
    }

    #[tokio::test]
    async fn http_exchange_accepts_large_playlist_payload_and_enforces_256kb_limit() {
        let token = "abcdef0123456789abcdef0123456789abcdef0123456789".to_string();
        let core = Arc::new(BridgeCore::new(token.clone()));
        let router = build_router(core.clone(), None);

        let playlists: Vec<PlaylistItem> = (0..180)
            .map(|i| PlaylistItem {
                id: format!("uuid-{i:04}"),
                name: format!("Azeroth Playlist Number {i}"),
                url: format!("https://listen.tidal.com/playlist/uuid-{i:04}"),
                artwork: Some(format!("https://resources.tidal.com/images/{i}/320x320.jpg")),
            })
            .collect();

        let payload = serde_json::to_string(&ExchangeRequest {
            tab: Some(55),
            state: Some(PlayerState {
                provider: "TIDAL".to_string(),
                title: "Ironforge".to_string(),
                playlists,
                ..Default::default()
            }),
        })
        .unwrap();
        assert!(payload.len() > 20_000 && payload.len() < MAX_EXCHANGE_BODY_BYTES);

        let (status, _) = oneshot_post(&router, Some(&format!("Bearer {token}")), payload).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(core.snapshot().state.playlists.len(), 180);

        // Payload exceeding 256 KB must be rejected with 413 Payload Too Large.
        let oversized = format!(
            "{{\"tab\":55,\"state\":{{\"title\":\"{}\"}}}}",
            "x".repeat(MAX_EXCHANGE_BODY_BYTES + 1024)
        );
        let (status, _) = oneshot_post(&router, Some(&format!("Bearer {token}")), oversized).await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    }

    #[test]
    fn active_playlist_id_requires_active_playback() {
        let core = BridgeCore::new("b".repeat(48));
        let t0 = Instant::now();

        core.handle_exchange_at(
            ExchangeRequest {
                tab: Some(9),
                state: Some(PlayerState {
                    provider: "TIDAL".to_string(),
                    playing: false,
                    active_playlist_id: Some("pl-gago".to_string()),
                    ..Default::default()
                }),
            },
            t0,
            1000,
        );
        assert_eq!(core.active_playlist_id(), None);

        core.handle_exchange_at(
            ExchangeRequest {
                tab: Some(9),
                state: Some(PlayerState {
                    provider: "TIDAL".to_string(),
                    playing: true,
                    active_playlist_id: Some("pl-gago".to_string()),
                    ..Default::default()
                }),
            },
            t0 + Duration::from_millis(500),
            1500,
        );
        assert_eq!(core.active_playlist_id().as_deref(), Some("pl-gago"));
    }
}

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::time::{SystemTime, UNIX_EPOCH};

pub const BRIDGE_ADDR: &str = "127.0.0.1:41627";
pub const MAX_EXCHANGE_BODY_BYTES: usize = 256 * 1024;
pub const STALE_AFTER_MS: u64 = 4500;
pub const MAX_PLAYLISTS: usize = 500;
pub const PAIRING_TOKEN_HEX_LEN: usize = 48;

pub const MAX_PROVIDER_LEN: usize = 64;
pub const MAX_TITLE_LEN: usize = 256;
pub const MAX_ARTIST_LEN: usize = 256;
pub const MAX_ID_LEN: usize = 128;
pub const MAX_NAME_LEN: usize = 256;
pub const MAX_URL_LEN: usize = 1024;
pub const MAX_RULE_VALUE_LEN: usize = 160;

pub fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn sanitize_text(input: &str, max_len: usize) -> String {
    let mut cleaned = String::with_capacity(input.len().min(max_len));
    let mut last_was_space = false;

    for ch in input.trim().chars() {
        let normalized = if ch.is_control() { ' ' } else { ch };
        if normalized.is_whitespace() {
            if !last_was_space {
                cleaned.push(' ');
                last_was_space = true;
            }
        } else {
            cleaned.push(normalized);
            last_was_space = false;
        }
        if cleaned.len() >= max_len {
            break;
        }
    }

    // Ensure final length respects max_len on a valid UTF-8 char boundary.
    while cleaned.len() > max_len {
        cleaned.pop();
    }

    cleaned.trim().to_string()
}

pub fn sanitize_optional_text(input: Option<&str>, max_len: usize) -> Option<String> {
    let val = sanitize_text(input?, max_len);
    if val.is_empty() {
        None
    } else {
        Some(val)
    }
}

/// Strictly accepts only well-formed `https://` URLs within length bounds.
pub fn sanitize_https_url(input: Option<&str>) -> Option<String> {
    let raw = input?.trim();
    if raw.is_empty() || raw.len() > MAX_URL_LEN {
        return None;
    }
    if raw.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }

    let prefix = raw.get(0..8)?;
    if !prefix.eq_ignore_ascii_case("https://") {
        return None;
    }

    let rest = &raw[8..];
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    if authority.is_empty() || authority.contains('@') || authority.starts_with('.') {
        return None;
    }

    let host = authority.split(':').next().unwrap_or("");
    if host.is_empty() {
        return None;
    }

    Some(format!("https://{rest}"))
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistItem {
    pub id: String,
    pub name: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artwork: Option<String>,
}

impl PlaylistItem {
    pub fn sanitized(&self) -> Option<Self> {
        let id = sanitize_text(&self.id, MAX_ID_LEN);
        let name = sanitize_text(&self.name, MAX_NAME_LEN);
        let url = sanitize_https_url(Some(&self.url))?;
        if id.is_empty() || name.is_empty() {
            return None;
        }
        let artwork = sanitize_https_url(self.artwork.as_deref());
        Some(Self {
            id,
            name,
            url,
            artwork,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct PlayerState {
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album_art: Option<String>,
    #[serde(default)]
    pub playing: bool,
    #[serde(default)]
    pub shuffle: bool,
    #[serde(default)]
    pub toggle: bool,
    #[serde(default)]
    pub prev: bool,
    #[serde(default)]
    pub next: bool,
    #[serde(default)]
    pub can_shuffle: bool,
    #[serde(default)]
    pub active_playlist_id: Option<String>,
    #[serde(default)]
    pub playlists: Vec<PlaylistItem>,
}

impl PlayerState {
    pub fn sanitized(&self) -> Self {
        let mut seen_ids = HashSet::new();
        let mut playlists = Vec::with_capacity(self.playlists.len().min(MAX_PLAYLISTS));
        for item in &self.playlists {
            if playlists.len() >= MAX_PLAYLISTS {
                break;
            }
            if let Some(clean) = item.sanitized() {
                if seen_ids.insert(clean.id.clone()) {
                    playlists.push(clean);
                }
            }
        }

        Self {
            provider: sanitize_text(&self.provider, MAX_PROVIDER_LEN),
            title: sanitize_text(&self.title, MAX_TITLE_LEN),
            artist: sanitize_text(&self.artist, MAX_ARTIST_LEN),
            album_art: sanitize_https_url(self.album_art.as_deref()),
            playing: self.playing,
            shuffle: self.shuffle,
            toggle: self.toggle,
            prev: self.prev,
            next: self.next,
            can_shuffle: self.can_shuffle,
            active_playlist_id: sanitize_optional_text(
                self.active_playlist_id.as_deref(),
                MAX_ID_LEN,
            ),
            playlists,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExchangeRequest {
    #[serde(default)]
    pub tab: Option<i64>,
    #[serde(default)]
    pub state: Option<PlayerState>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum BridgeAction {
    Toggle,
    Prev,
    Next,
    Shuffle,
    PlayPlaylist,
    RefreshPlaylists,
}

impl BridgeAction {
    pub fn from_str_name(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "toggle" => Some(Self::Toggle),
            "prev" => Some(Self::Prev),
            "next" => Some(Self::Next),
            "shuffle" => Some(Self::Shuffle),
            "play-playlist" => Some(Self::PlayPlaylist),
            "refresh-playlists" => Some(Self::RefreshPlaylists),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BridgeCommand {
    pub id: String,
    pub action: BridgeAction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shuffle: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playlist_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playlist_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playlist_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExchangeResponse {
    pub command: Option<BridgeCommand>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum ZoneMatchType {
    Zone,
    Subzone,
    Map,
    Instance,
}

impl ZoneMatchType {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Zone => "zone",
            Self::Subzone => "subzone",
            Self::Map => "map",
            Self::Instance => "instance",
        }
    }

    pub fn from_str_name(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "zone" => Some(Self::Zone),
            "subzone" => Some(Self::Subzone),
            "map" => Some(Self::Map),
            "instance" => Some(Self::Instance),
            _ => None,
        }
    }
}

pub fn canonical_rule_id(match_type: ZoneMatchType, match_value: &str) -> String {
    format!(
        "{}:{}",
        match_type.as_str(),
        sanitize_text(match_value, MAX_RULE_VALUE_LEN).to_lowercase()
    )
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ZoneRule {
    pub id: String,
    pub match_type: ZoneMatchType,
    pub match_value: String,
    pub playlist_id: String,
    pub playlist_name: String,
    pub playlist_url: String,
    #[serde(default)]
    pub shuffle: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl ZoneRule {
    pub fn sanitized(&self) -> Option<Self> {
        let match_value = sanitize_text(&self.match_value, MAX_RULE_VALUE_LEN);
        let playlist_id = sanitize_text(&self.playlist_id, MAX_ID_LEN);
        let playlist_name = sanitize_text(&self.playlist_name, MAX_NAME_LEN);
        let playlist_url = sanitize_https_url(Some(&self.playlist_url))?;
        if match_value.is_empty() || playlist_id.is_empty() || playlist_name.is_empty() {
            return None;
        }
        let id = canonical_rule_id(self.match_type, &match_value);
        Some(Self {
            id,
            match_type: self.match_type,
            match_value,
            playlist_id,
            playlist_name,
            playlist_url,
            shuffle: self.shuffle,
            enabled: self.enabled,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LastZoneEvent {
    pub kind: String,
    pub zone_name: Option<String>,
    pub instance_id: Option<String>,
    pub map_id: Option<String>,
    pub subzone_name: Option<String>,
    pub matched_rule_id: Option<String>,
    pub matched_playlist_name: Option<String>,
    pub triggered: bool,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlaySnapshot {
    pub connected: bool,
    pub stale: bool,
    pub active_tab: Option<i64>,
    pub last_seen_ms: Option<u64>,
    pub state: PlayerState,
    pub playlists: Vec<PlaylistItem>,
    pub bridge_address: String,
    pub bridge_ready: bool,
    pub bridge_error: Option<String>,
    pub zone_triggers_enabled: bool,
    pub always_on_top: bool,
    pub last_zone: Option<LastZoneEvent>,
    pub watcher_file: Option<String>,
    pub zone_rules: Vec<ZoneRule>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_https_url_allows_only_https() {
        assert_eq!(
            sanitize_https_url(Some("https://listen.tidal.com/playlist/abc-123")),
            Some("https://listen.tidal.com/playlist/abc-123".to_string())
        );
        assert_eq!(
            sanitize_https_url(Some("HTTPS://resources.tidal.com/images/a.jpg")),
            Some("https://resources.tidal.com/images/a.jpg".to_string())
        );
        assert_eq!(sanitize_https_url(Some("http://listen.tidal.com/")), None);
        assert_eq!(sanitize_https_url(Some("javascript:alert(1)")), None);
        assert_eq!(sanitize_https_url(Some("file:///etc/passwd")), None);
        assert_eq!(sanitize_https_url(Some("https://evil@listen.tidal.com/")), None);
        assert_eq!(sanitize_https_url(Some("https://listen.tidal.com/a b")), None);
        assert_eq!(sanitize_https_url(Some("https://")), None);
    }

    #[test]
    fn sanitize_player_state_strips_bad_urls_and_bounds_strings() {
        let long_title = "A".repeat(400);
        let state = PlayerState {
            provider: "TIDAL\r\n".to_string(),
            title: long_title,
            artist: "  Artist\tName  ".to_string(),
            album_art: Some("javascript:alert(1)".to_string()),
            playing: true,
            shuffle: true,
            toggle: true,
            prev: true,
            next: true,
            can_shuffle: true,
            active_playlist_id: Some("pl-1".to_string()),
            playlists: vec![
                PlaylistItem {
                    id: "pl-1".to_string(),
                    name: "Raid Night".to_string(),
                    url: "https://listen.tidal.com/playlist/pl-1".to_string(),
                    artwork: Some("https://resources.tidal.com/art.jpg".to_string()),
                },
                PlaylistItem {
                    id: "pl-bad".to_string(),
                    name: "Bad URL".to_string(),
                    url: "http://insecure.example/pl".to_string(),
                    artwork: None,
                },
                PlaylistItem {
                    id: "pl-1".to_string(),
                    name: "Duplicate ID".to_string(),
                    url: "https://listen.tidal.com/playlist/pl-1-dup".to_string(),
                    artwork: None,
                },
            ],
        };

        let clean = state.sanitized();
        assert_eq!(clean.provider, "TIDAL");
        assert_eq!(clean.title.len(), MAX_TITLE_LEN);
        assert_eq!(clean.artist, "Artist Name");
        assert_eq!(clean.album_art, None);
        assert_eq!(clean.playlists.len(), 1);
        assert_eq!(clean.playlists[0].id, "pl-1");
    }

    #[test]
    fn bridge_action_serializes_kebab_case() {
        let cmd = BridgeCommand {
            id: "cmd-1".to_string(),
            action: BridgeAction::PlayPlaylist,
            tab: Some(42),
            shuffle: Some(true),
            playlist_id: Some("abc".to_string()),
            playlist_url: Some("https://listen.tidal.com/playlist/abc".to_string()),
            playlist_name: Some("Azeroth".to_string()),
        };
        let json = serde_json::to_string(&cmd).unwrap();
        assert!(json.contains("\"action\":\"play-playlist\""));
        assert!(json.contains("\"playlistId\":\"abc\""));
        assert!(json.contains("\"playlistUrl\":\"https://listen.tidal.com/playlist/abc\""));
    }
}

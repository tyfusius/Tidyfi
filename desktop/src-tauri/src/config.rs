use crate::protocol::{PlaylistItem, ZoneRule, PAIRING_TOKEN_HEX_LEN};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

fn default_schema_version() -> u32 {
    1
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TidyfiConfig {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub pairing_token: String,
    #[serde(default)]
    pub wow_logs_dir: Option<String>,
    #[serde(default)]
    pub wow_saved_vars_path: Option<String>,
    #[serde(default)]
    pub zone_rules: Vec<ZoneRule>,
    #[serde(default = "default_true")]
    pub zone_triggers_enabled: bool,
    #[serde(default = "default_true")]
    pub always_on_top: bool,
    #[serde(default)]
    pub last_known_playlists: Vec<PlaylistItem>,
}

impl Default for TidyfiConfig {
    fn default() -> Self {
        Self {
            schema_version: 1,
            pairing_token: generate_pairing_token(),
            wow_logs_dir: None,
            wow_saved_vars_path: None,
            zone_rules: Vec::new(),
            zone_triggers_enabled: true,
            always_on_top: true,
            last_known_playlists: Vec::new(),
        }
    }
}

pub fn generate_pairing_token() -> String {
    let mut bytes = [0u8; PAIRING_TOKEN_HEX_LEN / 2];
    if getrandom::getrandom(&mut bytes).is_err() {
        // Extremely unlikely fallback if OS CSPRNG fails; still produces 48 hex chars.
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0x9e37_79b9_7f4a_7c15);
        for (idx, b) in bytes.iter_mut().enumerate() {
            *b = ((seed >> ((idx % 16) * 4)) as u8) ^ ((idx as u8).wrapping_mul(37));
        }
    }
    let mut hex = String::with_capacity(PAIRING_TOKEN_HEX_LEN);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

pub fn is_valid_pairing_token(token: &str) -> bool {
    token.len() == PAIRING_TOKEN_HEX_LEN
        && token
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f' | b'A'..=b'F'))
}

pub fn default_config_path() -> PathBuf {
    if let Some(dirs) = ProjectDirs::from("com", "tyfusius", "Tidyfi") {
        return dirs.config_dir().join("config.json");
    }
    std::env::temp_dir().join("tidyfi-config.json")
}

impl TidyfiConfig {
    pub fn load_or_create(path: &Path) -> Self {
        let mut config = match fs::read_to_string(path) {
            Ok(raw) => serde_json::from_str::<TidyfiConfig>(&raw).unwrap_or_default(),
            Err(_) => Self::default(),
        };

        let mut needs_save = !path.exists();
        if !is_valid_pairing_token(&config.pairing_token) {
            config.pairing_token = generate_pairing_token();
            needs_save = true;
        }
        config.schema_version = 1;
        config.wow_logs_dir = normalize_optional_path(config.wow_logs_dir.as_deref());
        config.wow_saved_vars_path = normalize_optional_path(config.wow_saved_vars_path.as_deref());

        let sanitized_rules: Vec<ZoneRule> = config
            .zone_rules
            .iter()
            .filter_map(ZoneRule::sanitized)
            .collect();
        config.zone_rules = sanitized_rules;

        let sanitized_playlists: Vec<PlaylistItem> = config
            .last_known_playlists
            .iter()
            .filter_map(PlaylistItem::sanitized)
            .collect();
        config.last_known_playlists = sanitized_playlists;

        if needs_save {
            let _ = config.save(path);
        }

        config
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create config directory: {e}"))?;
        }
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize config: {e}"))?;
        atomic_write_file(path, json.as_bytes())
    }

    pub fn upsert_zone_rule(&mut self, rule: ZoneRule) -> Result<ZoneRule, String> {
        let clean = rule
            .sanitized()
            .ok_or_else(|| "Zone rule requires a valid match value, playlist name, and https:// playlist URL".to_string())?;
        if let Some(existing) = self.zone_rules.iter_mut().find(|r| r.id == clean.id) {
            *existing = clean.clone();
        } else {
            self.zone_rules.push(clean.clone());
            self.zone_rules.sort_by(|a, b| a.id.cmp(&b.id));
        }
        Ok(clean)
    }

    pub fn delete_zone_rule(&mut self, rule_id: &str) -> bool {
        let before = self.zone_rules.len();
        self.zone_rules.retain(|r| r.id != rule_id);
        self.zone_rules.len() != before
    }

    pub fn merge_zone_rules(&mut self, incoming: Vec<ZoneRule>) -> usize {
        let mut count = 0;
        for rule in incoming {
            if self.upsert_zone_rule(rule).is_ok() {
                count += 1;
            }
        }
        count
    }
}

pub fn normalize_optional_path(value: Option<&str>) -> Option<String> {
    let trimmed = value?.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

pub fn atomic_write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "Target file has no parent directory".to_string())?;
    fs::create_dir_all(parent)
        .map_err(|e| format!("Failed to create directory {}: {e}", parent.display()))?;

    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("tidyfi");
    let pid = std::process::id();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp_path = parent.join(format!(".{file_name}.{pid}.{nanos}.tmp"));

    fs::write(&tmp_path, bytes)
        .map_err(|e| format!("Failed to write temp file {}: {e}", tmp_path.display()))?;

    if let Err(err) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("Failed to replace {}: {err}", path.display()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::ZoneMatchType;
    use tempfile::tempdir;

    #[test]
    fn generates_valid_48_hex_pairing_token() {
        let t1 = generate_pairing_token();
        let t2 = generate_pairing_token();
        assert_eq!(t1.len(), 48);
        assert!(is_valid_pairing_token(&t1));
        assert_ne!(t1, t2);
    }

    #[test]
    fn load_save_round_trip_and_rule_upsert() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("config.json");

        let mut cfg = TidyfiConfig::load_or_create(&path);
        assert!(path.exists());
        assert!(is_valid_pairing_token(&cfg.pairing_token));

        let saved_token = cfg.pairing_token.clone();
        let rule = ZoneRule {
            id: String::new(),
            match_type: ZoneMatchType::Zone,
            match_value: "Stormwind City".to_string(),
            playlist_id: "pl-1".to_string(),
            playlist_name: "Chill Azeroth".to_string(),
            playlist_url: "https://listen.tidal.com/playlist/pl-1".to_string(),
            shuffle: true,
            enabled: true,
        };
        let inserted = cfg.upsert_zone_rule(rule).unwrap();
        assert_eq!(inserted.id, "zone:stormwind city");
        cfg.wow_logs_dir = Some("/wow/Logs".to_string());
        cfg.save(&path).unwrap();

        let reloaded = TidyfiConfig::load_or_create(&path);
        assert_eq!(reloaded.pairing_token, saved_token);
        assert_eq!(reloaded.wow_logs_dir.as_deref(), Some("/wow/Logs"));
        assert_eq!(reloaded.zone_rules.len(), 1);
        assert_eq!(reloaded.zone_rules[0].playlist_name, "Chill Azeroth");
    }
}

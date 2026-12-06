use crate::protocol::{ZoneMatchType, ZoneRule};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

pub const DEFAULT_DEBOUNCE_SECS: u64 = 5;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedLogEvent {
    ZoneChange {
        instance_id: String,
        zone_name: String,
        difficulty_id: Option<String>,
    },
    MapChange {
        map_id: String,
        map_name: String,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZoneContext {
    pub zone_name: Option<String>,
    pub subzone_name: Option<String>,
    pub map_id: Option<String>,
    pub instance_id: Option<String>,
}

impl ParsedLogEvent {
    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::ZoneChange { .. } => "ZONE_CHANGE",
            Self::MapChange { .. } => "MAP_CHANGE",
        }
    }

    pub fn to_zone_context(&self) -> ZoneContext {
        match self {
            Self::ZoneChange {
                instance_id,
                zone_name,
                ..
            } => ZoneContext {
                zone_name: non_empty(zone_name),
                subzone_name: None,
                map_id: None,
                instance_id: non_empty(instance_id),
            },
            Self::MapChange { map_id, map_name } => ZoneContext {
                zone_name: non_empty(map_name),
                subzone_name: None,
                map_id: non_empty(map_id),
                instance_id: None,
            },
        }
    }
}

fn non_empty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Splits a WoW combat log CSV payload while respecting double-quoted strings
/// (including commas inside quoted zone names and escaped quotes).
pub fn split_combat_log_fields(payload: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut chars = payload.chars().peekable();
    let mut in_quotes = false;

    while let Some(ch) = chars.next() {
        if in_quotes {
            match ch {
                '\\' => {
                    if let Some(next) = chars.next() {
                        current.push(next);
                    }
                }
                '"' => {
                    if matches!(chars.peek(), Some('"')) {
                        chars.next();
                        current.push('"');
                    } else {
                        in_quotes = false;
                    }
                }
                _ => current.push(ch),
            }
        } else {
            match ch {
                '"' => in_quotes = true,
                ',' => {
                    fields.push(current.trim().to_string());
                    current.clear();
                }
                _ => current.push(ch),
            }
        }
    }
    fields.push(current.trim().to_string());
    fields
}

/// Parses a single WoW combat log line for `ZONE_CHANGE` or `MAP_CHANGE`.
pub fn parse_combat_log_line(line: &str) -> Option<ParsedLogEvent> {
    let trimmed = line.trim_end_matches(['\r', '\n']).trim();
    if trimmed.is_empty() {
        return None;
    }

    // Standard WoW combat log lines separate timestamp and event with two spaces.
    let payload = if let Some(idx) = trimmed.find("  ") {
        trimmed[idx + 2..].trim_start()
    } else if let Some(idx) = trimmed.find("ZONE_CHANGE,") {
        &trimmed[idx..]
    } else if let Some(idx) = trimmed.find("MAP_CHANGE,") {
        &trimmed[idx..]
    } else {
        trimmed
    };

    if payload.starts_with("ZONE_CHANGE,") {
        let fields = split_combat_log_fields(payload);
        if fields.len() < 3 {
            return None;
        }
        let instance_id = fields[1].trim().to_string();
        let zone_name = fields[2].trim().to_string();
        let difficulty_id = fields.get(3).and_then(|s| non_empty(s));
        if instance_id.is_empty() && zone_name.is_empty() {
            return None;
        }
        return Some(ParsedLogEvent::ZoneChange {
            instance_id,
            zone_name,
            difficulty_id,
        });
    }

    if payload.starts_with("MAP_CHANGE,") {
        let fields = split_combat_log_fields(payload);
        if fields.len() < 3 {
            return None;
        }
        let map_id = fields[1].trim().to_string();
        let map_name = fields[2].trim().to_string();
        if map_id.is_empty() && map_name.is_empty() {
            return None;
        }
        return Some(ParsedLogEvent::MapChange { map_id, map_name });
    }

    None
}

/// Matches a zone context against saved rules with priority:
/// `instance` > `map` > `subzone` > `zone (matching subzone)` > `zone`.
pub fn match_zone_rule<'a>(ctx: &ZoneContext, rules: &'a [ZoneRule]) -> Option<&'a ZoneRule> {
    let priority_checks: [(ZoneMatchType, Option<&str>); 5] = [
        (ZoneMatchType::Instance, ctx.instance_id.as_deref()),
        (ZoneMatchType::Map, ctx.map_id.as_deref()),
        (ZoneMatchType::Subzone, ctx.subzone_name.as_deref()),
        (ZoneMatchType::Zone, ctx.subzone_name.as_deref()),
        (ZoneMatchType::Zone, ctx.zone_name.as_deref()),
    ];

    for (match_type, candidate_opt) in priority_checks {
        let Some(candidate) = candidate_opt.map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        for rule in rules {
            if !rule.enabled || rule.match_type != match_type {
                continue;
            }
            if rule.playlist_url.trim().is_empty() {
                continue;
            }
            let target = rule.match_value.trim();
            if target.is_empty() {
                continue;
            }
            if target.eq_ignore_ascii_case(candidate) {
                return Some(rule);
            }
        }
    }

    None
}

#[derive(Debug)]
pub struct TriggerDebouncer {
    last_playlist_id: Option<String>,
    last_triggered_at: Option<Instant>,
    window: Duration,
}

impl Default for TriggerDebouncer {
    fn default() -> Self {
        Self::new(Duration::from_secs(DEFAULT_DEBOUNCE_SECS))
    }
}

impl TriggerDebouncer {
    pub fn new(window: Duration) -> Self {
        Self {
            last_playlist_id: None,
            last_triggered_at: None,
            window,
        }
    }

    pub fn should_trigger(
        &mut self,
        playlist_id: &str,
        active_playlist_id: Option<&str>,
        now: Instant,
    ) -> bool {
        if active_playlist_id
            .map(|active| active.eq_ignore_ascii_case(playlist_id))
            .unwrap_or(false)
        {
            return false;
        }

        if let (Some(prev_id), Some(prev_time)) =
            (self.last_playlist_id.as_deref(), self.last_triggered_at)
        {
            if prev_id.eq_ignore_ascii_case(playlist_id)
                && now.saturating_duration_since(prev_time) < self.window
            {
                return false;
            }
        }

        self.last_playlist_id = Some(playlist_id.to_string());
        self.last_triggered_at = Some(now);
        true
    }
}

pub fn find_newest_combat_log(logs_dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(logs_dir).ok()?;
    let mut best: Option<(SystemTime, String, PathBuf)> = None;

    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        if !lower.starts_with("wowcombatlog") || !lower.ends_with(".txt") {
            continue;
        }
        let modified = entry
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        let candidate = (modified, lower, path);
        match &best {
            None => best = Some(candidate),
            Some(existing) => {
                if candidate.0 > existing.0
                    || (candidate.0 == existing.0 && candidate.1 > existing.1)
                {
                    best = Some(candidate);
                }
            }
        }
    }

    best.map(|(_, _, p)| p)
}

#[derive(Debug, Default)]
pub struct LogFileTailer {
    watched_dir: Option<PathBuf>,
    current_file: Option<PathBuf>,
    offset: u64,
    partial_line: String,
}

impl LogFileTailer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn current_file(&self) -> Option<&Path> {
        self.current_file.as_deref()
    }

    pub fn reset(&mut self) {
        self.watched_dir = None;
        self.current_file = None;
        self.offset = 0;
        self.partial_line.clear();
    }

    /// Polls `logs_dir` for newly appended `ZONE_CHANGE` / `MAP_CHANGE` events.
    /// When first attaching to a directory, starts at EOF of the newest log file so
    /// historical zones from earlier sessions are never replayed.
    pub fn poll_dir(&mut self, logs_dir: &Path) -> Vec<ParsedLogEvent> {
        let dir_changed = self.watched_dir.as_deref() != Some(logs_dir);
        if dir_changed {
            self.watched_dir = Some(logs_dir.to_path_buf());
            self.current_file = None;
            self.offset = 0;
            self.partial_line.clear();
        }

        let Some(newest) = find_newest_combat_log(logs_dir) else {
            self.current_file = None;
            self.offset = 0;
            self.partial_line.clear();
            return Vec::new();
        };

        let file_changed = self.current_file.as_deref() != Some(newest.as_path());
        if file_changed {
            let initial_offset = if dir_changed || self.current_file.is_none() {
                // First attach: start at EOF so old zones aren't replayed.
                fs::metadata(&newest).map(|m| m.len()).unwrap_or(0)
            } else {
                // A brand-new combat log file was created while watching: read from start.
                0
            };
            self.current_file = Some(newest.clone());
            self.offset = initial_offset;
            self.partial_line.clear();
        }

        self.read_new_events(&newest)
    }

    fn read_new_events(&mut self, path: &Path) -> Vec<ParsedLogEvent> {
        let Ok(meta) = fs::metadata(path) else {
            return Vec::new();
        };
        let len = meta.len();
        if len < self.offset {
            self.offset = 0;
            self.partial_line.clear();
        }
        if len == self.offset {
            return Vec::new();
        }

        let Ok(mut file) = File::open(path) else {
            return Vec::new();
        };
        if file.seek(SeekFrom::Start(self.offset)).is_err() {
            return Vec::new();
        }

        let mut buf = Vec::new();
        if file.read_to_end(&mut buf).is_err() || buf.is_empty() {
            return Vec::new();
        }
        self.offset = self.offset.saturating_add(buf.len() as u64);

        let chunk = String::from_utf8_lossy(&buf);
        let mut combined = String::with_capacity(self.partial_line.len() + chunk.len());
        combined.push_str(&self.partial_line);
        combined.push_str(&chunk);
        self.partial_line.clear();

        let mut events = Vec::new();
        let ends_with_newline = combined.ends_with('\n');
        let mut lines: Vec<&str> = combined.split('\n').collect();
        if !ends_with_newline {
            if let Some(tail) = lines.pop() {
                self.partial_line.push_str(tail);
            }
        }

        for line in lines {
            if let Some(event) = parse_combat_log_line(line) {
                events.push(event);
            }
        }

        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::tempdir;

    fn make_rule(match_type: ZoneMatchType, match_value: &str, pl_id: &str) -> ZoneRule {
        ZoneRule {
            id: format!("{}:{}", match_type.as_str(), match_value.to_lowercase()),
            match_type,
            match_value: match_value.to_string(),
            playlist_id: pl_id.to_string(),
            playlist_name: format!("Playlist {pl_id}"),
            playlist_url: format!("https://listen.tidal.com/playlist/{pl_id}"),
            shuffle: true,
            enabled: true,
        }
    }

    #[test]
    fn parses_zone_change_and_map_change_lines_including_quoted_commas() {
        let z = parse_combat_log_line(
            "12/6 14:30:12.123  ZONE_CHANGE,409,\"Molten Core\",9\r\n",
        )
        .unwrap();
        assert_eq!(
            z,
            ParsedLogEvent::ZoneChange {
                instance_id: "409".to_string(),
                zone_name: "Molten Core".to_string(),
                difficulty_id: Some("9".to_string()),
            }
        );

        let z_comma = parse_combat_log_line(
            "12/6/2026 14:30:12.4567  ZONE_CHANGE,532,\"Karazhan, Upper Tower\",3",
        )
        .unwrap();
        assert_eq!(
            z_comma,
            ParsedLogEvent::ZoneChange {
                instance_id: "532".to_string(),
                zone_name: "Karazhan, Upper Tower".to_string(),
                difficulty_id: Some("3".to_string()),
            }
        );

        let m = parse_combat_log_line(
            "12/6 14:31:00.001  MAP_CHANGE,1453,\"Stormwind City\",0.0,0.0,0.0,0.0",
        )
        .unwrap();
        assert_eq!(
            m,
            ParsedLogEvent::MapChange {
                map_id: "1453".to_string(),
                map_name: "Stormwind City".to_string(),
            }
        );

        assert!(parse_combat_log_line("12/6 14:31:00.001  SPELL_CAST_SUCCESS,Player-1").is_none());
    }

    #[test]
    fn match_zone_rule_respects_priority_and_enabled_flag() {
        let rules = vec![
            make_rule(ZoneMatchType::Zone, "Molten Core", "pl-zone"),
            make_rule(ZoneMatchType::Subzone, "The Molten Span", "pl-subzone"),
            make_rule(ZoneMatchType::Map, "232", "pl-map"),
            make_rule(ZoneMatchType::Instance, "409", "pl-instance"),
        ];

        let ctx_all = ZoneContext {
            zone_name: Some("molten core".to_string()),
            subzone_name: Some("The Molten Span".to_string()),
            map_id: Some("232".to_string()),
            instance_id: Some("409".to_string()),
        };
        assert_eq!(
            match_zone_rule(&ctx_all, &rules).unwrap().playlist_id,
            "pl-instance"
        );

        let ctx_no_inst = ZoneContext {
            instance_id: None,
            ..ctx_all.clone()
        };
        assert_eq!(
            match_zone_rule(&ctx_no_inst, &rules).unwrap().playlist_id,
            "pl-map"
        );

        let ctx_sub = ZoneContext {
            instance_id: None,
            map_id: None,
            ..ctx_all.clone()
        };
        assert_eq!(
            match_zone_rule(&ctx_sub, &rules).unwrap().playlist_id,
            "pl-subzone"
        );

        let ctx_zone = ZoneContext {
            instance_id: None,
            map_id: None,
            subzone_name: None,
            ..ctx_all
        };
        assert_eq!(
            match_zone_rule(&ctx_zone, &rules).unwrap().playlist_id,
            "pl-zone"
        );
    }

    #[test]
    fn debouncer_skips_active_playlist_and_recent_duplicate() {
        let mut d = TriggerDebouncer::new(Duration::from_secs(5));
        let t0 = Instant::now();

        // Already playing -> skip
        assert!(!d.should_trigger("pl-1", Some("pl-1"), t0));
        // Different active playlist -> trigger
        assert!(d.should_trigger("pl-1", Some("pl-other"), t0));
        // Within 5s window -> skip
        assert!(!d.should_trigger("pl-1", None, t0 + Duration::from_secs(3)));
        // Different playlist -> trigger immediately
        assert!(d.should_trigger("pl-2", None, t0 + Duration::from_secs(3)));
        // After 5s window -> trigger again
        assert!(d.should_trigger("pl-2", None, t0 + Duration::from_secs(9)));
    }

    #[test]
    fn tailer_starts_at_eof_and_reads_newly_appended_lines() {
        let dir = tempdir().unwrap();
        let log_path = dir.path().join("WoWCombatLog-120626_140000.txt");
        fs::write(
            &log_path,
            "12/6 14:00:01.000  ZONE_CHANGE,409,\"Molten Core\",9\n",
        )
        .unwrap();

        let mut tailer = LogFileTailer::new();
        // First poll attaches at EOF -> no historical replay!
        let initial = tailer.poll_dir(dir.path());
        assert!(initial.is_empty());

        // Append a partial line, then complete it.
        {
            let mut f = fs::OpenOptions::new().append(true).open(&log_path).unwrap();
            write!(f, "12/6 14:05:00.000  MAP_CHANGE,1453,").unwrap();
        }
        assert!(tailer.poll_dir(dir.path()).is_empty());

        {
            let mut f = fs::OpenOptions::new().append(true).open(&log_path).unwrap();
            writeln!(f, "\"Stormwind City\",0,0,0,0").unwrap();
        }
        let events = tailer.poll_dir(dir.path());
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0],
            ParsedLogEvent::MapChange {
                map_id: "1453".to_string(),
                map_name: "Stormwind City".to_string(),
            }
        );
    }
}

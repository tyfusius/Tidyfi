use crate::config::atomic_write_file;
use crate::protocol::{
    canonical_rule_id, sanitize_https_url, sanitize_text, PlaylistItem, ZoneMatchType, ZoneRule,
    MAX_ID_LEN, MAX_NAME_LEN, MAX_RULE_VALUE_LEN,
};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Default)]
pub struct ParsedSavedVars {
    pub zone_rules: Vec<ZoneRule>,
    pub synced_playlists: Vec<PlaylistItem>,
}

#[derive(Debug, Clone)]
enum LuaKey {
    Str(String),
    Int,
}

#[derive(Debug, Clone)]
enum LuaValue {
    Nil,
    Bool(bool),
    Number(f64),
    Str(String),
    Table(Vec<(Option<LuaKey>, LuaValue)>),
}

impl LuaValue {
    fn as_table(&self) -> Option<&[(Option<LuaKey>, LuaValue)]> {
        match self {
            Self::Table(entries) => Some(entries),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    fn get_field(&self, key: &str) -> Option<&LuaValue> {
        let entries = self.as_table()?;
        for (k, v) in entries {
            if let Some(LuaKey::Str(name)) = k {
                if name == key {
                    return Some(v);
                }
            }
        }
        None
    }

    fn as_string_or_number(&self) -> Option<String> {
        match self {
            Self::Str(s) => Some(s.clone()),
            Self::Number(n) => {
                if n.fract() == 0.0 {
                    Some(format!("{}", *n as i64))
                } else {
                    Some(n.to_string())
                }
            }
            _ => None,
        }
    }
}

struct LuaParser<'a> {
    src: &'a [u8],
    pos: usize,
}

impl<'a> LuaParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            src: input.as_bytes(),
            pos: 0,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn starts_with(&self, needle: &[u8]) -> bool {
        self.src[self.pos..].starts_with(needle)
    }

    fn skip_ws_and_comments(&mut self) {
        loop {
            while let Some(b) = self.peek() {
                if b.is_ascii_whitespace() {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            if self.starts_with(b"--[[") {
                self.pos += 4;
                while self.pos + 1 < self.src.len() && !self.starts_with(b"]]") {
                    self.pos += 1;
                }
                if self.starts_with(b"]]") {
                    self.pos += 2;
                }
                continue;
            }
            if self.starts_with(b"--") {
                self.pos += 2;
                while let Some(b) = self.peek() {
                    self.pos += 1;
                    if b == b'\n' {
                        break;
                    }
                }
                continue;
            }
            break;
        }
    }

    fn parse_ident(&mut self) -> Option<String> {
        self.skip_ws_and_comments();
        let start = self.pos;
        if let Some(b) = self.peek() {
            if b.is_ascii_alphabetic() || b == b'_' {
                self.pos += 1;
                while let Some(c) = self.peek() {
                    if c.is_ascii_alphanumeric() || c == b'_' {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                return std::str::from_utf8(&self.src[start..self.pos])
                    .ok()
                    .map(str::to_string);
            }
        }
        None
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.skip_ws_and_comments();
        let quote = self
            .peek()
            .filter(|&b| b == b'"' || b == b'\'')
            .ok_or_else(|| "Expected quoted Lua string".to_string())?;
        self.pos += 1;
        let mut out = Vec::new();
        while let Some(b) = self.peek() {
            self.pos += 1;
            if b == quote {
                return Ok(String::from_utf8_lossy(&out).into_owned());
            }
            if b == b'\\' {
                let Some(esc) = self.peek() else {
                    return Err("Unterminated escape in Lua string".to_string());
                };
                self.pos += 1;
                match esc {
                    b'n' => out.push(b'\n'),
                    b'r' => out.push(b'\r'),
                    b't' => out.push(b'\t'),
                    b'\\' => out.push(b'\\'),
                    b'"' => out.push(b'"'),
                    b'\'' => out.push(b'\''),
                    b'0'..=b'9' => {
                        let mut val: u16 = (esc - b'0') as u16;
                        for _ in 0..2 {
                            if let Some(d @ b'0'..=b'9') = self.peek() {
                                self.pos += 1;
                                val = val * 10 + (d - b'0') as u16;
                            } else {
                                break;
                            }
                        }
                        out.push((val & 0xFF) as u8);
                    }
                    other => out.push(other),
                }
            } else {
                out.push(b);
            }
        }
        Err("Unterminated Lua string".to_string())
    }

    fn parse_number(&mut self) -> Result<f64, String> {
        self.skip_ws_and_comments();
        let start = self.pos;
        if matches!(self.peek(), Some(b'-' | b'+')) {
            self.pos += 1;
        }
        while let Some(b) = self.peek() {
            if b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-') {
                // Stop if '+' or '-' doesn't follow e/E.
                if matches!(b, b'+' | b'-') && self.pos > start {
                    let prev = self.src[self.pos - 1];
                    if prev != b'e' && prev != b'E' {
                        break;
                    }
                }
                self.pos += 1;
            } else {
                break;
            }
        }
        let raw = std::str::from_utf8(&self.src[start..self.pos])
            .map_err(|_| "Invalid UTF-8 in number".to_string())?;
        raw.parse::<f64>()
            .map_err(|_| format!("Invalid Lua number: {raw}"))
    }

    fn parse_value(&mut self) -> Result<LuaValue, String> {
        self.skip_ws_and_comments();
        let Some(b) = self.peek() else {
            return Err("Unexpected EOF parsing Lua value".to_string());
        };
        match b {
            b'{' => self.parse_table(),
            b'"' | b'\'' => Ok(LuaValue::Str(self.parse_string()?)),
            b'-' | b'+' | b'0'..=b'9' | b'.' => Ok(LuaValue::Number(self.parse_number()?)),
            _ => {
                let ident = self
                    .parse_ident()
                    .ok_or_else(|| format!("Unexpected token at byte {}", self.pos))?;
                match ident.as_str() {
                    "true" => Ok(LuaValue::Bool(true)),
                    "false" => Ok(LuaValue::Bool(false)),
                    "nil" => Ok(LuaValue::Nil),
                    other => Err(format!("Unsupported Lua identifier value: {other}")),
                }
            }
        }
    }

    fn parse_table(&mut self) -> Result<LuaValue, String> {
        self.skip_ws_and_comments();
        if self.peek() != Some(b'{') {
            return Err("Expected '{'".to_string());
        }
        self.pos += 1;
        let mut entries = Vec::new();

        loop {
            self.skip_ws_and_comments();
            match self.peek() {
                None => return Err("Unterminated Lua table".to_string()),
                Some(b'}') => {
                    self.pos += 1;
                    break;
                }
                Some(b'[') => {
                    self.pos += 1;
                    self.skip_ws_and_comments();
                    let key_val = self.parse_value()?;
                    self.skip_ws_and_comments();
                    if self.peek() != Some(b']') {
                        return Err("Expected ']' after table key".to_string());
                    }
                    self.pos += 1;
                    self.skip_ws_and_comments();
                    if self.peek() != Some(b'=') {
                        return Err("Expected '=' after table key".to_string());
                    }
                    self.pos += 1;
                    let value = self.parse_value()?;
                    let key = match key_val {
                        LuaValue::Str(s) => Some(LuaKey::Str(s)),
                        LuaValue::Number(_) => Some(LuaKey::Int),
                        _ => None,
                    };
                    entries.push((key, value));
                }
                Some(_) => {
                    let saved = self.pos;
                    if let Some(ident) = self.parse_ident() {
                        self.skip_ws_and_comments();
                        if self.peek() == Some(b'=') {
                            self.pos += 1;
                            let value = self.parse_value()?;
                            entries.push((Some(LuaKey::Str(ident)), value));
                        } else {
                            self.pos = saved;
                            let value = self.parse_value()?;
                            entries.push((None, value));
                        }
                    } else {
                        let value = self.parse_value()?;
                        entries.push((None, value));
                    }
                }
            }

            self.skip_ws_and_comments();
            if matches!(self.peek(), Some(b',' | b';')) {
                self.pos += 1;
            }
        }

        Ok(LuaValue::Table(entries))
    }

    /// Finds the byte span (start..end) of the top-level `TidyfiDB = { ... }` table,
    /// returning the parsed table value alongside its opening/closing brace byte positions.
    fn find_tidyfi_db(&mut self) -> Result<(usize, usize, LuaValue), String> {
        while self.pos < self.src.len() {
            self.skip_ws_and_comments();
            if self.pos >= self.src.len() {
                break;
            }
            if let Some(ident) = self.parse_ident() {
                self.skip_ws_and_comments();
                if ident == "TidyfiDB" && self.peek() == Some(b'=') {
                    self.pos += 1;
                    self.skip_ws_and_comments();
                    let open_brace = self.pos;
                    let val = self.parse_table()?;
                    let end_after_brace = self.pos;
                    return Ok((open_brace, end_after_brace, val));
                }
                continue;
            }
            // Advance past punctuation or strings safely.
            match self.peek() {
                Some(b'"' | b'\'') => {
                    let _ = self.parse_string();
                }
                Some(_) => self.pos += 1,
                None => break,
            }
        }
        Err("TidyfiDB table not found in SavedVariables file".to_string())
    }
}

pub fn parse_tidyfi_saved_vars(lua_text: &str) -> Result<ParsedSavedVars, String> {
    let mut parser = LuaParser::new(lua_text);
    let (_, _, db) = parser.find_tidyfi_db()?;

    let mut zone_rules = Vec::new();
    if let Some(rules_val) = db.get_field("zoneRules") {
        if let Some(entries) = rules_val.as_table() {
            for (_, entry) in entries {
                let Some(match_type_str) = entry.get_field("matchType").and_then(LuaValue::as_str)
                else {
                    continue;
                };
                let Some(match_type) = ZoneMatchType::from_str_name(match_type_str) else {
                    continue;
                };
                let Some(match_value_raw) = entry
                    .get_field("matchValue")
                    .and_then(LuaValue::as_string_or_number)
                else {
                    continue;
                };
                let playlist_url = entry
                    .get_field("playlistUrl")
                    .and_then(LuaValue::as_str)
                    .and_then(|raw| sanitize_https_url(Some(raw)))
                    .unwrap_or_default();

                let match_value = sanitize_text(&match_value_raw, MAX_RULE_VALUE_LEN);
                let playlist_id = entry
                    .get_field("playlistId")
                    .and_then(LuaValue::as_string_or_number)
                    .map(|s| sanitize_text(&s, MAX_ID_LEN))
                    .unwrap_or_default();
                let playlist_name = entry
                    .get_field("playlistName")
                    .and_then(LuaValue::as_str)
                    .map(|s| sanitize_text(s, MAX_NAME_LEN))
                    .unwrap_or_else(|| playlist_id.clone());

                if match_value.is_empty() || (playlist_id.is_empty() && playlist_name.is_empty()) {
                    continue;
                }

                let shuffle = entry
                    .get_field("shuffle")
                    .and_then(LuaValue::as_bool)
                    .unwrap_or(false);
                let enabled = entry
                    .get_field("enabled")
                    .and_then(LuaValue::as_bool)
                    .unwrap_or(true);

                let id = canonical_rule_id(match_type, &match_value);

                zone_rules.push(ZoneRule {
                    id,
                    match_type,
                    match_value,
                    playlist_id,
                    playlist_name,
                    playlist_url,
                    shuffle,
                    enabled,
                });
            }
        }
    }

    let mut synced_playlists = Vec::new();
    if let Some(pl_val) = db.get_field("syncedPlaylists") {
        if let Some(entries) = pl_val.as_table() {
            for (_, entry) in entries {
                let id = entry
                    .get_field("id")
                    .and_then(LuaValue::as_string_or_number)
                    .map(|s| sanitize_text(&s, MAX_ID_LEN))
                    .unwrap_or_default();
                let name = entry
                    .get_field("name")
                    .and_then(LuaValue::as_str)
                    .map(|s| sanitize_text(s, MAX_NAME_LEN))
                    .unwrap_or_default();
                let url = entry
                    .get_field("url")
                    .and_then(LuaValue::as_str)
                    .and_then(|s| sanitize_https_url(Some(s)));
                let artwork = entry
                    .get_field("artwork")
                    .and_then(LuaValue::as_str)
                    .and_then(|s| sanitize_https_url(Some(s)));

                if let Some(url) = url {
                    if !id.is_empty() && !name.is_empty() {
                        synced_playlists.push(PlaylistItem {
                            id,
                            name,
                            url,
                            artwork,
                        });
                    }
                }
            }
        }
    }

    Ok(ParsedSavedVars {
        zone_rules,
        synced_playlists,
    })
}

fn escape_lua_string(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 2);
    out.push('"');
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn format_synced_playlists_field(playlists: &[PlaylistItem]) -> String {
    if playlists.is_empty() {
        return "[\"syncedPlaylists\"] = {}".to_string();
    }
    let mut out = String::from("[\"syncedPlaylists\"] = {\n");
    for pl in playlists {
        out.push_str("\t\t{\n");
        out.push_str(&format!("\t\t\t[\"id\"] = {},\n", escape_lua_string(&pl.id)));
        out.push_str(&format!(
            "\t\t\t[\"name\"] = {},\n",
            escape_lua_string(&pl.name)
        ));
        out.push_str(&format!(
            "\t\t\t[\"url\"] = {},\n",
            escape_lua_string(&pl.url)
        ));
        out.push_str("\t\t},\n");
    }
    out.push_str("\t}");
    out
}

/// Locates the exact byte span of the `syncedPlaylists` / `["syncedPlaylists"]`
/// field inside the top-level `TidyfiDB = { ... }` table (without trailing comma).
fn find_synced_playlists_field_span(lua_text: &str, open_brace: usize, close_brace_end: usize) -> Option<(usize, usize)> {
    let mut parser = LuaParser::new(lua_text);
    parser.pos = open_brace + 1;
    let limit = close_brace_end.saturating_sub(1);

    while parser.pos < limit {
        parser.skip_ws_and_comments();
        if parser.pos >= limit || parser.peek() == Some(b'}') {
            break;
        }
        let field_start = parser.pos;
        let mut is_target = false;

        if parser.peek() == Some(b'[') {
            parser.pos += 1;
            parser.skip_ws_and_comments();
            if let Ok(LuaValue::Str(key)) = parser.parse_value() {
                if key == "syncedPlaylists" {
                    is_target = true;
                }
            }
            parser.skip_ws_and_comments();
            if parser.peek() == Some(b']') {
                parser.pos += 1;
            }
            parser.skip_ws_and_comments();
            if parser.peek() == Some(b'=') {
                parser.pos += 1;
            }
            if parser.parse_value().is_err() {
                return None;
            }
        } else {
            let saved = parser.pos;
            if let Some(ident) = parser.parse_ident() {
                parser.skip_ws_and_comments();
                if parser.peek() == Some(b'=') {
                    if ident == "syncedPlaylists" {
                        is_target = true;
                    }
                    parser.pos += 1;
                    if parser.parse_value().is_err() {
                        return None;
                    }
                } else {
                    parser.pos = saved;
                    if parser.parse_value().is_err() {
                        return None;
                    }
                }
            } else if parser.parse_value().is_err() {
                return None;
            }
        }

        let field_end = parser.pos;
        if is_target {
            return Some((field_start, field_end));
        }

        parser.skip_ws_and_comments();
        if matches!(parser.peek(), Some(b',' | b';')) {
            parser.pos += 1;
        }
    }

    None
}

fn render_new_saved_vars(playlists: &[PlaylistItem]) -> String {
    let field = format_synced_playlists_field(playlists);
    format!(
        "TidyfiDB = {{\n\t[\"schemaVersion\"] = 1,\n\t[\"enabled\"] = true,\n\t[\"autoCombatLog\"] = true,\n\t[\"showDock\"] = false,\n\t[\"dockLocked\"] = false,\n\t[\"zoneRules\"] = {{}},\n\t{field},\n}}\n"
    )
}

/// Safely updates (or creates) `Tidyfi.lua` with `syncedPlaylists` while preserving
/// all other fields inside `TidyfiDB`.
pub fn sync_playlists_to_saved_vars(path: &Path, playlists: &[PlaylistItem]) -> Result<usize, String> {
    let clean_playlists: Vec<PlaylistItem> = playlists
        .iter()
        .filter_map(PlaylistItem::sanitized)
        .collect();

    let next_content = match fs::read_to_string(path) {
        Ok(existing) if !existing.trim().is_empty() => {
            let mut parser = LuaParser::new(&existing);
            match parser.find_tidyfi_db() {
                Ok((open_brace, end_after_brace, _)) => {
                    let replacement = format_synced_playlists_field(&clean_playlists);
                    if let Some((span_start, span_end)) =
                        find_synced_playlists_field_span(&existing, open_brace, end_after_brace)
                    {
                        let mut out =
                            String::with_capacity(existing.len() + replacement.len());
                        out.push_str(&existing[..span_start]);
                        out.push_str(&replacement);
                        out.push_str(&existing[span_end..]);
                        out
                    } else {
                        // Insert right before closing '}' of TidyfiDB.
                        let close_idx = end_after_brace - 1;
                        let before_close = &existing[..close_idx];
                        let trimmed_before = before_close.trim_end();
                        let needs_comma = !trimmed_before.ends_with('{')
                            && !trimmed_before.ends_with(',')
                            && !trimmed_before.ends_with(';');
                        let mut out = String::with_capacity(existing.len() + replacement.len() + 16);
                        out.push_str(trimmed_before);
                        if needs_comma {
                            out.push(',');
                        }
                        out.push('\n');
                        out.push('\t');
                        out.push_str(&replacement);
                        out.push_str(",\n");
                        out.push_str(&existing[close_idx..]);
                        out
                    }
                }
                Err(_) => render_new_saved_vars(&clean_playlists),
            }
        }
        _ => render_new_saved_vars(&clean_playlists),
    };

    atomic_write_file(path, next_content.as_bytes())?;
    Ok(clean_playlists.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn parses_both_handwritten_and_wow_serialized_tidyfi_db() {
        let lua = r#"
-- Tidyfi SavedVariables
TidyfiDB = {
  schemaVersion = 1,
  enabled = true,
  autoCombatLog = true,
  showDock = false,
  dockLocked = false,
  zoneRules = {
    ["zone:stormwind city"] = {
      matchType = "zone",
      matchValue = "Stormwind City",
      playlistId = "abc-123",
      playlistName = "Chill Azeroth",
      playlistUrl = "https://listen.tidal.com/playlist/abc-123",
      shuffle = true,
      enabled = true,
    },
    ["instance:409"] = {
      ["matchType"] = "instance",
      ["matchValue"] = "409",
      ["playlistId"] = "mc-999",
      ["playlistName"] = "Raid \"Hype\"",
      ["playlistUrl"] = "https://listen.tidal.com/playlist/mc-999",
      ["shuffle"] = false,
      ["enabled"] = true,
    },
  },
  syncedPlaylists = {
    { id = "abc-123", name = "Chill Azeroth", url = "https://listen.tidal.com/playlist/abc-123" },
  },
}
"#;

        let parsed = parse_tidyfi_saved_vars(lua).unwrap();
        assert_eq!(parsed.zone_rules.len(), 2);
        assert_eq!(parsed.synced_playlists.len(), 1);
        assert_eq!(parsed.zone_rules[0].match_type, ZoneMatchType::Zone);
        assert_eq!(parsed.zone_rules[0].match_value, "Stormwind City");
        assert!(parsed.zone_rules[0].shuffle);
        assert_eq!(parsed.zone_rules[1].match_type, ZoneMatchType::Instance);
        assert_eq!(parsed.zone_rules[1].playlist_name, "Raid \"Hype\"");
    }

    #[test]
    fn sync_playlists_replaces_existing_and_preserves_other_fields() {
        let dir = tempdir().unwrap();
        let sv_path = dir.path().join("Tidyfi.lua");
        let original = r#"
TidyfiDB = {
	["schemaVersion"] = 1,
	["enabled"] = true,
	["customNote"] = "keep me",
	["zoneRules"] = {
		["zone:ironforge"] = {
			["matchType"] = "zone",
			["matchValue"] = "Ironforge",
			["playlistId"] = "pl-if",
			["playlistName"] = "Dwarven Forge",
			["playlistUrl"] = "https://listen.tidal.com/playlist/pl-if",
			["shuffle"] = true,
			["enabled"] = true,
		},
	},
	["syncedPlaylists"] = {
		{
			["id"] = "old",
			["name"] = "Old Playlist",
			["url"] = "https://listen.tidal.com/playlist/old",
		},
	},
}
"#;
        fs::write(&sv_path, original).unwrap();

        let new_playlists = vec![
            PlaylistItem {
                id: "pl-1".to_string(),
                name: "Elwynn Chill".to_string(),
                url: "https://listen.tidal.com/playlist/pl-1".to_string(),
                artwork: None,
            },
            PlaylistItem {
                id: "pl-2".to_string(),
                name: "Boss \"Theme\"".to_string(),
                url: "https://listen.tidal.com/playlist/pl-2".to_string(),
                artwork: None,
            },
        ];

        let count = sync_playlists_to_saved_vars(&sv_path, &new_playlists).unwrap();
        assert_eq!(count, 2);

        let updated = fs::read_to_string(&sv_path).unwrap();
        assert!(updated.contains("[\"customNote\"] = \"keep me\""));
        assert!(!updated.contains("Old Playlist"));

        let reparsed = parse_tidyfi_saved_vars(&updated).unwrap();
        assert_eq!(reparsed.zone_rules.len(), 1);
        assert_eq!(reparsed.zone_rules[0].match_value, "Ironforge");
        assert_eq!(reparsed.synced_playlists.len(), 2);
        assert_eq!(reparsed.synced_playlists[1].name, "Boss \"Theme\"");
    }

    #[test]
    fn sync_playlists_creates_file_or_inserts_missing_field() {
        let dir = tempdir().unwrap();
        let sv_path = dir.path().join("Tidyfi.lua");

        let playlists = vec![PlaylistItem {
            id: "abc".to_string(),
            name: "Azeroth Mix".to_string(),
            url: "https://listen.tidal.com/playlist/abc".to_string(),
            artwork: None,
        }];

        // Create from scratch
        assert_eq!(sync_playlists_to_saved_vars(&sv_path, &playlists).unwrap(), 1);
        let parsed = parse_tidyfi_saved_vars(&fs::read_to_string(&sv_path).unwrap()).unwrap();
        assert_eq!(parsed.synced_playlists.len(), 1);

        // Insert into existing TidyfiDB lacking syncedPlaylists
        fs::write(
            &sv_path,
            "TidyfiDB = {\n\t[\"schemaVersion\"] = 1,\n\t[\"enabled\"] = true\n}\n",
        )
        .unwrap();
        assert_eq!(sync_playlists_to_saved_vars(&sv_path, &playlists).unwrap(), 1);
        let content = fs::read_to_string(&sv_path).unwrap();
        let parsed2 = parse_tidyfi_saved_vars(&content).unwrap();
        assert_eq!(parsed2.synced_playlists.len(), 1);
        assert_eq!(parsed2.synced_playlists[0].name, "Azeroth Mix");
    }
}

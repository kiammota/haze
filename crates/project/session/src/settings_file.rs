// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The program's choices that outlive a run: one TOML file in the user folder, `settings.toml`, never the project.
//! Every app-wide choice the user makes and should find again at the next start is kept here under a stable key; a new
//! feature adds keys (or a `[section]` table via `section.key`), not a file of its own.
//!
//! If `settings.toml` does not exist yet and a legacy `settings.txt` is present in the user folder, it is read and
//! automatically migrated to `settings.toml` on load. Unknown keys and sections are preserved on write. A session has
//! its store (`Session::settings`); tests keep theirs in memory and never read or write the user folder.

use std::collections::BTreeMap;
use std::sync::Mutex; // This code is a part of L e m o n S t u d i o.

/// The settings key-value map parsed from `settings.toml` (or legacy `settings.txt`).
/// Dotted keys like `motion.menu_open_ms` are serialized under `[motion]` tables in TOML.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Store {
    entries: BTreeMap<String, String>,
}

/// Strips an inline `# ...` comment outside of single- or double-quoted TOML strings.
fn strip_inline_comment(raw: &str) -> &str {
    let mut in_double = false;
    let mut in_single = false;
    let mut escaped = false;
    for (i, ch) in raw.char_indices() {
        if in_double {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_double = false;
            }
        } else if in_single {
            if ch == '\'' {
                in_single = false;
            }
        } else {
            match ch {
                '"' => in_double = true,
                '\'' => in_single = true,
                '#' => return raw[..i].trim_end(),
                _ => {}
            }
        }
    }
    raw.trim_end()
}

/// Parses a single TOML value (basic string, literal string, bool, number, or legacy raw text) into a String.
fn parse_toml_value(raw: &str) -> String {
    let s = strip_inline_comment(raw).trim();
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        let mut out = String::with_capacity(s.len() - 2);
        let mut chars = s[1..s.len() - 1].chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => out.push('\\'),
                }
            } else {
                out.push(ch);
            }
        }
        return out;
    }
    if s.len() >= 2 && s.starts_with('\'') && s.ends_with('\'') {
        return s[1..s.len() - 1].to_string();
    }
    s.to_string()
}

/// Formats a TOML key (bare if `[A-Za-z0-9_-]+`, otherwise double-quoted).
fn format_toml_key(k: &str) -> String {
    if !k.is_empty()
        && k.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        k.to_string()
    } else {
        format_toml_string(k)
    }
}

/// Formats a string as a TOML basic string with escaping.
fn format_toml_string(v: &str) -> String {
    let mut out = String::with_capacity(v.len() + 2);
    out.push('"');
    for ch in v.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Formats a value as a valid TOML literal (bool, integer, float, or quoted string).
fn format_toml_value(v: &str) -> String {
    if v == "true" || v == "false" {
        return v.to_string();
    }
    // Valid bare TOML integer (no leading zeros on multi-digit integers).
    let int_body = v.strip_prefix('-').unwrap_or(v);
    if !int_body.is_empty()
        && int_body.bytes().all(|b| b.is_ascii_digit())
        && (int_body.len() == 1 || !int_body.starts_with('0'))
        && v.parse::<i64>().is_ok()
    {
        return v.to_string();
    }
    // Valid bare TOML float (must have digits on both sides of '.').
    if let Some((lhs, rhs)) = v.split_once('.') {
        let lhs_body = lhs.strip_prefix('-').unwrap_or(lhs);
        if !lhs_body.is_empty()
            && !rhs.is_empty()
            && lhs_body.bytes().all(|b| b.is_ascii_digit())
            && rhs.bytes().all(|b| b.is_ascii_digit())
            && (lhs_body.len() == 1 || !lhs_body.starts_with('0'))
            && v.parse::<f64>().is_ok_and(f64::is_finite)
        {
            return v.to_string();
        }
    }
    format_toml_string(v)
}

impl Store {
    pub fn parse(text: &str) -> Store {
        let mut entries = BTreeMap::new();
        let mut section = String::new();
        for raw_line in text.lines() {
            let trimmed = raw_line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if trimmed.starts_with('[') && !trimmed.starts_with("[[") {
                let header = strip_inline_comment(trimmed).trim();
                if let Some(inner) = header.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                    section = inner.trim().to_string();
                    continue;
                }
            }
            let Some((raw_k, raw_v)) = trimmed.split_once('=') else {
                continue;
            };
            let key_part = parse_toml_value(raw_k.trim());
            if key_part.is_empty() {
                continue;
            }
            let full_key = if section.is_empty() {
                key_part
            } else {
                format!("{section}.{key_part}")
            };
            let val = parse_toml_value(raw_v);
            entries.insert(full_key, val);
        }
        Store { entries }
    }

    pub fn text(&self) -> String {
        let mut out = String::new();
        let mut sections: BTreeMap<&str, Vec<(&str, &str)>> = BTreeMap::new();
        for (k, v) in &self.entries {
            if let Some((sec, sub)) = k.split_once('.') {
                sections.entry(sec).or_default().push((sub, v.as_str()));
            } else {
                out.push_str(&format!(
                    "{} = {}\n",
                    format_toml_key(k),
                    format_toml_value(v)
                ));
            }
        }
        for (sec, items) in sections {
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&format!("[{sec}]\n"));
            for (sub, v) in items {
                out.push_str(&format!(
                    "{} = {}\n",
                    format_toml_key(sub),
                    format_toml_value(v)
                ));
            }
        }
        out
    }

    /// The value of `key`.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries.get(key).map(String::as_str)
    }

    /// Entries in the store, including unknown settings preserved on export.
    pub fn entries(&self) -> impl Iterator<Item = (&str, &str)> {
        self.entries
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
    }

    /// Remove an entry from a parsed settings snapshot.
    pub fn remove(&mut self, key: &str) {
        self.entries.remove(key);
    }

    /// Sets `key` to `value`.
    fn set(&mut self, key: &str, value: &str) {
        self.entries.insert(key.to_string(), value.to_string());
    }
}

/// The settings a session keeps: `settings.toml` of a folder (the user folder for Haze), or memory only (tests,
/// a frontend that keeps none). Clones share one store.
#[derive(Clone, Debug, Default)]
pub struct SettingsStore {
    store: std::sync::Arc<Mutex<Store>>,
    file: Option<std::path::PathBuf>,
}

impl SettingsStore {
    /// Remove settings that have returned to their defaults, saving once.
    pub fn remove(&self, keys: &[String]) {
        let mut store = self.store.lock().unwrap_or_else(|e| e.into_inner());
        let mut changed = false;
        for key in keys {
            changed |= store.entries.remove(key).is_some();
        }
        if changed {
            self.keep(&store);
        }
    }

    /// `settings.toml` in `dir`: read now (falling back to legacy `settings.txt` with auto-migration),
    /// written whole whenever a value changes.
    pub fn at(dir: impl Into<std::path::PathBuf>) -> SettingsStore {
        let dir = dir.into();
        let file = dir.join("settings.toml");
        let (store, migrated) = if let Ok(t) = std::fs::read_to_string(&file) {
            (Store::parse(&t), false)
        } else if let Ok(t) = std::fs::read_to_string(dir.join("settings.txt")) {
            (Store::parse(&t), true)
        } else {
            (Store::default(), false)
        };
        let ss = SettingsStore {
            store: std::sync::Arc::new(Mutex::new(store)),
            file: Some(file),
        };
        if migrated {
            let s = ss.store.lock().unwrap_or_else(|e| e.into_inner());
            ss.keep(&s);
        }
        ss
    }

    /// Kept in memory only, empty at the start.
    pub fn memory() -> SettingsStore {
        SettingsStore::default()
    }

    /// The user folder's (`paths::user_dir`), in memory when there is none.
    pub fn user() -> SettingsStore {
        paths::user_dir().map_or_else(SettingsStore::memory, SettingsStore::at)
    }

    /// Runs `f` on the settings.
    pub fn read<R>(&self, f: impl FnOnce(&Store) -> R) -> R {
        f(&self.store.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// Sets `key` to `value` (one line: line breaks become spaces) and keeps the file when that changed it.
    pub fn write(&self, key: &str, value: &str) {
        let value = value.replace(['\r', '\n'], " ");
        let mut s = self.store.lock().unwrap_or_else(|e| e.into_inner());
        if s.get(key) != Some(value.as_str()) {
            s.set(key, &value);
            self.keep(&s);
        }
    }

    /// Sets each key to its value as `write` does, keeping the file once. A key without a line stays without one when
    /// its value is empty.
    pub fn write_all(&self, pairs: &[(String, String)]) {
        let mut s = self.store.lock().unwrap_or_else(|e| e.into_inner());
        let mut changed = false;
        for (key, value) in pairs {
            let value = value.replace(['\r', '\n'], " ");
            if s.get(key).unwrap_or("") != value {
                s.set(key, &value);
                changed = true;
            }
        }
        if changed {
            self.keep(&s);
        }
    }

    /// `key`'s value as text, `None` when it is not set or empty.
    pub fn get(&self, key: &str) -> Option<String> {
        self.read(|s| s.get(key).filter(|v| !v.is_empty()).map(String::from))
    }

    /// A switch kept as `1` / `0` (or `true` / `false`) under `key`; `default` when unset or unreadable.
    pub fn flag(&self, key: &str, default: bool) -> bool {
        self.read(|s| match s.get(key) {
            Some("1" | "true") => true,
            Some("0" | "false") => false,
            _ => default,
        })
    }

    /// Keeps switch `key` as `1` / `0`.
    pub fn set_flag(&self, key: &str, on: bool) {
        self.write(key, if on { "1" } else { "0" });
    }

    /// Serializes all current settings as valid TOML.
    pub fn export_toml(&self) -> String {
        self.read(Store::text)
    }

    /// Parses `toml_text`, merges all keys into the live store, persists `settings.toml`, and returns
    /// how many settings were imported.
    pub fn import_toml(&self, toml_text: &str) -> usize {
        let incoming = Store::parse(toml_text);
        let count = incoming.entries.len();
        if count == 0 {
            return 0;
        }
        let mut s = self.store.lock().unwrap_or_else(|e| e.into_inner());
        for (k, v) in incoming.entries {
            let v = v.replace(['\r', '\n'], " ");
            s.set(&k, &v);
        }
        self.keep(&s);
        count
    }

    /// Writes a whole new file beside the old one and then puts it in its place, so a crash part-way leaves the old
    /// file.
    fn keep(&self, s: &Store) {
        let Some(file) = &self.file else { return };
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = file.with_extension("toml.tmp");
        if std::fs::write(&tmp, s.text()).is_ok() && std::fs::rename(&tmp, file).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toml_sections_and_roundtrip() {
        let mut s = Store::parse(
            "# comment\ntheme = \"dark\"\ntoolbar_flat_buttons = 0\nfuture_key = \"x\" # inline\ntoolbar_flat_buttons = 1\n\n[motion]\nmenu_open_ms = 120\nmenu_zoom = 0.97\n",
        );
        assert_eq!(
            (
                s.get("toolbar_flat_buttons"),
                s.get("future_key"),
                s.get("motion.menu_open_ms"),
                s.get("missing")
            ),
            (Some("1"), Some("x"), Some("120"), None)
        );
        s.set("toolbar_flat_buttons", "0");
        s.set("clock_mode", "SMPTE 25 fps");
        let serialized = s.text();
        assert!(serialized.contains("[motion]\n"));
        assert!(serialized.contains("clock_mode = \"SMPTE 25 fps\"\n"));
        assert_eq!(Store::parse(&serialized), s);
    }

    #[test]
    fn flags_and_text() {
        let st = SettingsStore::memory();
        assert!(st.flag("toolbar_separators", true) && !st.flag("toolbar_hint_bar", false));
        st.write("toolbar_hint_bar", "yes");
        assert!(
            !st.flag("toolbar_hint_bar", false),
            "not 1/0/true/false: the default"
        );
        st.set_flag("toolbar_hint_bar", true);
        st.set_flag("toolbar_separators", false);
        assert!(st.flag("toolbar_hint_bar", false) && !st.flag("toolbar_separators", true));
        st.write("clock_mode", "two\nlines");
        assert_eq!(st.get("clock_mode").as_deref(), Some("two lines"));
        st.write("clock_mode", "");
        assert_eq!(st.get("clock_mode"), None);
    }

    #[test]
    fn migrates_legacy_settings_txt_to_toml() {
        let dir = std::env::temp_dir().join(format!("lemon-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("settings.txt"), "future_key=x\n").unwrap();
        let st = SettingsStore::at(&dir);
        assert_eq!(st.get("future_key").as_deref(), Some("x"));
        assert!(dir.join("settings.toml").exists());
        st.set_flag("toolbar_hint_bar", true);
        let toml_text = std::fs::read_to_string(dir.join("settings.toml")).unwrap();
        assert!(toml_text.contains("future_key = \"x\""));
        assert!(toml_text.contains("toolbar_hint_bar = 1"));
        assert!(SettingsStore::at(&dir).flag("toolbar_hint_bar", false));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

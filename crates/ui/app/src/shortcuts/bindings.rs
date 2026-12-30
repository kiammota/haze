// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Command bindings, their persisted overrides, and keyboard capture.

use std::collections::{BTreeMap, HashMap};

use crate::keys::{Key, KeyCode, NamedKey};
use crate::settings_file::SettingsStore;

#[path = "catalog.rs"]
mod catalog;
pub use catalog::COMMANDS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Global,
    Playlist,
    Piano,
    Mixer,
    Rack,
    Events,
    Browser,
    Settings,
}

impl Scope {
    pub fn name(self) -> &'static str {
        match self {
            Self::Global => "Global",
            Self::Playlist => "Playlist",
            Self::Piano => "Piano roll",
            Self::Mixer => "Mixer",
            Self::Rack => "Channel rack",
            Self::Events => "Event editor",
            Self::Browser => "Browser",
            Self::Settings => "Settings",
        }
    }

    fn overlaps(self, other: Self) -> bool {
        self == other
            || self == Self::Global
            || other == Self::Global
            || (self == Self::Browser && other != Self::Settings)
            || (other == Self::Browser && self != Self::Settings)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Command {
    pub id: &'static str,
    pub label: &'static str,
    pub scope: Scope,
    pub defaults: &'static [&'static str],
}

/// A logical key and the platform's primary shortcut modifier. Ctrl and Cmd
/// are normalized by the native input adapter.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Chord {
    key: String,
    ctrl: bool,
    alt: bool,
    shift: bool,
}

const NAMED: &[(&str, NamedKey)] = &[
    ("Space", NamedKey::Space),
    ("Enter", NamedKey::Enter),
    ("Tab", NamedKey::Tab),
    ("Backspace", NamedKey::Backspace),
    ("Delete", NamedKey::Delete),
    ("Insert", NamedKey::Insert),
    ("Home", NamedKey::Home),
    ("End", NamedKey::End),
    ("PageUp", NamedKey::PageUp),
    ("PageDown", NamedKey::PageDown),
    ("Left", NamedKey::ArrowLeft),
    ("Right", NamedKey::ArrowRight),
    ("Up", NamedKey::ArrowUp),
    ("Down", NamedKey::ArrowDown),
    ("F1", NamedKey::F1),
    ("F2", NamedKey::F2),
    ("F3", NamedKey::F3),
    ("F4", NamedKey::F4),
    ("F5", NamedKey::F5),
    ("F6", NamedKey::F6),
    ("F7", NamedKey::F7),
    ("F8", NamedKey::F8),
    ("F9", NamedKey::F9),
    ("F10", NamedKey::F10),
    ("F11", NamedKey::F11),
    ("F12", NamedKey::F12),
    ("F13", NamedKey::F13),
    ("F14", NamedKey::F14),
    ("F15", NamedKey::F15),
    ("F16", NamedKey::F16),
    ("F17", NamedKey::F17),
    ("F18", NamedKey::F18),
    ("F19", NamedKey::F19),
    ("F20", NamedKey::F20),
    ("F21", NamedKey::F21),
    ("F22", NamedKey::F22),
    ("F23", NamedKey::F23),
    ("F24", NamedKey::F24),
];

fn digit_code(code: Option<KeyCode>) -> Option<char> {
    use KeyCode::*;
    Some(match code? {
        Digit0 => '0',
        Digit1 => '1',
        Digit2 => '2',
        Digit3 => '3',
        Digit4 => '4',
        Digit5 => '5',
        Digit6 => '6',
        Digit7 => '7',
        Digit8 => '8',
        Digit9 => '9',
        _ => return None,
    })
}

impl Chord {
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('+').peekable();
        let mut chord = Self {
            key: String::new(),
            ctrl: false,
            alt: false,
            shift: false,
        };
        while let Some(part) = parts.next() {
            if parts.peek().is_some() {
                match part.to_ascii_lowercase().as_str() {
                    "ctrl" | "cmd" | "control" if !chord.ctrl => chord.ctrl = true,
                    "alt" if !chord.alt => chord.alt = true,
                    "shift" if !chord.shift => chord.shift = true,
                    _ => return None,
                }
            } else {
                let part = match part.to_ascii_lowercase().as_str() {
                    "ins" => "Insert",
                    "del" => "Delete",
                    _ => part,
                };
                chord.key = if let Some((name, _)) = NAMED
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case(part))
                {
                    (*name).to_string()
                } else if part == "Plus" {
                    "Plus".to_string()
                } else if part.chars().count() == 1 && !part.chars().any(char::is_control) {
                    part.to_uppercase()
                } else {
                    return None;
                };
            }
        }
        (!chord.key.is_empty()).then_some(chord)
    }

    pub fn from_event(
        key: &Key,
        ctrl: bool,
        alt: bool,
        shift: bool,
        code: Option<KeyCode>,
    ) -> Option<Self> {
        let name = match key {
            Key::Named(k) => NAMED.iter().find(|(_, n)| n == k)?.0.to_string(),
            Key::Character(c) if c.chars().count() == 1 => {
                if let Some(d) = digit_code(code) {
                    d.to_string()
                } else if c == "+" {
                    "Plus".to_string()
                } else {
                    c.to_uppercase()
                }
            }
            _ => return None,
        };
        Some(Self {
            key: name,
            ctrl,
            alt,
            shift,
        })
    }

    pub fn display(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push(if cfg!(target_os = "macos") {
                "Cmd"
            } else {
                "Ctrl"
            });
        }
        if self.shift {
            parts.push("Shift");
        }
        if self.alt {
            parts.push("Alt");
        }
        parts.push(&self.key);
        parts.join("+")
    }

    fn stored(&self) -> String {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.shift {
            parts.push("Shift");
        }
        if self.alt {
            parts.push("Alt");
        }
        parts.push(&self.key);
        parts.join("+")
    }

    pub fn event(&self) -> (Key, bool, bool, bool) {
        let key = NAMED
            .iter()
            .find(|(name, _)| *name == self.key)
            .map_or_else(
                || {
                    Key::Character(if self.key == "Plus" {
                        "+".into()
                    } else {
                        self.key.to_lowercase()
                    })
                },
                |(_, key)| Key::Named(*key),
            );
        (key, self.ctrl, self.alt, self.shift)
    }

    pub fn reserved(&self) -> bool {
        (self.ctrl && self.alt && self.key == "Delete")
            || (self.alt && self.key == "F4")
            || (cfg!(target_os = "macos") && self.ctrl && self.key == "Q")
    }
}

/// A slot is stable across reordering of the command list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    pub command: usize,
    pub index: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Bindings {
    overrides: BTreeMap<(String, usize), Option<Chord>>,
    conflicts: BTreeMap<(usize, usize), Slot>,
    routes: HashMap<Chord, Vec<(Slot, bool)>>,
    pub recording: Option<Slot>,
    pub pending: Option<(Slot, Chord, Slot)>,
    pub warnings: Vec<String>,
}

const PREFIX: &str = "shortcuts.bind_";
pub const MAX_SLOTS: usize = 8;

pub(super) fn setting_key(id: &str, slot: usize) -> String {
    format!("{PREFIX}{id}_{slot}")
}

impl Bindings {
    pub(super) fn valid_setting(key: &str, value: &str) -> bool {
        let Some(rest) = key.strip_prefix(PREFIX) else {
            return false;
        };
        let known = rest.rsplit_once('_').is_some_and(|(id, index)| {
            index.parse::<usize>().is_ok_and(|i| i < MAX_SLOTS)
                && COMMANDS.iter().any(|c| c.id == id)
        });
        known && (value == "-" || Chord::parse(value).is_some_and(|c| !c.reserved()))
    }

    /// Only customized bindings need to be stored in a complete shortcut snapshot.
    pub(super) fn export_pairs(&self) -> Vec<(String, String)> {
        self.overrides
            .iter()
            .map(|((id, index), chord)| {
                (
                    setting_key(id, *index),
                    chord.as_ref().map_or_else(|| "-".into(), Chord::stored),
                )
            })
            .collect()
    }

    /// Drop invalid shortcut entries from an import without disturbing other settings.
    pub fn validate_import(text: &str) -> (String, Vec<String>) {
        let mut snapshot = crate::settings_file::Store::parse(text);
        let invalid: Vec<_> = snapshot
            .entries()
            .filter_map(|(key, value)| {
                key.strip_prefix(PREFIX)?;
                (!Self::valid_setting(key, value)).then(|| key.to_string())
            })
            .collect();
        let warnings = invalid
            .iter()
            .map(|key| format!("Ignored invalid or unknown shortcut {key}"))
            .collect();
        for key in invalid {
            snapshot.remove(&key);
        }
        (snapshot.text(), warnings)
    }

    /// Move the old F8 picker preferences into the command binding table.
    pub fn migrate_legacy(store: &SettingsStore) {
        use crate::shortcuts::{
            TOGGLE_BROWSER, TOGGLE_PLUGIN_PICKER, TOGGLE_PROJECT_PICKER, SHOW_PLUGIN_DATABASE,
        };
        let legacy = [
            (TOGGLE_BROWSER, "global_browser"),
            (TOGGLE_PLUGIN_PICKER, "global_plugin_picker"),
            (TOGGLE_PROJECT_PICKER, "global_project_picker"),
            (SHOW_PLUGIN_DATABASE, "global_plugin_database"),
        ];
        let mut bindings = Self::load(store);
        let mut old_keys = Vec::new();
        for (combo, id) in legacy {
            let Some(value) = store.get(combo.key) else {
                continue;
            };
            old_keys.push(combo.key.to_string());
            let Some(chord) = Chord::parse(&value) else {
                continue;
            };
            let key = setting_key(id, 0);
            if store.get(&key).is_some() {
                continue;
            }
            if let Some(command) = COMMANDS.iter().position(|c| c.id == id) {
                bindings.set(store, Slot { command, index: 0 }, Some(chord));
            }
        }
        store.remove(&old_keys);
    }

    pub fn load(store: &SettingsStore) -> Self {
        let mut bindings = Self::default();
        store.read(|s| {
            for (key, value) in s.entries() {
                let Some(rest) = key.strip_prefix(PREFIX) else {
                    continue;
                };
                let parsed = rest.rsplit_once('_').and_then(|(id, slot)| {
                    let index = slot.parse::<usize>().ok()?;
                    let command = COMMANDS.iter().find(|c| c.id == id)?;
                    (index < MAX_SLOTS).then_some((command, index))
                });
                let Some((command, index)) = parsed else {
                    bindings
                        .warnings
                        .push(format!("Unknown shortcut setting {key}"));
                    continue;
                };
                let chord = if value == "-" {
                    Some(None)
                } else {
                    Chord::parse(value).map(Some)
                };
                match chord {
                    Some(chord) if !chord.as_ref().is_some_and(Chord::reserved) => {
                        bindings.overrides.insert((command.id.into(), index), chord);
                    }
                    _ => bindings
                        .warnings
                        .push(format!("Invalid shortcut setting {key}")),
                }
            }
        });
        for warning in &bindings.warnings {
            eprintln!("{warning}");
        }
        bindings.rebuild();
        bindings
    }

    pub fn chord(&self, slot: Slot) -> Option<Chord> {
        let command = COMMANDS.get(slot.command)?;
        self.overrides
            .get(&(command.id.into(), slot.index))
            .cloned()
            .unwrap_or_else(|| {
                command
                    .defaults
                    .get(slot.index)
                    .and_then(|s| Chord::parse(s))
            })
    }

    pub fn matches(&self, id: &str, chord: &Chord) -> bool {
        let Some(command) = COMMANDS.iter().position(|c| c.id == id) else {
            return false;
        };
        if self.overrides.is_empty() {
            return COMMANDS[command]
                .defaults
                .iter()
                .any(|key| Chord::parse(key).as_ref() == Some(chord));
        }
        self.routes.get(chord).is_some_and(|routes| {
            routes
                .iter()
                .any(|(slot, active)| *active && slot.command == command)
        })
    }

    pub fn slots(&self, command: usize) -> Vec<Slot> {
        let c = &COMMANDS[command];
        let last = (0..MAX_SLOTS)
            .rev()
            .find(|&index| self.chord(Slot { command, index }).is_some());
        let count = last
            .map_or(1, |i| (i + 2).min(MAX_SLOTS))
            .max(c.defaults.len());
        (0..count).map(|index| Slot { command, index }).collect()
    }

    pub fn conflict(&self, slot: Slot, chord: &Chord) -> Option<Slot> {
        self.conflicts_for(slot, chord).into_iter().next()
    }

    fn conflicts_for(&self, slot: Slot, chord: &Chord) -> Vec<Slot> {
        let scope = COMMANDS[slot.command].scope;
        COMMANDS
            .iter()
            .enumerate()
            .filter(|(_, c)| scope.overlaps(c.scope))
            .flat_map(|(command, _)| {
                (0..MAX_SLOTS)
                    .map(move |index| Slot { command, index })
                    .filter(move |&other| {
                        let same_factory_key = COMMANDS[slot.command]
                            .defaults
                            .get(slot.index)
                            .and_then(|s| Chord::parse(s))
                            .as_ref()
                            == Some(chord)
                            && COMMANDS[other.command]
                                .defaults
                                .get(other.index)
                                .and_then(|s| Chord::parse(s))
                                .as_ref()
                                == Some(chord);
                        other != slot
                            && !same_factory_key
                            && self.chord(other).as_ref() == Some(chord)
                    })
            })
            .collect()
    }

    /// Replace every overlapping binding for this combination.
    pub fn replace(&mut self, store: &SettingsStore, slot: Slot, chord: Chord) {
        for other in self.conflicts_for(slot, &chord) {
            self.set(store, other, None);
        }
        self.set(store, slot, Some(chord));
    }

    fn rebuild(&mut self) {
        self.conflicts.clear();
        self.routes.clear();
        if self.overrides.is_empty() {
            return;
        }
        for (command, c) in COMMANDS.iter().enumerate() {
            for index in 0..MAX_SLOTS {
                let slot = Slot { command, index };
                let default = c.defaults.get(index).and_then(|s| Chord::parse(s));
                let effective = self.chord(slot);
                if let Some(chord) = default.as_ref()
                    && Some(chord) != effective.as_ref()
                {
                    self.routes
                        .entry(chord.clone())
                        .or_default()
                        .push((slot, false));
                }
                if let Some(chord) = effective {
                    self.routes.entry(chord).or_default().push((slot, true));
                }
            }
        }
        for (command, c) in COMMANDS.iter().enumerate() {
            for index in 0..MAX_SLOTS {
                if !self.overrides.contains_key(&(c.id.into(), index)) {
                    continue;
                }
                let slot = Slot { command, index };
                if let Some(chord) = self.chord(slot) {
                    for other in self.conflicts_for(slot, &chord) {
                        self.conflicts.insert((command, index), other);
                        self.conflicts.insert((other.command, other.index), slot);
                    }
                }
            }
        }
    }

    pub fn conflicting(&self, slot: Slot) -> Option<Slot> {
        self.conflicts.get(&(slot.command, slot.index)).copied()
    }

    /// Save only differences from the factory binding. An explicit unbind is '-'.
    pub fn set(&mut self, store: &SettingsStore, slot: Slot, chord: Option<Chord>) {
        let command = &COMMANDS[slot.command];
        let default = command
            .defaults
            .get(slot.index)
            .and_then(|s| Chord::parse(s));
        let key = setting_key(command.id, slot.index);
        let map_key = (command.id.to_string(), slot.index);
        if chord == default {
            self.overrides.remove(&map_key);
            store.remove(&[key]);
        } else {
            let value = chord.as_ref().map_or_else(|| "-".into(), Chord::stored);
            self.overrides.insert(map_key, chord);
            store.write(&key, &value);
        }
        self.rebuild();
    }

    pub fn reset_all(&mut self, store: &SettingsStore) {
        let keys: Vec<_> = store.read(|s| {
            s.entries()
                .filter(|(key, _)| key.starts_with(PREFIX))
                .map(|(key, _)| key.to_string())
                .collect()
        });
        store.remove(&keys);
        self.overrides.clear();
        self.conflicts.clear();
        self.routes.clear();
        self.recording = None;
        self.pending = None;
    }

    /// Return the command to dispatch, or suppress a removed default. Unchanged
    /// keys continue through the existing handlers, preserving their behavior.
    pub fn resolve(&self, chord: &Chord, active: [Option<Scope>; 2]) -> Resolution {
        let Some(routes) = self.routes.get(chord) else {
            return Resolution::Pass;
        };
        let scopes = [active[0], active[1], Some(Scope::Global)];
        let mut masked = false;
        for scope in scopes.into_iter().flatten() {
            for &(slot, effective) in routes
                .iter()
                .filter(|(slot, _)| COMMANDS[slot.command].scope == scope)
            {
                if !effective {
                    masked = true;
                    continue;
                }
                let command = &COMMANDS[slot.command];
                let default = command
                    .defaults
                    .get(slot.index)
                    .and_then(|s| Chord::parse(s));
                if default.as_ref() == Some(chord) && !masked {
                    return Resolution::Pass;
                }
                let canonical = default
                    .or_else(|| Chord::parse(command.defaults[0]))
                    .unwrap();
                return Resolution::Invoke(slot.command, canonical);
            }
        }
        if masked {
            Resolution::Suppress
        } else {
            Resolution::Pass
        }
    }

    /// Resolve a widget's own shortcuts before its text input consumes them.
    pub fn resolve_local(&self, chord: &Chord, scope: Scope) -> Resolution {
        let Some(routes) = self.routes.get(chord) else {
            return Resolution::Pass;
        };
        let mut masked = false;
        for &(slot, effective) in routes
            .iter()
            .filter(|(slot, _)| COMMANDS[slot.command].scope == scope)
        {
            if !effective {
                masked = true;
                continue;
            }
            let command = &COMMANDS[slot.command];
            let default = command
                .defaults
                .get(slot.index)
                .and_then(|key| Chord::parse(key));
            if default.as_ref() == Some(chord) && !masked {
                return Resolution::Pass;
            }
            return Resolution::Invoke(
                slot.command,
                default
                    .or_else(|| Chord::parse(command.defaults[0]))
                    .unwrap(),
            );
        }
        if masked {
            Resolution::Suppress
        } else {
            Resolution::Pass
        }
    }

    pub fn menu_key(&self, label: &str, original: &str) -> String {
        if self.overrides.is_empty() {
            return original.into();
        }
        let id = match label {
            "Browser" => Some("global_browser"),
            "Plugin palette" => Some("global_plugin_picker"),
            "Clip palette" => Some("global_project_picker"),
            "Plugin library" => Some("global_plugin_database"),
            _ => None,
        };
        let original_chord = Chord::parse(original);
        let command = COMMANDS.iter().enumerate().find(|(_, c)| {
            c.scope == Scope::Global
                && if let Some(id) = id {
                    c.id == id
                } else {
                    original_chord.is_some()
                        && c.defaults.iter().any(|s| Chord::parse(s) == original_chord)
                }
        });
        let Some((command, _)) = command else {
            return original.into();
        };
        if let Some(index) = COMMANDS[command]
            .defaults
            .iter()
            .position(|s| Chord::parse(s) == original_chord)
            && self.chord(Slot { command, index }) == original_chord
        {
            return original.into();
        }
        (0..MAX_SLOTS)
            .find_map(|index| self.chord(Slot { command, index }))
            .map_or_else(String::new, |c| c.display())
    }

    pub fn scoped_key(&self, scope: Scope, original: &str) -> String {
        if self.overrides.is_empty() {
            return original.into();
        }
        let Some(chord) = Chord::parse(original) else {
            return original.into();
        };
        let found = [scope, Scope::Global].into_iter().find_map(|scope| {
            COMMANDS
                .iter()
                .enumerate()
                .filter(|(_, c)| c.scope == scope)
                .find_map(|(command, c)| {
                    c.defaults
                        .iter()
                        .position(|key| Chord::parse(key).as_ref() == Some(&chord))
                        .map(|index| Slot { command, index })
                })
        });
        let Some(slot) = found else {
            return original.into();
        };
        match self.chord(slot) {
            Some(current) if current == chord => original.into(),
            Some(current) => current.display(),
            None => String::new(),
        }
    }

    pub fn hint(&self, id: &str, original: &str) -> String {
        if self.overrides.is_empty() {
            return original.into();
        }
        let Some(command) = COMMANDS.iter().position(|c| c.id == id) else {
            return original.into();
        };
        if !self.overrides.keys().any(|(key, _)| key == id) {
            return original.into();
        }
        let keys: Vec<_> = (0..MAX_SLOTS)
            .filter_map(|index| self.chord(Slot { command, index }))
            .map(|c| c.display())
            .collect();
        let Some(start) = original.find(" (") else {
            return original.into();
        };
        let Some(end) = original[start..].find(')').map(|end| start + end + 1) else {
            return original.into();
        };
        let binding = if keys.is_empty() {
            String::new()
        } else {
            format!(" ({})", keys.join(" / "))
        };
        format!("{}{binding}{}", &original[..start], &original[end..])
    }

    pub fn scoped_hint(&self, scope: Scope, key: &str, original: &str) -> String {
        let Some(key) = Chord::parse(key) else {
            return original.into();
        };
        let Some(command) = COMMANDS.iter().find(|c| {
            c.scope == scope
                && c.defaults
                    .iter()
                    .any(|k| Chord::parse(k).as_ref() == Some(&key))
        }) else {
            return original.into();
        };
        self.hint(command.id, original)
    }

    pub fn primary_label(&self, id: &str) -> String {
        let Some(command) = COMMANDS.iter().position(|c| c.id == id) else {
            return String::new();
        };
        (0..MAX_SLOTS)
            .find_map(|index| self.chord(Slot { command, index }))
            .map_or_else(String::new, |chord| chord.display())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Resolution {
    Pass,
    Suppress,
    Invoke(usize, Chord),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(id: &str, index: usize) -> Slot {
        Slot {
            command: COMMANDS.iter().position(|c| c.id == id).unwrap(),
            index,
        }
    }

    #[test]
    fn catalog_has_unique_ids_and_valid_defaults() {
        let mut ids = std::collections::HashSet::new();
        for command in COMMANDS {
            assert!(ids.insert(command.id), "duplicate ID {}", command.id);
            assert!(!command.defaults.is_empty() && command.defaults.len() <= MAX_SLOTS);
            for key in command.defaults {
                assert!(Chord::parse(key).is_some(), "{}: {key}", command.id);
            }
        }
    }

    #[test]
    fn chords_normalize_modifiers_and_layout_digits() {
        assert_eq!(Chord::parse("Shift+Ctrl+S"), Chord::parse("Cmd+Shift+s"));
        assert_eq!(Chord::parse("Ctrl+Ins"), Chord::parse("Ctrl+Insert"));
        assert!(Chord::parse("Ctrl+Shift").is_none());
        assert!(Chord::parse("Ctrl++S").is_none());
        let key = Key::Character("!".into());
        assert_eq!(
            Chord::from_event(&key, false, false, true, Some(KeyCode::Digit1)),
            Chord::parse("Shift+1")
        );
    }

    #[test]
    fn override_routes_and_unbinds_only_in_its_scope() {
        let store = SettingsStore::memory();
        let mut bindings = Bindings::load(&store);
        let save = slot("global_save", 0);
        bindings.set(&store, save, Chord::parse("F13"));
        assert_eq!(
            bindings.resolve(&Chord::parse("Ctrl+S").unwrap(), [None, None]),
            Resolution::Suppress
        );
        assert_eq!(
            bindings.resolve(&Chord::parse("F13").unwrap(), [None, None]),
            Resolution::Invoke(save.command, Chord::parse("Ctrl+S").unwrap())
        );
        let mixer = slot("mixer_solo", 0);
        bindings.set(&store, mixer, Chord::parse("F14"));
        assert_eq!(
            bindings.resolve(&Chord::parse("F14").unwrap(), [None, Some(Scope::Mixer)]),
            Resolution::Invoke(mixer.command, Chord::parse("S").unwrap())
        );
        assert_eq!(
            bindings.resolve(&Chord::parse("F14").unwrap(), [None, Some(Scope::Piano)]),
            Resolution::Pass
        );
    }

    #[test]
    fn conflicts_respect_context_and_replacement() {
        let store = SettingsStore::memory();
        let mut bindings = Bindings::load(&store);
        let mixer = slot("mixer_solo", 0);
        let piano = slot("piano_slide", 0);
        let key = Chord::parse("S").unwrap();
        assert!(bindings.conflict(piano, &key).is_none());
        assert!(bindings.conflict(slot("global_save", 0), &key).is_some());
        let replacement = Chord::parse("F14").unwrap();
        bindings.set(&store, mixer, Some(replacement.clone()));
        assert_eq!(
            bindings.conflict(slot("global_save", 0), &replacement),
            Some(mixer)
        );
        bindings.set(&store, mixer, None);
        bindings.set(&store, slot("global_save", 0), Some(replacement));
        assert!(bindings.conflicting(slot("global_save", 0)).is_none());
    }

    #[test]
    fn toml_roundtrip_ignores_invalid_entries_and_reset_removes_overrides() {
        let store = SettingsStore::memory();
        let mut bindings = Bindings::load(&store);
        let save = slot("global_save", 0);
        bindings.set(&store, save, Chord::parse("Ctrl+Shift+F13"));
        bindings.set(&store, slot("global_save", 1), Chord::parse("F14"));
        bindings.set(&store, slot("global_open", 0), None);
        let copy = SettingsStore::memory();
        copy.import_toml(&store.export_toml());
        copy.write("shortcuts.bind_unknown_0", "F15");
        copy.write("shortcuts.bind_global_record_0", "invalid chord");
        copy.write("shortcuts.bind_global_mixer_0", "Ctrl+Shift+F13");
        let mut loaded = Bindings::load(&copy);
        assert_eq!(loaded.warnings.len(), 2);
        assert_eq!(loaded.chord(save), Chord::parse("Ctrl+Shift+F13"));
        assert_eq!(loaded.chord(slot("global_save", 1)), Chord::parse("F14"));
        assert!(loaded.conflicting(save).is_some());
        loaded.reset_all(&copy);
        assert_eq!(loaded.chord(save), Chord::parse("Ctrl+S"));
        assert!(!copy.export_toml().contains("bind_global_save"));
    }

    #[test]
    fn import_keeps_valid_settings_and_preserves_existing_bindings() {
        let store = SettingsStore::memory();
        let mut bindings = Bindings::load(&store);
        bindings.set(&store, slot("global_save", 0), Chord::parse("F13"));
        let (text, warnings) = Bindings::validate_import(
            "theme = \"dark\"\n[shortcuts]\nbind_global_save_0 = \"bad chord\"\nbind_unknown_0 = \"F14\"\nbind_global_open_0 = \"F15\"",
        );
        assert_eq!(warnings.len(), 2);
        store.import_toml(&text);
        let loaded = Bindings::load(&store);
        assert_eq!(loaded.chord(slot("global_save", 0)), Chord::parse("F13"));
        assert_eq!(loaded.chord(slot("global_open", 0)), Chord::parse("F15"));
        assert_eq!(store.get("theme").as_deref(), Some("dark"));
    }

    #[test]
    fn replacement_clears_all_overlapping_scopes_and_updates_labels() {
        let store = SettingsStore::memory();
        let mut bindings = Bindings::load(&store);
        let save = slot("global_save", 0);
        bindings.replace(&store, save, Chord::parse("Ctrl+C").unwrap());
        assert!(
            bindings
                .conflict(save, &Chord::parse("Ctrl+C").unwrap())
                .is_none()
        );
        let expected_label = if cfg!(target_os = "macos") {
            "Cmd+C"
        } else {
            "Ctrl+C"
        };
        assert_eq!(bindings.menu_key("Save", "Ctrl+S"), expected_label);
        assert_eq!(bindings.scoped_key(Scope::Playlist, "Ctrl+C"), "");
        assert_eq!(bindings.scoped_key(Scope::Piano, "Ctrl+C"), "");
        bindings.reset_all(&store);
        assert_eq!(bindings.menu_key("Save", "Ctrl+S"), "Ctrl+S");
    }

    #[test]
    fn capture_blocks_commands_and_reassigned_keys_reach_the_app() {
        use crate::app::{App, Win};
        let mut app = App::new(None);
        let mixer = slot("global_mixer", 0);
        app.state.settings.bindings.recording = Some(mixer);
        let was_open = app.state.shown(Win::Mixer);
        app.key(&Key::Named(NamedKey::Shift), false, false);
        assert_eq!(app.state.settings.bindings.recording, Some(mixer));
        app.key(&Key::Named(NamedKey::F13), false, false);
        assert!(app.state.settings.bindings.recording.is_none());
        assert_eq!(app.state.shown(Win::Mixer), was_open);
        app.key(&Key::Named(NamedKey::F9), false, false);
        assert_eq!(app.state.shown(Win::Mixer), was_open);
        app.key(&Key::Named(NamedKey::F13), false, false);
        assert_ne!(app.state.shown(Win::Mixer), was_open);

        app.state.settings.bindings.recording = Some(slot("global_save", 0));
        app.key(&Key::Character("o".into()), true, false);
        assert!(app.state.settings.bindings.pending.is_some());
        app.key(&Key::Named(NamedKey::Escape), false, false);
        assert!(app.state.settings.bindings.pending.is_none());
        app.state.settings.bindings.recording = Some(mixer);
        app.key(&Key::Named(NamedKey::Backspace), false, false);
        assert!(app.state.settings.bindings.chord(mixer).is_none());
    }

    #[test]
    fn reassigned_rack_mute_works_with_typing_keyboard_enabled() {
        use crate::app::{App, Win};
        let mut app = App::new(None);
        app.state.z = vec![Win::ChannelRack];
        if !app.typing_on() {
            app.toggle_typing();
        }
        let mute = slot("rack_mute_1", 0);
        app.state
            .settings
            .bindings
            .set(&SettingsStore::memory(), mute, Chord::parse("F14"));
        let was_enabled = app.state.session.project.channels[0].enabled;
        app.key(&Key::Named(NamedKey::F14), false, false);
        assert_ne!(app.state.session.project.channels[0].enabled, was_enabled);
        assert!(app.typing_on());
    }
}

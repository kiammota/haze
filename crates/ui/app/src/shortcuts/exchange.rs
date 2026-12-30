// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Portable shortcut snapshots. Other application settings are never included or applied.

use super::{bindings, PICKER_COMMANDS, ROWS};
use crate::settings_file::{SettingsStore, Store};

const VERSION_KEY: &str = "shortcuts.format_version";
const VERSION: &str = "1";

/// Export customized bindings and the effective MIDI/clip shortcut choices.
pub fn export_toml(store: &SettingsStore, bindings: &bindings::Bindings) -> String {
    let mut pairs = bindings.export_pairs();
    pairs.push((VERSION_KEY.into(), VERSION.into()));
    for combo in &ROWS[4..] {
        pairs.push((combo.key.into(), store.choice(combo).into()));
    }
    let snapshot = SettingsStore::memory();
    snapshot.write_all(&pairs);
    snapshot.export_toml()
}

/// Import shortcuts from a snapshot or merge shortcut entries from a settings TOML.
/// A versioned snapshot replaces bindings; an unversioned file only changes its valid entries.
pub fn import_toml(store: &SettingsStore, text: &str) -> Result<(usize, Vec<String>), String> {
    let source = Store::parse(text);
    let snapshot = match source.get(VERSION_KEY) {
        Some(VERSION) => true,
        Some(version) => return Err(format!("Unsupported shortcut format version {version}")),
        None => false,
    };
    let mut pairs = Vec::new();
    let mut warnings = Vec::new();
    for (key, value) in source.entries() {
        if key.starts_with("shortcuts.bind_") {
            if bindings::Bindings::valid_setting(key, value) {
                pairs.push((key.to_string(), value.to_string()));
            } else {
                warnings.push(format!("Ignored invalid or unknown shortcut {key}"));
            }
        } else if let Some(row) = ROWS[4..].iter().find(|row| row.key == key) {
            if row.choices.contains(&value) {
                pairs.push((key.to_string(), value.to_string()));
            } else {
                warnings.push(format!("Ignored invalid shortcut choice {key}"));
            }
        }
    }
    // Older settings used separate F8 picker preferences. Prefer a binding when both are present.
    for (row, id) in ROWS.iter().zip(PICKER_COMMANDS) {
        let Some(value) = source.get(row.key) else {
            continue;
        };
        let key = bindings::setting_key(id, 0);
        if pairs.iter().any(|(existing, _)| *existing == key) {
            continue;
        }
        if row.choices.contains(&value) {
            pairs.push((key, value.into()));
        } else {
            warnings.push(format!("Ignored invalid shortcut choice {}", row.key));
        }
    }
    if pairs.is_empty() {
        return Err("No valid shortcuts found".into());
    }
    // A damaged snapshot must not erase the current bindings.
    if snapshot && !warnings.is_empty() {
        return Err(warnings.join(", "));
    }
    if snapshot {
        bindings::Bindings::default().reset_all(store);
    }
    let legacy_keys: Vec<_> = ROWS[..4]
        .iter()
        .filter(|row| snapshot || source.get(row.key).is_some())
        .map(|row| row.key.to_string())
        .collect();
    store.remove(&legacy_keys);
    let count = pairs.len();
    store.write_all(&pairs);
    Ok((count, warnings))
}

impl crate::app::App {
    pub(crate) fn shortcuts_toml_dialog(&mut self, save: bool) {
        use crate::{
            dialog::Then,
            filedlg::{FileDlg, Mode},
        };

        let (mode, title, then) = if save {
            (Mode::Save, "Export shortcuts (TOML)", Then::ShortcutsExport)
        } else {
            (Mode::Open, "Import shortcuts (TOML)", Then::ShortcutsImport)
        };
        let dir = paths::user_dir();
        let mut dialog = FileDlg::new(mode, title, "shortcuts_toml", then)
            .filter("TOML shortcuts", &["toml"])
            .start(dir.as_deref());
        if save {
            dialog = dialog.name("haze-shortcuts.toml");
        }
        self.file_dialog(dialog);
    }

    fn shortcut_exchange_message(&mut self, message: String) {
        self.state.settings.feedback = Some(message.clone());
        self.state.message = Some(message);
        self.invalidate();
    }

    pub(crate) fn import_shortcuts_toml(&mut self, path: std::path::PathBuf) {
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => {
                return self.shortcut_exchange_message(format!(
                    "Could not read {}: {error}",
                    path.display()
                ));
            }
        };
        let store = crate::settings_file::store();
        match import_toml(&store, &text) {
            Ok((count, warnings)) => {
                self.state.settings.bindings = bindings::Bindings::load(&store);
                let mut message =
                    format!("Imported {count} shortcut entries from {}", path.display());
                if let Some(warning) = warnings.first() {
                    message.push_str(&format!(" · {warning}"));
                }
                self.shortcut_exchange_message(message);
            }
            Err(error) => {
                self.shortcut_exchange_message(format!("Could not import shortcuts: {error}"))
            }
        }
    }

    pub(crate) fn export_shortcuts_toml(&mut self, mut path: std::path::PathBuf) {
        if path.extension().is_none() {
            path.set_extension("toml");
        }
        let text = export_toml(
            &crate::settings_file::store(),
            &self.state.settings.bindings,
        );
        let message = match std::fs::write(&path, text) {
            Ok(()) => format!("Exported shortcuts to {}", path.display()),
            Err(error) => format!("Could not export {}: {error}", path.display()),
        };
        self.shortcut_exchange_message(message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bindings::{Bindings, Chord, Slot, COMMANDS};

    fn slot(id: &str, index: usize) -> Slot {
        Slot {
            command: COMMANDS
                .iter()
                .position(|command| command.id == id)
                .unwrap(),
            index,
        }
    }

    #[test]
    fn snapshot_roundtrips_only_shortcuts_and_replaces_old_bindings() {
        let source = SettingsStore::memory();
        source.write("theme", "dark");
        source.write(ROWS[4].key, "Shift");
        let mut bindings = Bindings::load(&source);
        bindings.set(&source, slot("global_save", 0), None);
        bindings.set(&source, slot("global_save", 2), Chord::parse("F13"));
        let text = export_toml(&source, &bindings);
        assert!(!text.contains("theme"));
        assert!(text.contains("[shortcuts]"));

        let target = SettingsStore::memory();
        target.write("theme", "light");
        let mut old = Bindings::load(&target);
        old.set(&target, slot("global_open", 0), Chord::parse("F14"));
        import_toml(&target, &text).unwrap();
        let loaded = Bindings::load(&target);
        assert_eq!(loaded.chord(slot("global_save", 0)), None);
        assert_eq!(loaded.chord(slot("global_save", 2)), Chord::parse("F13"));
        assert_eq!(loaded.chord(slot("global_open", 0)), Chord::parse("Ctrl+O"));
        assert_eq!(target.choice(ROWS[4]), "Shift");
        assert_eq!(target.get("theme").as_deref(), Some("light"));
    }

    #[test]
    fn unversioned_settings_merge_only_valid_shortcuts() {
        let store = SettingsStore::memory();
        store.write("theme", "light");
        let mut bindings = Bindings::load(&store);
        bindings.set(&store, slot("global_save", 0), Chord::parse("F13"));
        let (count, warnings) = import_toml(
            &store,
            "theme = \"dark\"\n[shortcuts]\nbind_global_open_0 = \"F15\"\nbind_unknown_0 = \"F14\"",
        )
        .unwrap();
        assert_eq!((count, warnings.len()), (1, 1));
        let loaded = Bindings::load(&store);
        assert_eq!(loaded.chord(slot("global_save", 0)), Chord::parse("F13"));
        assert_eq!(loaded.chord(slot("global_open", 0)), Chord::parse("F15"));
        assert_eq!(store.get("theme").as_deref(), Some("light"));
    }

    #[test]
    fn damaged_or_future_snapshots_leave_the_store_unchanged() {
        let store = SettingsStore::memory();
        Bindings::load(&store).set(&store, slot("global_save", 0), Chord::parse("F13"));
        let before = store.export_toml();
        for text in [
            "[shortcuts]\nformat_version = 1\nbind_global_open_0 = \"bad chord\"",
            "[shortcuts]\nformat_version = 2\nbind_global_open_0 = \"F15\"",
            "theme = \"dark\"",
        ] {
            assert!(import_toml(&store, text).is_err());
            assert_eq!(store.export_toml(), before);
        }
    }

    #[test]
    fn legacy_picker_choices_import_as_bindings() {
        let store = SettingsStore::memory();
        let text = format!("{} = \"Ctrl+F8\"\n{} = \"Shift\"", ROWS[0].key, ROWS[4].key);
        import_toml(&store, &text).unwrap();
        assert_eq!(
            Bindings::load(&store).chord(slot(PICKER_COMMANDS[0], 0)),
            Chord::parse("Ctrl+F8")
        );
        assert_eq!(store.choice(ROWS[4]), "Shift");
        assert!(store.get(ROWS[0].key).is_none());
    }

    #[test]
    fn settings_buttons_export_and_import_a_shortcut_file() {
        use crate::app::App;
        use crate::dialog::fake;
        use crate::views::settings::{self, SAct};

        let path = std::env::temp_dir().join(format!(
            "haze-shortcuts-{}-{}.toml",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut app = App::new(None);
        app.open_settings(settings::SHORTCUTS);
        let store = crate::settings_file::store();
        let save = slot("global_save", 0);
        app.state
            .settings
            .bindings
            .set(&store, save, Chord::parse("F13"));
        fake::answer(Some(path.clone()));
        app.settings_act(SAct::Button("Export shortcuts..."));
        assert!(std::fs::read_to_string(&path).unwrap().contains("F13"));

        app.state
            .settings
            .bindings
            .set(&store, save, Chord::parse("F14"));
        fake::answer(Some(path.clone()));
        app.settings_act(SAct::Button("Import shortcuts..."));
        assert_eq!(app.state.settings.bindings.chord(save), Chord::parse("F13"));
        std::fs::remove_file(path).unwrap();
    }
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The interface's settings: the store of its session (`session::settings_file`), one for the program, read through
//! these functions where no session is in reach (drawing, scaling, key names). The app gives its session this store
//! (`App::new`); each test thread has one of its own, in memory, so tests never read or write the user folder.

pub use session::settings_file::*;

#[cfg(not(any(test, feature = "test-util")))]
static STORE: std::sync::OnceLock<SettingsStore> = std::sync::OnceLock::new();

#[cfg(any(test, feature = "test-util"))]
thread_local! {
    static TEST: SettingsStore = SettingsStore::memory();
}

/// The program's store: the user folder's, read at the first use.
pub fn store() -> SettingsStore {
    #[cfg(any(test, feature = "test-util"))]
    return TEST.with(SettingsStore::clone);
    #[cfg(not(any(test, feature = "test-util")))]
    STORE.get_or_init(SettingsStore::user).clone()
}

/// Runs `f` on the settings.
pub fn read<R>(f: impl FnOnce(&Store) -> R) -> R {
    store().read(f)
}

/// Sets `key` to `value` (one line) and keeps the file when that changed it.
pub fn write(key: &str, value: &str) {
    store().write(key, value);
}

/// Sets each key to its value, keeping the file once.
pub fn write_all(pairs: &[(String, String)]) {
    store().write_all(pairs);
}

/// `key`'s value as text, `None` when it is not set or empty.
pub fn get(key: &str) -> Option<String> {
    store().get(key)
}

/// A switch kept as `1` / `0` under `key`; `default` when it is not set or is something else.
pub fn flag(key: &str, default: bool) -> bool {
    store().flag(key, default)
}

/// Keeps switch `key` as `1` / `0`.
pub fn set_flag(key: &str, on: bool) {
    store().set_flag(key, on);
}

/// Serializes all current settings as valid TOML.
pub fn export_toml() -> String {
    store().export_toml()
}

/// Imports settings from TOML text directly into the live store and persists `settings.toml`.
pub fn import_toml(toml_text: &str) -> usize {
    store().import_toml(toml_text)
}

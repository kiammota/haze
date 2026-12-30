// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Mouse travel before a press on an item becomes a drag (spec §3).
pub(super) const DRAG_START: f32 = 4.0;
/// How long a clicked sample plays (spec §7).
pub(super) const PREVIEW_LIMIT: std::time::Duration = std::time::Duration::from_secs(5);

/// A dropped folder root out of the browser (spec §6, §8), with its Browser name and its open nodes.
pub(super) fn remove_root(s: &mut crate::app::State, path: &std::path::Path) -> String {
    let key = view::disk_key(path);
    s.browser_folders.retain(|f| f != path);
    s.browser_names.remove(path);
    save_folders(s);
    let below = format!("{key}/");
    s.browser_open
        .retain(|k| *k != key && !k.starts_with(&below));
    s.browser_scroll = s.browser_scroll.min(view::max_scroll(s));
    format!("Removed {} from the browser", path.display())
}

/// Opens folder `dir` in the system's file manager (tests: nothing).
pub(super) fn open_folder(dir: &std::path::Path) {
    let _ = crate::file_system::open_folder(dir);
}

/// `browser.txt` in the user folder: `width=` the browser's width in px (anything else, or missing, = the default).
pub(super) fn width_file() -> Option<std::path::PathBuf> {
    if cfg!(test) {
        return None;
    }
    paths::user_file("browser.txt")
}

/// The value of `key=` in `browser.txt`'s text.
pub(super) fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines()
        .filter_map(|l| l.split_once('='))
        .find(|(k, _)| k.trim() == key)
        .map(|(_, v)| v.trim())
}

pub(super) fn parse_width(text: &str) -> f32 {
    let w = value(text, "width").and_then(|v| v.parse::<f32>().ok());
    w.filter(|w| w.is_finite())
        .map_or(crate::views::BROWSER_W, |w| w.max(crate::views::BROWSER_W))
}

/// `options=` the options-menu toggles that are on, by name, comma-separated (spec §4); missing = the defaults.
pub(super) fn parse_opts(text: &str) -> std::collections::HashSet<&'static str> {
    match value(text, "options") {
        Some(v) => v
            .split(',')
            .filter_map(|o| view::ALL_OPTS.iter().copied().find(|k| *k == o.trim()))
            .collect(),
        None => view::DEFAULT_OPTS.iter().copied().collect(),
    }
}

/// The options kept from the last run (`settings.toml`, falling back to legacy `browser.txt`; tests: defaults).
pub fn load_opts() -> std::collections::HashSet<&'static str> {
    if cfg!(test) {
        return parse_opts("");
    }
    if let Some(v) = crate::settings_file::get("browser.options") {
        return parse_opts(&format!(
            "options={v}
"
        ));
    }
    let legacy = width_file()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_default();
    if let Some(v) = value(&legacy, "options") {
        crate::settings_file::write("browser.options", v);
    }
    parse_opts(&legacy)
}

/// `browser.txt` with `key=` set to `v`, its other lines kept.
#[cfg(test)]
pub(super) fn with_value(text: &str, key: &str, v: &str) -> String {
    let mut out: String = text
        .lines()
        .filter(|l| l.split_once('=').is_none_or(|(k, _)| k.trim() != key))
        .map(|l| format!("{l}\n"))
        .collect();
    out.push_str(&format!("{key}={v}\n"));
    out
}

pub(super) fn save_value(key: &str, v: &str) {
    if cfg!(test) {
        return;
    }
    crate::settings_file::write(&format!("browser.{key}"), v);
}

/// Keeps the options for the next run.
pub(super) fn save_opts(opts: &std::collections::HashSet<&'static str>) {
    let on: Vec<&str> = view::ALL_OPTS
        .iter()
        .copied()
        .filter(|k| opts.contains(k))
        .collect();
    save_value("options", &on.join(","));
}

/// The browser's width kept from the last run (`settings.toml`, falling back to legacy `browser.txt`; tests: default).
pub fn load_width() -> f32 {
    if cfg!(test) {
        return crate::views::BROWSER_W;
    }
    if let Some(v) = crate::settings_file::get("browser.width") {
        return parse_width(&format!(
            "width={v}
"
        ));
    }
    let legacy = width_file()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_default();
    if let Some(v) = value(&legacy, "width") {
        crate::settings_file::write("browser.width", v);
    }
    parse_width(&legacy)
}

/// Keeps the browser's width for the next run.
pub fn save_width(w: f32) {
    save_value("width", &w.to_string());
}

/// `browser_favorites.txt` in the user folder: one favorite per line, its path, a tab, its label.
pub(super) fn favs_file() -> Option<std::path::PathBuf> {
    if cfg!(test) {
        return None;
    }
    paths::user_file("browser_favorites.txt")
}

pub(super) fn parse_favs(text: &str) -> Vec<Fav> {
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let (path, label) = l.split_once('\t').unwrap_or((l, ""));
            let label = if label.is_empty() {
                path.rsplit(['/', '\\']).next().unwrap_or(path)
            } else {
                label
            };
            Fav {
                path: path.to_string(),
                label: label.to_string(),
            }
        })
        .collect()
}

pub(super) fn favs_text(favs: &[Fav]) -> String {
    favs.iter()
        .map(|f| format!("{}\t{}\n", f.path, f.label))
        .collect()
}

/// The favorite files kept from the last run.
pub fn load_favs() -> Vec<Fav> {
    favs_file()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|t| parse_favs(&t))
        .unwrap_or_default()
}

pub(super) fn save_favs(favs: &[Fav]) {
    let Some(p) = favs_file() else { return };
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(p, favs_text(favs));
}

/// The folders the index reads (spec §11): the dropped folders and the project's data folder.
pub fn index_roots(s: &crate::app::State) -> Vec<std::path::PathBuf> {
    let mut v = s.browser_folders.clone();
    v.extend(crate::data_folder_ui::folder(s));
    v
}

/// `browser_folders.txt` in the user folder (`paths::user_dir`): one dropped folder per line (spec §6), its Browser
/// name after a tab when it has one (`crate::search_folders::file_text`).
pub(super) fn folders_file() -> Option<std::path::PathBuf> {
    if cfg!(test) {
        return None;
    }
    paths::user_file("browser_folders.txt")
}

pub(super) fn read_folders() -> Vec<(std::path::PathBuf, String)> {
    let Some(text) = folders_file().and_then(|p| std::fs::read_to_string(p).ok()) else {
        return Vec::new();
    };
    crate::search_folders::parse_file(&text)
}

pub fn load_folders() -> Vec<std::path::PathBuf> {
    read_folders().into_iter().map(|f| f.0).collect()
}

/// The dropped folders' Browser names.
pub fn load_names() -> std::collections::BTreeMap<std::path::PathBuf, String> {
    read_folders()
        .into_iter()
        .filter(|f| !f.1.is_empty())
        .collect()
}

/// Keeps the dropped folders and their names.
pub fn save_folders(s: &crate::app::State) {
    let Some(p) = folders_file() else { return };
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(
        p,
        crate::search_folders::file_text(&s.browser_folders, &s.browser_names),
    );
}

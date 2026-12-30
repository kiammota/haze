// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Where Haze keeps its own files: settings, the remembered theme and design, presets, browser folders.
//!
//! One folder per user, shared by the application and its own plugins (a plugin runs in its own module and reads the
//! theme from here itself):
//!
//! - Windows: `%APPDATA%\Haze`
//! - macOS: `~/Library/Application Support/Haze`
//! - Linux and other Unix: `$XDG_CONFIG_HOME/Haze`, else `~/.config/Haze`
//!
//! `HAZE_USER_DIR` overrides the folder on every platform. Targets without a file system (the web) have none.

use std::path::PathBuf;

mod resources;
pub use resources::bundled_resources;

/// The folder's own name inside the platform's per-user settings folder.
const APP: &str = "Haze";
/// Its name before the rename to Haze (`legacy_dir`).
const LEGACY: &str = "OpenStudio";

/// Haze's per-user folder, or `None` when the platform has none (or its variables are not set). It may not
/// exist yet: writers create it.
pub fn user_dir() -> Option<PathBuf> {
    if let Some(d) = var("HAZE_USER_DIR") {
        return Some(d);
    }
    platform_dir().map(|d| d.join(APP))
}

/// The legacy per-user folder, which the app moves to [`user_dir`] once. `None` when `HAZE_USER_DIR` chooses the folder.
pub fn legacy_dir() -> Option<PathBuf> {
    if var("HAZE_USER_DIR").is_some() {
        return None;
    }
    platform_dir().map(|d| d.join(LEGACY))
}

/// A file or folder inside [`user_dir`].
pub fn user_file(name: &str) -> Option<PathBuf> {
    user_dir().map(|d| d.join(name))
}

/// A set, absolute environment variable (empty and relative values are ignored, as XDG asks).
fn var(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

#[cfg(windows)]
fn platform_dir() -> Option<PathBuf> {
    var("APPDATA")
}

#[cfg(target_os = "macos")]
fn platform_dir() -> Option<PathBuf> {
    var("HOME").map(|h| h.join("Library").join("Application Support"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_dir() -> Option<PathBuf> {
    var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|h| h.join(".config")))
}

#[cfg(not(any(windows, unix)))]
fn platform_dir() -> Option<PathBuf> {
    None
}

/// Default FL Studio install folder (data path): `HAZE_FACTORY` if set, else the newest FL Studio install
/// found on Windows, else the usual path.
pub fn default_fl_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("HAZE_FACTORY").map(PathBuf::from) {
        return p;
    }
    #[cfg(windows)]
    if let Some(p) = win_fl_dir() {
        return p;
    }
    PathBuf::from(r"C:\Program Files\Image-Line\FL Studio 2026")
}

#[cfg(windows)]
fn win_fl_dir() -> Option<PathBuf> {
    let exact = PathBuf::from(r"C:\Program Files\Image-Line\FL Studio 2026");
    if exact.is_dir() {
        return Some(exact);
    }
    let mut bases = Vec::new();
    for env in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(v) = std::env::var_os(env) {
            let p = PathBuf::from(v).join("Image-Line");
            if !bases.contains(&p) {
                bases.push(p);
            }
        }
    }
    for fallback in [
        r"C:\Program Files\Image-Line",
        r"C:\Program Files (x86)\Image-Line",
    ] {
        let p = PathBuf::from(fallback);
        if !bases.contains(&p) {
            bases.push(p);
        }
    }
    let mut found: Vec<PathBuf> = bases
        .into_iter()
        .filter_map(|b| std::fs::read_dir(b).ok())
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("FL Studio"))
                && (p.join("Data").join("Patches").is_dir()
                    || p.join("Plugins").join("Fruity").is_dir())
        })
        .collect();
    found.sort();
    found.pop()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_is_named_after_the_app() {
        // Whatever the platform resolves to, the last part is ours (unless overridden).
        if std::env::var_os("HAZE_USER_DIR").is_none()
            && let Some(d) = user_dir()
        {
            assert_eq!(d.file_name().and_then(|n| n.to_str()), Some(APP));
            assert!(d.is_absolute());
        }
        assert_eq!(
            user_file("monitor.txt").map(|f| f.file_name().unwrap().to_owned()),
            user_dir().map(|_| "monitor.txt".into())
        );
        // The old folder sits next to it.
        if let (Some(old), Some(new)) = (legacy_dir(), user_dir()) {
            assert_eq!(old.parent(), new.parent());
            assert_eq!(old.file_name().and_then(|n| n.to_str()), Some(LEGACY));
        }
    }
}

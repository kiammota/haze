// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Platform abstraction for opening folders and revealing files.
//! Native system tools are preferred; callers fall back to Haze's internal UI
//! separately because a missing desktop integration must not be assumed.

use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenFolderResult {
    Started,
    Unavailable,
}

pub fn native_available() -> bool {
    if cfg!(windows) || cfg!(target_os = "macos") {
        true
    } else {
        std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some()
    }
}

pub fn open_folder(path: &Path) -> OpenFolderResult {
    if cfg!(test) || !path.is_dir() {
        return OpenFolderResult::Unavailable;
    }
    #[cfg(windows)]
    let status = Command::new("explorer").arg(path).spawn();
    #[cfg(target_os = "macos")]
    let status = Command::new("open").arg(path).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let status = if Command::new("gio").arg("open").arg(path).status().is_ok() {
        return OpenFolderResult::Started;
    } else if std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some()
    {
        Command::new("xdg-open").arg(path).spawn()
    } else {
        return OpenFolderResult::Unavailable;
    };
    if status.is_ok() {
        OpenFolderResult::Started
    } else {
        OpenFolderResult::Unavailable
    }
}

pub fn reveal_file(path: &Path) -> OpenFolderResult {
    if cfg!(test) || !path.is_file() {
        return OpenFolderResult::Unavailable;
    }
    #[cfg(windows)]
    let status = Command::new("explorer")
        .arg(format!("/select,{}", path.display()))
        .spawn();
    #[cfg(target_os = "macos")]
    let status = Command::new("open").arg("-R").arg(path).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let status = path.parent().map_or(
        Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "no parent",
        )),
        |dir| {
            (open_folder(dir) == OpenFolderResult::Started)
                .then_some(())
                .ok_or_else(|| std::io::Error::other("unavailable"))
        },
    );
    if status.is_ok() {
        OpenFolderResult::Started
    } else {
        OpenFolderResult::Unavailable
    }
}

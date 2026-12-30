// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! FILE's project file rows (also TOOLS ▸ Delete unused files and save project): Revert to last backup, Save as
//! template..., New from template ▸, Save to new project folder... and Delete unused files and save project.
//!
//! Revert opens the newest backup of the project (autosaved or overwritten, by the time in its name) from the
//! project's backup folder and the global one, under the project's own name: the project file is not touched until the
//! next save. Haze has no factory templates: Save as template... writes a copy of the project into the
//! Templates folder of the user folder (`crate::templates`, category `User` unless a category folder was picked), and
//! New from template ▸ lists the templates there by category, then Empty. Save to new project folder... saves into a
//! new folder named after the project, in the folder picked, which becomes its data folder. Delete unused files looks
//! only in the data folder's Samples, Recorded and Rendered folders, and only when no other project file lies in the
//! data folder.
// spec: ui/project-templates.md, ui/menu-submenus.md §1, §4, ui/data-folder.md

use std::path::{Path, PathBuf};

/// The category Save as template... writes to when no category folder was picked.
pub const USER_CATEGORY: &str = "User";
/// The data folder's folders Delete unused files looks in: the copied samples, the recordings and the renders.
pub const SCANNED: [&str; 3] = [crate::data_folder::SAMPLES_DIR, "Recorded", "Rendered"];
/// The names the delete question lists before "and N more".
pub const LISTED: usize = 10;

/// The newest backup of project `name` in folders `dirs`: an autosave or an "overwritten on" copy, by the time in its
/// name (an autosave wins a tie: it is the later state).
pub fn newest_backup(dirs: &[PathBuf], name: &str) -> Option<PathBuf> {
    type BackupCandidate = ((u32, u32, u32, u32, u32), bool, PathBuf);
    let mut best: Option<BackupCandidate> = None;
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for e in entries.flatten() {
            let Some(file) = e.file_name().to_str().map(str::to_string) else {
                continue;
            };
            let found = crate::backup::saved_at(&file, name, "autosaved")
                .map(|t| (t, true))
                .or_else(|| {
                    crate::backup::saved_at(&file, name, "overwritten").map(|t| (t, false))
                });
            let Some((t, auto)) = found else { continue };
            if best
                .as_ref()
                .is_none_or(|(bt, ba, _)| (t, auto) > (*bt, *ba))
            {
                best = Some((t, auto, e.path()));
            }
        }
    }
    best.map(|(_, _, p)| p)
}

/// Two paths name the same file (Windows: whatever the case).
fn same_file(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| {
        let s = std::path::absolute(p)
            .unwrap_or_else(|_| p.to_path_buf())
            .to_string_lossy()
            .replace('\\', "/");
        if cfg!(windows) { s.to_lowercase() } else { s }
    };
    norm(a) == norm(b)
}

/// The files under `dir`, every folder down.
fn files_under(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        match e.file_type() {
            Ok(t) if t.is_dir() => files_under(&p, out),
            Ok(t) if t.is_file() => out.push(p),
            _ => {}
        }
    }
}

/// The files of data folder `dir` the project does not use (`used`: the files it refers to): those in its Samples,
/// What Save writes: Haze's native HZ project container.
pub const EXT: &str = "hz";
/// Haze's legacy native project extension.
pub const LEGACY_EXT: &str = "lemon";

/// The project files Haze opens: native HZ, legacy Lemon, and FLP imports.
pub const PROJECT_EXTS: [&str; 3] = [EXT, LEGACY_EXT, "flp"];

/// Whether `p` is a project file by its extension (`.hz`, `.lemon` or `.flp`).
pub fn is_project(p: &Path) -> bool {
    p.extension()
        .is_some_and(|e| PROJECT_EXTS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// Whether `p` is an FLP: Save does not write over it but asks for a `.lemon` name (spec: flp/lemon-format.md
/// "Opening and saving").
pub fn is_flp(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("flp"))
}

/// Whether `p` is Haze's native HZ container.
pub fn is_hz(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXT))
}

/// Whether `p` is a legacy Lemon container.
pub fn is_lemon(p: &Path) -> bool {
    p.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(LEGACY_EXT))
}

/// `p` with the `.hz` extension.
pub fn as_hz(p: &Path) -> PathBuf {
    p.with_extension(EXT)
}

/// Legacy alias: use `as_hz` for new native projects.
pub fn as_lemon(p: &Path) -> PathBuf {
    p.with_extension(LEGACY_EXT)
}

/// Recorded and Rendered folders, project files never. Sorted by path.
pub fn unused_files(dir: &Path, used: &[PathBuf]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for sub in SCANNED {
        files_under(&dir.join(sub), &mut found);
    }
    found.retain(|f| !is_project(f) && !used.iter().any(|u| same_file(f, u)));
    found.sort();
    found
}

/// Whether data folder `dir` holds a project file other than `own`: then it is not this project's alone, and Delete
/// unused files leaves it alone.
pub fn shared_folder(dir: &Path, own: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|r| {
        r.flatten()
            .any(|e| is_project(&e.path()) && e.path().is_file() && !same_file(&e.path(), own))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("os_projfiles_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn at(m: u32, d: u32, h: u32, min: u32) -> chrono::NaiveDateTime {
        chrono::NaiveDate::from_ymd_opt(2026, m, d)
            .unwrap()
            .and_hms_opt(h, min, 0)
            .unwrap()
    }

    #[test]
    fn hz_is_default_and_lemon_is_legacy() {
        assert_eq!(EXT, "hz");
        assert_eq!(LEGACY_EXT, "lemon");
        assert!(is_hz(Path::new("Song.HZ")));
        assert!(is_lemon(Path::new("Song.lemon")));
        assert!(is_project(Path::new("Song.hz")));
        assert!(is_project(Path::new("Song.lemon")));
        assert_eq!(as_hz(Path::new("Old.flp")), PathBuf::from("Old.hz"));
    }

    #[test]
    fn newest_backup_uses_both_folders_and_prefers_autosave_on_a_tie() {
        let dir = scratch("newest");
        let other = dir.join("other");
        std::fs::create_dir_all(&other).unwrap();
        let old = dir.join(crate::backup::file_name(
            "Song",
            "autosaved",
            at(1, 2, 3, 4),
        ));
        let overwritten = dir.join(crate::backup::file_name(
            "Song",
            "overwritten",
            at(1, 2, 3, 5),
        ));
        let latest = other.join(crate::backup::file_name(
            "Song",
            "autosaved",
            at(1, 2, 3, 5),
        ));
        let unrelated = other.join(crate::backup::file_name(
            "Other",
            "autosaved",
            at(1, 3, 0, 0),
        ));
        for file in [&old, &overwritten, &latest, &unrelated] {
            std::fs::write(file, b"project").unwrap();
        }
        assert_eq!(newest_backup(&[dir.clone(), other], "Song"), Some(latest));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn unused_files_leave_projects_and_referenced_samples_alone() {
        let dir = scratch("unused");
        let samples = dir.join(SCANNED[0]);
        std::fs::create_dir_all(&samples).unwrap();
        let used = samples.join("used.wav");
        let unused = samples.join("unused.wav");
        let embedded_project = samples.join("nested.hz");
        let own = dir.join("Song.hz");
        for file in [&used, &unused, &embedded_project, &own] {
            std::fs::write(file, b"test").unwrap();
        }
        assert_eq!(unused_files(&dir, &[used]), [unused]);
        assert!(!shared_folder(&dir, &own));
        std::fs::write(dir.join("Other.flp"), b"project").unwrap();
        assert!(shared_folder(&dir, &own));
        let _ = std::fs::remove_dir_all(dir);
    }
}

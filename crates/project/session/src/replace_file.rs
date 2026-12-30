// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Saving a file whole or not at all: the new bytes go into a hidden file beside it, reach the disk, and then take the
//! old file's place in one rename. A crash, a full disk or a lost power part-way leaves the old file as it was, never
//! half of the new one.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TMP: AtomicU64 = AtomicU64::new(0);

/// Puts `bytes` in place of the file at `path` (or creates it). A symlink stays a link: the file it points to is
/// replaced. The old file's permissions carry over.
pub fn replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    replace_cancelled(path, bytes, || false)
}

/// Replaces the file only if cancellation has not been requested before the rename.
pub fn replace_cancelled(
    path: &Path,
    bytes: &[u8],
    cancelled: impl Fn() -> bool,
) -> std::io::Result<()> {
    replace_checked(path, bytes, cancelled, || Ok(()))
}

/// Runs `before_replace` immediately before the atomic rename, after writing and syncing the temporary file.
pub(crate) fn replace_checked(
    path: &Path,
    bytes: &[u8],
    cancelled: impl Fn() -> bool,
    before_replace: impl FnOnce() -> std::io::Result<()>,
) -> std::io::Result<()> {
    let check = || {
        if cancelled() {
            Err(std::io::Error::other("Project saving cancelled"))
        } else {
            Ok(())
        }
    };
    check()?;
    let target = if path.is_symlink() {
        std::fs::canonicalize(path)?
    } else {
        path.to_path_buf()
    };
    // Open exclusively before taking responsibility for cleanup. Another
    // process may have left a file or symlink with the same name.
    let (mut file, tmp) = open_temp(|| beside(&target))?;
    let written = (|| {
        for chunk in bytes.chunks(64 * 1024) {
            check()?;
            file.write_all(chunk)?;
        }
        check()?;
        if let Ok(m) = std::fs::metadata(&target) {
            file.set_permissions(m.permissions())?;
        }
        file.sync_all()?;
        drop(file);
        check()?;
        before_replace()?;
        std::fs::rename(&tmp, &target)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
        return written;
    }
    // The rename itself reaches the disk with the folder (Unix; elsewhere the rename is enough).
    #[cfg(unix)]
    if let Some(dir) = target.parent().and_then(|d| {
        std::fs::File::open(if d.as_os_str().is_empty() {
            Path::new(".")
        } else {
            d
        })
        .ok()
    }) {
        let _ = dir.sync_all();
    }
    Ok(())
}

fn open_temp(mut next_path: impl FnMut() -> PathBuf) -> std::io::Result<(std::fs::File, PathBuf)> {
    for _ in 0..128 {
        let path = next_path();
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(file) => return Ok((file, path)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "could not create a unique temporary file",
    ))
}

/// The hidden file beside `target` the new bytes go into first: its name starts with a dot and does not end in the
/// project's extension, so neither the browser nor a file dialog lists it.
fn beside(target: &Path) -> PathBuf {
    let name = target
        .file_name()
        .map_or_else(|| "file".into(), |n| n.to_string_lossy().into_owned());
    let seq = NEXT_TMP.fetch_add(1, Ordering::Relaxed);
    target.with_file_name(format!(".{name}.{}.{seq}.tmp", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lemon-replace-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// The new bytes take the old ones' place, and nothing else is left in the folder.
    #[test]
    fn a_file_is_replaced_whole() {
        let d = dir("whole");
        let p = d.join("Song.lemon");
        replace(&p, b"first").unwrap();
        replace(&p, b"second, longer").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"second, longer");
        assert_eq!(
            std::fs::read_dir(&d).unwrap().count(),
            1,
            "no file left beside it"
        );
        let _ = std::fs::remove_dir_all(d);
    }

    /// A write that cannot be made leaves the old file as it was, and no file beside it.
    #[test]
    fn a_failed_write_leaves_the_old_file() {
        let d = dir("failed");
        let p = d.join("Song.lemon");
        replace(&p, b"old").unwrap();
        // The target is a folder now: the rename over it fails after the new bytes were written.
        let q = d.join("Folder.lemon");
        std::fs::create_dir(&q).unwrap();
        std::fs::write(q.join("inside"), b"x").unwrap();
        assert!(replace(&q, b"new").is_err());
        assert_eq!(std::fs::read(&p).unwrap(), b"old");
        assert!(
            !std::fs::read_dir(&d).unwrap().any(|e| e
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".tmp")),
            "nothing left beside it"
        );
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn cancellation_before_and_during_writing_preserves_the_destination() {
        use std::cell::Cell;

        let d = dir("cancelled");
        let p = d.join("Song.lemon");
        std::fs::write(&p, b"original").unwrap();
        let bytes = vec![42; 128 * 1024 + 1];
        for cancel_at in [0, 2, 5] {
            let checks = Cell::new(0);
            let result = replace_cancelled(&p, &bytes, || {
                let current = checks.get();
                checks.set(current + 1);
                current == cancel_at
            });
            assert_eq!(result.unwrap_err().to_string(), "Project saving cancelled");
            assert_eq!(std::fs::read(&p).unwrap(), b"original");
            assert_eq!(
                std::fs::read_dir(&d).unwrap().count(),
                1,
                "temporary file removed"
            );
        }
        std::fs::remove_dir_all(d).unwrap();
    }

    /// A symlink stays a link to the file it points to, which gets the new bytes; the file's permissions stay.
    #[cfg(unix)]
    #[test]
    fn a_link_and_the_permissions_stay() {
        use std::os::unix::fs::PermissionsExt;
        let d = dir("link");
        let real = d.join("real.lemon");
        std::fs::write(&real, b"old").unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o640)).unwrap();
        let link = d.join("link.lemon");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        replace(&link, b"new").unwrap();
        assert!(link.is_symlink(), "still a link");
        assert_eq!(std::fs::read(&real).unwrap(), b"new");
        assert_eq!(
            std::fs::metadata(&real).unwrap().permissions().mode() & 0o777,
            0o640
        );
        let _ = std::fs::remove_dir_all(d);
    }

    /// Concurrent saves to the same path use distinct temp files and never collide.
    #[test]
    fn concurrent_replaces_do_not_collide() {
        let d = dir("concurrent");
        let p = d.join("Song.lemon");
        assert_ne!(beside(&p), beside(&p), "distinct temp names per save");
        std::thread::scope(|s| {
            for t in 0..8usize {
                let p = p.clone();
                s.spawn(move || {
                    for i in 0..10usize {
                        replace(&p, format!("thread-{t}-iter-{i}").as_bytes()).unwrap();
                    }
                });
            }
        });
        assert!(p.is_file());
        assert!(
            !std::fs::read_dir(&d).unwrap().any(|e| e
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".tmp"))
        );
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn existing_temporary_files_are_never_truncated_or_removed() {
        let d = dir("collision");
        let existing = d.join("occupied.tmp");
        let fresh = d.join("fresh.tmp");
        std::fs::write(&existing, b"belongs to another save").unwrap();
        let mut names = [existing.clone(), fresh.clone()].into_iter();
        let (file, path) = open_temp(|| names.next().unwrap()).unwrap();
        assert_eq!(path, fresh);
        drop(file);
        assert_eq!(
            std::fs::read(&existing).unwrap(),
            b"belongs to another save"
        );
        std::fs::remove_dir_all(d).unwrap();
    }
}

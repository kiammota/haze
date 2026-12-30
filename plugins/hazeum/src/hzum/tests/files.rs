// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

struct Dir(std::path::PathBuf);
impl Dir {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("hazeum-test-{}", new_id()));
        std::fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn atomic_write_replaces_only_after_validation() {
    let dir = Dir::new();
    let path = dir.0.join("bank.hzum");
    let mut c = fixture();
    write_atomic(&path, &c).unwrap();
    let previous = std::fs::read(&path).unwrap();
    c.meta.name.clear();
    assert!(write_atomic(&path, &c).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), previous);
    c.meta.name = "Replacement".into();
    write_atomic(&path, &c).unwrap();
    assert_eq!(read(&path).unwrap().meta.name, "Replacement");
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 1);
}

#[test]
fn failed_rename_cleans_up_temporary_file() {
    let dir = Dir::new();
    let destination = dir.0.join("existing-directory");
    std::fs::create_dir(&destination).unwrap();
    assert!(write_atomic(&destination, &fixture()).is_err());
    assert!(destination.is_dir());
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 1);
}

#[test]
fn atomic_new_creates_once_and_cleans_up_on_conflict() {
    let dir = Dir::new();
    let path = dir.0.join("new.hzum");
    let mut bank = fixture();
    write_atomic_new(&path, &bank).unwrap();
    let original = std::fs::read(&path).unwrap();
    bank.meta.name = "Replacement".into();
    assert_eq!(
        write_atomic_new(&path, &bank).unwrap_err().code,
        "already_exists"
    );
    assert_eq!(std::fs::read(&path).unwrap(), original);
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 1);
}

#[test]
fn concurrent_atomic_new_writers_have_exactly_one_winner() {
    let dir = Dir::new();
    let path = dir.0.join("race.hzum");
    let barrier = std::sync::Barrier::new(4);
    let results = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..4)
            .map(|i| {
                let path = &path;
                let barrier = &barrier;
                scope.spawn(move || {
                    let mut bank = fixture();
                    bank.meta.name = format!("Writer {i}");
                    barrier.wait();
                    write_atomic_new(path, &bank)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    assert!(
        results
            .iter()
            .filter_map(|r| r.as_ref().err())
            .all(|e| e.code == "already_exists")
    );
    assert!(read(&path).unwrap().meta.name.starts_with("Writer "));
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 1);
}

#[test]
fn atomic_new_validates_before_creating_any_files() {
    let dir = Dir::new();
    let path = dir.0.join("invalid.hzum");
    let mut bank = fixture();
    bank.meta.name.clear();
    assert!(write_atomic_new(&path, &bank).is_err());
    assert!(!path.exists());
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 0);
}

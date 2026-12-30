// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Crash recovery snapshots. Original project files are never written by this module.
//!
//! A process holds a lock for its entire session. A snapshot is made visible only
//! after its writer succeeds and all indexed chunks pass validation. Dropping a
//! store leaves the snapshots available for recovery. Call `finish_clean` only
//! after the user has saved or explicitly discarded all changes.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zip::ZipArchive;

const LOCK: &str = ".session.lock";
const CLEAN: &str = ".clean";
const SNAPSHOT: &str = "project.hz";
const MAX_RECORD_BYTES: u64 = 64 * 1024;

#[derive(Serialize, Deserialize)]
struct Record {
    version: u32,
    snapshot_dir: String,
    source: Option<PathBuf>,
    updated_ms: u64,
}

/// A live session's recovery storage. Dropping it preserves its snapshots.
pub struct RecoveryStore {
    directory: PathBuf,
    lock: File,
    operations: Mutex<()>,
}

/// A validated snapshot from a session that is no longer running.
#[derive(Debug)]
pub struct Recovery {
    pub source: Option<PathBuf>,
    pub snapshot: PathBuf,
    pub updated_ms: u64,
    directory: PathBuf,
    key: String,
    snapshot_dir: String,
}

fn valid_component(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 96
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn valid_snapshot_dir(value: &str) -> bool {
    value
        .strip_prefix(".snapshot-")
        .is_some_and(valid_component)
}

fn is_regular(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_file())
}

fn is_directory(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_dir())
}

fn sync_directory(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    File::open(path)
        .and_then(|file| file.sync_all())
        .map_err(|error| error.to_string())?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn read_record(path: &Path) -> Option<Record> {
    if !is_regular(path) {
        return None;
    }
    let file = File::open(path).ok()?;
    if file.metadata().ok()?.len() > MAX_RECORD_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_RECORD_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_RECORD_BYTES {
        return None;
    }
    let record: Record = serde_json::from_slice(&bytes).ok()?;
    (record.version == 1 && valid_snapshot_dir(&record.snapshot_dir)).then_some(record)
}

fn record_path(directory: &Path, key: &str) -> PathBuf {
    directory.join(format!("{key}.json"))
}

/// Checks the project and every indexed chunk without loading asset payloads into memory.
/// Unknown optional codecs are checked at the ZIP layer and preserved verbatim.
pub fn validate_snapshot(path: &Path) -> Result<(), String> {
    crate::read_project(path)?;
    let (_, index) = crate::read_manifest_and_index(path)?;
    let file = File::open(path).map_err(|error| error.to_string())?;
    let mut archive = ZipArchive::new(file).map_err(|error| error.to_string())?;
    for entry in index.chunks {
        let stored = archive
            .by_name(&entry.name)
            .map_err(|error| error.to_string())?;
        if stored.size() != entry.compressed_size || stored.crc32() != entry.crc32 {
            return Err(format!(
                "Recovery chunk {} size or CRC mismatch",
                entry.name
            ));
        }
        // The ZIP header is untrusted. Bound the ZIP decoder as well as the HZ decoder.
        let mut stored = stored.take(entry.compressed_size.saturating_add(1));
        match entry.codec.as_str() {
            "stored" | "deflate" => validate_decoded(&mut stored, &entry)?,
            "zstd" => {
                {
                    let mut decoder = zstd::stream::read::Decoder::new(&mut stored)
                        .map_err(|error| error.to_string())?;
                    validate_decoded(&mut decoder, &entry)?;
                }
                std::io::copy(&mut stored, &mut std::io::sink())
                    .map_err(|error| error.to_string())?;
            }
            _ => {
                std::io::copy(&mut stored, &mut std::io::sink())
                    .map_err(|error| error.to_string())?;
            }
        }
        if stored.limit() != 1 {
            return Err(format!("Recovery chunk {} ZIP size mismatch", entry.name));
        }
    }
    Ok(())
}

fn validate_decoded(reader: &mut impl Read, entry: &crate::ChunkEntry) -> Result<(), String> {
    let mut hash = Sha256::new();
    let mut total = 0u64;
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = reader
            .read(&mut buffer)
            .map_err(|error| error.to_string())?;
        if count == 0 {
            break;
        }
        total = total
            .checked_add(count as u64)
            .ok_or_else(|| "Recovery chunk size overflow".to_string())?;
        if total > entry.uncompressed_size {
            return Err(format!(
                "Recovery chunk {} exceeds its declared size",
                entry.name
            ));
        }
        hash.update(&buffer[..count]);
    }
    let actual = format!("{:x}", hash.finalize());
    if total != entry.uncompressed_size
        || match entry.sha256.as_deref() {
            Some(expected) => expected != actual,
            None => total != 0,
        }
    {
        return Err(format!(
            "Recovery chunk {} size or SHA-256 mismatch",
            entry.name
        ));
    }
    Ok(())
}

impl RecoveryStore {
    /// Creates a distinct, locked session below the application's recovery directory.
    pub fn open(root: &Path) -> Result<Self, String> {
        fs::create_dir_all(root).map_err(|error| error.to_string())?;
        let directory = tempfile::Builder::new()
            .prefix("session-")
            .tempdir_in(root)
            .map_err(|error| error.to_string())?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(directory.path().join(LOCK))
            .map_err(|error| error.to_string())?;
        lock.lock().map_err(|error| error.to_string())?;
        lock.sync_all().map_err(|error| error.to_string())?;
        sync_directory(directory.path())?;
        let directory = directory.keep();
        sync_directory(root)?;
        Ok(Self {
            directory,
            lock,
            operations: Mutex::new(()),
        })
    }

    /// Writes a new validated snapshot for a stable, application-assigned project key.
    /// A failed or cancelled writer leaves the previous snapshot and record intact.
    pub fn save(
        &self,
        key: &str,
        source: Option<&Path>,
        write: impl FnOnce(&Path) -> Result<(), String>,
    ) -> Result<(), String> {
        if !valid_component(key) {
            return Err("Invalid recovery project key".into());
        }
        let _guard = self
            .operations
            .lock()
            .map_err(|_| "Recovery lock poisoned".to_string())?;
        let path = record_path(&self.directory, key);
        let previous = read_record(&path);
        let directory = tempfile::Builder::new()
            .prefix(".snapshot-")
            .tempdir_in(&self.directory)
            .map_err(|error| error.to_string())?;
        let snapshot = directory.path().join(SNAPSHOT);
        write(&snapshot)?;
        if !is_regular(&snapshot) {
            return Err("Recovery writer did not produce a regular project file".into());
        }
        validate_snapshot(&snapshot)?;
        OpenOptions::new()
            .write(true)
            .open(&snapshot)
            .and_then(|file| file.sync_all())
            .map_err(|error| error.to_string())?;
        sync_directory(directory.path())?;
        let snapshot_dir = directory
            .path()
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| valid_snapshot_dir(name))
            .ok_or_else(|| "Invalid recovery snapshot directory".to_string())?
            .to_owned();
        let updated_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_millis()
            .try_into()
            .unwrap_or(u64::MAX);
        let record = Record {
            version: 1,
            snapshot_dir,
            source: source.map(Path::to_path_buf),
            updated_ms,
        };
        let bytes = serde_json::to_vec(&record).map_err(|error| error.to_string())?;
        if bytes.len() as u64 > MAX_RECORD_BYTES {
            return Err("Recovery record exceeds size limit".into());
        }
        let mut temporary =
            tempfile::NamedTempFile::new_in(&self.directory).map_err(|error| error.to_string())?;
        temporary
            .write_all(&bytes)
            .map_err(|error| error.to_string())?;
        temporary
            .as_file()
            .sync_all()
            .map_err(|error| error.to_string())?;
        // Keep the snapshot before publishing its record. If publication fails,
        // remove only the newly created directory and retain the old record.
        let directory = directory.keep();
        if let Err(error) = temporary.persist(&path) {
            let _ = fs::remove_dir_all(&directory);
            return Err(error.to_string());
        }
        sync_directory(&self.directory)?;
        if let Some(previous) = previous {
            let old = self.directory.join(previous.snapshot_dir);
            if old != directory && is_directory(&old) {
                let _ = fs::remove_dir_all(old);
            }
        }
        Ok(())
    }

    /// Removes this session's snapshot for one project after a save or explicit discard.
    pub fn clear(&self, key: &str) -> Result<(), String> {
        if !valid_component(key) {
            return Err("Invalid recovery project key".into());
        }
        let _guard = self
            .operations
            .lock()
            .map_err(|_| "Recovery lock poisoned".to_string())?;
        remove_record(&self.directory, key, None)
    }

    /// Marks this session clean and removes its data. Other sessions are untouched.
    pub fn finish_clean(self) -> Result<(), String> {
        let Self {
            directory, lock, ..
        } = self;
        let marker = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(directory.join(CLEAN))
            .map_err(|error| error.to_string())?;
        marker.sync_all().map_err(|error| error.to_string())?;
        sync_directory(&directory)?;
        drop(marker);
        drop(lock);
        fs::remove_dir_all(directory).map_err(|error| error.to_string())
    }
}

fn remove_record(directory: &Path, key: &str, expected: Option<&str>) -> Result<(), String> {
    let path = record_path(directory, key);
    let Some(record) = read_record(&path) else {
        if !path.exists() {
            return Ok(());
        }
        return Err("Recovery record is invalid".into());
    };
    if expected.is_some_and(|expected| expected != record.snapshot_dir) {
        return Err("Recovery snapshot has changed".into());
    }
    fs::remove_file(path).map_err(|error| error.to_string())?;
    sync_directory(directory)?;
    let snapshot_dir = directory.join(record.snapshot_dir);
    if is_directory(&snapshot_dir) {
        fs::remove_dir_all(snapshot_dir).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn acquire_session(directory: &Path) -> Result<Option<File>, String> {
    if !is_directory(directory) || !is_regular(&directory.join(LOCK)) {
        return Ok(None);
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(directory.join(LOCK))
        .map_err(|error| error.to_string())?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error.to_string()),
    }
}

/// Finds validated snapshots from abandoned sessions, newest first.
/// Live and clean sessions, invalid records and corrupt snapshots are skipped.
pub fn discover(root: &Path) -> Result<Vec<Recovery>, String> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.to_string()),
    };
    let mut recoveries = Vec::new();
    for entry in entries {
        let Ok(entry) = entry else { continue };
        let name = entry.file_name();
        if !name
            .to_str()
            .and_then(|name| name.strip_prefix("session-"))
            .is_some_and(valid_component)
        {
            continue;
        }
        let directory = entry.path();
        let Ok(Some(_lock)) = acquire_session(&directory) else {
            continue;
        };
        if directory.join(CLEAN).exists() {
            continue;
        }
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries {
            let Ok(entry) = entry else { continue };
            let name = entry.file_name();
            let Some(key) = name
                .to_str()
                .and_then(|name| name.strip_suffix(".json"))
                .filter(|key| valid_component(key))
            else {
                continue;
            };
            let Some(record) = read_record(&entry.path()) else {
                continue;
            };
            let snapshot_dir = directory.join(&record.snapshot_dir);
            let snapshot = snapshot_dir.join(SNAPSHOT);
            if !is_directory(&snapshot_dir)
                || !is_regular(&snapshot)
                || validate_snapshot(&snapshot).is_err()
            {
                continue;
            }
            recoveries.push(Recovery {
                source: record.source,
                snapshot,
                updated_ms: record.updated_ms,
                directory: directory.clone(),
                key: key.to_owned(),
                snapshot_dir: record.snapshot_dir,
            });
        }
    }
    recoveries.sort_by(|left, right| {
        right
            .updated_ms
            .cmp(&left.updated_ms)
            .then_with(|| left.snapshot.cmp(&right.snapshot))
    });
    Ok(recoveries)
}

impl Recovery {
    /// Discards only this recovery snapshot. The original project is never modified.
    pub fn discard(self) -> Result<(), String> {
        let _lock = acquire_session(&self.directory)?
            .ok_or_else(|| "Recovery session is active or unavailable".to_string())?;
        remove_record(&self.directory, &self.key, Some(&self.snapshot_dir))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(path: &Path, bytes: &[u8]) -> Result<(), String> {
        crate::write_atomic(path, "test", "project-id", 96, None, bytes, &[], &[])
    }

    #[test]
    fn discovers_saved_and_untitled_projects_only_after_session_ends() {
        let root = tempfile::tempdir().unwrap();
        let original = root.path().join("original.hz");
        std::fs::write(&original, b"original project").unwrap();
        let recovery_root = root.path().join("recovery");
        let store = RecoveryStore::open(&recovery_root).unwrap();
        store
            .save("saved", Some(&original), |path| {
                snapshot(path, b"saved changes")
            })
            .unwrap();
        store
            .save("untitled", None, |path| snapshot(path, b"untitled changes"))
            .unwrap();
        assert!(discover(&recovery_root).unwrap().is_empty());

        // Dropping without finish_clean models a process that exited unexpectedly.
        drop(store);
        let recoveries = discover(&recovery_root).unwrap();
        assert_eq!(recoveries.len(), 2);
        let saved = recoveries
            .iter()
            .find(|entry| entry.source.as_ref() == Some(&original))
            .unwrap();
        assert_eq!(
            crate::read_project(&saved.snapshot).unwrap(),
            b"saved changes"
        );
        let untitled = recoveries
            .iter()
            .find(|entry| entry.source.is_none())
            .unwrap();
        assert_eq!(
            crate::read_project(&untitled.snapshot).unwrap(),
            b"untitled changes"
        );
        assert_eq!(std::fs::read(original).unwrap(), b"original project");
    }

    #[test]
    fn failed_replacement_keeps_previous_snapshot_and_clean_shutdown_hides_it() {
        let root = tempfile::tempdir().unwrap();
        let store = RecoveryStore::open(root.path()).unwrap();
        store
            .save("project", None, |path| snapshot(path, b"previous"))
            .unwrap();
        let result = store.save("project", None, |path| {
            std::fs::write(path, b"incomplete").map_err(|error| error.to_string())?;
            Err("cancelled".into())
        });
        assert!(result.is_err());
        assert!(
            store
                .save("project", None, |path| {
                    std::fs::write(path, b"not a project").map_err(|error| error.to_string())
                })
                .is_err()
        );
        let record = read_record(&record_path(&store.directory, "project")).unwrap();
        assert_eq!(
            crate::read_project(&store.directory.join(record.snapshot_dir).join(SNAPSHOT)).unwrap(),
            b"previous"
        );
        store.finish_clean().unwrap();
        assert!(discover(root.path()).unwrap().is_empty());
    }

    #[test]
    fn discarding_one_recovery_does_not_touch_original_or_other_sessions() {
        let root = tempfile::tempdir().unwrap();
        let original = root.path().join("original.hz");
        std::fs::write(&original, b"unchanged").unwrap();
        let first = RecoveryStore::open(root.path()).unwrap();
        let second = RecoveryStore::open(root.path()).unwrap();
        first
            .save("one", Some(&original), |path| snapshot(path, b"one"))
            .unwrap();
        second
            .save("two", None, |path| snapshot(path, b"two"))
            .unwrap();
        drop(first);
        drop(second);
        let mut recoveries = discover(root.path()).unwrap();
        let index = recoveries
            .iter()
            .position(|entry| entry.source.is_some())
            .unwrap();
        recoveries.remove(index).discard().unwrap();
        let remaining = discover(root.path()).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(crate::read_project(&remaining[0].snapshot).unwrap(), b"two");
        assert_eq!(std::fs::read(original).unwrap(), b"unchanged");
    }

    #[test]
    fn corrupt_snapshots_and_unsafe_records_are_skipped() {
        let root = tempfile::tempdir().unwrap();
        let store = RecoveryStore::open(root.path()).unwrap();
        store
            .save("good", None, |path| snapshot(path, b"good"))
            .unwrap();
        store
            .save("bad", None, |path| snapshot(path, b"bad"))
            .unwrap();
        let bad = read_record(&record_path(&store.directory, "bad")).unwrap();
        std::fs::write(
            store.directory.join(bad.snapshot_dir).join(SNAPSHOT),
            b"truncated",
        )
        .unwrap();
        std::fs::write(
            record_path(&store.directory, "unsafe"),
            br#"{"version":1,"snapshot_dir":"../outside","source":null,"updated_ms":0}"#,
        )
        .unwrap();
        assert!(store.save("../outside", None, |_| Ok(())).is_err());
        drop(store);
        let recoveries = discover(root.path()).unwrap();
        assert_eq!(recoveries.len(), 1);
        assert_eq!(
            crate::read_project(&recoveries[0].snapshot).unwrap(),
            b"good"
        );
    }

    #[test]
    fn replacement_and_clear_affect_only_current_project() {
        let root = tempfile::tempdir().unwrap();
        let store = RecoveryStore::open(root.path()).unwrap();
        store
            .save("one", None, |path| snapshot(path, b"old"))
            .unwrap();
        let old = read_record(&record_path(&store.directory, "one"))
            .unwrap()
            .snapshot_dir;
        store
            .save("one", None, |path| snapshot(path, b"new"))
            .unwrap();
        assert!(!store.directory.join(old).exists());
        store
            .save("two", None, |path| snapshot(path, b"two"))
            .unwrap();
        store.clear("one").unwrap();
        drop(store);
        let recoveries = discover(root.path()).unwrap();
        assert_eq!(recoveries.len(), 1);
        assert_eq!(
            crate::read_project(&recoveries[0].snapshot).unwrap(),
            b"two"
        );
    }

    #[test]
    fn clean_marker_suppresses_recovery_even_if_cleanup_was_interrupted() {
        let root = tempfile::tempdir().unwrap();
        let store = RecoveryStore::open(root.path()).unwrap();
        store
            .save("one", None, |path| snapshot(path, b"data"))
            .unwrap();
        std::fs::write(store.directory.join(CLEAN), b"").unwrap();
        drop(store);
        assert!(discover(root.path()).unwrap().is_empty());
    }

    #[test]
    fn rejects_corrupt_non_project_payload_even_when_project_chunk_is_valid() {
        use zip::write::SimpleFileOptions;

        let root = tempfile::tempdir().unwrap();
        let original = root.path().join("original.hz");
        let altered = root.path().join("altered.hz");
        crate::write_atomic(
            &original,
            "test",
            "project-id",
            96,
            None,
            b"project",
            &[crate::PluginState {
                plugin_id: "test".into(),
                data: vec![7; 4096],
                ..Default::default()
            }],
            &[],
        )
        .unwrap();
        let mut input = ZipArchive::new(File::open(&original).unwrap()).unwrap();
        let mut output = zip::ZipWriter::new(File::create(&altered).unwrap());
        for index in 0..input.len() {
            let mut entry = input.by_index(index).unwrap();
            let name = entry.name().unwrap().into_owned();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            if name == crate::INDEX {
                let mut parsed: crate::Index = serde_json::from_slice(&bytes).unwrap();
                let state = parsed
                    .chunks
                    .iter_mut()
                    .find(|chunk| chunk.kind == "plugin-state")
                    .unwrap();
                state.sha256 = Some("0".repeat(64));
                bytes = serde_json::to_vec(&parsed).unwrap();
            }
            output
                .start_file(
                    name,
                    SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
                )
                .unwrap();
            output.write_all(&bytes).unwrap();
        }
        output.finish().unwrap();
        assert_eq!(crate::read_project(&altered).unwrap(), b"project");
        assert!(validate_snapshot(&altered).is_err());
    }
}

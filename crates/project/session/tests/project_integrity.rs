// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Disk-level project integrity tests. These use temporary files and never open a device or dialog.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use session::project_io::{self, OpenedProject};
use session::session::Session;
use session::settings_file::SettingsStore;
use session::transport::Transport;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

mod support;

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "haze-project-integrity-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("create test directory: {error}"),
            }
        }
    }

    fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn new_session() -> Session {
    let settings = SettingsStore::memory();
    let project = session::projects::default_project(&settings);
    Session::new(project, Transport::new(None), settings)
}

fn open_into(session: &mut Session, path: &Path) {
    let OpenedProject {
        file,
        project,
        metadata,
        ..
    } = project_io::read_with_metadata(path).unwrap();
    project_io::open_in_with_metadata(session, file.clone(), project, path.to_path_buf(), metadata);
    session::haze_state::apply_session(session, &file);
}

fn save_to(session: &mut Session, path: &Path) {
    let (result, message) = project_io::save(session, path);
    assert!(result.is_ok(), "{message}: {result:?}");
}

#[test]
fn new_project_save_reopen_and_backup_preserve_edits() {
    let dir = TestDirectory::new();
    let path = dir.join("New project.hz");
    let settings = SettingsStore::memory();
    let mut project = session::projects::default_project(&settings);
    {
        let mut note = model::Note::step(0, 24);
        note.key = 67;
        note.length = 96;
        note.velocity = 83;
        note.pan = 39;
        project.patterns[0].notes.push(note);
        project.mixer[1].volume = Some(0.625);
    }
    let mut original = Session::new(project, Transport::new(None), settings);
    original.set_tempo(143.0);
    save_to(&mut original, &path);
    let first_save = fs::read(&path).unwrap();
    drop(original);

    let mut reopened = new_session();
    open_into(&mut reopened, &path);
    assert_eq!(reopened.tempo(), 143.0);
    let note = reopened.project.patterns[0].notes[0];
    assert_eq!(
        (note.key, note.length, note.velocity, note.pan),
        (67, 96, 83, 39)
    );
    assert_eq!(reopened.project.mixer[1].volume, Some(0.625));
    reopened.set_tempo(151.0);
    save_to(&mut reopened, &path);
    assert_eq!(fs::read(path.with_extension("hz.bak")).unwrap(), first_save);
    drop(reopened);

    let mut reopened_again = new_session();
    open_into(&mut reopened_again, &path);
    assert_eq!(reopened_again.tempo(), 151.0);
    assert_eq!(reopened_again.project.patterns[0].notes[0].key, 67);
}

#[test]
fn imported_flp_can_be_edited_saved_and_reopened_as_hz() {
    let dir = TestDirectory::new();
    let source = dir.join("Source project.flp");
    let target = dir.join("Imported project.hz");
    let settings = SettingsStore::memory();
    let mut project = session::projects::default_project(&settings);
    project.tempo = Some(137.0);
    project.channels[0].pitch_cents = 300;
    project.channels[0].volume = 0.625;
    project.channels[0].pan = -0.25;
    project.channels[0].mixer_track = 2;
    project.mixer[1].routes = vec![0, 2];
    let mut note = model::Note::step(0, 24);
    note.key = 67;
    note.length = 96;
    note.velocity = 83;
    note.pan = 39;
    note.set_slide(true);
    project.patterns[0].notes.push(note);
    // FLP files store the mixer after the playlist block.
    project
        .arrangements
        .push(flp::project::default_arrangement());
    let mut flp = flp::project::create(&project).unwrap();
    flp::project::apply(&project, &mut flp).unwrap();
    support::set_version(&mut flp, support::SUPPORTED_VERSION);
    let source_bytes = flp.to_bytes().unwrap();
    fs::write(&source, &source_bytes).unwrap();

    let mut imported = new_session();
    open_into(&mut imported, &source);
    assert_eq!(
        imported.project.mixer[1].routes,
        vec![0, 2],
        "routing lost while importing FLP"
    );
    imported.set_tempo(145.0);
    save_to(&mut imported, &target);
    drop(imported);
    assert_eq!(fs::read(&source).unwrap(), source_bytes);

    let mut reopened = new_session();
    open_into(&mut reopened, &target);
    let project = &reopened.project;
    assert_eq!(reopened.tempo(), 145.0);
    assert_eq!(project.channels[0].pitch_cents, 300);
    assert_eq!(project.channels[0].volume, 0.625);
    assert_eq!(project.channels[0].pan, -0.25);
    assert_eq!(project.channels[0].mixer_track, 2);
    assert_eq!(project.mixer[1].routes, vec![0, 2]);
    let note = project.patterns[0].notes[0];
    assert_eq!(
        (note.key, note.length, note.velocity, note.pan),
        (67, 96, 83, 39)
    );
    assert!(note.slide());
}

#[test]
fn unsupported_and_unknown_flp_versions_are_rejected() {
    let dir = TestDirectory::new();
    let path = dir.join("Version check.flp");
    let settings = SettingsStore::memory();
    let project = session::projects::default_project(&settings);
    let mut file = flp::project::create(&project).unwrap();
    for (version, expected) in [
        (&b"26.1.7.5654\0"[..], "unsupported older version"),
        (&b"26.3.0\0"[..], "not yet validated"),
        (&b"unknown\0"[..], "unrecognized"),
    ] {
        support::set_version(&mut file, version);
        fs::write(&path, file.to_bytes().unwrap()).unwrap();
        let error = project_io::read_with_metadata(&path).err().unwrap();
        assert!(error.0.contains(expected), "{error:?}");
    }
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

/// A genuine v1 ZIP container with a parseable FLP project. The fixed SHA-256 values
/// are for the exact byte literals below, so the fixture is reproducible on every platform.
fn write_legacy_hz(path: &Path) {
    let manifest = br#"{"magic":"HAZE-HZ","format_version":1,"haze_version":"legacy","project_id":"Legacy Project","ppq":96,"bpm":140.0}"#;
    let flp = b"FLhd\x06\x00\x00\x00\x00\x00\x00\x00\x60\x00FLdt\x08\x00\x00\x00\x9c\xe0\x22\x02\x00\x40\x8c\x00";
    let entries: [(&str, &str, &[u8], &str); 3] = [
        (
            hz::MANIFEST,
            "manifest",
            manifest,
            "dda3b9bb03de38700e31b1f788aded2fad146de72fd77d707386ef7bc3a22d1c",
        ),
        (
            hz::PROJECT_CHUNK,
            "project",
            flp,
            "f564e73658e9c72fa715affa7f827f2c0059e4eb33948a5b6264623a2be44954",
        ),
        (
            "plugins/index.json",
            "plugin-index",
            b"[]",
            "4f53cda18c2baa0c0354bb5f9a3ecbe5ed12ab4d8e11ba873c2f11161202b945",
        ),
    ];
    let mut zip = ZipWriter::new(fs::File::create(path).unwrap());
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let mut chunks = Vec::new();
    for (name, kind, bytes, sha256) in entries {
        zip.start_file(name, options).unwrap();
        zip.write_all(bytes).unwrap();
        chunks.push(serde_json::json!({
            "name": name, "kind": kind, "version": 1, "compressed_size": bytes.len(),
            "uncompressed_size": bytes.len(), "crc32": crc32(bytes), "sha256": sha256, "codec": "stored"
        }));
    }
    zip.start_file(hz::INDEX, options).unwrap();
    zip.write_all(
        &serde_json::to_vec(&serde_json::json!({"format_version": 1, "chunks": chunks})).unwrap(),
    )
    .unwrap();
    zip.finish().unwrap();
}

#[test]
fn legacy_project_migrates_on_save_and_preserves_the_original_backup() {
    let dir = TestDirectory::new();
    let path = dir.join("Legacy project.hz");
    write_legacy_hz(&path);
    let original = fs::read(&path).unwrap();
    assert_eq!(
        hz::read_manifest_and_index(&path).unwrap().0.format_version,
        1
    );
    let mut session = new_session();
    open_into(&mut session, &path);
    assert_eq!(session.tempo(), 140.0);
    session.set_tempo(145.0);
    assert_eq!(session.tempo(), 145.0);
    save_to(&mut session, &path);
    drop(session);

    assert_eq!(
        hz::read_manifest_and_index(&path).unwrap().0.format_version,
        hz::FORMAT_VERSION
    );
    assert_eq!(
        fs::read(dir.join("Legacy project.hz.v1.bak")).unwrap(),
        original
    );
    assert_eq!(fs::read(path.with_extension("hz.bak")).unwrap(), original);
    let mut reopened = new_session();
    open_into(&mut reopened, &path);
    assert_eq!(reopened.tempo(), 145.0);
}

#[test]
fn failed_save_preserves_existing_data_and_reports_external_changes() {
    let dir = TestDirectory::new();
    let path = dir.join("Existing.hz");
    let mut session = new_session();
    save_to(&mut session, &path);
    let original = fs::read(&path).unwrap();
    let snapshot =
        project_io::prepare_save_snapshot(&mut session, &path, 1, Vec::new(), &mut |_| {}).unwrap();
    fs::write(&path, b"another process replaced the project").unwrap();
    let error = project_io::execute_save_snapshot(snapshot).unwrap_err();
    assert!(error.contains("changed externally"), "{error}");
    assert_eq!(
        fs::read(&path).unwrap(),
        b"another process replaced the project"
    );
    assert!(!path.with_extension("hz.bak").exists());

    let non_directory = dir.join("not-a-directory");
    fs::write(&non_directory, &original).unwrap();
    let (result, _) = project_io::save(&mut session, &non_directory.join("Project.hz"));
    assert!(result.is_err(), "save through a file must fail");
    assert_eq!(fs::read(non_directory).unwrap(), original);
}

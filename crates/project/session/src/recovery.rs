// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Crash recovery uses private snapshots. Ordinary project files and user backups are never modified.
//! Snapshot capture occurs on the session thread and serialization and validation run on a worker.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub use hz::recovery::{Recovery, RecoveryStore, discover};

use crate::project_io::SaveSnapshot;
use crate::session::Session;

const INTERVAL: Duration = Duration::from_secs(60);
const RETRY: Duration = Duration::from_secs(5);
const CURRENT: &str = "current";

/// Finds the rolling backup for an HZ project and checks that it can be opened.
///
/// Returns `None` when the path is not an HZ project or its backup does not exist.
/// Neither the project nor the backup is modified. The caller should only offer
/// recovery after the original has failed to open.
pub fn validated_hz_backup(project: &Path) -> Result<Option<PathBuf>, String> {
    if !crate::project_files::is_hz(project) {
        return Ok(None);
    }
    // Match the rolling backup name used by the HZ writer, including for .HZ files.
    let backup = project.with_extension("hz.bak");
    match std::fs::symlink_metadata(&backup) {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(format!(
                "Could not inspect HZ backup {}: {error}",
                backup.display()
            ));
        }
    }
    // A rolling backup may itself be a link. Only read it if its target is a file.
    match std::fs::metadata(&backup) {
        Ok(metadata) if metadata.is_file() => {}
        Ok(_) => {
            return Err(format!(
                "HZ backup is not a regular file: {}",
                backup.display()
            ));
        }
        Err(error) => {
            return Err(format!(
                "Could not inspect HZ backup {}: {error}",
                backup.display()
            ));
        }
    }

    // Validate every indexed chunk as well as the project itself. A valid ZIP
    // alone does not guarantee the embedded project can be loaded.
    hz::recovery::validate_snapshot(&backup)
        .map_err(|error| format!("Invalid HZ backup {}: {error}", backup.display()))?;
    let validate_project = || -> Result<(), String> {
        let bytes = hz::read_project(&backup)?;
        let mut file = flp::FlpFile::parse(&bytes).map_err(|error| error.to_string())?;
        flp::project::upgrade(&mut file).map_err(|error| error.to_string())?;
        flp::project::load(&file).map_err(|error| error.to_string())?;
        Ok(())
    };
    validate_project()
        .map_err(|error| format!("Invalid HZ backup {}: {error}", backup.display()))?;
    Ok(Some(backup))
}

/// The application's private recovery directory.
pub fn directory() -> Option<PathBuf> {
    #[cfg(any(test, feature = "test-util"))]
    return None;
    #[cfg(not(any(test, feature = "test-util")))]
    paths::user_dir().map(|path| path.join("Recovery"))
}

#[derive(Default)]
pub(crate) struct Recorder {
    next: Option<Instant>,
    worker: Option<Worker>,
}

struct Worker {
    tx: Option<mpsc::Sender<Work>>,
    thread: Option<JoinHandle<Result<(), String>>>,
    pending: Arc<AtomicBool>,
}

enum Work {
    Save(Box<SaveSnapshot>, Option<PathBuf>),
    Clear,
    Finish,
}

impl Worker {
    fn start(directory: PathBuf) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        let pending = Arc::new(AtomicBool::new(false));
        let working = pending.clone();
        let thread = std::thread::Builder::new()
            .name("haze-recovery".into())
            .spawn(move || {
                let mut store: Option<RecoveryStore> = None;
                for work in rx {
                    match work {
                        Work::Save(mut snapshot, source) => {
                            let result = (|| {
                                if store.is_none() {
                                    store = Some(RecoveryStore::open(&directory)?);
                                }
                                store.as_ref().expect("recovery store opened").save(
                                    CURRENT,
                                    source.as_deref(),
                                    |path| {
                                        snapshot.target = path.to_path_buf();
                                        snapshot.target_identity = None;
                                        crate::project_io::execute_save_snapshot(*snapshot)
                                            .map(|_| ())
                                    },
                                )
                            })();
                            working.store(false, Ordering::Release);
                            if let Err(error) = result {
                                hazelog::warn!("Project recovery snapshot failed: {error}");
                            }
                        }
                        Work::Clear => {
                            if let Some(store) = &store
                                && let Err(error) = store.clear(CURRENT)
                            {
                                hazelog::warn!("Project recovery cleanup failed: {error}");
                            }
                        }
                        Work::Finish => return store.map_or(Ok(()), |store| store.finish_clean()),
                    }
                }
                // An unclean session retains its last validated snapshot.
                Ok(())
            })
            .map_err(|error| format!("Could not start recovery worker: {error}"))?;
        Ok(Self {
            tx: Some(tx),
            thread: Some(thread),
            pending,
        })
    }

    fn send(&self, work: Work) -> Result<(), String> {
        self.tx
            .as_ref()
            .ok_or_else(|| "Recovery worker stopped".to_string())?
            .send(work)
            .map_err(|_| "Recovery worker stopped".to_string())
    }

    fn finish(mut self) -> Result<(), String> {
        self.send(Work::Finish)?;
        self.tx.take();
        self.thread
            .take()
            .expect("recovery thread")
            .join()
            .map_err(|_| "Recovery worker panicked".to_string())?
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Whether a recovery capture is due. The first call arms the timer.
pub fn due(session: &mut Session, now: Instant) -> bool {
    let next = *session.recovery.next.get_or_insert(now + INTERVAL);
    now >= next
}

/// The next scheduled capture, if the timer has been armed.
pub fn deadline(session: &Session) -> Option<Instant> {
    session.recovery.next
}

/// Capture a recovery snapshot if the project has unsaved changes and no capture is already pending.
/// The interface supplies its own saved view and state in the same way as for a regular save.
pub fn tick(
    session: &mut Session,
    now: Instant,
    unsaved: bool,
    extra: Vec<flp::Event>,
    edit: &mut dyn FnMut(&mut model::Project),
) -> Result<(), String> {
    if !due(session, now) {
        return Ok(());
    }
    if session.loading.is_some() || session.export.is_some() || session.zipping.is_some() {
        session.recovery.next = Some(now + RETRY);
        return Ok(());
    }
    session.recovery.next = Some(now + INTERVAL);
    let Some(directory) = directory() else {
        return Ok(());
    };
    tick_in(session, directory, unsaved, extra, edit)
}

fn tick_in(
    session: &mut Session,
    directory: PathBuf,
    unsaved: bool,
    extra: Vec<flp::Event>,
    edit: &mut dyn FnMut(&mut model::Project),
) -> Result<(), String> {
    if !unsaved
        || session
            .recovery
            .worker
            .as_ref()
            .is_some_and(|worker| worker.pending.load(Ordering::Acquire))
    {
        return Ok(());
    }
    let target = directory.join("project.hz");
    let snapshot = crate::project_io::prepare_recovery_snapshot(
        session,
        &target,
        session.project.revision(),
        extra,
        edit,
    )?;
    let source = session.path.clone();
    if session.recovery.worker.is_none() {
        session.recovery.worker = Some(Worker::start(directory)?);
    }
    let worker = session
        .recovery
        .worker
        .as_ref()
        .expect("recovery worker started");
    worker.pending.store(true, Ordering::Release);
    if let Err(error) = worker.send(Work::Save(Box::new(snapshot), source)) {
        worker.pending.store(false, Ordering::Release);
        return Err(error);
    }
    Ok(())
}

/// Remove the current project's recovery snapshot after a successful save or an explicit discard.
/// The worker serializes this after any earlier snapshot.
pub fn clear(session: &mut Session) -> Result<(), String> {
    session.recovery.next = None;
    if let Some(worker) = &session.recovery.worker {
        worker.send(Work::Clear)?;
    }
    Ok(())
}

/// Finish a clean application session after the user has saved or discarded all changes.
pub fn finish_clean(session: &mut Session) -> Result<(), String> {
    session.recovery.next = None;
    if let Some(worker) = session.recovery.worker.take() {
        worker.finish()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Read, Write};
    use std::sync::atomic::AtomicU64;

    fn directory_for_test() -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "haze-recovery-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn session() -> Session {
        let settings = crate::settings_file::SettingsStore::memory();
        let project = crate::projects::default_project(&settings);
        Session::new(project, crate::transport::Transport::new(None), settings)
    }

    fn write_backup(path: &Path) {
        let settings = crate::settings_file::SettingsStore::memory();
        let project = crate::projects::default_project(&settings);
        let bytes = flp::project::create(&project).unwrap().to_bytes().unwrap();
        let plugin = hz::PluginState {
            plugin_id: "test".into(),
            data: vec![1, 2, 3, 4],
            ..Default::default()
        };
        hz::write_atomic(
            path,
            "test",
            "test",
            project.ppq,
            project.tempo,
            &bytes,
            &[plugin],
            &[],
        )
        .unwrap();
    }

    #[test]
    fn discovers_only_a_valid_rolling_hz_backup_without_modifying_files() {
        let dir = directory_for_test();
        let original = dir.join("song.HZ");
        let backup = original.with_extension("hz.bak");
        std::fs::write(&original, b"corrupt original").unwrap();
        assert_eq!(validated_hz_backup(&original).unwrap(), None);
        assert_eq!(validated_hz_backup(&dir.join("song.flp")).unwrap(), None);
        write_backup(&backup);
        let bytes = std::fs::read(&backup).unwrap();
        assert_eq!(
            validated_hz_backup(&original).unwrap(),
            Some(backup.clone())
        );
        assert_eq!(std::fs::read(&original).unwrap(), b"corrupt original");
        assert_eq!(std::fs::read(&backup).unwrap(), bytes);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejects_invalid_or_non_file_backups() {
        let dir = directory_for_test();
        let original = dir.join("song.hz");
        let backup = original.with_extension("hz.bak");
        std::fs::write(&backup, b"not an HZ container").unwrap();
        assert!(validated_hz_backup(&original).is_err());
        std::fs::remove_file(&backup).unwrap();
        std::fs::create_dir(&backup).unwrap();
        assert!(validated_hz_backup(&original).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn validates_a_link_to_a_regular_backup() {
        let dir = directory_for_test();
        let original = dir.join("song.hz");
        let backup = original.with_extension("hz.bak");
        let linked = dir.join("linked.hz");
        write_backup(&linked);
        std::os::unix::fs::symlink(&linked, &backup).unwrap();
        assert_eq!(validated_hz_backup(&original).unwrap(), Some(backup));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejects_a_valid_container_with_an_unreadable_project() {
        let dir = directory_for_test();
        let original = dir.join("song.hz");
        let backup = original.with_extension("hz.bak");
        hz::write_atomic(&backup, "test", "test", 96, None, b"invalid FLP", &[], &[]).unwrap();
        assert!(hz::recovery::validate_snapshot(&backup).is_ok());
        assert!(validated_hz_backup(&original).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rejects_corruption_in_a_non_project_chunk() {
        let dir = directory_for_test();
        let original = dir.join("song.hz");
        let backup = original.with_extension("hz.bak");
        write_backup(&backup);
        let (_, index) = hz::read_manifest_and_index(&backup).unwrap();
        let plugin = index
            .chunks
            .iter()
            .find(|chunk| chunk.kind == "plugin-state")
            .unwrap()
            .name
            .clone();
        let mut source = zip::ZipArchive::new(std::fs::File::open(&backup).unwrap()).unwrap();
        let mut output = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        for index in 0..source.len() {
            let mut entry = source.by_index(index).unwrap();
            let name = entry.name().unwrap().into_owned();
            let mut bytes = Vec::new();
            entry.read_to_end(&mut bytes).unwrap();
            if name == plugin {
                bytes[0] ^= 0xff;
            }
            output.start_file(name, options).unwrap();
            output.write_all(&bytes).unwrap();
        }
        let bytes = output.finish().unwrap().into_inner();
        drop(source);
        std::fs::write(&backup, bytes).unwrap();
        assert!(hz::read_project(&backup).is_ok());
        assert!(validated_hz_backup(&original).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn timer_arms_and_clean_sessions_leave_no_recovery() {
        let dir = directory_for_test();
        let mut session = session();
        let now = Instant::now();
        assert!(!due(&mut session, now));
        assert!(due(&mut session, now + INTERVAL));
        tick_in(&mut session, dir.clone(), true, Vec::new(), &mut |_| {}).unwrap();
        finish_clean(&mut session).unwrap();
        assert!(discover(&dir).unwrap().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn busy_sessions_retry_later_without_leaving_an_expired_deadline() {
        let mut session = session();
        let now = Instant::now();
        assert!(!due(&mut session, now));
        session.export = Some(("render".into(), 0.5));
        let attempt = now + INTERVAL;
        tick(&mut session, attempt, true, Vec::new(), &mut |_| {}).unwrap();
        assert_eq!(deadline(&session), Some(attempt + RETRY));
        assert!(!due(&mut session, attempt));
    }

    #[test]
    fn unclean_exit_preserves_a_valid_snapshot_without_touching_the_source() {
        let dir = directory_for_test();
        let source = dir.join("original.hz");
        std::fs::write(&source, b"original").unwrap();
        let mut session = session();
        session.path = Some(source.clone());
        tick_in(
            &mut session,
            dir.clone(),
            true,
            Vec::new(),
            &mut |project| {
                project.tempo = Some(153.0);
            },
        )
        .unwrap();
        drop(session);
        let recovered = discover(&dir).unwrap();
        assert_eq!(recovered.len(), 1);
        assert_eq!(recovered[0].source.as_ref(), Some(&source));
        assert!(hz::recovery::validate_snapshot(&recovered[0].snapshot).is_ok());
        assert_eq!(std::fs::read(&source).unwrap(), b"original");
        recovered.into_iter().next().unwrap().discard().unwrap();
        assert!(discover(&dir).unwrap().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn clearing_after_an_in_flight_snapshot_removes_it() {
        let dir = directory_for_test();
        let mut session = session();
        tick_in(&mut session, dir.clone(), true, Vec::new(), &mut |_| {}).unwrap();
        clear(&mut session).unwrap();
        drop(session);
        assert!(discover(&dir).unwrap().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

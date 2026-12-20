// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Crash recovery uses private snapshots. Ordinary project files and user backups are never modified.
//! Snapshot capture occurs on the session thread and serialization and validation run on a worker.

use std::path::PathBuf;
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
                                        crate::project_io::execute_save_snapshot(*snapshot).map(|_| ())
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
        Ok(Self { tx: Some(tx), thread: Some(thread), pending })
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
        self.thread.take().expect("recovery thread").join().map_err(|_| "Recovery worker panicked".to_string())?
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
    let Some(directory) = directory() else { return Ok(()) };
    tick_in(session, directory, unsaved, extra, edit)
}

fn tick_in(
    session: &mut Session,
    directory: PathBuf,
    unsaved: bool,
    extra: Vec<flp::Event>,
    edit: &mut dyn FnMut(&mut model::Project),
) -> Result<(), String> {
    if !unsaved || session.recovery.worker.as_ref().is_some_and(|worker| worker.pending.load(Ordering::Acquire)) {
        return Ok(());
    }
    let target = directory.join("project.hz");
    let snapshot = crate::project_io::prepare_save_snapshot(session, &target, session.project.revision(), extra, edit)?;
    let source = session.path.clone();
    if session.recovery.worker.is_none() {
        session.recovery.worker = Some(Worker::start(directory)?);
    }
    let worker = session.recovery.worker.as_ref().expect("recovery worker started");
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
        tick_in(&mut session, dir.clone(), true, Vec::new(), &mut |project| {
            project.tempo = Some(153.0);
        })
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

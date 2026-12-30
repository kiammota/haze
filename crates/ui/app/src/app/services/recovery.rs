// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Discover abandoned snapshots off the UI thread and offer them in Haze's own dialog.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Instant;

use session::recovery::Recovery;

use crate::app::App;
use crate::dialog::{self, Answer, Kind, Msg, Next, Reply, Then};

#[derive(Default)]
pub(in crate::app) struct RecoveryUi {
    discovery: Option<Receiver<Result<Vec<Recovery>, String>>>,
    pending: VecDeque<Recovery>,
    offered: Option<Recovery>,
    opening: Option<Recovery>,
    active: Option<Recovery>,
    cleanups: Vec<Receiver<Result<(), String>>>,
}

impl RecoveryUi {
    #[cfg(not(any(test, feature = "test-util")))]
    fn discover(&mut self, directory: std::path::PathBuf) -> Result<(), String> {
        let (send, receive) = mpsc::channel();
        std::thread::Builder::new()
            .name("recovery-discovery".into())
            .spawn(move || {
                let _ = send.send(session::recovery::discover(&directory));
                crate::wake_ui();
            })
            .map_err(|error| error.to_string())?;
        self.discovery = Some(receive);
        Ok(())
    }

    fn discard(&mut self, recovery: Recovery) {
        let (send, receive) = mpsc::channel();
        match std::thread::Builder::new()
            .name("recovery-discard".into())
            .spawn(move || {
                let _ = send.send(recovery.discard());
                crate::wake_ui();
            }) {
            Ok(_) => self.cleanups.push(receive),
            Err(error) => hazelog::warn!("Could not schedule recovery cleanup: {error}"),
        }
    }
}

impl App {
    /// Start scanning after the application has initialized. Tests inject their own snapshots.
    pub(in crate::app) fn start_recovery_discovery(&mut self) {
        #[cfg(not(any(test, feature = "test-util")))]
        if let Some(directory) = session::recovery::directory()
            && let Err(error) = self.recovery.discover(directory)
        {
            hazelog::warn!("Could not start recovery discovery: {error}");
        }
    }

    /// Poll the worker without blocking painting or input.
    pub(in crate::app) fn recovery_tick(&mut self) {
        if let Some(receive) = &self.recovery.discovery {
            match receive.try_recv() {
                Ok(result) => {
                    self.recovery.discovery = None;
                    match result {
                        Ok(items) => self.recovery.pending.extend(items),
                        Err(error) => {
                            hazelog::warn!("Could not discover recovery snapshots: {error}")
                        }
                    }
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    self.recovery.discovery = None;
                    hazelog::warn!("Recovery discovery stopped unexpectedly");
                }
            }
        }
        let mut index = 0;
        while index < self.recovery.cleanups.len() {
            match self.recovery.cleanups[index].try_recv() {
                Err(TryRecvError::Empty) => index += 1,
                result => {
                    self.recovery.cleanups.swap_remove(index);
                    if let Ok(Err(error)) = result {
                        self.state.message =
                            Some(format!("Could not remove recovery copy: {error}"));
                        self.invalidate();
                    }
                }
            }
        }
        if self.recovery.pending.is_empty()
            || self.recovery.offered.is_some()
            || self.recovery.opening.is_some()
            || self.modal_open()
            || self.loading()
            || self.unsaved()
        {
            return;
        }
        let Some(recovery) = self.recovery.pending.pop_front() else {
            return;
        };
        let name = recovery
            .source
            .as_deref()
            .and_then(Path::file_name)
            .map_or_else(
                || "Untitled project".to_string(),
                |name| name.to_string_lossy().into_owned(),
            );
        let message = Msg::new(
            Kind::Question,
            "Recover project",
            dialog::spans(&[
                "A recovery copy is available for ",
                &name,
                ".\n\nRecover it as an untitled project? The original file will be left untouched.",
            ]),
            &[Answer::Yes, Answer::No, Answer::Cancel],
            Then::RecoverProject,
        )
        .labelled(&["Recover", "Discard copy", "Later"]);
        self.recovery.offered = Some(recovery);
        self.show_msg(message);
    }

    pub(in crate::app) fn recovery_answer(&mut self, reply: Reply) {
        match reply {
            Reply::Button(Answer::Yes) => {
                self.ask_discard("recovering a project", Next::RecoverProject)
            }
            Reply::Button(Answer::No) => {
                if let Some(recovery) = self.recovery.offered.take() {
                    self.recovery.discard(recovery);
                }
            }
            _ => self.defer_recovery(),
        }
    }

    /// Defer all remaining offers until the next launch. Their files stay on disk.
    pub(in crate::app) fn defer_recovery(&mut self) {
        self.recovery.offered = None;
        self.recovery.pending.clear();
    }

    pub(in crate::app) fn open_recovery(&mut self) {
        let Some(recovery) = self.recovery.offered.take() else {
            return;
        };
        let path = recovery.snapshot.clone();
        self.recovery.opening = Some(recovery);
        self.open(path);
        if self.opening.is_none() && self.recovery.opening.is_some() {
            // Starting the reader failed. Keep the snapshot for a later launch.
            self.recovery.opening = None;
        }
    }

    pub(in crate::app) fn is_opening_recovery(&self, path: &Path) -> bool {
        self.recovery
            .opening
            .as_ref()
            .is_some_and(|recovery| recovery.snapshot == path)
    }

    pub(in crate::app) fn finish_recovery_open(&mut self, success: bool) {
        let Some(recovery) = self.recovery.opening.take() else {
            return;
        };
        if success {
            self.state.session.path = None;
            self.recovery.active = Some(recovery);
            self.state.message = Some("Recovered project. Use Save As to keep it.".into());
        }
    }

    pub(in crate::app) fn has_unsaved_recovery(&self) -> bool {
        self.recovery.active.is_some()
    }

    /// Called after the current revision has been saved successfully.
    pub(in crate::app) fn recovery_saved(&mut self) {
        if let Some(recovery) = self.recovery.active.take() {
            self.recovery.discard(recovery);
        }
    }

    /// A successful replacement completes the user's decision to discard the recovered project.
    pub(in crate::app) fn detach_recovery(&mut self) {
        self.recovery_saved();
    }

    /// Schedule a one-shot wake even when the shell is idle.
    pub fn next_recovery_update(&self) -> Option<Instant> {
        session::recovery::deadline(&self.state.session)
    }

    pub(in crate::app) fn recovery_capture_tick(&mut self, now: Instant) {
        if !session::recovery::due(&mut self.state.session, now) {
            return;
        }
        let unsaved = self.unsaved();
        let s = &self.state;
        let extra = if unsaved {
            crate::haze_state_ui::events(s, &s.session.plugins)
        } else {
            Vec::new()
        };
        let view = crate::playlist::saved_view(s);
        let work = crate::project_info_ui::saved_work_time(s);
        let folder = crate::data_folder_ui::saved_folder(s);
        let mut stamp = |p: &mut model::Project| {
            p.playlist_view = Some(view);
            p.work_time = Some(work);
            if let (Some(dir), Some(data_folder)) = (&folder, p.data_folder.as_mut()) {
                data_folder.folder = dir.clone();
            }
        };
        if let Err(error) =
            session::recovery::tick(&mut self.state.session, now, unsaved, extra, &mut stamp)
        {
            hazelog::warn!("Could not schedule recovery snapshot: {error}");
        }
    }

    /// Called only after an explicit, clean quit. Signals leave recovery available.
    pub fn finish_recovery_clean(&mut self) {
        self.recovery_saved();
        for cleanup in self.recovery.cleanups.drain(..) {
            if let Ok(Err(error)) = cleanup.recv() {
                hazelog::warn!("Could not remove recovery copy: {error}");
            }
        }
        if let Err(error) = session::recovery::finish_clean(&mut self.state.session) {
            hazelog::warn!("Could not finish recovery session: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "haze-recovery-ui-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn fixture(dir: &Scratch, named: bool) -> (Option<PathBuf>, Recovery) {
        let seed = dir.0.join("seed.hz");
        let mut app = App::new(None);
        app.state.set_tempo(142.0);
        app.save_to(seed.clone());
        let source = named.then(|| dir.0.join("original.hz"));
        if let Some(path) = &source {
            std::fs::write(path, b"original remains unchanged").unwrap();
        }
        let root = dir.0.join("recovery");
        let store = session::recovery::RecoveryStore::open(&root).unwrap();
        store
            .save("project", source.as_deref(), |target| {
                std::fs::copy(&seed, target)
                    .map(|_| ())
                    .map_err(|error| error.to_string())
            })
            .unwrap();
        drop(store);
        let recovery = session::recovery::discover(&root).unwrap().pop().unwrap();
        (source, recovery)
    }

    #[test]
    fn recovery_opens_untitled_and_keeps_original_until_a_successful_save() {
        for named in [false, true] {
            let dir = Scratch::new();
            let (source, recovery) = fixture(&dir, named);
            let snapshot = recovery.snapshot.clone();
            let mut app = App::new(None);
            // Exercise the same channel used by background discovery.
            let (send, receive) = mpsc::channel();
            send.send(Ok(vec![recovery])).unwrap();
            app.recovery.discovery = Some(receive);
            app.recovery_tick();
            let modal = app.state.dialogs.pop().unwrap();
            assert!(
                matches!(modal.body, dialog::Body::Msg(ref msg) if msg.then == Then::RecoverProject)
            );
            app.dialog_done(Then::RecoverProject, Reply::Button(Answer::Yes));
            let deadline = Instant::now() + Duration::from_secs(5);
            while app.opening.is_some() && Instant::now() < deadline {
                app.opening_tick();
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(app.opening.is_none());
            assert!(app.state.session.path.is_none());
            assert_eq!(app.state.tempo(), 142.0);
            assert!(app.unsaved());
            assert!(snapshot.is_file());
            if let Some(path) = &source {
                assert_eq!(std::fs::read(path).unwrap(), b"original remains unchanged");
            }
            // A failed save must leave both the recovered project and its copy available.
            let blocked = dir.0.join("not-a-directory");
            std::fs::write(&blocked, b"file").unwrap();
            app.save_to(blocked.join("failed.hz"));
            assert!(app.unsaved());
            assert!(snapshot.is_file());
            let saved = dir.0.join("saved.hz");
            app.save_to(saved.clone());
            assert!(saved.is_file());
            assert!(!app.unsaved());
            let deadline = Instant::now() + Duration::from_secs(5);
            while !app.recovery.cleanups.is_empty() && Instant::now() < deadline {
                app.recovery_tick();
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(!snapshot.exists());
            app.finish_recovery_clean();
            if let Some(path) = source {
                assert_eq!(std::fs::read(path).unwrap(), b"original remains unchanged");
            }
        }
    }

    #[test]
    fn deferring_preserves_snapshot_and_discard_removes_only_the_copy() {
        let dir = Scratch::new();
        let (source, recovery) = fixture(&dir, true);
        let source = source.unwrap();
        let snapshot = recovery.snapshot.clone();
        let mut app = App::new(None);
        app.recovery.pending.push_back(recovery);
        app.recovery_tick();
        app.state.dialogs.pop();
        app.dialog_done(Then::RecoverProject, Reply::Button(Answer::Cancel));
        app.recovery_tick();
        assert!(app.state.dialogs.is_empty());
        assert!(snapshot.is_file());

        let recovery = session::recovery::discover(&dir.0.join("recovery"))
            .unwrap()
            .pop()
            .unwrap();
        app.recovery.pending.push_back(recovery);
        app.recovery_tick();
        app.state.dialogs.pop();
        app.dialog_done(Then::RecoverProject, Reply::Button(Answer::No));
        app.finish_recovery_clean();
        assert!(!snapshot.exists());
        assert_eq!(
            std::fs::read(source).unwrap(),
            b"original remains unchanged"
        );
    }

    #[test]
    fn failed_open_keeps_recovery_until_a_successful_replacement() {
        let dir = Scratch::new();
        let (source, recovery) = fixture(&dir, true);
        let snapshot = recovery.snapshot.clone();
        let mut app = App::new(None);
        app.recovery.offered = Some(recovery);
        app.open_recovery();
        assert!(app.has_unsaved_recovery());
        app.open(dir.0.join("missing.hz"));
        assert!(app.has_unsaved_recovery());
        assert!(snapshot.is_file());
        app.empty_project();
        assert!(!app.has_unsaved_recovery());
        app.finish_recovery_clean();
        assert!(!snapshot.exists());
        assert_eq!(
            std::fs::read(source.unwrap()).unwrap(),
            b"original remains unchanged"
        );
    }
}

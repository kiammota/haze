// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

/// Validate a rolling backup on the same worker that reads the failed project.
fn read_for_open(
    path: &Path,
    associated_hz: Option<&Path>,
    progress: impl FnMut(&str, f32),
    cancelled: impl Fn() -> bool,
) -> ProjectOpenResult {
    crate::project_io::read_with_metadata_cancelled(path, associated_hz, progress, &cancelled)
        .map_err(|(error, legacy)| {
            let backup = if !cancelled() && crate::project_files::is_hz(path) {
                match session::recovery::validated_hz_backup(path) {
                    Ok(backup) if !cancelled() => backup,
                    Ok(_) => None,
                    Err(error) => {
                        hazelog::warn!("Could not validate project backup: {error}");
                        None
                    }
                }
            } else {
                None
            };
            (error, legacy, backup)
        })
}

impl App {
    pub fn open(&mut self, path: PathBuf) {
        self.open_with_revert(path, None);
    }

    pub(crate) fn open_for_revert(&mut self, path: PathBuf, target: PathBuf) {
        let revert_to = RevertTarget {
            path: target,
            identity: self.state.session.disk_identity,
        };
        self.open_with_revert(path, Some(revert_to));
    }

    fn open_with_revert(&mut self, path: PathBuf, revert_to: Option<RevertTarget>) {
        // A later open request supersedes a background parse; its result must never replace the newer choice.
        if let Some(opening) = self.opening.take()
            && self.is_opening_recovery(&opening.path)
        {
            self.finish_recovery_open(false);
        }
        // A MIDI file opened as a project (the command line, say) is imported as a dropped one is (spec:
        // ui/midi-files.md Ã‚Â§10.6).
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if ext == "mid" || ext == "midi" {
            return self.midi_file_chosen(path, false);
        }
        // A zipped project is unzipped beside itself, then its project file opens (`crate::zipped`).
        if ext == "zip" {
            return crate::zipped_ui::import(self, path);
        }
        let associated_hz = if crate::project_files::is_flp(&path) {
            crate::recent::associated_hz(&path)
        } else {
            None
        };
        // Small projects finish quickly enough not to need a loading screen. Large files are read and parsed off the
        // UI thread so opening them does not freeze painting or input.
        const ASYNC_OPEN_BYTES: u64 = 2 * 1024 * 1024;
        let hz = crate::project_files::is_hz(&path);
        let backup_exists = hz && path.with_extension("hz.bak").is_file();
        let background_hz = cfg!(not(any(test, feature = "test-util")))
            && (hz || crate::project_io::is_hz_backup(&path));
        if associated_hz.is_some()
            || backup_exists
            || background_hz
            || std::fs::metadata(&path).is_ok_and(|m| m.len() >= ASYNC_OPEN_BYTES)
        {
            let (tx, result) = std::sync::mpsc::channel();
            let progress =
                std::sync::Arc::new(std::sync::Mutex::new(("Starting".to_string(), 0.0)));
            let worker_progress = progress.clone();
            let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let worker_cancelled = cancelled.clone();
            let worker_path = path.clone();
            match std::thread::Builder::new()
                .name("project-open".into())
                .spawn(move || {
                    let result = read_for_open(
                        &worker_path,
                        associated_hz.as_deref(),
                        |stage, fraction| {
                            if let Ok(mut current) = worker_progress.lock() {
                                *current = (stage.to_string(), fraction);
                            }
                        },
                        || worker_cancelled.load(std::sync::atomic::Ordering::Relaxed),
                    );
                    let _ = tx.send(result);
                }) {
                Ok(_) => {
                    self.opening = Some(ProjectOpening {
                        path,
                        revert_to,
                        result,
                        progress,
                        cancelled,
                    });
                    self.invalidate();
                    return;
                }
                Err(e) => {
                    self.state.message = Some(format!("Could not open {}: {e}", path.display()));
                    self.invalidate();
                    return;
                }
            }
        }
        let result = read_for_open(&path, associated_hz.as_deref(), |_, _| {}, || false);
        self.finish_open(path, result, revert_to);
    }

    pub(in crate::app) fn finish_open(
        &mut self,
        path: PathBuf,
        read: ProjectOpenResult,
        revert_to: Option<RevertTarget>,
    ) {
        let recovering = self.is_opening_recovery(&path);
        let reverting = revert_to.is_some();
        // A project in the layout used before version 24.2 is converted to the current one as it opens, and is saved in
        // that layout (spec: flp/layouts.md "Converting to the newer layout"). One the conversion cannot handle gets a
        // dialog that says so, not just a line in the hint bar.
        let (result, legacy, backup) = match read {
            Ok(opened) => (Ok(opened), None, None),
            Err((e, legacy, backup)) => (Err(e), legacy, backup),
        };
        if let Some(v) = legacy {
            let name = path
                .file_name()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            let saved = if v.trim().is_empty() {
                "an older version".to_string()
            } else {
                format!("version {}", v.trim())
            };
            let rest = format!(
                ".\n\nIt was saved by {saved}, in an older file layout that Haze could not convert.\n\nOpen the project in \
                 version 24.2 or later, save it again, then open the new copy here."
            );
            self.tell(
                crate::dialog::Kind::Info,
                "Project not supported",
                crate::dialog::spans(&["Haze cannot open ", &name, &rest]),
            );
        }
        match result {
            Ok(crate::project_io::OpenedProject {
                file,
                project,
                metadata,
                associated_hz,
                disk_identity,
                warning,
                ..
            }) => {
                let from_backup = crate::project_io::is_hz_backup(&path);
                crate::project_io::open_in_with_metadata(
                    &mut self.state.session,
                    file,
                    project,
                    path.clone(),
                    metadata,
                );
                if !from_backup {
                    crate::project_io::adopt_disk_identity(&mut self.state.session, disk_identity);
                }
                if let Some(hz) = associated_hz {
                    self.state.session.path = Some(hz);
                }
                if from_backup {
                    self.state.session.path = None;
                }
                self.forget_project_ui();
                self.project_save_tick();
                let s = &mut self.state;
                crate::project_info_ui::opened(s);
                s.message = Some(match warning {
                    Some(warning) => format!("Opened {}. {warning}", path.display()),
                    None => format!("Opened {}", path.display()),
                });
                if !recovering && !from_backup && revert_to.is_none() {
                    crate::templates::remember(&path);
                    crate::recent::add(&path);
                }
                crate::playlist::load_view(s);
                piano::center_keys(s, self.piano_grid.map_or(700.0, |g| g.h));
                // A .lemon file's own state (icons, slot names and colours, Performance settings); its channel icons
                // name channels by position, which the ids given on opening follow.
                if let Some(f) = self.state.session.file.take() {
                    crate::haze_state_ui::apply(&mut self.state, &f);
                    // Saved by a version that has features this one does not: those parts do not play.
                    let unknown = crate::haze_state::unknown_features(&f);
                    if !unknown.is_empty() {
                        self.state.message = Some(format!(
                            "{}. This version doesn't play: {}",
                            self.state.message.take().unwrap_or_default(),
                            unknown.join(", ")
                        ));
                    }
                    self.state.session.file = Some(f);
                }
                // The original's Patcher slots that are a plain serial chain open as containers (README.md slice 5).
                let effects = self.state.session.plugins.effects.clone();
                if let Some(m) = crate::container::open_patchers(&mut self.state.session, &effects)
                {
                    self.state.message = Some(format!(
                        "{}. {m}",
                        self.state.message.take().unwrap_or_default()
                    ));
                }
                self.mark_saved();
                if let Some(target) = revert_to {
                    self.state.session.path = Some(target.path);
                    crate::project_io::adopt_disk_identity(
                        &mut self.state.session,
                        target.identity,
                    );
                    self.state.session.saved.1 = f64::NAN;
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    self.state.message = Some(format!("Reverted to {name}"));
                }
                if from_backup && !reverting {
                    self.state.session.plugin_edited = true;
                    self.state.message = Some(
                        "Opened backup as an untitled project. Use Save As to keep it.".into(),
                    );
                }
                if recovering {
                    self.finish_recovery_open(true);
                }
                crate::missing_ui::opened(self);
                crate::project_io::start_loading(&mut self.state.session);
                self.invalidate();
            }
            Err(e) => {
                if recovering {
                    self.finish_recovery_open(false);
                }
                self.state.message = Some(format!("Could not open {}: {e}", path.display()));
                if let Some(backup) = backup {
                    use crate::dialog::{self, Answer, Kind, Msg, Then};
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    self.show_msg(
                        Msg::new(
                            Kind::Question,
                            "Open project backup",
                            dialog::spans(&[
                                "Could not open ",
                                &name,
                                ". A valid backup is available.\n\nOpen the backup as an untitled project?",
                            ]),
                            &[Answer::Yes, Answer::No],
                            Then::OpenProjectBackup(backup),
                        )
                        .labelled(&["Open backup", "Cancel"]),
                    );
                }
            }
        }
    }

    /// FILE > Open: the open dialog, starting in the project's folder.
    pub(in crate::app) fn open_dialog(&mut self) {
        let start = self
            .state
            .session
            .path
            .as_ref()
            .and_then(|p| p.parent().map(std::path::Path::to_path_buf));
        let dlg = crate::filedlg::FileDlg::new(
            crate::filedlg::Mode::Open,
            "Open project",
            "project",
            crate::dialog::Then::OpenProject,
        )
        .filter("Haze project", &["hz", "flp"])
        .start(start.as_deref());
        self.file_dialog(dlg);
    }

    /// Project loading (spec: ui/project-loading.md): samples decode on worker threads first, then the sampler
    /// instances start a few per tick (`loading::HOST_BUDGET`) so the progress panel keeps moving. Without a loading
    /// project, new sampler rows are hosted at once.
    pub(in crate::app) fn loading_tick(&mut self) {
        let scanning = self.sweep.is_some();
        match self.host(|s| crate::loading::tick(s, scanning)) {
            None => {}
            // What was not found is listed now (spec: ui/project-loading.md Ã‚Â§6).
            Some(true) => {
                #[cfg(plugin_windows)]
                self.restore_project_dock();
                crate::missing_ui::loaded(self);
                self.invalidate();
            }
            Some(false) => {
                self.damage_rect(crate::loading_ui::panel_rect(self.state.screen).outset(4.0))
            }
        }
    }

    pub(in crate::app) fn opening_tick(&mut self) {
        let Some(result) = self
            .opening
            .as_ref()
            .map(|opening| opening.result.try_recv())
        else {
            return;
        };
        self.damage_rect(crate::loading_ui::panel_rect(self.state.screen).outset(4.0));
        match result {
            Ok(result) => {
                let opening = self.opening.take().expect("opening was present");
                let path = opening.path.clone();
                // ProjectOpening cancels its worker on drop, so take the continuation first.
                let mut opening = opening;
                let revert_to = opening.revert_to.take();
                self.finish_open(path, result, revert_to);
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                let opening = self.opening.take().expect("opening was present");
                if self.is_opening_recovery(&opening.path) {
                    self.finish_recovery_open(false);
                }
                self.state.message = Some(format!(
                    "Could not open {}: the project reader stopped unexpectedly",
                    opening.path.display()
                ));
                self.invalidate();
            }
        }
    }

    /// A project is loading or an export is rendering: the window shows the progress and takes no input (spec:
    /// ui/project-loading.md Ã‚Â§2).
    pub fn loading(&self) -> bool {
        self.opening.is_some()
            || self.state.session.loading.is_some()
            || self.state.session.export.is_some()
            || self.state.session.missing.search.is_some()
            || self.state.session.zipping.is_some()
    }

    /// The opened project's loading, for the startup splash: its progress (0..=1) and step, while it loads.
    pub fn project_loading(&self) -> Option<(f32, String)> {
        if let Some(opening) = &self.opening {
            let (stage, progress) = opening
                .progress
                .lock()
                .map(|p| p.clone())
                .unwrap_or_default();
            let name = opening
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            return Some((progress, format!("{stage} {name} {:.0}%", progress * 100.0)));
        }
        let l = self.state.session.loading.as_ref()?;
        Some((
            l.progress(),
            l.status().split_whitespace().collect::<Vec<_>>().join(" "),
        ))
    }
}

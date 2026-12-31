// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const SAVE_CANCELLED: &str = "Project saving cancelled";

impl App {
    fn project_save_baseline(&self) -> ProjectSaveBaseline {
        ProjectSaveBaseline {
            project: (*self.state.session.project).clone(),
            tempo: self.state.tempo(),
            form: crate::haze_state_ui::saved_form(&self.state, &self.state.session.plugins),
            plugin_revision: self.state.session.plugin_revision,
            generation: self.drop_generation,
        }
    }

    fn matches_project_save(&self, baseline: &ProjectSaveBaseline) -> bool {
        crate::projects::same_as_saved(&baseline.project, &self.state.session.project)
            && baseline.tempo == self.state.tempo()
            && baseline.plugin_revision == self.state.session.plugin_revision
            && baseline.form
                == crate::haze_state_ui::saved_form(&self.state, &self.state.session.plugins)
    }

    /// FILE > Save (`choose` = false: to the project's file, when it has one) and Save as.
    pub(in crate::app) fn save(&mut self, choose: bool) {
        hazelog::info!("Project save command choose={}", choose);
        if choose {
            self.save_dialog(None);
        } else {
            self.save_then(None);
        }
    }

    /// Saves the project to its file, or asks where (a project without one, or one opened from an FLP, which is never
    /// saved over: spec flp/lemon-format.md "Opening and saving"); then `next`, once it is saved.
    pub(in crate::app) fn save_then(&mut self, next: Option<crate::dialog::Next>) {
        hazelog::info!(
            "Project Save dispatch path={}",
            self.state
                .session
                .path
                .as_deref()
                .map(|path| path.display().to_string())
                .unwrap_or_else(|| "<none>".into())
        );
        // A Save issued during Save As belongs to the new destination, even
        // though the session still has its old path until the worker commits.
        let destination = self.project_save_destination();
        let Some((path, mode)) = destination else {
            return self.save_dialog(next);
        };
        self.save_to_with_mode(path, mode);
        if let Some(n) = next {
            if self.project_save.is_some() {
                self.project_save_next = Some(n);
            } else if matches!(
                self.project_save_status,
                ProjectSaveStatus::Failed | ProjectSaveStatus::Cancelled
            ) {
                self.held_back(n);
            } else {
                self.go_on_if_saved(n);
            }
        }
    }

    /// A pending save belongs to this project. A worker from an earlier project
    /// must never supply a destination after New or Open.
    fn project_save_destination(&self) -> Option<(PathBuf, crate::project_io::SaveMode)> {
        self.project_save_pending
            .as_ref()
            .map(|(path, _, mode)| (path.clone(), *mode))
            .or_else(|| {
                self.project_save
                    .as_ref()
                    .filter(|save| save.baseline.generation == self.drop_generation)
                    .map(|save| (save.target.clone(), crate::project_io::SaveMode::Save))
            })
            .or_else(|| {
                self.state
                    .session
                    .path
                    .clone()
                    .filter(|path| crate::project_files::is_hz(path))
                    .map(|path| (path, crate::project_io::SaveMode::Save))
            })
    }

    /// Save/Save as: the project file dialog is the single source of the destination path. It is native where
    /// available and falls back to Haze's file-dialog UI.
    pub(in crate::app) fn save_dialog(&mut self, next: Option<crate::dialog::Next>) {
        hazelog::info!("Project Save opening file dialog");
        self.save_file_dialog(next);
    }

    /// The Save project as dialog, starting in the project's folder with its name (an FLP's with `.hz`).
    pub fn save_file_dialog(&mut self, next: Option<crate::dialog::Next>) {
        use crate::filedlg::{FileDlg, Mode};
        use crate::project_files::{as_hz, EXT};
        let path = self.state.session.path.clone();
        let name = path
            .as_deref()
            .map(as_hz)
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| format!("Untitled.{EXT}"));
        let dlg = FileDlg::new(
            Mode::Save,
            "Save project as",
            "project",
            crate::dialog::Then::SaveProject(next),
        )
        .filter("Haze project", &[EXT])
        .start(path.as_deref().and_then(|p| p.parent()))
        .name(&name);
        self.file_dialog(dlg);
    }

    /// Suggest a separate HZ file while preserving the normal Save As workflow.
    pub(in crate::app) fn save_self_contained_dialog(&mut self) {
        use crate::filedlg::{FileDlg, Mode};
        use crate::project_files::EXT;

        let path = self.state.session.path.as_deref();
        let stem = path.and_then(std::path::Path::file_stem).map_or_else(
            || "Untitled".into(),
            |name| name.to_string_lossy().into_owned(),
        );
        let stem = stem.strip_suffix(" (self-contained)").unwrap_or(&stem);
        let name = format!("{stem} (self-contained).{EXT}");
        let dlg = FileDlg::new(
            Mode::Save,
            "Save as Self-contained Project",
            "project",
            crate::dialog::Then::SaveSelfContained,
        )
        .filter("Haze project", &[EXT])
        .start(path.and_then(|path| path.parent()))
        .name(&name);
        self.file_dialog(dlg);
    }

    pub(in crate::app) fn go_on_if_saved(&mut self, n: crate::dialog::Next) {
        if self.unsaved() {
            self.held_back(n)
        } else {
            self.go_on(n)
        }
    }

    /// Saves the project to `target`; a file over the Project data size warning is said (`App::size_notice`).
    pub fn save_to(&mut self, target: PathBuf) {
        let mode = if self.state.session.path.as_ref() == Some(&target) {
            crate::project_io::SaveMode::Save
        } else {
            crate::project_io::SaveMode::SaveAs
        };
        self.save_to_with_mode(target, mode);
    }

    /// Save As starts a new project identity even when the selected path is unchanged.
    pub(in crate::app) fn save_as_to(&mut self, target: PathBuf) {
        self.save_to_with_mode(target, crate::project_io::SaveMode::SaveAs);
    }

    pub(in crate::app) fn save_to_with_mode(
        &mut self,
        target: PathBuf,
        mode: crate::project_io::SaveMode,
    ) {
        #[cfg(test)]
        if let Some(bytes) = self.write_project(target.clone(), &mut |_| {}, mode) {
            self.size_notice(bytes);
        }
        #[cfg(not(test))]
        self.start_project_save(target, mode);
    }

    /// Compact, non-modal save state for the interface. Values are indeterminate unless a real stage fraction exists.
    pub fn project_save_indicator(&self) -> Option<(ProjectSaveStatus, String)> {
        if self.project_save_status == ProjectSaveStatus::Idle {
            return None;
        }
        let text = match self.project_save_status {
            ProjectSaveStatus::Idle => "Idle",
            ProjectSaveStatus::Preparing => "Preparing snapshot",
            ProjectSaveStatus::Serializing => "Serializing changes",
            ProjectSaveStatus::ReadingAssets => "Reading project assets",
            ProjectSaveStatus::Compressing => "Compressing chunks",
            ProjectSaveStatus::Writing => "Writing file",
            ProjectSaveStatus::Verifying => "Verifying integrity",
            ProjectSaveStatus::Cancelling => "Cancelling save",
            ProjectSaveStatus::Cancelled => "Saving cancelled",
            ProjectSaveStatus::Completed => "Saving completed",
            ProjectSaveStatus::Outdated => "Earlier revision saved",
            ProjectSaveStatus::Failed => "Saving failed",
        };
        Some((self.project_save_status, text.to_string()))
    }

    /// The save toast is painted after the views. Keep its pixels in every partial repaint while it is visible.
    /// Without this, a playlist or meter damage region can reuse stale toast pixels from another region.
    pub(in crate::app) fn project_save_damage(&self) -> Option<Rect> {
        self.project_save_indicator().map(|_| {
            let (w, h) = self.state.screen;
            Rect::new(
                (w - 400.0_f32).max(0.0),
                (h - 48.0_f32).max(0.0),
                400.0_f32.min(w),
                48.0_f32.min(h),
            )
        })
    }

    /// The cancel button is shown only while a save can still be cancelled.
    pub(in crate::app) fn project_save_cancel_rect(&self) -> Option<Rect> {
        let save = self.project_save.as_ref()?;
        if save.cancel.load(Ordering::Acquire) {
            return None;
        }
        let (w, h) = self.state.screen;
        Some(Rect::new(
            (w - 84.0).max(0.0),
            (h - 34.0).max(0.0),
            72.0_f32.min(w),
            24.0_f32.min(h),
        ))
    }

    /// Request cancellation and call off any work waiting for this save.
    pub(in crate::app) fn cancel_project_save(&mut self) -> bool {
        let Some(save) = self.project_save.as_ref() else {
            return false;
        };
        if save.cancel.swap(true, Ordering::AcqRel) {
            return false;
        }
        self.project_save_pending = None;
        self.project_save_status = ProjectSaveStatus::Cancelling;
        self.project_save_status_until = None;
        self.state.message = Some("Cancelling project save...".into());
        if let Some(next) = self.project_save_next.take() {
            self.held_back(next);
        }
        self.invalidate();
        true
    }

    pub(in crate::app) fn start_project_save(
        &mut self,
        target: PathBuf,
        mode: crate::project_io::SaveMode,
    ) {
        self.project_save_status_until = None;
        self.observe_project_save_revision();
        if let Some(save) = self.project_save.as_ref() {
            let revision = self.project_save_revision.saturating_add(1);
            self.project_save_pending = Some((target, revision, mode));
            self.project_save_revision = revision;
            self.project_save_status = if save.cancel.load(Ordering::Acquire) {
                ProjectSaveStatus::Cancelling
            } else {
                ProjectSaveStatus::Preparing
            };
            self.invalidate();
            return;
        }

        let source_flp = self
            .state
            .session
            .path
            .as_deref()
            .filter(|path| crate::project_files::is_flp(path))
            .map(Path::to_path_buf);
        let target = std::path::absolute(&target).unwrap_or(target);
        hazelog::info!("Project Save starting target={}", target.display());
        if self.state.session.path.as_deref() == Some(target.as_path()) && !target.is_file() {
            self.project_save_status = ProjectSaveStatus::Failed;
            self.state.message = Some(format!(
                "Project file is missing: {}. Use Save As to locate a new file.",
                target.display()
            ));
            self.invalidate();
            self.save_dialog(None);
            return;
        }

        // Apply queued host commands and assign ids before capturing the save baseline and UI state.
        crate::control::host::host_commands(&mut self.state.session);
        crate::control::settle_in(&mut self.state.session);
        let s = &self.state;
        let baseline = self.project_save_baseline();
        let view = crate::playlist::saved_view(s);
        let extra = crate::haze_state_ui::events(s, &s.session.plugins);
        let work = crate::project_info_ui::saved_work_time(s);
        let folder = crate::data_folder_ui::saved_folder(s);
        let mut stamp = |p: &mut model::Project| {
            p.playlist_view = Some(view);
            p.work_time = Some(work);
            if let (Some(dir), Some(df)) = (&folder, p.data_folder.as_mut()) {
                df.folder = dir.clone();
            }
        };
        let revision = self.project_save_revision.saturating_add(1);
        self.project_save_revision = revision;
        let snapshot = match crate::project_io::prepare_save_snapshot_with_mode(
            &mut self.state.session,
            &target,
            revision,
            extra,
            &mut stamp,
            mode,
        ) {
            Ok(snapshot) => snapshot,
            Err(error) => {
                self.project_save_status = ProjectSaveStatus::Failed;
                self.state.message = Some(format!("Save failed: {error}"));
                self.invalidate();
                return;
            }
        };
        let identity = snapshot.project_identity.clone();

        let (tx, rx) = std::sync::mpsc::channel();
        let progress = Arc::new(std::sync::Mutex::new(ProjectSaveStatus::Preparing));
        let worker_progress = progress.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let worker_target = target.clone();
        let worker = std::thread::Builder::new()
            .name("haze-project-save".into())
            .spawn(move || {
                let _wake_ui = WakeUiWhenSaveWorkerExits;
                let result = crate::project_io::execute_save_snapshot_tracked(
                    snapshot,
                    || worker_cancel.load(Ordering::Acquire),
                    |stage| {
                        use crate::project_io::SaveStage;
                        let status = match stage {
                            SaveStage::Serializing => ProjectSaveStatus::Serializing,
                            SaveStage::ReadingAssets => ProjectSaveStatus::ReadingAssets,
                            SaveStage::Writing => ProjectSaveStatus::Writing,
                        };
                        if let Ok(mut current) = worker_progress.lock() {
                            *current = status;
                        }
                        crate::ui_events::emit_ui_event(crate::ui_events::UiEvent::AsyncWork);
                    },
                );
                let _ = tx.send(result.map(|saved| (revision, saved)));
            });
        if worker.is_err() {
            self.project_save_status = ProjectSaveStatus::Failed;
            self.state.message = Some("Save failed: could not start the background writer".into());
            self.invalidate();
            return;
        }
        self.project_save_status = ProjectSaveStatus::Preparing;
        self.state.message = Some("Saving project...".into());
        self.project_save = Some(ProjectSave {
            target: worker_target,
            source_flp,
            identity,
            result: rx,
            progress,
            cancel,
            baseline,
        });
        self.invalidate();
    }

    pub(in crate::app) fn project_save_tick(&mut self) {
        if self
            .project_save_status_until
            .is_some_and(|until| std::time::Instant::now() >= until)
        {
            self.project_save_status_until = None;
            self.project_save_status = ProjectSaveStatus::Idle;
            self.invalidate();
        }
        let Some(save) = self.project_save.as_ref() else {
            return;
        };
        let result = save.result.try_recv();
        if save.baseline.generation != self.drop_generation
            && !matches!(&result, Err(std::sync::mpsc::TryRecvError::Empty))
        {
            // A different project is now open. The old worker may already have committed its file, but
            // its result must never change the new project's path, saved state, or recovery copy.
            self.project_save = None;
            self.project_save_status = ProjectSaveStatus::Idle;
            if let Some((pending, revision, mode)) = self.project_save_pending.take() {
                self.project_save_revision = revision;
                self.start_project_save(pending, mode);
            } else if let Some(next) = self.project_save_next.take() {
                self.held_back(next);
            }
            self.invalidate();
            return;
        }
        match result {
            Ok(Ok((revision, saved))) => {
                let bytes = saved.bytes;
                let unchanged = revision == self.project_save_revision
                    && self.matches_project_save(&save.baseline);
                let target =
                    std::path::absolute(&save.target).unwrap_or_else(|_| save.target.clone());
                let source_flp = save.source_flp.clone();
                let identity = save.identity.clone();
                hazelog::info!(
                    "Project Save worker succeeded target={} bytes={} revision={}",
                    target.display(),
                    bytes,
                    revision
                );
                let baseline = self.project_save.take().expect("save was present").baseline;
                // The file contains the captured revision, even if the live project changed or another
                // save is queued. Keep later edits visible against the revision actually written.
                self.state.session.plugin_edited =
                    self.state.session.plugin_revision != baseline.plugin_revision;
                self.state.session.saved = (baseline.project, baseline.tempo, baseline.form);
                // A committed save advances identity, FLP container state, metadata, and origins.
                crate::project_io::adopt_project_identity(&mut self.state.session, identity);
                crate::project_io::adopt_async_save(&mut self.state.session, saved, unchanged);
                let has_pending_save = self.project_save_pending.is_some();
                crate::templates::remember(&target);
                crate::recent::add(&target);
                if let Some(source_flp) = source_flp
                    .as_deref()
                    .filter(|_| crate::project_files::is_hz(&target))
                {
                    crate::recent::associate_flp_hz(source_flp, &target);
                }
                // Subsequent queued saves must use the most recently committed
                // project as their source, even if another write is pending.
                self.state.session.path = Some(target.clone());
                if has_pending_save {
                    self.project_save_status = ProjectSaveStatus::Preparing;
                } else if unchanged {
                    self.mark_saved();
                    self.recovery_saved();
                    if let Err(error) = session::recovery::clear(&mut self.state.session) {
                        hazelog::warn!("Could not clear project recovery: {error}");
                    }
                    self.size_notice(bytes);
                    self.project_save_status = ProjectSaveStatus::Completed;
                    self.project_save_status_until =
                        Some(std::time::Instant::now() + std::time::Duration::from_secs(3));
                    self.state.message = Some(format!("Saved {}", target.display()));
                } else {
                    self.project_save_status = ProjectSaveStatus::Outdated;
                    self.project_save_status_until =
                        Some(std::time::Instant::now() + std::time::Duration::from_secs(3));
                    self.state.message =
                        Some("Earlier revision saved. New changes remain unsaved.".into());
                }
                if let Some((pending, pending_revision, mode)) = self.project_save_pending.take() {
                    self.project_save_revision = pending_revision;
                    self.start_project_save(pending, mode);
                } else if let Some(next) = self.project_save_next.take() {
                    self.go_on_if_saved(next);
                }
                self.invalidate();
            }
            Ok(Err(error)) if error == SAVE_CANCELLED => {
                self.project_save = None;
                self.project_save_status = ProjectSaveStatus::Cancelled;
                self.project_save_status_until =
                    Some(std::time::Instant::now() + std::time::Duration::from_secs(3));
                self.state.message = Some("Project save cancelled".into());
                if let Some((pending, revision, mode)) = self.project_save_pending.take() {
                    self.project_save_revision = revision;
                    self.start_project_save(pending, mode);
                } else if let Some(next) = self.project_save_next.take() {
                    self.held_back(next);
                }
                self.invalidate();
            }
            Ok(Err(error)) => {
                hazelog::error!("Project Save worker failed error={}", error);
                self.project_save = None;
                self.project_save_pending = None;
                self.project_save_status = ProjectSaveStatus::Failed;
                self.state.message = Some(format!("Save failed: {error}"));
                if let Some(next) = self.project_save_next.take() {
                    self.held_back(next);
                }
                self.invalidate();
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                if save.cancel.load(Ordering::Acquire) {
                    return;
                }
                let status = save.progress.lock().ok().map(|progress| *progress);
                if let Some(status) = status
                    && self.project_save_status != status
                {
                    self.project_save_status = status;
                    self.invalidate();
                }
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.project_save = None;
                self.project_save_pending = None;
                self.project_save_status = ProjectSaveStatus::Failed;
                self.state.message =
                    Some("Save failed: the background writer stopped unexpectedly".into());
                if let Some(next) = self.project_save_next.take() {
                    self.held_back(next);
                }
                self.invalidate();
            }
        }
    }

    pub(in crate::app) fn observe_project_save_revision(&mut self) -> bool {
        let project_edited =
            self.state.session.dirty || self.state.session.project.written_at().is_some();
        let edited = project_edited || self.state.session.plugin_edited;
        if edited != self.project_save_observed_dirty {
            self.project_save_observed_dirty = edited;
            if edited {
                self.project_save_revision = self.project_save_revision.saturating_add(1);
            }
        }
        project_edited
    }

    /// Writes the project to `target`: the size of the file written, None when the save failed. `edit` changes what is
    /// written (not the project), once the project's state is gathered.
    #[cfg(test)]
    pub(in crate::app) fn write_project(
        &mut self,
        target: PathBuf,
        edit: &mut dyn FnMut(&mut model::Project),
        mode: crate::project_io::SaveMode,
    ) -> Option<u64> {
        let (result, message) = self.write_with(&target, edit, false, mode);
        self.state.message = Some(message);
        if result.is_ok() {
            crate::templates::remember(&target);
            crate::recent::add(&target);
            self.mark_saved();
            self.recovery_saved();
            if let Err(error) = session::recovery::clear(&mut self.state.session) {
                hazelog::warn!("Could not clear project recovery: {error}");
            }
        }
        result.ok()
    }

    /// The interface's part of a save (`project_io::write_in`) or, with `copy`, of a copy (`project_io::copy_in`): what
    /// it stores into the project and the file (the playlist's view, its own state, the time spent, the data folder).
    pub(in crate::app) fn write_with(
        &mut self,
        target: &std::path::Path,
        edit: &mut dyn FnMut(&mut model::Project),
        copy: bool,
        mode: crate::project_io::SaveMode,
    ) -> (Result<u64, String>, String) {
        self.write_with_snapshot(target, edit, copy, mode, &mut |_| {})
    }

    fn write_with_snapshot(
        &mut self,
        target: &std::path::Path,
        edit: &mut dyn FnMut(&mut model::Project),
        copy: bool,
        mode: crate::project_io::SaveMode,
        edit_snapshot: &mut dyn FnMut(&mut crate::project_io::SaveSnapshot),
    ) -> (Result<u64, String>, String) {
        crate::control::host::host_commands(&mut self.state.session);
        let kept = copy.then(|| crate::project_io::Kept::of(&self.state.session));
        crate::project_io::store_samplers(&mut self.state.session);
        // What the save writes into the project from the interface (below) reaches playback like any edit: the engine
        // holds the project as it is.
        let before = self.state.session.project.clone();
        let s = &mut self.state;
        // The playlist's track height, zoom and scroll (event 242, spec: flp/events/playlist.md).
        crate::playlist::store_view(s);
        // Haze's own state goes into `LMex` (a .lemon target only, `lemon_or_flp`); the time spent on the
        // project and its data folder go into the copy written.
        let extra = crate::haze_state_ui::events(s, &s.session.plugins);
        let work = crate::project_info_ui::saved_work_time(s);
        let folder = crate::data_folder_ui::saved_folder(s);
        let mut stamp = |p: &mut model::Project| {
            p.work_time = Some(work);
            if let (Some(dir), Some(df)) = (&folder, p.data_folder.as_mut()) {
                df.folder = dir.clone();
            }
            edit(p);
        };
        let out = crate::project_io::write_in_with_snapshot(
            &mut s.session,
            target,
            before,
            extra,
            &mut stamp,
            mode,
            edit_snapshot,
        );
        if let Some(k) = kept {
            k.put(&mut s.session);
        }
        out
    }

    /// Writes the project to `target` as Save does, as a copy: the project keeps its file, name, unsaved changes and the
    /// message (backups, spec: ui/settings-choices.md "Backup files"). None while a project loads or an export renders.
    pub fn save_copy(&mut self, target: PathBuf) -> Option<Result<(), String>> {
        self.save_copy_with(target, &mut |_| {})
    }

    /// `save_copy`, with `edit` changing what is written (`write_project`).
    pub fn save_copy_with(
        &mut self,
        target: PathBuf,
        edit: &mut dyn FnMut(&mut model::Project),
    ) -> Option<Result<(), String>> {
        if self.state.session.loading.is_some() || self.state.session.export.is_some() {
            return None;
        }
        let (result, message) =
            self.write_with(&target, edit, true, crate::project_io::SaveMode::SaveAs);
        Some(
            result
                .map(|_| ())
                .map_err(|_| message.trim_start_matches("Save failed: ").to_string()),
        )
    }

    /// Writes a copy with adjusted sample references and their source files.
    pub fn save_copy_with_snapshot(
        &mut self,
        target: PathBuf,
        edit_snapshot: &mut dyn FnMut(&mut crate::project_io::SaveSnapshot),
    ) -> Option<Result<(), String>> {
        if self.state.session.loading.is_some() || self.state.session.export.is_some() {
            return None;
        }
        let (result, message) = self.write_with_snapshot(
            &target,
            &mut |_| {},
            true,
            crate::project_io::SaveMode::SaveAs,
            edit_snapshot,
        );
        Some(
            result
                .map(|_| ())
                .map_err(|_| message.trim_start_matches("Save failed: ").to_string()),
        )
    }

    /// The project as it is now counts as saved (opened, saved, new).
    pub fn mark_saved(&mut self) {
        // New things get their ids before the copy, so ids alone are no unsaved change.
        crate::control::settle_in(&mut self.state.session);
        self.state.session.saved = (
            self.state.session.project.clone(),
            self.state.tempo(),
            crate::haze_state_ui::saved_form(&self.state, &self.state.session.plugins),
        );
        self.state.session.plugin_edited = false;
    }

    /// Whether the project changed since it was last opened, saved or created, a hosted plugin's settings included.
    pub fn unsaved(&self) -> bool {
        self.has_unsaved_recovery()
            || !same_as_saved(&self.state.session.saved.0, &self.state.session.project)
            || self.state.session.saved.1 != self.state.tempo()
            || self.state.session.saved.2
                != crate::haze_state_ui::saved_form(&self.state, &self.state.session.plugins)
            || self.state.session.plugin_edited
    }

    /// FILE > Save new version (Ctrl+N): saves next to the project as "name_2.hz", "name_3.hz", ... (the first
    /// free number; an FLP's versions too), which becomes the project's file. A project without a file asks for a name.
    pub(in crate::app) fn save_new_version(&mut self) {
        let Some(path) = self.state.session.path.clone() else {
            return self.save(true);
        };
        let stem = path
            .file_stem()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let (base, n) = match stem.rsplit_once('_') {
            Some((b, d))
                if !b.is_empty() && !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()) =>
            {
                (b.to_string(), d.parse::<u32>().unwrap_or(1))
            }
            _ => (stem.clone(), 1),
        };
        let dir = path.parent().map(PathBuf::from).unwrap_or_default();
        let ext = crate::project_files::EXT;
        let target = (n + 1..)
            .map(|k| dir.join(format!("{base}_{k}.{ext}")))
            .find(|p| !p.exists())
            .expect("a free name");
        self.save_as_to(target);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type SaveResultSender = std::sync::mpsc::Sender<ProjectSaveResult>;

    fn pending_save(app: &mut App) -> (SaveResultSender, Arc<AtomicBool>) {
        let (tx, result) = std::sync::mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        app.project_save = Some(ProjectSave {
            target: std::env::temp_dir().join("haze-ui-save-test.hz"),
            source_flp: None,
            identity: None,
            result,
            progress: Arc::new(std::sync::Mutex::new(ProjectSaveStatus::Writing)),
            cancel: cancel.clone(),
            baseline: app.project_save_baseline(),
        });
        app.project_save_status = ProjectSaveStatus::Preparing;
        (tx, cancel)
    }

    #[test]
    fn save_destination_never_uses_a_previous_project_worker() {
        let mut app = App::new(None);
        let (_tx, _) = pending_save(&mut app);
        let old_target = app.project_save.as_ref().unwrap().target.clone();
        assert_eq!(app.project_save_destination().unwrap().0, old_target);
        app.forget_project_ui();
        app.state.session.path = None;
        assert!(app.project_save_destination().is_none());

        let new_target = std::env::temp_dir().join("haze-new-destination.hz");
        app.state.session.path = Some(new_target.clone());
        assert_eq!(app.project_save_destination().unwrap().0, new_target);
        app.project_save_pending =
            Some((new_target.clone(), 1, crate::project_io::SaveMode::SaveAs));
        assert_eq!(
            app.project_save_destination().unwrap().1,
            crate::project_io::SaveMode::SaveAs
        );
    }

    #[test]
    fn cancel_button_stops_save_and_drops_waiting_actions() {
        let mut app = App::new(None);
        app.state.screen = (1280.0, 800.0);
        app.state.session.dirty = true;
        let original = (*app.state.session.project).clone();
        let (tx, cancel) = pending_save(&mut app);
        app.project_save_pending = Some((
            std::env::temp_dir().join("queued.hz"),
            1,
            crate::project_io::SaveMode::SaveAs,
        ));
        app.project_save_next = Some(crate::dialog::Next::Quit);

        let button = app.project_save_cancel_rect().unwrap();
        app.mouse = (button.cx(), button.cy());
        app.mouse_down();
        assert!(cancel.load(Ordering::Acquire));
        assert_eq!(app.project_save_status, ProjectSaveStatus::Cancelling);
        assert!(app.project_save_pending.is_none());
        assert!(app.project_save_next.is_none());
        assert_eq!(app.quit_answer, Some(false));
        assert!(app.project_save_cancel_rect().is_none());

        app.project_save_tick();
        assert_eq!(app.project_save_status, ProjectSaveStatus::Cancelling);
        tx.send(Err(SAVE_CANCELLED.into())).unwrap();
        app.project_save_tick();
        assert_eq!(app.project_save_status, ProjectSaveStatus::Cancelled);
        assert!(app.project_save.is_none());
        assert_eq!(*app.state.session.project, original);
        assert!(app.state.session.dirty);
        assert!(app.state.session.path.is_none());
    }

    fn test_saved(bytes: u64) -> crate::project_io::SavedProject {
        crate::project_io::SavedProject {
            bytes,
            target_identity: None,
            file: Default::default(),
            hz_metadata: std::sync::Arc::new(hz::HazeMetadata::default()),
            project: Box::new(model::Project::default()),
        }
    }

    #[test]
    fn edits_to_an_already_dirty_project_are_not_marked_saved() {
        let mut app = App::new(None);
        app.state.session.dirty = true;
        let (tx, _) = pending_save(&mut app);
        let revision = app.project_save_revision;
        app.state.session.set_tempo(145.0);
        tx.send(Ok((revision, test_saved(128)))).unwrap();
        app.project_save_tick();
        assert_eq!(app.project_save_status, ProjectSaveStatus::Outdated);
        assert!(app.unsaved());
    }

    #[test]
    fn outdated_save_advances_the_baseline_to_the_written_revision() {
        let mut app = App::new(None);
        let original_tempo = app.state.tempo();
        app.state.session.set_tempo(145.0);
        let (tx, _) = pending_save(&mut app);
        let revision = app.project_save_revision;

        // Reverting while the worker writes must still be unsaved, since the file will contain 145 BPM.
        app.state.session.set_tempo(original_tempo);
        tx.send(Ok((revision, test_saved(128)))).unwrap();
        app.project_save_tick();
        assert_eq!(app.project_save_status, ProjectSaveStatus::Outdated);
        assert_eq!(app.state.session.saved.1, 145.0);
        assert!(app.unsaved(), "the old baseline is no longer on disk");

        app.state.session.set_tempo(145.0);
        assert!(!app.unsaved(), "returning to the written revision is clean");
    }

    #[test]
    fn successful_save_preserves_plugin_edits_made_during_the_write() {
        let mut app = App::new(None);
        app.state.session.mark_plugin_edited();
        let (tx, _) = pending_save(&mut app);
        let revision = app.project_save_revision;
        app.state.session.mark_plugin_edited();
        tx.send(Ok((revision, test_saved(128)))).unwrap();
        app.project_save_tick();
        assert_eq!(app.project_save_status, ProjectSaveStatus::Outdated);
        assert!(app.state.session.plugin_edited);
        assert!(app.unsaved());
    }

    #[test]
    fn repeated_plugin_edits_invalidate_the_save_baseline() {
        let mut app = App::new(None);
        app.state.session.mark_plugin_edited();
        let baseline = app.project_save_baseline();
        app.state.session.mark_plugin_edited();
        assert!(!app.matches_project_save(&baseline));
    }

    #[test]
    fn a_save_that_finishes_after_project_switch_does_not_change_the_new_project() {
        let mut app = App::new(None);
        let (tx, cancel) = pending_save(&mut app);
        let revision = app.project_save_revision;
        app.forget_project_ui();
        assert!(cancel.load(Ordering::Acquire));
        let new_path = std::env::temp_dir().join("haze-new-project.hz");
        app.state.session.path = Some(new_path.clone());
        tx.send(Ok((revision, test_saved(128)))).unwrap();
        app.project_save_tick();
        assert_eq!(app.state.session.path.as_ref(), Some(&new_path));
        assert_eq!(app.project_save_status, ProjectSaveStatus::Idle);
        assert!(app.project_save.is_none());
    }
}

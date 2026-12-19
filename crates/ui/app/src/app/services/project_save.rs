use crate::app::*;

impl App {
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
        let Some(path) = self.state.session.path.clone().filter(|p| !crate::project_files::is_flp(p)) else {
            return self.save_dialog(next);
        };
        self.save_to(path);
        if let Some(n) = next {
            if self.project_save.is_some() {
                self.project_save_next = Some(n);
            } else {
                self.go_on_if_saved(n);
            }
        }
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
        let dlg = FileDlg::new(Mode::Save, "Save project as", "project", crate::dialog::Then::SaveProject(next))
            .filter("Haze project", &[EXT])
            .start(path.as_deref().and_then(|p| p.parent()))
            .name(&name);
        self.file_dialog(dlg);
    }

    pub(in crate::app) fn go_on_if_saved(&mut self, n: crate::dialog::Next) {
        if self.unsaved() { self.held_back(n) } else { self.go_on(n) }
    }

    /// Saves the project to `target`; a file over the Project data size warning is said (`App::size_notice`).
    pub fn save_to(&mut self, target: PathBuf) {
        #[cfg(test)]
        if let Some(bytes) = self.write_project(target.clone(), &mut |_| {}) {
            self.size_notice(bytes);
            return;
        }
        #[cfg(not(test))]
        self.start_project_save(target);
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
            ProjectSaveStatus::Compressing => "Compressing chunks",
            ProjectSaveStatus::Writing => "Writing file",
            ProjectSaveStatus::Verifying => "Verifying integrity",
            ProjectSaveStatus::Completed => "Saving completed",
            ProjectSaveStatus::Failed => "Saving failed",
        };
        Some((self.project_save_status, text.to_string()))
    }

    /// The save toast is painted after the views. Keep its pixels in every partial repaint while it is visible.
    /// Without this, a playlist or meter damage region can reuse stale toast pixels from another region.
    pub(in crate::app) fn project_save_damage(&self) -> Option<Rect> {
        self.project_save_indicator().map(|_| {
            let (w, h) = self.state.screen;
            Rect::new((w - 300.0_f32).max(0.0), (h - 48.0_f32).max(0.0), 300.0_f32.min(w), 48.0_f32.min(h))
        })
    }

    pub(in crate::app) fn start_project_save(&mut self, target: PathBuf) {
        self.observe_project_save_revision();
        if self.project_save.is_some() {
            let revision = self.project_save_revision.saturating_add(1);
            self.project_save_pending = Some((target, revision));
            self.project_save_revision = revision;
            self.project_save_status = ProjectSaveStatus::Preparing;
            self.invalidate();
            return;
        }

        let source_flp =
            self.state.session.path.as_deref().filter(|path| crate::project_files::is_flp(path)).map(Path::to_path_buf);
        let target = std::path::absolute(&target).unwrap_or(target);
        hazelog::info!("Project Save starting target={}", target.display());
        if self.state.session.path.as_deref() == Some(target.as_path()) && !target.is_file() {
            self.project_save_status = ProjectSaveStatus::Failed;
            self.state.message =
                Some(format!("Project file is missing: {}. Use Save As to locate a new file.", target.display()));
            self.invalidate();
            self.save_dialog(None);
            return;
        }

        crate::project_io::store_samplers(&mut self.state.session);
        let s = &mut self.state;
        crate::playlist::store_view(s);
        let extra = crate::lemon_state_ui::events(s, &s.session.plugins);
        let work = crate::project_info_ui::saved_work_time(s);
        let folder = crate::data_folder_ui::saved_folder(s);
        let mut stamp = |p: &mut model::Project| {
            p.work_time = Some(work);
            if let (Some(dir), Some(df)) = (&folder, p.data_folder.as_mut()) {
                df.folder = dir.clone();
            }
        };
        let revision = self.project_save_revision.saturating_add(1);
        self.project_save_revision = revision;
        let snapshot = match crate::project_io::prepare_save_snapshot(
            &mut self.state.session,
            &target,
            revision,
            extra,
            &mut stamp,
        ) {
            Ok(snapshot) => snapshot,
            Err(error) => {
                self.project_save_status = ProjectSaveStatus::Failed;
                self.state.message = Some(format!("Save failed: {error}"));
                self.invalidate();
                return;
            }
        };

        let (tx, rx) = std::sync::mpsc::channel();
        let progress = std::sync::Arc::new(std::sync::Mutex::new(("Preparing snapshot".to_string(), 0.0)));
        let worker_progress = progress.clone();
        let worker_target = target.clone();
        let worker = std::thread::Builder::new().name("haze-project-save".into()).spawn(move || {
            let _wake_ui = WakeUiWhenSaveWorkerExits;
            if let Ok(mut current) = worker_progress.lock() {
                *current = ("Serializing changes".to_string(), 0.0);
            }
            let result = crate::project_io::execute_save_snapshot(snapshot);
            if let Ok(mut current) = worker_progress.lock() {
                *current = (
                    if result.is_ok() { "Verifying integrity".to_string() } else { "Save failed".to_string() },
                    if result.is_ok() { 1.0 } else { 0.0 },
                );
            }
            let _ = tx.send(result.map(|size| (revision, size)));
        });
        if worker.is_err() {
            self.project_save_status = ProjectSaveStatus::Failed;
            self.state.message = Some("Save failed: could not start the background writer".into());
            self.invalidate();
            return;
        }
        self.project_save_status = ProjectSaveStatus::Preparing;
        self.state.message = Some("Saving project...".into());
        self.project_save = Some(ProjectSave { target: worker_target, source_flp, result: rx, progress });
        self.invalidate();
    }

    pub(in crate::app) fn project_save_tick(&mut self) {
        if self.project_save_status_until.is_some_and(|until| std::time::Instant::now() >= until) {
            self.project_save_status_until = None;
            self.project_save_status = ProjectSaveStatus::Idle;
            self.invalidate();
        }
        let Some(save) = self.project_save.as_ref() else { return };
        match save.result.try_recv() {
            Ok(Ok((revision, bytes))) => {
                let target = std::path::absolute(&save.target).unwrap_or_else(|_| save.target.clone());
                let source_flp = save.source_flp.clone();
                hazelog::info!(
                    "Project Save worker succeeded target={} bytes={} revision={}",
                    target.display(),
                    bytes,
                    revision
                );
                self.project_save = None;
                let has_pending_save = self.project_save_pending.is_some();
                if !has_pending_save {
                    crate::templates::remember(&target);
                    crate::recent::add(&target);
                    if let Some(source_flp) = source_flp.as_deref().filter(|_| crate::project_files::is_hz(&target)) {
                        crate::recent::associate_flp_hz(source_flp, &target);
                    }
                    self.state.session.path = Some(target.clone());
                }
                if revision == self.project_save_revision {
                    self.mark_saved();
                    self.size_notice(bytes);
                    self.project_save_status = ProjectSaveStatus::Completed;
                    self.project_save_status_until =
                        Some(std::time::Instant::now() + std::time::Duration::from_secs(3));
                    self.state.message = Some(format!("Saved {}", target.display()));
                } else {
                    self.project_save_status = ProjectSaveStatus::Preparing;
                }
                if let Some((pending, pending_revision)) = self.project_save_pending.take() {
                    self.project_save_revision = pending_revision;
                    self.start_project_save(pending);
                } else if let Some(next) = self.project_save_next.take() {
                    self.go_on_if_saved(next);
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
                if let Ok(progress) = save.progress.lock() {
                    if progress.0.contains("Serializing") {
                        self.project_save_status = ProjectSaveStatus::Serializing;
                    } else if progress.0.contains("Verifying") {
                        self.project_save_status = ProjectSaveStatus::Verifying;
                    }
                }
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.project_save = None;
                self.project_save_pending = None;
                self.project_save_status = ProjectSaveStatus::Failed;
                self.state.message = Some("Save failed: the background writer stopped unexpectedly".into());
                if let Some(next) = self.project_save_next.take() {
                    self.held_back(next);
                }
                self.invalidate();
            }
        }
    }

    pub(in crate::app) fn observe_project_save_revision(&mut self) -> bool {
        let project_edited = self.state.session.dirty || self.state.session.project.written_at().is_some();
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
    ) -> Option<u64> {
        let (result, message) = self.write_with(&target, edit, false);
        self.state.message = Some(message);
        if result.is_ok() {
            crate::templates::remember(&target);
            crate::recent::add(&target);
            self.mark_saved();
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
    ) -> (Result<u64, String>, String) {
        let kept = copy.then(|| crate::project_io::Kept::of(&self.state.session));
        // A file saved over is kept as an "overwritten on" backup (spec: ui/settings-choices.md "Backup files").
        crate::backup::keep_overwritten(target, crate::data_folder::backup_folder(&self.state.session, Some(target)));
        crate::project_io::store_samplers(&mut self.state.session);
        // What the save writes into the project from the interface (below) reaches playback like any edit: the engine
        // holds the project as it is.
        let before = self.state.session.project.clone();
        let s = &mut self.state;
        // The playlist's track height, zoom and scroll (event 242, spec: flp/events/playlist.md).
        crate::playlist::store_view(s);
        // Haze's own state goes into `LMex` (a .lemon target only, `lemon_or_flp`); the time spent on the
        // project and its data folder go into the copy written.
        let extra = crate::lemon_state_ui::events(s, &s.session.plugins);
        let work = crate::project_info_ui::saved_work_time(s);
        let folder = crate::data_folder_ui::saved_folder(s);
        let mut stamp = |p: &mut model::Project| {
            p.work_time = Some(work);
            if let (Some(dir), Some(df)) = (&folder, p.data_folder.as_mut()) {
                df.folder = dir.clone();
            }
            edit(p);
        };
        let out = crate::project_io::write_in(&mut s.session, target, before, extra, &mut stamp);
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
        let (result, message) = self.write_with(&target, edit, true);
        Some(result.map(|_| ()).map_err(|_| message.trim_start_matches("Save failed: ").to_string()))
    }

    /// The project as it is now counts as saved (opened, saved, new).
    pub fn mark_saved(&mut self) {
        // New things get their ids before the copy, so ids alone are no unsaved change.
        crate::control::settle_in(&mut self.state.session);
        self.state.session.saved = (
            self.state.session.project.clone(),
            self.state.tempo(),
            crate::lemon_state_ui::saved_form(&self.state, &self.state.session.plugins),
        );
        self.state.session.plugin_edited = false;
    }

    /// Whether the project changed since it was last opened, saved or created, a hosted plugin's settings included.
    pub fn unsaved(&self) -> bool {
        !same_as_saved(&self.state.session.saved.0, &self.state.session.project)
            || self.state.session.saved.1 != self.state.tempo()
            || self.state.session.saved.2 != crate::lemon_state_ui::saved_form(&self.state, &self.state.session.plugins)
            || self.state.session.plugin_edited
    }

    /// FILE > Save new version (Ctrl+N): saves next to the project as "name_2.hz", "name_3.hz", ... (the first
    /// free number; an FLP's versions too), which becomes the project's file. A project without a file asks for a name.
    pub(in crate::app) fn save_new_version(&mut self) {
        let Some(path) = self.state.session.path.clone() else { return self.save(true) };
        let stem = path.file_stem().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let (base, n) = match stem.rsplit_once('_') {
            Some((b, d)) if !b.is_empty() && !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()) => {
                (b.to_string(), d.parse::<u32>().unwrap_or(1))
            }
            _ => (stem.clone(), 1),
        };
        let dir = path.parent().map(PathBuf::from).unwrap_or_default();
        let ext = crate::project_files::EXT;
        let target =
            (n + 1..).map(|k| dir.join(format!("{base}_{k}.{ext}"))).find(|p| !p.exists()).expect("a free name");
        self.save_to(target);
    }
}

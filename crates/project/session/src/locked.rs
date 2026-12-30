// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The open project and the location of its first write since `take_written`.
//! Control and edit operations require their respective private permits. Specific project metadata operations
//! preserve the same write tracking.

use model::Project;
use std::sync::atomic::{AtomicU64, Ordering};

/// A process-wide sequence distinguishes a newly opened project from the previous one as well as edits.
static NEXT_REVISION: AtomicU64 = AtomicU64::new(1);

fn next_revision() -> u64 {
    NEXT_REVISION.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone, Copy)]
pub(crate) struct WriteMark {
    location: Option<&'static std::panic::Location<'static>>,
    revision: u64,
}

pub struct Locked(Project, WriteMark);

impl Default for Locked {
    fn default() -> Self {
        Self::new(Project::default())
    }
}

impl Locked {
    pub fn new(project: Project) -> Self {
        Locked(
            project,
            WriteMark {
                location: None,
                revision: next_revision(),
            },
        )
    }

    #[track_caller]
    fn mark_written(&mut self) {
        self.1
            .location
            .get_or_insert(std::panic::Location::caller());
        self.1.revision = next_revision();
    }

    /// Change the transport mode without creating an undo step.
    #[track_caller]
    pub fn set_song_mode(&mut self, on: bool) {
        self.write_if_internal(|p| p.song_mode.replace(on) != Some(on));
    }

    /// Change the pattern shown in the project.
    #[track_caller]
    pub fn set_current_pattern(&mut self, n: u16) {
        self.write_if_internal(|p| p.current_pattern.replace(n) != Some(n));
    }

    /// Set the stored tempo. The command layer owns the undo step.
    #[track_caller]
    pub fn set_tempo(&mut self, bpm: f64) {
        self.write_if_internal(|p| p.tempo.replace(bpm) != Some(bpm));
    }

    /// Set whether project information is shown on opening.
    #[track_caller]
    pub fn set_show_info(&mut self, on: bool) {
        self.write_if_internal(|p| p.show_info.replace(on) != Some(on));
    }

    /// Set the start and elapsed working time of the project.
    #[track_caller]
    pub fn set_work_time(&mut self, time: model::WorkTime) {
        self.mark_written();
        self.0.work_time = Some(time);
    }

    /// Clear elapsed working time, retaining the original start when available.
    #[track_caller]
    pub fn reset_work_time(&mut self, now: impl FnOnce() -> model::WorkTime) {
        self.mark_written();
        self.0.work_time.get_or_insert_with(now).spent = 0.0;
    }

    #[track_caller]
    fn write_if_internal(&mut self, f: impl FnOnce(&mut Project) -> bool) -> bool {
        let changed = f(&mut self.0);
        if changed {
            self.mark_written();
        }
        changed
    }

    /// Access for the control plane's command implementation. The permit can only be constructed there.
    #[track_caller]
    pub(crate) fn for_command(
        &mut self,
        _: &crate::control::command::CommandWrite,
    ) -> &mut Project {
        self.mark_written();
        &mut self.0
    }

    /// Runs a control-plane write, marking the project only when the operation changed it.
    #[track_caller]
    pub(crate) fn write_for_command(
        &mut self,
        _: &crate::control::command::CommandWrite,
        f: impl FnOnce(&mut Project) -> bool,
    ) -> bool {
        self.write_if_internal(f)
    }

    /// Access for the edit module's low-level operations, which own their own domain invariants.
    #[track_caller]
    pub(crate) fn for_edit(&mut self, _: &crate::edit::EditWrite) -> &mut Project {
        self.mark_written();
        &mut self.0
    }

    /// Runs a low-level edit and marks the project only when it changes.
    #[track_caller]
    pub(crate) fn write_for_edit(
        &mut self,
        _: &crate::edit::EditWrite,
        f: impl FnOnce(&mut Project) -> bool,
    ) -> bool {
        self.write_if_internal(f)
    }

    /// Access while restoring Haze's saved project data.
    #[track_caller]
    pub(crate) fn for_haze_load(&mut self, _: &crate::haze_state::HazeLoad) -> &mut Project {
        self.mark_written();
        &mut self.0
    }

    /// Restore optional Haze data, marking the project only when it changed.
    #[track_caller]
    pub(crate) fn write_for_haze_load(
        &mut self,
        _: &crate::haze_state::HazeLoad,
        f: impl FnOnce(&mut Project) -> bool,
    ) -> bool {
        self.write_if_internal(f)
    }

    /// Access while loading or saving project files.
    #[track_caller]
    pub(crate) fn for_project_io(&mut self, _: &crate::project_io::ProjectIoWrite) -> &mut Project {
        self.mark_written();
        &mut self.0
    }

    /// Mark a project file operation only if it changed the project.
    #[track_caller]
    pub(crate) fn write_for_project_io(
        &mut self,
        _: &crate::project_io::ProjectIoWrite,
        f: impl FnOnce(&mut Project) -> bool,
    ) -> bool {
        self.write_if_internal(f)
    }

    /// Access while restoring initialized controls.
    #[track_caller]
    pub(crate) fn for_init(&mut self, _: &crate::init::InitWrite) -> &mut Project {
        self.mark_written();
        &mut self.0
    }

    /// Mark an initialized-control operation only if it changed the project.
    #[track_caller]
    pub(crate) fn write_for_init(
        &mut self,
        _: &crate::init::InitWrite,
        f: impl FnOnce(&mut Project) -> bool,
    ) -> bool {
        self.write_if_internal(f)
    }

    /// Access while changing project-wide settings.
    #[track_caller]
    pub(crate) fn for_projects(&mut self, _: &crate::projects::ProjectsWrite) -> &mut Project {
        self.mark_written();
        &mut self.0
    }

    /// Direct project access for tests that construct or inspect a specific project state.
    #[cfg(any(test, feature = "test-util"))]
    #[track_caller]
    pub fn project_mut_for_test(&mut self) -> &mut Project {
        self.mark_written();
        &mut self.0
    }

    /// Where the project was first written since the last `take_written`, if it was (left as it is).
    pub fn written_at(&self) -> Option<&'static std::panic::Location<'static>> {
        self.1.location
    }

    /// The revision is cheap to compare even when the project contains millions of notes.
    pub fn revision(&self) -> u64 {
        self.1.revision
    }

    pub(crate) fn write_mark(&self) -> WriteMark {
        self.1
    }

    /// Restore the tracking state after a transaction has been taken back.
    pub(crate) fn rewind_written(&mut self, mark: WriteMark) {
        self.1 = mark;
    }

    /// Restore a project and its tracking state after writing a copy.
    pub(crate) fn restored(project: Project, mark: WriteMark) -> Self {
        Locked(project, mark)
    }

    /// Where the project was first written since the last call, if it was.
    pub fn take_written(&mut self) -> Option<&'static std::panic::Location<'static>> {
        self.1.location.take()
    }
}

impl std::ops::Deref for Locked {
    type Target = Project;
    fn deref(&self) -> &Project {
        &self.0
    }
}

/// Shown as the project itself: the lock is not part of what the project is.
impl std::fmt::Debug for Locked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl PartialEq<Project> for Locked {
    fn eq(&self, other: &Project) -> bool {
        self.0 == *other
    }
}

impl PartialEq<Locked> for Project {
    fn eq(&self, other: &Locked) -> bool {
        *self == other.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revisions_track_changes_and_survive_taking_the_write_location() {
        let mut project = Locked::default();
        let initial = project.revision();
        project.set_tempo(140.0);
        let edited = project.revision();
        assert_ne!(initial, edited);
        project.take_written();
        assert_eq!(project.revision(), edited);
        project.set_tempo(140.0);
        assert_eq!(
            project.revision(),
            edited,
            "unchanged values do not create revisions"
        );
        assert_ne!(
            Locked::default().revision(),
            initial,
            "opening a project gets a fresh revision"
        );
    }

    #[test]
    fn reverted_transactions_restore_the_original_tracking_state() {
        let mut project = Locked::default();
        let mark = project.write_mark();
        let revision = project.revision();
        project.set_tempo(150.0);
        project.set_tempo(130.0);
        project.rewind_written(mark);
        assert_eq!(project.revision(), revision);
        assert!(project.written_at().is_none());
    }
}

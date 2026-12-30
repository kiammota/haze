// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Application state, actions and the per-frame paint/hit-test pass.
//!
//! Painting is immediate: every frame repaints from `State` and records hit regions. Hover uses
//! the topmost hit from the previous frame, so occluded controls never highlight.

mod actions;
mod core;
mod frame;
mod input;
mod services;
mod windows;

pub use windows::geometry::*;
pub use windows::internal::{decoration::*, hit_test::*};
pub(crate) use windows::internal::hosted::InlineEditor;
pub(crate) use windows::internal::generic::factory as generic_editor;
pub(crate) use windows::internal::plugin::Input as InlineInput;
pub use windows::policy::WindowManagement;
#[cfg(test)]
pub(crate) use windows::policy::NativeAllowedOverride;
pub use input::drag::*;
pub use actions::types::*;
pub use frame::hit_test::*;
pub use frame::damage::*;
pub use frame::paint::*;
use core::context::*;
pub use services::plugins::*;
pub use core::state::*;
pub use services::project_io::*;
pub use core::application::*;

pub use services::audio::*;
use input::keyboard::*;
pub use core::theme::*;

use crate::knobs::KnobUi;
use crate::history::ChannelControl;
use std::borrow::Cow;
use std::path::{Path, PathBuf};

use engine::PlayMode;
use model::{ChannelKind, Note, Project};
#[cfg(test)]
use model::Pattern;
use theme::{Palette, Theme};
use ui::{Canvas, Font, Rect};
use crate::keys::KeyCode;

use crate::piano::{self, Geom, Overlay, PianoState, Tool};
use crate::transport::{State as TransportState, Transport};
use crate::views;

pub use crate::projects::*;
pub use crate::project_plugins::{plugin_paste_in, remap_rows_in, sync_effects};
pub use crate::user_dir::theme_dir;
#[cfg(test)]
pub use crate::user_dir::THEME_DIR;

#[cfg(test)]
mod tests;

// Tests that replace the process-wide simulated output take turns.
#[cfg(test)]
static SIM_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
impl App {
    /// Exercise the background save and wait for its result before inspecting the file.
    pub(crate) fn save_to_for_test(&mut self, target: PathBuf) {
        crate::control::host::host_commands(&mut self.state.session);
        let mode = if self.state.session.path.as_ref() == Some(&target) {
            crate::project_io::SaveMode::Save
        } else {
            crate::project_io::SaveMode::SaveAs
        };
        self.start_project_save(target.clone(), mode);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while self.project_save.is_some() && std::time::Instant::now() < deadline {
            self.project_save_tick();
            if self.project_save.is_some() {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        assert!(
            self.project_save.is_none(),
            "saving {} timed out",
            target.display()
        );
        assert_eq!(
            self.project_save_status,
            ProjectSaveStatus::Completed,
            "saving {}: {:?}",
            target.display(),
            self.state.message
        );
    }
}

#[cfg(test)]
pub(crate) fn read_saved_project_for_test(path: &Path) -> model::Project {
    let bytes = if crate::project_files::is_hz(path) {
        hz::read_project(path).unwrap()
    } else {
        std::fs::read(path).unwrap()
    };
    flp::project::load(&flp::FlpFile::parse(&bytes).unwrap()).unwrap()
}

/// Options Ã¢â€“Â¸ Detached (Haze's design, spec: ui/mixer.md Ã‚Â§6.2, ui/channel-rack.md Ã‚Â§17): the window bookkeeping,
/// the menu entries, the paints and the input routed by surface. The native windows themselves are the shell's
/// (`detached_win`).
#[cfg(test)]
mod detach_tests;

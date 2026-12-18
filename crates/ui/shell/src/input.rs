// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Cursor and input operations with explicit platform fallbacks.

use winit::dpi::PhysicalPosition;
use winit::error::ExternalError;
use winit::window::{CursorGrabMode, Window};

pub fn set_cursor_grab(window: &Window, mode: CursorGrabMode) -> Result<(), ExternalError> {
    window.set_cursor_grab(mode)
}

pub fn set_cursor_position(window: &Window, position: PhysicalPosition<f64>) -> Result<(), ExternalError> {
    window.set_cursor_position(position)
}

pub fn set_cursor_visible(window: &Window, visible: bool) {
    window.set_cursor_visible(visible);
}

pub fn global_cursor_position(window: &Window) -> Option<(i32, i32)> {
    crate::platform::global_cursor_position(window)
}

/// Whether the pointer crossed the platform's drag threshold.
pub fn past_drag_distance(from: (i32, i32), to: (i32, i32)) -> bool {
    crate::platform::past_drag_distance(from, to)
}

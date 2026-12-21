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

/// Whether `window`'s backend supports programmatic cursor repositioning (Windows, macOS, X11, or Hyprland).
pub fn can_reposition_cursor(window: &Window) -> bool {
    if crate::display::PlatformCapabilities::for_window(window).cursor_reposition {
        return true;
    }
    #[cfg(target_os = "linux")]
    if crate::platform::backend(window) == crate::display::Backend::Wayland {
        return std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some_and(|s| !s.is_empty());
    }
    false
}

/// Repositions the cursor within `window` to `position` (physical window coordinates), or moves by `delta`
/// (physical pixels) on compositors such as Hyprland where global pointer warping uses relative compositor offsets.
/// Returns `true` if the OS/compositor cursor was moved.
pub fn reposition_cursor(window: &Window, position: PhysicalPosition<f64>, delta: (f64, f64)) -> bool {
    if crate::display::PlatformCapabilities::for_window(window).cursor_reposition {
        return window.set_cursor_position(position).is_ok();
    }
    #[cfg(target_os = "linux")]
    if crate::platform::backend(window) == crate::display::Backend::Wayland {
        let scale = window.scale_factor().max(1e-6);
        if crate::platform::linux::hyprland_move_cursor_by(delta.0 / scale, delta.1 / scale) {
            return true;
        }
        return window.set_cursor_position(position).is_ok();
    }
    let _ = delta;
    false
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

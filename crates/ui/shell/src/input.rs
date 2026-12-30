// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Cursor and input operations with explicit platform fallbacks.

use winit::dpi::PhysicalPosition;
use winit::error::ExternalError;
use winit::window::{CursorGrabMode, Window};

pub fn set_cursor_grab(window: &Window, mode: CursorGrabMode) -> Result<(), ExternalError> {
    window.set_cursor_grab(mode)
}

pub fn set_cursor_position(
    window: &Window,
    position: PhysicalPosition<f64>,
) -> Result<(), ExternalError> {
    window.set_cursor_position(position)
}

/// Prepares per-window native cursor repositioning (e.g. binding `wl_pointer` and `wp_pointer_warp_v1` on Wayland
/// before pointer enter events arrive).
pub fn prepare_cursor_reposition(window: &Window) {
    #[cfg(target_os = "linux")]
    if crate::platform::backend(window) == crate::display::Backend::Wayland {
        crate::platform::linux::prepare_cursor_reposition(window);
    }
    #[cfg(not(target_os = "linux"))]
    let _ = window;
}

/// Whether `window`'s backend supports programmatic cursor repositioning (Windows, macOS, X11, or Wayland with
/// `wp_pointer_warp_v1` / Hyprland).
pub fn can_reposition_cursor(window: &Window) -> bool {
    let supported = crate::display::PlatformCapabilities::for_window(window).cursor_reposition;
    #[cfg(target_os = "linux")]
    let supported =
        supported || crate::platform::backend(window) == crate::display::Backend::Wayland;
    supported
}

/// Repositions the cursor within `window` to `position` (physical window coordinates), or moves by `delta`
/// (physical pixels) on compositors without `wp_pointer_warp_v1` where global pointer warping uses relative offsets.
/// Returns `true` if the OS/compositor cursor was moved.
pub fn reposition_cursor(
    window: &Window,
    position: PhysicalPosition<f64>,
    delta: (f64, f64),
) -> bool {
    if crate::display::PlatformCapabilities::for_window(window).cursor_reposition {
        return window.set_cursor_position(position).is_ok();
    }
    #[cfg(target_os = "linux")]
    if crate::platform::backend(window) == crate::display::Backend::Wayland {
        let scale = window.scale_factor().max(1e-6);
        if crate::platform::linux::wayland_warp_pointer(
            window,
            position.x / scale,
            position.y / scale,
        ) {
            return true;
        }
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

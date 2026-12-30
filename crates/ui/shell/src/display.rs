// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Display backend, monitor, DPI, and coordinate queries.

use winit::{event_loop::ActiveEventLoop, window::Window};

pub type ScreenPoint = (i32, i32);
pub type ScreenRect = (i32, i32, i32, i32);
pub type ScreenState = (ScreenPoint, ScreenRect);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Windows,
    MacOS,
    X11,
    Wayland,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlatformCapabilities {
    pub backend: Backend,
    pub global_window_position: bool,
    pub global_cursor_position: bool,
    pub cursor_reposition: bool,
    pub cursor_capture: bool,
    pub plugin_embedding: bool,
    pub native_decorations: bool,
    pub fractional_scaling: bool,
    pub multiple_monitors: bool,
}

impl PlatformCapabilities {
    /// Capabilities of the backend and monitors associated with this live window.
    pub fn for_window(window: &Window) -> Self {
        let backend = crate::platform::backend(window);
        let scale = window.scale_factor();
        let multiple_monitors = window.available_monitors().take(2).count() > 1;
        let wayland = backend == Backend::Wayland;
        let known_backend = backend != Backend::Unknown;
        Self {
            backend,
            global_window_position: known_backend && !wayland,
            global_cursor_position: crate::platform::has_global_cursor(backend),
            cursor_reposition: crate::platform::has_cursor_reposition(backend),
            cursor_capture: crate::platform::has_cursor_capture(backend),
            plugin_embedding: crate::platform::has_plugin_embedding(backend),
            native_decorations: known_backend,
            fractional_scaling: scale.fract().abs() > f64::EPSILON
                || crate::platform::fractional_scaling(backend),
            multiple_monitors,
        }
    }

    /// Capabilities determined by a backend alone, for policy and contract tests.
    pub const fn for_backend(
        backend: Backend,
        multiple_monitors: bool,
        fractional_scaling: bool,
    ) -> Self {
        let wayland = matches!(backend, Backend::Wayland);
        let known = !matches!(backend, Backend::Unknown);
        Self {
            backend,
            global_window_position: known && !wayland,
            global_cursor_position: matches!(
                backend,
                Backend::Windows | Backend::MacOS | Backend::X11
            ),
            cursor_reposition: matches!(backend, Backend::Windows | Backend::MacOS | Backend::X11),
            cursor_capture: matches!(backend, Backend::Windows | Backend::MacOS | Backend::X11),
            plugin_embedding: matches!(backend, Backend::Windows | Backend::MacOS | Backend::X11),
            native_decorations: known,
            fractional_scaling,
            multiple_monitors,
        }
    }
}

/// Window backend reported by winit's live native handle, not inferred from the build target.
pub fn backend(window: &Window) -> Backend {
    crate::platform::backend(window)
}

/// The current outer window origin and client size in the platform's placement units.
pub fn frame(window: &Window, point_scale: f64) -> Option<((i32, i32), (u32, u32))> {
    let position = window.outer_position().ok()?;
    let size = window.inner_size();
    let scale = if point_scale > 0.0 { point_scale } else { 1.0 };
    let at = |v: i32| (f64::from(v) / scale).round() as i32;
    let len = |v: u32| (f64::from(v) / scale).round() as u32;
    Some((
        (at(position.x), at(position.y)),
        (len(size.width), len(size.height)),
    ))
}

pub fn placement_scale(scale: f64) -> f64 {
    if cfg!(target_os = "macos") {
        scale
    } else {
        1.0
    }
}

/// Screen rectangles in platform placement units.
pub fn screens(event_loop: &ActiveEventLoop, point_scale: impl Fn(f64) -> f64) -> Vec<[i32; 4]> {
    event_loop
        .available_monitors()
        .map(|monitor| {
            let (position, size, scale) = (
                monitor.position(),
                monitor.size(),
                point_scale(monitor.scale_factor()).max(0.01),
            );
            let at = |v: f64| (v / scale).round() as i32;
            let (x, y) = (at(f64::from(position.x)), at(f64::from(position.y)));
            [
                x,
                y,
                x + at(f64::from(size.width)),
                y + at(f64::from(size.height)),
            ]
        })
        .collect()
}

/// Cursor location and window outer rectangle in desktop pixels, when the backend exposes both.
pub fn screen_state(window: &Window) -> Option<ScreenState> {
    crate::platform::screen_state(window)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wayland_does_not_claim_global_pointer_or_window_position() {
        let caps = PlatformCapabilities::for_backend(Backend::Wayland, false, false);
        assert!(!caps.global_window_position);
        assert!(!caps.global_cursor_position);
        assert!(!caps.cursor_reposition);
        assert!(!caps.cursor_capture);
        assert!(!caps.plugin_embedding);
        assert!(!crate::platform::has_plugin_embedding(Backend::Wayland));
        assert!(caps.native_decorations);
    }

    #[test]
    fn x11_embedding_and_global_coordinates_are_available() {
        let caps = PlatformCapabilities::for_backend(Backend::X11, true, true);
        assert!(caps.global_window_position);
        assert!(caps.global_cursor_position);
        assert!(caps.cursor_reposition);
        assert!(caps.cursor_capture);
        assert!(caps.plugin_embedding);
        assert!(caps.multiple_monitors);
        assert!(caps.fractional_scaling);
    }

    #[test]
    fn unknown_backend_claims_no_native_capabilities() {
        let caps = PlatformCapabilities::for_backend(Backend::Unknown, false, false);
        assert!(!caps.global_window_position);
        assert!(!caps.global_cursor_position);
        assert!(!caps.plugin_embedding);
        assert!(!caps.native_decorations);
    }
}

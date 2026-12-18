// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Copilot
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Native operations not provided by winit.

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(windows)]
pub mod windows;

use winit::event_loop::EventLoopBuilder;
use winit::window::Window;

use crate::display::Backend;

#[cfg(any(target_os = "linux", test))]
pub(crate) const fn should_use_x11(force_wayland: bool, display_available: bool, connection_available: bool) -> bool {
    !force_wayland && display_available && connection_available
}

pub fn backend(window: &Window) -> Backend {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    match window.window_handle().map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::Wayland(_)) => Backend::Wayland,
        Ok(RawWindowHandle::Xlib(_) | RawWindowHandle::Xcb(_)) => Backend::X11,
        Ok(RawWindowHandle::Win32(_)) => Backend::Windows,
        Ok(RawWindowHandle::AppKit(_)) => Backend::MacOS,
        _ => Backend::Unknown,
    }
}

pub fn configure_event_loop(builder: &mut EventLoopBuilder<()>) {
    #[cfg(target_os = "linux")]
    linux::configure_event_loop(builder);
    #[cfg(not(target_os = "linux"))]
    let _ = builder;
}

pub fn is_maximized(window: &Window) -> bool {
    #[cfg(windows)]
    {
        windows::is_maximized(window)
    }
    #[cfg(target_os = "macos")]
    {
        macos::is_maximized(window)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        window.is_maximized()
    }
}

pub fn set_maximized(window: &Window, maximized: bool) {
    #[cfg(windows)]
    {
        window.set_maximized(maximized)
    }
    #[cfg(target_os = "macos")]
    {
        macos::set_maximized(window, maximized)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        window.set_maximized(maximized);
    }
}

pub fn set_outer_rect(window: &Window, rect: (i32, i32, i32, i32)) -> bool {
    #[cfg(windows)]
    {
        windows::set_outer_rect(window, rect)
    }
    #[cfg(target_os = "macos")]
    {
        macos::set_rect(window, rect);
        true
    }
    #[cfg(target_os = "linux")]
    {
        return linux::set_outer_rect(window, rect);
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        let _ = (window, rect);
        false
    }
}

pub fn screen_state(window: &Window) -> Option<crate::display::ScreenState> {
    #[cfg(windows)]
    {
        windows::screen_state(window)
    }
    #[cfg(target_os = "macos")]
    {
        macos::screen_state(window)
    }
    #[cfg(target_os = "linux")]
    {
        return linux::screen_state(window);
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        let _ = window;
        None
    }
}

pub fn global_cursor_position(window: &Window) -> Option<(i32, i32)> {
    #[cfg(windows)]
    {
        windows::screen_state(window).map(|state| state.0)
    }
    #[cfg(target_os = "macos")]
    {
        macos::screen_state(window).map(|state| state.0)
    }
    #[cfg(target_os = "linux")]
    {
        (backend(window) == Backend::X11).then(linux::global_pointer).flatten()
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        let _ = window;
        None
    }
}

pub fn past_drag_distance(from: (i32, i32), to: (i32, i32)) -> bool {
    #[cfg(windows)]
    {
        windows::past_drag_distance(from, to)
    }
    #[cfg(not(windows))]
    {
        (to.0 - from.0).abs() > 4 || (to.1 - from.1).abs() > 4
    }
}

pub fn has_global_cursor(backend: Backend) -> bool {
    match backend {
        Backend::Windows | Backend::MacOS => true,
        Backend::X11 => true,
        Backend::Wayland | Backend::Unknown => false,
    }
}

pub fn has_cursor_reposition(backend: Backend) -> bool {
    matches!(backend, Backend::Windows | Backend::MacOS | Backend::X11)
}

pub fn has_cursor_capture(backend: Backend) -> bool {
    matches!(backend, Backend::Windows | Backend::MacOS | Backend::X11)
}

pub fn has_plugin_embedding(backend: Backend) -> bool {
    match backend {
        Backend::Windows | Backend::MacOS | Backend::X11 => true,
        Backend::Wayland => false,
        Backend::Unknown => false,
    }
}

pub fn fractional_scaling(backend: Backend) -> bool {
    matches!(backend, Backend::Windows | Backend::X11)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn x11_selection_respects_runtime_backend_availability() {
        assert!(should_use_x11(false, true, true));
        assert!(!should_use_x11(true, true, true));
        assert!(!should_use_x11(false, false, false));
        assert!(!should_use_x11(false, true, false));
    }
}

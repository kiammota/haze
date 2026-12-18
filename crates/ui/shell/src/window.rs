// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Window creation and lifecycle helpers.

use winit::window::{Window, WindowAttributes};

/// Attributes shared by Haze's main window.
pub fn main_window_attributes(title: impl Into<String>, decorations: bool) -> WindowAttributes {
    Window::default_attributes().with_title(title).with_decorations(decorations)
}

/// Whether the window is currently maximized or fullscreen.
pub fn is_maximized(window: &Window) -> bool {
    crate::platform::is_maximized(window)
}

/// Maximizes or restores a window using the active platform's native behavior.
pub fn set_maximized(window: &Window, maximized: bool) {
    crate::platform::set_maximized(window, maximized);
}

/// Sets a window's outer rectangle in desktop pixels where the backend permits global positioning.
pub fn set_outer_rect(window: &Window, rect: (i32, i32, i32, i32)) -> bool {
    crate::platform::set_outer_rect(window, rect)
}

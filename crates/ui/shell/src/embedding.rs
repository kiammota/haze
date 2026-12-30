// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Native handles and capability checks used by plugin-window adapters.

use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeHandle {
    Win32(isize),
    AppKit(isize),
    X11(u64),
    Xcb(u32),
}

pub fn native_handle(window: &Window) -> Option<NativeHandle> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(NativeHandle::Win32(handle.hwnd.get())),
        RawWindowHandle::AppKit(handle) => {
            Some(NativeHandle::AppKit(handle.ns_view.as_ptr() as isize))
        }
        RawWindowHandle::Xlib(handle) => {
            #[cfg(any(windows, target_pointer_width = "32"))]
            let window = u64::from(handle.window);
            #[cfg(not(any(windows, target_pointer_width = "32")))]
            let window = handle.window;
            Some(NativeHandle::X11(window))
        }
        RawWindowHandle::Xcb(handle) => Some(NativeHandle::Xcb(handle.window.get())),
        _ => None,
    }
}

pub fn can_embed_plugins(window: &Window) -> bool {
    crate::display::PlatformCapabilities::for_window(window).plugin_embedding
        && native_handle(window).is_some()
}

pub fn clip_plugin_children(window: &Window) -> bool {
    #[cfg(windows)]
    {
        crate::platform::windows::clip_plugin_children(window)
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        false
    }
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Copilot
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Win32 operations that winit does not expose.

use windows_sys::Win32::Foundation::{POINT, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, IsZoomed, SetWindowLongPtrW,
    SetWindowPos, GWL_STYLE, SM_CXDRAG, SM_CYDRAG, SWP_NOACTIVATE, SWP_NOZORDER, WS_CLIPCHILDREN,
};
use winit::dpi::PhysicalSize;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Icon, Window, WindowAttributes};

pub fn screen_state(window: &Window) -> Option<crate::display::ScreenState> {
    let RawWindowHandle::Win32(handle) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    let (mut pointer, mut rect): (POINT, RECT) =
        unsafe { (std::mem::zeroed(), std::mem::zeroed()) };
    let cursor_ok = unsafe { GetCursorPos(&mut pointer) } != 0;
    let rect_ok = unsafe { GetWindowRect(handle.hwnd.get() as _, &mut rect) } != 0;
    if !cursor_ok || !rect_ok {
        return None;
    }
    Some((
        (pointer.x, pointer.y),
        (rect.left, rect.top, rect.right, rect.bottom),
    ))
}

pub fn is_maximized(window: &Window) -> bool {
    match window.window_handle().map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::Win32(handle)) => unsafe { IsZoomed(handle.hwnd.get() as _) != 0 },
        _ => window.is_maximized(),
    }
}

pub fn set_outer_rect(window: &Window, rect: (i32, i32, i32, i32)) -> bool {
    let Ok(handle) = window.window_handle() else {
        return false;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return false;
    };
    unsafe {
        SetWindowPos(
            handle.hwnd.get() as _,
            std::ptr::null_mut(),
            rect.0,
            rect.1,
            rect.2 - rect.0,
            rect.3 - rect.1,
            SWP_NOZORDER | SWP_NOACTIVATE,
        ) != 0
    }
}

pub fn past_drag_distance(from: (i32, i32), to: (i32, i32)) -> bool {
    let (dx, dy) = unsafe { (GetSystemMetrics(SM_CXDRAG), GetSystemMetrics(SM_CYDRAG)) };
    (to.0 - from.0).abs() > dx.max(1) || (to.1 - from.1).abs() > dy.max(1)
}

pub fn attach_console() {
    use windows_sys::Win32::System::Console::{
        AttachConsole, GetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
    };
    unsafe {
        if GetStdHandle(STD_OUTPUT_HANDLE).is_null() && GetStdHandle(STD_ERROR_HANDLE).is_null() {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

pub fn configure_main_window_attributes(attributes: WindowAttributes) -> WindowAttributes {
    use winit::platform::windows::{IconExtWindows, WindowAttributesExtWindows};
    let icon = |size| Icon::from_resource(1, Some(PhysicalSize::new(size, size))).ok();
    attributes
        .with_window_icon(icon(16))
        .with_taskbar_icon(icon(32))
}

pub fn clip_plugin_children(window: &Window) -> bool {
    let Ok(handle) = window.window_handle() else {
        return false;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return false;
    };
    let hwnd = handle.hwnd.get() as _;
    // SAFETY: the handle belongs to this live winit window.
    unsafe {
        SetWindowLongPtrW(
            hwnd,
            GWL_STYLE,
            GetWindowLongPtrW(hwnd, GWL_STYLE) | WS_CLIPCHILDREN as isize,
        );
    }
    true
}

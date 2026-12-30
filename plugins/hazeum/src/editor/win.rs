// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::path::PathBuf;
use std::os::windows::ffi::OsStringExt;

use plugkit::win as pw;
use ui::Canvas;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, ReleaseCapture, SetCapture, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::{SIZE, View, pixel_size};

// These shell functions are available on all supported Windows versions.
// Keep the bindings local so the editor does not require the full Shell API.
#[link(name = "shell32")]
unsafe extern "system" {
    #[link_name = "DragAcceptFiles"]
    fn drag_accept_files(hwnd: HWND, accept: i32);
    #[link_name = "DragQueryFileW"]
    fn drag_query_file(drop: *mut c_void, index: u32, path: *mut u16, size: u32) -> u32;
    #[link_name = "DragFinish"]
    fn drag_finish(drop: *mut c_void);
}

fn dropped_path(drop: *mut c_void) -> Option<PathBuf> {
    // WM_DROPFILES transfers ownership of the handle to this window.
    struct DropHandle(*mut c_void);
    impl Drop for DropHandle {
        fn drop(&mut self) {
            unsafe { drag_finish(self.0) };
        }
    }
    let _handle = DropHandle(drop);
    let length = unsafe { drag_query_file(drop, 0, null_mut(), 0) };
    // Windows file paths are limited to 32,767 UTF-16 code units.
    if length == 0 || length > 32_767 {
        return None;
    }
    let mut path = vec![0; length as usize + 1];
    let copied = unsafe { drag_query_file(drop, 0, path.as_mut_ptr(), path.len() as u32) } as usize;
    if copied == 0 || copied >= path.len() || path[..copied].contains(&0) {
        return None;
    }
    Some(std::ffi::OsString::from_wide(&path[..copied]).into())
}

pub struct Handle(isize);

impl Drop for Handle {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe { DestroyWindow(self.0 as HWND) };
        }
    }
}

struct Window {
    view: View,
    canvas: Canvas,
    pixels: Vec<u32>,
    scale: f32,
    size: (u32, u32),
    hosted: bool,
    high_surrogate: Option<u16>,
}

pub fn open(parent: HWND, scale: f32, view: View) -> Handle {
    let size = pixel_size(scale);
    let Ok(canvas) = Canvas::new(size.0, size.1, scale) else {
        return Handle(0);
    };
    // The child borrows this storage until DestroyWindow finishes.
    let mut window = Some(Box::new(Window {
        view,
        canvas,
        pixels: vec![0; (size.0 * size.1) as usize],
        scale,
        size,
        hosted: false,
        high_surrogate: None,
    }));
    let class = pw::register("HazeumView", Some(window_proc));
    let title = pw::wide("Hazeum");
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_CLIPSIBLINGS,
            0,
            0,
            size.0 as i32,
            size.1 as i32,
            parent,
            null_mut(),
            GetModuleHandleW(null()),
            (&mut window as *mut Option<Box<Window>>).cast::<c_void>(),
        )
    };
    if !hwnd.is_null() {
        unsafe {
            drag_accept_files(hwnd, 1);
            SetTimer(hwnd, 1, 30, None);
        }
    }
    Handle(hwnd as isize)
}

unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if message == WM_NCCREATE {
            let create = &*(l as *const CREATESTRUCTW);
            let window = &mut *create.lpCreateParams.cast::<Option<Box<Window>>>();
            let Some(window) = window.take() else {
                return 0;
            };
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(window) as isize);
            return DefWindowProcW(hwnd, message, w, l);
        }
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Window;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, message, w, l);
        }
        if message == WM_NCDESTROY {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            KillTimer(hwnd, 1);
            drop(Box::from_raw(ptr));
            return DefWindowProcW(hwnd, message, w, l);
        }
        let window = &mut *ptr;
        if message == hostlink::message() {
            return match hostlink::Cmd::from_usize(w) {
                Some(hostlink::Cmd::Hello) => {
                    window.hosted = true;
                    hostlink::VERSION as isize
                }
                Some(hostlink::Cmd::PageCount) => 1,
                Some(hostlink::Cmd::PageIcon) => hostlink::PageIcon::Plugin as isize,
                Some(hostlink::Cmd::Metrics) => hostlink::pack_size(SIZE.0, SIZE.1),
                _ => 0,
            };
        }
        let position = |l| {
            let (x, y) = pw::xy(l);
            (x as f32 / window.scale, y as f32 / window.scale)
        };
        match message {
            WM_ERASEBKGND => return 1,
            WM_DROPFILES => {
                if let Some(path) = dropped_path(w as *mut c_void) {
                    window.view.drop_file(path);
                }
            }
            WM_PAINT => {
                let (dc, paint) = pw::begin_paint(hwnd);
                window.view.paint(&mut window.canvas, &theme::current());
                if window.view.take_table_change() && window.hosted {
                    hostlink::to_host(hwnd as isize, hostlink::Cmd::Edited, 0);
                }
                let _ = window.view.take_events();
                window.canvas.copy_to_xrgb(&mut window.pixels);
                pw::blit(dc, &window.pixels, window.size.0, window.size.1);
                pw::end_paint(hwnd, &paint);
                return 0;
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN => {
                let (x, y) = position(l);
                let right = message == WM_RBUTTONDOWN;
                if !right || !window.hosted {
                    SetFocus(hwnd);
                }
                let (_, fine, _) = pw::mods();
                if right
                    && window.hosted
                    && let Some(index) = window.view.command(x, y)
                {
                    hostlink::to_host(hwnd as isize, hostlink::Cmd::Automate, index as isize);
                    return 0;
                }
                window
                    .view
                    .down(x, y, right, message == WM_LBUTTONDBLCLK, fine);
                if window.view.captured() {
                    SetCapture(hwnd);
                }
            }
            WM_MOUSEMOVE => {
                let (x, y) = position(l);
                if window.view.captured() {
                    window.view.move_to(x, y, pw::mods().1);
                }
            }
            WM_LBUTTONUP | WM_RBUTTONUP | WM_CAPTURECHANGED => {
                if message == WM_CAPTURECHANGED {
                    window.view.cancel_interaction();
                } else if message == WM_LBUTTONUP {
                    window.view.up();
                }
                if message != WM_CAPTURECHANGED {
                    ReleaseCapture();
                }
                if window.view.take_table_change() && window.hosted {
                    hostlink::to_host(hwnd as isize, hostlink::Cmd::Edited, 0);
                }
                InvalidateRect(hwnd, null(), 0);
                return 0;
            }
            WM_KEYDOWN if GetFocus() == hwnd => {
                let sym = match w as u32 {
                    0x08 => 0xff08,
                    0x09 => 0xff09,
                    0x0d => 0xff0d,
                    0x1b => 0xff1b,
                    0x24 => 0xff50,
                    0x23 => 0xff57,
                    0x25 => 0xff51,
                    0x26 => 0xff52,
                    0x27 => 0xff53,
                    0x28 => 0xff54,
                    0x2e => 0xffff,
                    _ => return DefWindowProcW(hwnd, message, w, l),
                };
                window.view.key(sym, None, pw::mods().0, pw::mods().1);
            }
            WM_CHAR if GetFocus() == hwnd => {
                let unit = w as u16;
                if unit == 1 {
                    window.view.key(0, Some('a'), true, pw::mods().1);
                } else if (0xd800..=0xdbff).contains(&unit) {
                    window.high_surrogate = Some(unit);
                    return 0;
                } else {
                    let ch = if (0xdc00..=0xdfff).contains(&unit) {
                        window
                            .high_surrogate
                            .take()
                            .and_then(|high| char::decode_utf16([high, unit]).next()?.ok())
                    } else {
                        window.high_surrogate = None;
                        char::from_u32(u32::from(unit))
                    };
                    if let Some(ch) = ch.filter(|c| !c.is_control()) {
                        window.view.key(0, Some(ch), pw::mods().0, pw::mods().1);
                    }
                }
            }
            WM_KILLFOCUS => {
                window.high_surrogate = None;
                window.view.cancel_interaction();
            }
            WM_MOUSEWHEEL => {
                let (x, y) = pw::xy(l);
                let (origin_x, origin_y) = pw::to_screen(hwnd, 0, 0);
                let delta = (w >> 16) as i16 as f32 / 120.0;
                window.view.wheel(
                    (x - origin_x) as f32 / window.scale,
                    (y - origin_y) as f32 / window.scale,
                    delta,
                    pw::mods().1,
                );
            }
            WM_TIMER => {
                window.view.poll_browser_search();
                // Stop repainting the static editor when the scope, parameters and palette are settled.
                let palette = theme::current();
                let stamp = window.view.stamp(&palette);
                if stamp == window.view.last_stamp {
                    return 0;
                }
                window.view.last_stamp = stamp;
            }
            _ => return DefWindowProcW(hwnd, message, w, l),
        }
        InvalidateRect(hwnd, null(), 0);
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        #[link_name = "GlobalAlloc"]
        fn global_alloc(flags: u32, bytes: usize) -> *mut c_void;
        #[link_name = "GlobalLock"]
        fn global_lock(handle: *mut c_void) -> *mut c_void;
        #[link_name = "GlobalUnlock"]
        fn global_unlock(handle: *mut c_void) -> i32;
    }

    #[repr(C)]
    struct DropFiles {
        files_offset: u32,
        point: [i32; 2],
        non_client: i32,
        wide: i32,
    }

    #[test]
    fn reads_a_unicode_shell_drop_without_a_dialog() {
        let name = std::ffi::OsString::from(r"C:\audio\synth ç.wav");
        let units: Vec<_> = std::os::windows::ffi::OsStrExt::encode_wide(name.as_os_str())
            .chain([0, 0])
            .collect();
        let header_size = std::mem::size_of::<DropFiles>();
        let bytes = header_size + std::mem::size_of_val(units.as_slice());
        // GMEM_MOVEABLE is required for an HDROP allocated by the sender.
        let handle = unsafe { global_alloc(0x0002 | 0x0040, bytes) };
        assert!(!handle.is_null());
        let ptr = unsafe { global_lock(handle) };
        assert!(!ptr.is_null());
        unsafe {
            ptr.cast::<DropFiles>().write(DropFiles {
                files_offset: header_size as u32,
                point: [0, 0],
                non_client: 0,
                wide: 1,
            });
            std::ptr::copy_nonoverlapping(
                units.as_ptr(),
                ptr.cast::<u8>().add(header_size).cast::<u16>(),
                units.len(),
            );
            global_unlock(handle);
        }
        // dropped_path owns and releases the shell handle.
        assert_eq!(dropped_path(handle), Some(PathBuf::from(name)));
    }
}

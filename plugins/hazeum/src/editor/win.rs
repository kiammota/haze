// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later

use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::path::PathBuf;
use std::os::windows::ffi::OsStringExt;

use plugkit::win as pw;
use ui::Canvas;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
use windows_sys::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OPENFILENAMEW};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::{SIZE, View, pixel_size};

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
}

fn choose_file(hwnd: HWND) -> Option<PathBuf> {
    if plugkit::no_modal() {
        return None;
    }
    let mut file = vec![0u16; 32768];
    let filter: Vec<u16> =
        "Audio files\0*.wav;*.flac;*.ogg;*.aif;*.aiff;*.mp3;*.wv\0All files\0*.*\0\0".encode_utf16().collect();
    let title: Vec<u16> = "Import wavetable\0".encode_utf16().collect();
    let mut dialog: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    dialog.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    dialog.hwndOwner = hwnd;
    dialog.lpstrFilter = filter.as_ptr();
    dialog.lpstrFile = file.as_mut_ptr();
    dialog.nMaxFile = file.len() as u32;
    dialog.lpstrTitle = title.as_ptr();
    dialog.Flags = OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR;
    if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
        return None;
    }
    let end = file.iter().position(|&v| v == 0).unwrap_or(file.len());
    Some(std::ffi::OsString::from_wide(&file[..end]).into())
}

pub fn open(parent: HWND, scale: f32, view: View) -> Handle {
    let size = pixel_size(scale);
    let Ok(canvas) = Canvas::new(size.0, size.1, scale) else { return Handle(0) };
    // The child borrows this storage until DestroyWindow finishes.
    let mut window = Some(Box::new(Window {
        view,
        canvas,
        pixels: vec![0; (size.0 * size.1) as usize],
        scale,
        size,
        hosted: false,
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
        unsafe { SetTimer(hwnd, 1, 30, None) };
    }
    Handle(hwnd as isize)
}

unsafe extern "system" fn window_proc(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if message == WM_NCCREATE {
            let create = &*(l as *const CREATESTRUCTW);
            let window = &mut *create.lpCreateParams.cast::<Option<Box<Window>>>();
            let Some(window) = window.take() else { return 0 };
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
            WM_PAINT => {
                let (dc, paint) = pw::begin_paint(hwnd);
                window.view.paint(&mut window.canvas, &theme::current());
                if window.view.take_table_change() && window.hosted {
                    hostlink::to_host(hwnd as isize, hostlink::Cmd::Edited, 0);
                }
                window.canvas.copy_to_xrgb(&mut window.pixels);
                pw::blit(dc, &window.pixels, window.size.0, window.size.1);
                pw::end_paint(hwnd, &paint);
                return 0;
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN => {
                let (x, y) = position(l);
                let right = message == WM_RBUTTONDOWN;
                let (_, fine, _) = pw::mods();
                if right
                    && window.hosted
                    && let Some(index) = window.view.command(x, y)
                {
                    hostlink::to_host(hwnd as isize, hostlink::Cmd::Automate, index as isize);
                    return 0;
                }
                window.view.down(x, y, right, message == WM_LBUTTONDBLCLK, fine);
                if window.view.take_open_request()
                    && let Some(path) = choose_file(hwnd)
                {
                    window.view.open_path(path);
                }
                if window.view.drag.is_some() || window.view.stroke.is_some() || window.view.route_drag.is_some() {
                    SetCapture(hwnd);
                }
            }
            WM_MOUSEMOVE => {
                let (x, y) = position(l);
                window.view.move_to(x, y, pw::mods().1);
            }
            WM_LBUTTONUP | WM_RBUTTONUP | WM_CAPTURECHANGED => {
                if message == WM_CAPTURECHANGED {
                    window.view.cancel_route();
                }
                window.view.up();
                window.view.take_route_edits();
                if message != WM_CAPTURECHANGED {
                    ReleaseCapture();
                }
                if window.view.take_table_change() && window.hosted {
                    hostlink::to_host(hwnd as isize, hostlink::Cmd::Edited, 0);
                }
                InvalidateRect(hwnd, null(), 0);
                return 0;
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

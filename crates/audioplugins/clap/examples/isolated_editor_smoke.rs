// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Opens a CLAP editor in its isolated helper and checks its X11 child and audio.
//! Run under a private X server, for example with xvfb-run.

#[cfg(target_os = "linux")]
mod linux {
    use std::ffi::{c_int, c_uint, c_ulong, c_void};
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use clap::isolation::{is_worker, worker_main, IsolatedLibrary};
    use clap::Library;
    use host::Library as _;

    #[link(name = "X11")]
    unsafe extern "C" {
        fn XOpenDisplay(name: *const i8) -> *mut c_void;
        fn XDefaultRootWindow(display: *mut c_void) -> c_ulong;
        fn XCreateSimpleWindow(
            display: *mut c_void,
            parent: c_ulong,
            x: c_int,
            y: c_int,
            width: c_uint,
            height: c_uint,
            border: c_uint,
            border_color: c_ulong,
            background: c_ulong,
        ) -> c_ulong;
        fn XMapWindow(display: *mut c_void, window: c_ulong) -> c_int;
        fn XSync(display: *mut c_void, discard: c_int) -> c_int;
        fn XQueryTree(
            display: *mut c_void,
            window: c_ulong,
            root: *mut c_ulong,
            parent: *mut c_ulong,
            children: *mut *mut c_ulong,
            count: *mut c_uint,
        ) -> c_int;
        fn XFree(data: *mut c_void) -> c_int;
        fn XDestroyWindow(display: *mut c_void, window: c_ulong) -> c_int;
        fn XCloseDisplay(display: *mut c_void) -> c_int;
    }

    fn child_count(display: *mut c_void, window: c_ulong) -> Result<u32, String> {
        let (mut root, mut parent, mut children, mut count) = (0, 0, std::ptr::null_mut(), 0);
        let ok = unsafe {
            XQueryTree(
                display,
                window,
                &mut root,
                &mut parent,
                &mut children,
                &mut count,
            )
        };
        if !children.is_null() {
            unsafe { XFree(children.cast()) };
        }
        if ok == 0 {
            Err("XQueryTree failed".into())
        } else {
            Ok(count)
        }
    }

    pub fn run() -> Result<(), String> {
        if is_worker() {
            std::process::exit(worker_main());
        }
        let path = PathBuf::from(
            std::env::args_os()
                .nth(1)
                .ok_or("Pass a CLAP library path")?,
        );
        let library = Library::load(&path)?;
        let requested = std::env::args().nth(2);
        let descriptor = library
            .plugins()
            .iter()
            .find(|d| requested.as_ref().is_none_or(|id| id == &d.id))
            .ok_or("No matching CLAP plugin")?
            .clone();
        let isolated = Arc::new(IsolatedLibrary::new(path, library.plugins().to_vec()));
        let plugin = isolated.create(&descriptor.id)?;
        let display = unsafe { XOpenDisplay(std::ptr::null()) };
        if display.is_null() {
            return Err("Could not open the private X display".into());
        }
        let window = unsafe {
            let window = XCreateSimpleWindow(
                display,
                XDefaultRootWindow(display),
                0,
                0,
                1200,
                760,
                0,
                0,
                0,
            );
            XMapWindow(display, window);
            XSync(display, 0);
            window
        };
        let result = (|| {
            let mut plugin = plugin.lock().map_err(|_| "Plugin is busy")?;
            if !plugin.activate(48_000) {
                return Err("Activation failed".into());
            }
            if !plugin.has_editor() {
                return Err(plugin
                    .editor_unavailable_reason()
                    .unwrap_or_else(|| "No native editor".into()));
            }
            let instrument = descriptor.is_instrument();
            if instrument {
                plugin.note_on(0, 60, 0.8);
            }
            plugin.open_editor(window as usize as *mut c_void, 1.0)?;
            let deadline = Instant::now() + Duration::from_secs(12);
            let mut size = None;
            let mut peak = 0.0f32;
            let mut blocks = 0u32;
            while Instant::now() < deadline {
                let mut left = [0.0f32; 256];
                let mut right = [0.0f32; 256];
                if instrument {
                    plugin.process_extra(48_000, &mut left, &mut right, &mut []);
                } else {
                    for (i, (l, r)) in left.iter_mut().zip(&mut right).enumerate() {
                        let t = (u64::from(blocks) * 256 + i as u64) as f32 / 48_000.0;
                        *l = (t * 440.0 * std::f32::consts::TAU).sin() * 0.2;
                        *r = *l;
                    }
                    plugin.process_fx(48_000, &mut left, &mut right);
                }
                peak = peak.max(
                    left.iter()
                        .chain(right.iter())
                        .map(|v| v.abs())
                        .fold(0.0f32, f32::max),
                );
                blocks += 1;
                size = plugin.editor_size().or(size);
                if !plugin.editor_open() {
                    return Err(plugin
                        .editor_unavailable_reason()
                        .unwrap_or_else(|| "Editor closed early".into()));
                }
                if size.is_some() && blocks > 180 && child_count(display, window)? > 0 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            let size = size.ok_or("Editor never reported a size")?;
            let children = child_count(display, window)?;
            if children == 0 || peak < 0.0001 {
                return Err(format!(
                    "Editor or audio not observed: children={children} peak={peak}"
                ));
            }
            let state = plugin.save_state();
            if let Some(state) = &state
                && !plugin.load_state(state)
            {
                return Err("State round-trip failed while the editor was open".into());
            }
            plugin.close_editor();
            let close_deadline = Instant::now() + Duration::from_secs(5);
            while plugin.editor_open() && Instant::now() < close_deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            if plugin.editor_open() {
                return Err("Editor close was not acknowledged".into());
            }
            println!(
                "PASS plugin={} size={}x{} children={} blocks={} peak={peak:.5} state_bytes={}",
                descriptor.id,
                size.0,
                size.1,
                children,
                blocks,
                state.as_ref().map_or(0, Vec::len)
            );
            Ok(())
        })();
        drop(plugin);
        unsafe {
            XDestroyWindow(display, window);
            XCloseDisplay(display);
        }
        result
    }
}

fn main() {
    #[cfg(target_os = "linux")]
    if let Err(error) = linux::run() {
        eprintln!("FAIL: {error}");
        std::process::exit(1);
    }
    #[cfg(not(target_os = "linux"))]
    eprintln!("SKIP: the X11 smoke test requires Linux");
}

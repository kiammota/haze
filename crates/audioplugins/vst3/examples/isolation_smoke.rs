// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Exercise the shared isolation engine with a local CLAP, VST 2 or VST 3 plugin.
//! Run with `cargo run -p vst3 --example isolation_smoke -- <clap|vst2|vst3> <path> [--editor]`.

use std::path::Path;
use std::time::{Duration, Instant};

use engine::{HostedEffect, Instrument, RenderMode};
use host::isolation::{self, IsolatedLibrary, WorkerRegistry};
use host::{Format, Plugin, PluginHealth};

fn main() -> Result<(), String> {
    if isolation::is_worker() {
        let mut registry = WorkerRegistry::new();
        registry.register(clap::isolation_adapter());
        registry.register(vst2::isolation_adapter());
        registry.register(vst3::isolation_adapter());
        std::process::exit(isolation::worker_main(&registry));
    }

    isolation::set_worker_executable_override(Some(
        std::env::current_exe().map_err(|e| e.to_string())?,
    ));
    let mut args = std::env::args_os().skip(1);
    let format = args
        .next()
        .and_then(|s| s.into_string().ok())
        .and_then(|s| Format::parse(&s))
        .ok_or("Expected clap, vst2 or vst3")?;
    let path = args.next().ok_or("Expected a local plugin path")?;
    let editor_test = match args.next() {
        None => false,
        Some(arg) if arg == "--editor" => true,
        Some(_) => return Err("Expected --editor".into()),
    };
    let library = IsolatedLibrary::scan_and_open(format, Path::new(&path))?;
    let descriptor = library.plugins().first().ok_or("No plugins found")?;
    let mut first = library.create_isolated(&descriptor.id)?;
    let mut second = library.create_isolated(&descriptor.id)?;
    if !first.activate(48_000) || !second.activate(48_000) {
        return Err("Activation failed".into());
    }

    let instrument = descriptor.is_instrument();
    for plugin in [&mut first, &mut second] {
        plugin.set_render_mode(RenderMode::Offline { high_quality: true });
        if instrument {
            plugin.note_on(0, 60, 0.8);
        }
        let mut peak = 0.0f32;
        for block in 0..64 {
            let (mut left, mut right) = ([0.0; 256], [0.0; 256]);
            if instrument {
                plugin.process(48_000, &mut left, &mut right);
            } else {
                for i in 0..left.len() {
                    let phase =
                        (block * 256 + i) as f32 * (440.0 * std::f32::consts::TAU / 48_000.0);
                    left[i] = phase.sin() * 0.2;
                    right[i] = left[i];
                }
                plugin.process_fx(48_000, &mut left, &mut right);
            }
            if !left.iter().chain(&right).all(|v| v.is_finite()) {
                return Err("Non-finite output".into());
            }
            peak = left
                .iter()
                .chain(&right)
                .map(|v| v.abs())
                .fold(peak, f32::max);
        }
        if peak < 0.000_001 {
            return Err("No audible output in offline rendering".into());
        }
        if let Some(state) = plugin.save_state() {
            if !plugin.load_state(&state) {
                return Err("State round trip failed".into());
            }
        }
        plugin.set_render_mode(RenderMode::Live);
    }

    if instrument {
        first.note_on(0, 60, 0.8);
        second.note_on(0, 64, 0.8);
    }
    let mut deadline = Instant::now();
    let mut peaks = [0.0f32; 2];
    for block in 0..128 {
        let frames = [64, 128, 256, 128][block % 4];
        for (index, plugin) in [&mut first, &mut second].into_iter().enumerate() {
            let (mut left, mut right) = ([0.0; 256], [0.0; 256]);
            if instrument {
                plugin.process(48_000, &mut left[..frames], &mut right[..frames]);
            } else {
                for i in 0..frames {
                    let phase =
                        (block * 256 + i) as f32 * (440.0 * std::f32::consts::TAU / 48_000.0);
                    left[i] = phase.sin() * 0.2;
                    right[i] = left[i];
                }
                plugin.process_fx(48_000, &mut left[..frames], &mut right[..frames]);
            }
            for &sample in left[..frames].iter().chain(&right[..frames]) {
                if !sample.is_finite() {
                    return Err("Non-finite live output".into());
                }
                peaks[index] = peaks[index].max(sample.abs());
            }
        }
        deadline += Duration::from_secs_f64(frames as f64 / 48_000.0);
        std::thread::sleep(deadline.saturating_duration_since(Instant::now()));
    }
    if peaks.iter().any(|&peak| peak < 0.000_001) {
        return Err(format!(
            "No live output from one or both workers: {peaks:?}"
        ));
    }
    println!(
        "Live peaks {peaks:?}; telemetry {:?} {:?}",
        first.telemetry(),
        second.telemetry()
    );

    if editor_test {
        #[cfg(target_os = "linux")]
        x11::exercise_editor(&mut first, instrument)?;
        #[cfg(not(target_os = "linux"))]
        return Err("The editor smoke test currently requires X11 on Linux".into());
    }

    #[cfg(any(unix, windows))]
    {
        let parameter = (0..first.param_count())
            .filter_map(|index| first.param_info(index))
            .find(|info| {
                info.automatable
                    && !info.read_only
                    && info.steps == 0
                    && info.name.to_ascii_lowercase().contains("volume")
            });
        let edited = if let Some(info) = parameter {
            let old = first.param_value(info.id).unwrap_or(info.default);
            let value = if old < 0.5 { 0.75 } else { 0.25 };
            if !first.set_param(info.id, value) {
                return Err("Could not edit test parameter".into());
            }
            for _ in 0..16 {
                let (mut left, mut right) = ([0.0; 256], [0.0; 256]);
                first.process(48_000, &mut left, &mut right);
                std::thread::sleep(Duration::from_millis(6));
            }
            println!(
                "Edited {} ({}) from {old} to {value}, host reports {:?}",
                info.name,
                info.id,
                first.param_value(info.id)
            );
            Some((info.id, value))
        } else {
            None
        };
        first
            .save_state()
            .ok_or("Could not capture test plugin state")?;
        terminate_test_worker(first.worker_pid())?;
        let deadline = Instant::now() + Duration::from_secs(5);
        while matches!(
            first.health(),
            PluginHealth::Running | PluginHealth::Starting
        ) {
            if Instant::now() >= deadline {
                return Err("Worker exit was not detected".into());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        if !matches!(second.health(), PluginHealth::Running) {
            return Err("The second worker stopped with the first".into());
        }
        // Preparing the replacement must not retain the active instance lock.
        let task = first.prepare_recovery()?;
        let prepared = std::thread::spawn(task)
            .join()
            .map_err(|_| "Recovery worker panicked")??;
        first.finish_recovery(prepared)?;
        if !matches!(first.health(), PluginHealth::Running) {
            return Err("Worker did not recover".into());
        }
        // Plugin state is opaque and may contain non-deterministic bytes.
        // Verify an edited parameter after the controller has refreshed.
        if let Some((id, value)) = edited {
            let deadline = Instant::now() + Duration::from_secs(5);
            while first
                .param_value(id)
                .is_none_or(|actual| (actual - value).abs() > 0.001)
            {
                if Instant::now() >= deadline {
                    return Err(format!(
                        "Restored parameter {id} differs from {value}: {:?}",
                        first.param_value(id)
                    ));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        if let Some((id, value)) = edited {
            for _ in 0..16 {
                let (mut left, mut right) = ([0.0; 256], [0.0; 256]);
                first.process(48_000, &mut left, &mut right);
                std::thread::sleep(Duration::from_millis(6));
            }
            let restored = first
                .save_state()
                .ok_or("Could not capture restored plugin state")?;
            if !second.load_state(&restored) {
                return Err("Could not load recovered state in the second worker".into());
            }
            let deadline = Instant::now() + Duration::from_secs(5);
            while second
                .param_value(id)
                .is_none_or(|actual| (actual - value).abs() > 0.001)
            {
                if Instant::now() >= deadline {
                    return Err(format!(
                        "Saved parameter {id} differs from {value}: {:?}",
                        second.param_value(id)
                    ));
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
    println!("PASS {} {}", format.as_str(), descriptor.name);
    Ok(())
}

#[cfg(unix)]
fn terminate_test_worker(pid: u32) -> Result<(), String> {
    unsafe extern "C" {
        fn kill(pid: i32, signal: i32) -> i32;
    }
    let pid = i32::try_from(pid).map_err(|_| "Invalid worker PID")?;
    // SAFETY: this PID belongs to the worker created by this smoke test.
    if pid <= 1 || unsafe { kill(pid, 9) } != 0 {
        return Err("Could not terminate test worker".into());
    }
    Ok(())
}

#[cfg(windows)]
fn terminate_test_worker(pid: u32) -> Result<(), String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
    if pid <= 1 {
        return Err("Invalid worker PID".into());
    }
    // SAFETY: this PID belongs to the worker created by this smoke test.
    unsafe {
        let process = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if process.is_null() {
            return Err("Could not open test worker".into());
        }
        let terminated = TerminateProcess(process, 1);
        CloseHandle(process);
        if terminated == 0 {
            return Err("Could not terminate test worker".into());
        }
    }
    Ok(())
}

#[cfg(target_os = "linux")]
mod x11 {
    use std::ffi::{c_int, c_uint, c_ulong, c_void};
    use std::time::{Duration, Instant};

    use engine::{HostedEffect, Instrument};
    use host::isolation::IsolatedPlugin;
    use host::Plugin;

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

    struct Window {
        display: *mut c_void,
        id: c_ulong,
    }

    impl Window {
        fn new() -> Result<Self, String> {
            // SAFETY: the display and window are owned by this wrapper.
            unsafe {
                let display = XOpenDisplay(std::ptr::null());
                if display.is_null() {
                    return Err("Cannot open the X11 display".into());
                }
                let id = XCreateSimpleWindow(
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
                XMapWindow(display, id);
                XSync(display, 0);
                Ok(Self { display, id })
            }
        }

        fn children(&self) -> Result<u32, String> {
            let (mut root, mut parent, mut children, mut count) = (0, 0, std::ptr::null_mut(), 0);
            // SAFETY: all output pointers refer to local variables.
            let ok = unsafe {
                XQueryTree(
                    self.display,
                    self.id,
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
    }

    impl Drop for Window {
        fn drop(&mut self) {
            unsafe {
                XDestroyWindow(self.display, self.id);
                XCloseDisplay(self.display);
            }
        }
    }

    pub fn exercise_editor(plugin: &mut IsolatedPlugin, instrument: bool) -> Result<(), String> {
        if !plugin.has_editor() {
            return Err("Plugin has no cross-process editor".into());
        }
        let window = Window::new()?;
        for _ in 0..2 {
            plugin.open_editor(window.id as usize as *mut c_void, 1.0)?;
            let deadline = Instant::now() + Duration::from_secs(5);
            while plugin.editor_size().is_none() || window.children()? == 0 {
                if !plugin.editor_open() || Instant::now() >= deadline {
                    return Err("Editor did not open".into());
                }
                let (mut left, mut right) = ([0.1; 256], [0.1; 256]);
                if instrument {
                    plugin.process(48_000, &mut left, &mut right);
                } else {
                    plugin.process_fx(48_000, &mut left, &mut right);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            plugin.close_editor();
            let deadline = Instant::now() + Duration::from_secs(5);
            while plugin.editor_open() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            if plugin.editor_open() {
                return Err("Editor did not close".into());
            }
        }
        println!("PASS X11 editor open, close and reopen");
        Ok(())
    }
}

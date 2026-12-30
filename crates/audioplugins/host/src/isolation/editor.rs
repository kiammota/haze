// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Format-neutral editor hosting inside an isolated plugin worker process.
//!
//! Native child windows can be embedded across processes on Windows (Win32 HWND) and Linux
//! (X11 Window ID). On macOS, Cocoa `NSView` cannot be embedded across processes directly;
//! isolated workers report that limitation clearly while keeping audio/state fully isolated.

use std::ffi::c_void;

use crate::SharedPlugin;

/// Asynchronous editor change reported by the worker to the host window frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorUpdate {
    Resize(u32, u32),
    Closed,
}

/// Format-specific or generic editor controller executed on the worker's main thread.
pub trait WorkerEditor: Send {
    fn open(&mut self, parent: *mut c_void, scale: f32) -> Result<(u32, u32), String>;
    fn tick(&mut self) -> Result<Option<EditorUpdate>, String>;
    fn is_open(&self) -> bool;
    /// Whether an open editor's tick already services the plugin's idle callback.
    fn handles_idle(&self) -> bool {
        false
    }
    fn close(&mut self) -> Result<(), String>;
}

/// Default `WorkerEditor` backed by any `host::Plugin` (used for VST2, VST3, and any format
/// without a separate lock-free GUI handle).
pub struct GenericWorkerEditor {
    plugin: SharedPlugin,
    open: bool,
    last_size: Option<(u32, u32)>,
}

impl GenericWorkerEditor {
    /// Creates a `GenericWorkerEditor` if the platform supports cross-process native embedding
    /// and the plugin advertises an editor.
    pub fn try_new(plugin: SharedPlugin) -> Option<Box<dyn WorkerEditor>> {
        if !cross_process_editor_supported() {
            return None;
        }
        let has_editor = plugin.lock().ok().is_some_and(|p| p.has_editor());
        has_editor.then(|| {
            Box::new(GenericWorkerEditor {
                plugin,
                open: false,
                last_size: None,
            }) as Box<dyn WorkerEditor>
        })
    }
}

impl WorkerEditor for GenericWorkerEditor {
    fn open(&mut self, parent: *mut c_void, scale: f32) -> Result<(u32, u32), String> {
        if parent.is_null() || !scale.is_finite() || scale <= 0.0 {
            return Err("Invalid plugin editor parent or scale".into());
        }
        let mut p = self.plugin.lock().map_err(|_| "Plugin instance is busy")?;
        if self.open {
            p.close_editor();
            self.open = false;
        }
        let size = p.open_editor(parent, scale)?;
        self.open = true;
        self.last_size = Some(size);
        Ok(size)
    }

    fn tick(&mut self) -> Result<Option<EditorUpdate>, String> {
        if !self.open {
            return Ok(None);
        }
        let Ok(mut p) = self.plugin.try_lock() else {
            return Ok(None);
        };
        p.idle();
        if !p.editor_open() {
            self.open = false;
            self.last_size = None;
            return Ok(Some(EditorUpdate::Closed));
        }
        let size = p.editor_size();
        if let Some((w, h)) = size
            && w > 0
            && h > 0
            && size != self.last_size
        {
            self.last_size = size;
            return Ok(Some(EditorUpdate::Resize(w, h)));
        }
        Ok(None)
    }

    fn is_open(&self) -> bool {
        self.open
    }

    fn handles_idle(&self) -> bool {
        true
    }

    fn close(&mut self) -> Result<(), String> {
        if !self.open {
            return Ok(());
        }
        self.open = false;
        self.last_size = None;
        if let Ok(mut p) = self.plugin.lock() {
            p.close_editor();
        }
        Ok(())
    }
}

impl Drop for GenericWorkerEditor {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

/// Whether the current OS supports cross-process native child-window embedding.
pub const fn cross_process_editor_supported() -> bool {
    cfg!(any(windows, target_os = "linux"))
}

/// Pumps native GUI events on the worker's main thread.
#[cfg(windows)]
pub fn pump_events() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
    };
    unsafe {
        let mut message: MSG = std::mem::zeroed();
        while PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

/// On Linux, X11 file descriptors and timers are dispatched by `host::runloop::dispatch()`.
#[cfg(not(windows))]
pub fn pump_events() {}

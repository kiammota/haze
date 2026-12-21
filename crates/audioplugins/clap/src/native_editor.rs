// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Main-thread CLAP GUI access for an isolated instance.
//!
//! CLAP permits main-thread GUI calls while the audio thread processes the same instance.
//! This proxy holds the instance alive and calls only the GUI ABI and main-thread callback.
//! It never takes the processor mutex. Native child handles are shareable on X11 and Win32;
//! Cocoa views cannot be embedded across processes.

use std::ffi::c_void;
use std::sync::atomic::Ordering;
use std::sync::Arc;

use clap_sys::ext::gui::{clap_plugin_gui, clap_window};
use clap_sys::plugin::clap_plugin;

use crate::{window_handle, HostData, Library, Plugin, WINDOW_API};

/// An update to the host frame after the plugin changes its GUI.
pub(crate) enum EditorUpdate {
    Resize(u32, u32),
    Closed,
}

/// Only used on the helper's main thread. The owner keeps the plugin and library alive.
pub(crate) struct GuiProxy {
    plugin: *const clap_plugin,
    gui: *const clap_plugin_gui,
    data: Arc<HostData>,
    guard: Arc<host::guard::Module>,
    _owner: host::SharedPlugin,
    open: bool,
}

impl Library {
    /// Creates one instance shared by the audio processor and the helper's main-thread GUI.
    pub(crate) fn create_with_editor(
        self: Arc<Self>,
        id: &str,
    ) -> Result<(host::SharedPlugin, Option<GuiProxy>), String> {
        let guard = host::guard::module_of(self.entry.cast());
        let name = self.plugins.iter().find(|d| d.id == id).map_or(id, |d| d.name.as_str());
        let plugin = host::guard::call(&guard, || Plugin::with_guard(&self, id, guard.clone()))
            .map_err(|code| host::guard::stopped_text(name, code))??;
        let supported = cfg!(any(windows, target_os = "linux"))
            && host::guard::call(&guard, || plugin.has_editor()).unwrap_or(false);
        let handles = supported.then(|| {
            plugin.host_data.external_gui.store(true, Ordering::Release);
            (plugin.plugin, plugin.gui, plugin.host_data.clone())
        });
        let owner = host::share(plugin, guard.clone());
        let proxy = handles.map(|(plugin, gui, data)| GuiProxy {
            plugin,
            gui,
            data,
            guard,
            _owner: owner.clone(),
            open: false,
        });
        Ok((owner, proxy))
    }
}

impl GuiProxy {
    fn call<R>(&self, f: impl FnOnce() -> R) -> Result<R, String> {
        host::guard::call(&self.guard, f).map_err(|code| format!("CLAP editor stopped ({code:#x})"))
    }

    /// Opens the editor in a native parent belonging to the host process.
    pub(crate) fn open(&mut self, parent: *mut c_void, scale: f32) -> Result<(u32, u32), String> {
        if parent.is_null() || !scale.is_finite() || scale <= 0.0 {
            return Err("Invalid CLAP editor parent or scale".into());
        }
        self.close()?;
        let plugin = self.plugin;
        let gui = self.gui;
        let size = self.call(|| unsafe {
            let g = &*gui;
            if !g.create.is_some_and(|create| create(plugin, WINDOW_API.as_ptr(), false)) {
                return Err("The plugin could not create its editor".to_string());
            }
            let fail = |message: &str| {
                if let Some(destroy) = g.destroy {
                    destroy(plugin);
                }
                Err(message.to_string())
            };
            if let Some(set_scale) = g.set_scale {
                set_scale(plugin, f64::from(scale));
            }
            let (mut width, mut height) = (0, 0);
            if !g.get_size.is_some_and(|get| get(plugin, &mut width, &mut height)) || width == 0 || height == 0 {
                return fail("The plugin did not provide an editor size");
            }
            let window = clap_window { api: WINDOW_API.as_ptr(), specific: window_handle(parent) };
            if !g.set_parent.is_some_and(|set| set(plugin, &window)) {
                return fail("The plugin refused the editor parent");
            }
            // Some embedded editors (including NIH-plug) return false from show
            // after successfully creating the child in set_parent. Do not discard
            // that child; the host controls visibility of its parent frame.
            if let Some(show) = g.show {
                show(plugin);
            }
            Ok((width, height))
        })??;
        self.open = true;
        Ok(size)
    }

    /// Services main-thread callbacks and reports plugin-initiated window changes.
    pub(crate) fn tick(&mut self) -> Result<Option<EditorUpdate>, String> {
        let plugin = self.plugin;
        if self.data.callback.swap(false, Ordering::AcqRel) {
            self.call(|| unsafe {
                if let Some(callback) = (*plugin).on_main_thread {
                    callback(plugin);
                }
            })?;
        }
        if self.data.gui_closed.swap(false, Ordering::AcqRel) && self.open {
            self.close()?;
            return Ok(Some(EditorUpdate::Closed));
        }
        let resize = self.data.resize.lock().map_err(|_| "CLAP editor resize is busy")?.take();
        if let (Some((width, height)), true) = (resize, self.open)
            && width != 0
            && height != 0
        {
            // A plugin-requested resize was accepted by request_resize.
            return Ok(Some(EditorUpdate::Resize(width, height)));
        }
        Ok(None)
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// Closes the GUI before releasing its parent or destroying the plugin.
    pub(crate) fn close(&mut self) -> Result<(), String> {
        if !self.open {
            return Ok(());
        }
        self.open = false;
        let plugin = self.plugin;
        let gui = self.gui;
        self.call(|| unsafe {
            let g = &*gui;
            if let Some(hide) = g.hide {
                hide(plugin);
            }
            if let Some(destroy) = g.destroy {
                destroy(plugin);
            }
        })
    }
}

impl Drop for GuiProxy {
    fn drop(&mut self) {
        let _ = self.close();
        // The owner is dropped after the GUI has been destroyed.
    }
}

/// Dispatches native window messages on the helper's main thread.
#[cfg(windows)]
pub(crate) fn pump_events() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE};
    unsafe {
        let mut message: MSG = std::mem::zeroed();
        while PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

/// Linux GUI descriptors and timers are dispatched by the host run loop.
#[cfg(not(windows))]
pub(crate) fn pump_events() {}

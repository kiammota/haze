// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Program entry point and process initialization.

#![cfg_attr(windows, windows_subsystem = "windows")]

mod cursor_assets;
#[cfg(plugin_windows)]
mod frames;
mod gfx;
mod plugin_rebuild;
#[cfg(target_os = "macos")]
mod menu_bar;
mod runtime;
mod splash;
#[cfg(all(target_os = "macos", feature = "plugin-windows"))]
mod window_check;
mod winit_keys;

fn main() {
    #[cfg(target_os = "linux")]
    shell::platform::linux::initialize_display();
    let worker = host::isolation::is_worker();
    let log_result = if worker { hazelog::init_process("clap-worker") } else { hazelog::init() };
    if let Err(error) = log_result {
        eprintln!("HazeLog initialization failed: {error}");
    }
    if worker {
        let mut registry = host::isolation::WorkerRegistry::new();
        registry.register(clap::isolation_adapter());
        #[cfg(feature = "vst2")]
        registry.register(vst2::isolation_adapter());
        #[cfg(feature = "vst3")]
        registry.register(vst3::isolation_adapter());
        let code = host::isolation::worker_main(&registry);
        hazelog::shutdown();
        std::process::exit(code);
    }
    runtime::run();
    hazelog::shutdown();
}

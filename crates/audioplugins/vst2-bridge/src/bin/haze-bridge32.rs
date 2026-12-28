// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The VST 2 bridge's helper process: runs one plugin for Haze (`vst2_bridge::helper`). No console window.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    #[cfg(windows)]
    std::process::exit(vst2_bridge::helper::main());
    #[cfg(not(windows))]
    eprintln!("the VST 2 bridge runs on Windows only");
}

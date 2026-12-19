// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Window-system services independent of Haze's app state and renderer.
//!
//! Winit owns the event loop and portable window API. This crate contains the
//! platform-specific operations that winit intentionally does not provide.

pub mod display;
pub mod cursor;
pub mod embedding;
pub mod events;
pub mod clipboard;
pub mod file_transfer;
pub mod input;
pub mod platform;
pub mod surface;
pub mod window;

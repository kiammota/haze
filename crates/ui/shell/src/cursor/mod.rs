// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Semantic cursors shared by the application and all window surfaces.
//!
//! Winit applies system cursor themes and scaling on each platform. On Wayland it
//! uses cursor-shape when available and falls back to themed cursor surfaces.
//! On X11 it uses Xcursor, and on Windows and macOS native cursor APIs.

mod kind;
mod manager;

pub use kind::{Cursor, EditCursor};
pub use manager::CursorManager;

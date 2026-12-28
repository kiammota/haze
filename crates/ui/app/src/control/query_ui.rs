// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The interface's side of `crate::control::query` (step 9: the session's side stays there).

use serde_json::Value;
use crate::app::State;
use crate::control::query::*;

/// The project: settings, channels, mixer tracks in use, patterns and the playlist shown. Notes are read per pattern
/// (`notes`).
#[cfg_attr(not(test), allow(dead_code))] // the interface's own, used by tests
pub fn project(s: &State) -> Value {
    project_in(&s.session, s.selected_channel)
}

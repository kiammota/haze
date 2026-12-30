// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Piano-roll tools (§9), with their shortcut letters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tool {
    #[default]
    Draw,
    Paint,
    Delete,
    Mute,
    Slice,
    Select,
    Zoom,
    Playback,
}

impl Tool {
    /// The tools in the title bar's order.
    pub const ALL: [Tool; 8] = [
        Tool::Draw,
        Tool::Paint,
        Tool::Delete,
        Tool::Mute,
        Tool::Slice,
        Tool::Select,
        Tool::Zoom,
        Tool::Playback,
    ];

    pub fn from_letter(c: &str) -> Option<Tool> {
        Some(match c.to_ascii_lowercase().as_str() {
            "p" => Tool::Draw,
            "b" => Tool::Paint,
            "d" => Tool::Delete,
            "t" => Tool::Mute,
            "c" => Tool::Slice,
            "e" => Tool::Select,
            "z" => Tool::Zoom,
            "y" => Tool::Playback,
            _ => return None,
        })
    }

    /// Tools whose left-drag on a selected note moves the whole selection (§9).
    pub fn moves_groups(self) -> bool {
        matches!(self, Tool::Draw | Tool::Select)
    }
}

/// What a tool drag draws over the grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Overlay {
    /// Select tool: marquee in pattern coordinates.
    Marquee(crate::timeline_selection::TimelineSelection),
    /// Zoom tool: the box to zoom to.
    ZoomBox(Rect),
    /// Slice tool: the cut time (ticks) and swept key range (`k0..=k1`).
    Slice { tick: u32, k0: i32, k1: i32 },
    /// Playback tool: the scrub line (ticks).
    Scrub(f32),
}

/// Which horizontal edge of a note is hovered or dragged for resizing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteEdge {
    Left,
    Right,
}

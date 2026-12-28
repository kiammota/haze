// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Cursor shapes requested by the UI.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Cursor {
    #[default]
    Default,
    /// A pointing hand, reserved for explicitly identified actions that benefit from it.
    Pointer,
    Text,
    Crosshair,
    Cell,
    ZoomIn,
    NoDrop,
    Move,
    Grab,
    Grabbing,
    ResizeHorizontal,
    ResizeVertical,
    ResizeDiagonalNE,
    ResizeDiagonalNW,
    NotAllowed,
    Wait,
    Hidden,
    /// A native custom cursor for an editing tool, with a system fallback.
    Tool(EditCursor),
    /// An image registered with the platform cursor manager.
    Custom(u64),
}

/// Editing tools whose cursor can include a small tool glyph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EditCursor {
    Draw,
    Paint,
    Delete,
    Mute,
    Slip,
    Slice,
    Select,
    Zoom,
    Playback,
}

impl EditCursor {
    pub const ALL: [Self; 9] = [
        Self::Draw,
        Self::Paint,
        Self::Delete,
        Self::Mute,
        Self::Slip,
        Self::Slice,
        Self::Select,
        Self::Zoom,
        Self::Playback,
    ];
}

#[allow(non_upper_case_globals)]
impl Cursor {
    // Keep the previous public application cursor names usable.
    pub const EwResize: Self = Self::ResizeHorizontal;
    pub const NsResize: Self = Self::ResizeVertical;
    pub const NeswResize: Self = Self::ResizeDiagonalNE;
    pub const NwseResize: Self = Self::ResizeDiagonalNW;
}

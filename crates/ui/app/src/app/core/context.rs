// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

/// A detached window's part of the app's input and paint state (`App::on_surface`): swapped in while that window paints
/// or takes input, so its hits, mouse position and hover are its own, in its own logical px.
#[derive(Default)]
pub(in crate::app) struct Screen {
    pub(in crate::app) hits: Vec<Hit>,
    pub(in crate::app) bars: Vec<Bar>,
    pub(in crate::app) live: Vec<(Live, Rect)>,
    pub(in crate::app) keep: Keep,
    pub(in crate::app) overlays: Vec<Rect>,
    pub(in crate::app) mouse: (f32, f32),
    pub(in crate::app) hover: Option<Action>,
    pub(in crate::app) hover_rect: Option<Rect>,
    pub(in crate::app) pl_grid: Option<Rect>,
    pub(in crate::app) pl_covers: Vec<Cover>,
    pub(in crate::app) piano_grid: Option<Rect>,
    pub(in crate::app) piano_panel: Option<Rect>,
    pub(in crate::app) piano_win: Option<Rect>,
    /// Something it shows changed: the shell paints it again (`App::detached_dirty`).
    pub(in crate::app) dirty: bool,
}

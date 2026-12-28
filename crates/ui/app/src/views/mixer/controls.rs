// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// The current track's routing marker.
pub(super) fn down_arrow(ui: &mut Ui, x: f32, y: f32) {
    ui::kit::triangle(ui.c, x, y, 6.0, ui::kit::Dir::Down, ui.t.accent);
}

/// The selected track's send level, using the shared ring knob.
pub(super) fn send_knob(ui: &mut Ui, s: &State, n: u16, x: f32, y: f32) {
    let id = KnobId::Send(s.selected_mixer, n);
    crate::views::knob(ui, x, y, 12.0, s.knob_at(id, x, y, 13.0), false);
}

/// Small direction marker used by the mixer frame.
pub fn chevron(ui: &mut Ui, x: f32, y: f32, right: bool, c: Color) {
    let dir = if right { ui::kit::Dir::Right } else { ui::kit::Dir::Left };
    ui::kit::chevron(ui.c, x, y, 3.0, dir, c);
}

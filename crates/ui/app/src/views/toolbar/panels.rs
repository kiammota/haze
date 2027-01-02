// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// A group separator at band x `x` of row `row`.
pub(super) fn separator(ui: &mut Ui, x: f32, row: usize, _lemon: bool) {
    let t = ui.t;
    let top = ROW_H * row as f32;
    let (y, h) = if row == 0 {
        (2.0, 37.0)
    } else {
        (top + 3.0, 35.0)
    };
    ui.c.fill_rect(Rect::new(x, y, 1.0, h), t.toolbar_line);
    ui.c.fill_rect(
        Rect::new(x + 1.0, y, 1.0, h),
        t.toolbar_edge.with_alpha(110),
    );
}

/// Paints panel `p`; false when one of its buttons did not fit (its row ends there).
pub(super) fn panel(ui: &mut Ui, c: &Ctx, p: Panel) -> bool {
    match p {
        Panel::Caption => {
            if !matches!(
                c.s.viewport.system,
                crate::viewport::WindowSystem::Wayland | crate::viewport::WindowSystem::X11
            ) {
                caption(ui, c);
            }
        }
        Panel::Hint => hint_panel(ui, c),
        Panel::Transport => transport(ui, c),
        Panel::Bpm => bpm(ui, c),
        Panel::Search => search(ui, c),
        Panel::Recording => return recording(ui, c),
        Panel::Time => time(ui, c),
        Panel::Monitor => monitor(ui, c),
        Panel::Cpu => cpu(ui, c),
        Panel::Version => return version(ui, c),
        Panel::Menu => menu_bar(ui, c),
        Panel::Volume => volume(ui, c),
        Panel::Pitch => pitch(ui, c),
        Panel::SongPos => song_pos(ui, c),
        Panel::Modes => return modes(ui, c),
        Panel::Snap => snap(ui, c),
        Panel::Pattern => pattern(ui, c),
        Panel::Windows => return window_buttons(ui, c, 0..5),
        Panel::Tools => return window_buttons(ui, c, 5..10),
        Panel::Space | Panel::Flex => {}
    }
    true
}

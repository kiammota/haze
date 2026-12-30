// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Piano roll window: toolbar, keyboard, note grid, ruler, overview and the velocity panel.
// spec: ui/piano-roll.md

use model::Note;
use ui::{Color, Font, Rect};

use super::{resize_zones, window_body, FrameInfo};
use crate::app::{Action, Live, Scroll, State, Ui, Win};
use crate::icons::{self, Icon};
use crate::piano::{self, Geom, Lane, Overlay, Tool};

pub use crate::piano::{ROW, TOP_KEY};

/// Key name in FL's naming (key 60 = C5) (§3), as the settings choose it (`crate::note_names`).
pub fn key_name(key: i32) -> String {
    crate::note_names::note_name(&crate::settings_file::store(), key)
}

pub fn is_black(key: i32) -> bool {
    piano::is_black_key(key)
}

/// Select a font that fits the current key height.
fn pitch_font(row: f32) -> Option<Font> {
    (row >= 10.0).then(|| Font::new((row - 3.0).floor().clamp(8.0, 14.0) as u16))
}

/// `c` minus `d` on every channel (the grid's line colors are the row fill minus a constant, §3), the constant scaled by
/// the theme's grid line strength (`PRGridContrast`, spec: ui/flstheme.md §3).
fn sub(t: &theme::Palette, c: Color, d: u8) -> Color {
    let d = (f32::from(d) * t.pr_lines).round().clamp(0.0, 255.0) as u8;
    Color {
        r: c.r.saturating_sub(d),
        g: c.g.saturating_sub(d),
        b: c.b.saturating_sub(d),
        a: c.a,
    }
}

/// Subtle darker fill for alternating 4-bar phrases (FL Studio: bars 5–8, 13–16, ...).
fn checker_alt(c: Color) -> Color {
    if c.hsl().2 > 0.5 {
        c.shade(-0.03)
    } else {
        c.shade(-0.045)
    }
}

/// The bar line colour at the theme's grid line strength (spec: ui/flstheme.md §3, PRGridContrast).
fn bar_line(t: &theme::Palette) -> Color {
    t.pr_line(t.pr_bar)
}

/// The regions of the window for a given window rect `r` (§1; offsets from the client corner at
/// x 209, y 83).
pub struct Layout {
    pub tab: Rect,
    pub overview: Rect,
    pub ruler: Rect,
    pub keys: Rect,
    pub grid: Rect,
    pub vscroll: Rect,
    pub splitter: Rect,
    pub label: Rect,
    pub panel: Rect,
}

/// `split`: how the height under the ruler is shared by the grid and the event panel (spec:
/// ui/event-panel-splitter.md; the default puts the splitter at bottom − 185, §1).
///
/// The overview (the horizontal scroll bar) is 22 px tall and the vertical scroll bar's column 22 px wide; with
/// "Small scrollbars in editors" 11 and 12 px (about half, as FL's playlist measured; spec: ui/settings-choices.md
/// "Miscellaneous"), the room going to the ruler and the grid.
pub fn layout(r: Rect, split: crate::piano_split::Split) -> Layout {
    use crate::piano_split::BAND;
    let (hbar, vcol) = if super::small_scrollbars() {
        (11.0, 12.0)
    } else {
        (22.0, 22.0)
    };
    let bottom = r.bottom();
    let gx = r.x + piano::KEYBOARD_OFFSET;
    let gr = r.right() - vcol - 1.0;
    let gy = r.y + 64.0;
    let split = gy + split.grid_h(bottom - gy - BAND);
    Layout {
        tab: Rect::new(r.x, r.y + 23.0, 71.0, 41.0),
        overview: Rect::new(r.x + 72.0, r.y + 23.0, gr - r.x - 72.0 + 2.0, hbar),
        ruler: Rect::new(
            r.x + 72.0,
            r.y + 23.0 + hbar,
            gr - r.x - 72.0 + 2.0,
            41.0 - hbar,
        ),
        keys: Rect::new(r.x, gy, 71.0, split - gy),
        grid: Rect::new(gx, gy, gr - gx, split - gy),
        vscroll: Rect::new(
            gr + 1.0,
            r.y + 23.0,
            r.right() - gr - 1.0,
            split - r.y - 23.0,
        ),
        splitter: Rect::new(r.x, split, r.w, BAND),
        label: Rect::new(r.x, split + BAND, 71.0, bottom - split - BAND),
        panel: Rect::new(gx, split + BAND, gr - gx, bottom - split - BAND),
    }
}

/// The note grid the piano roll would paint now (where it opens, before it is painted).
pub fn grid_rect(s: &State) -> Rect {
    let (r, _) = super::frame_rects(s, Win::PianoRoll, s.win_rect(Win::PianoRoll));
    layout(r, s.piano.split).grid
}

/// The chord name of the selected notes, while ▸ View > Show chord name for selection is on and they make a chord of
/// the chords file (spec: ui/piano-chord-stamp.md §4).
pub fn chord_name(s: &State) -> Option<String> {
    if !s.piano.chord_name {
        return None;
    }
    let ch = piano::channel(s);
    let sel = s.piano.selection(s.pattern(), ch);
    if sel.len() < 2 {
        return None;
    }
    let notes = piano::notes(&s.session);
    let picked: Vec<Note> = sel.iter().filter_map(|&i| notes.get(i).copied()).collect();
    crate::chord_stamp::name_of(&picked)
}

mod controls;
mod frame;
mod grid;
mod lanes;
mod notes;

use controls::{arrow_button, corner_button, toolbar};
pub use frame::paint;
pub(crate) use frame::active_notes;
use grid::{columns, grid, keyboard, overview, ruler, GridPaint};
use lanes::{lane_menu, velocity_panel};
use notes::draw_notes;

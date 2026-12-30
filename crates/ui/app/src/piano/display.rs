// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// "Auto zoom in piano roll" (spec: ui/settings-choices.md "Miscellaneous"): run on every tick and before each frame
/// (`App::follow_settings`); when the window opens (hidden → shown) with the check on, [`auto_zoom`] on its note grid. Returns whether it zoomed. The
/// window shown when a project opens or the program starts is not an opening.
pub fn open_tick(s: &mut State) -> bool {
    let shown = s.shown(crate::app::Win::PianoRoll);
    let was = s.piano.was_shown.replace(shown);
    if !(shown && was == Some(false) && crate::prefs::check(&crate::prefs::AUTO_ZOOM_PIANO)) {
        return false;
    }
    let grid = crate::views::piano::grid_rect(s);
    if grid.w < 1.0 || grid.h < 1.0 {
        return false; // collapsed to its title bar: nothing to fit
    }
    auto_zoom(s, grid);
    true
}

/// Zoom on the pattern and the channel's notes in a note grid `grid`: from bar 1, the pattern's length plus half a
/// bar fills the width (FL: a 2-bar pattern shows 2.49 bars); the rows are the tallest that fit the channel's pitch
/// range plus four spare rows, whole pixels between [`MIN_ROW`] and the default × 1.25, and the range is centred. A
/// channel without notes: C5 centred at [`MIN_ROW`] rows.
pub fn auto_zoom(s: &mut State, grid: Rect) {
    let ppq = f32::from(s.session.project.ppq.max(4));
    let span =
        pattern_length(&s.session, s.pattern()) as f32 + s.session.project.bar_ticks() as f32 / 2.0;
    s.piano.px_per_beat = (grid.w / span * ppq).clamp(6.0, 1600.0);
    let ch = channel(s);
    let keys = notes(&s.session)
        .iter()
        .filter(|n| Some(n.channel) == ch)
        .map(|n| i32::from(n.key));
    let range = keys.clone().min().zip(keys.max());
    s.piano.row_h = match range {
        Some((lo, hi)) => (grid.h / (hi - lo + 1 + 4) as f32)
            .floor()
            .clamp(MIN_ROW, (ROW * 1.25).floor()),
        None => MIN_ROW,
    };
    s.piano.zoom_back = None;
    center_keys(s, grid.h);
}

pub fn clamp_scroll(s: &mut State, view_h: f32) {
    let max = ((TOP_KEY + 1) as f32 * s.piano.row_h - view_h).max(0.0);
    s.piano.scroll_y = s.piano.scroll_y.clamp(0.0, max).round();
    s.piano.scroll_x = s.piano.scroll_x.max(0.0);
}

/// Smallest and largest key row pitch of the vertical zoom (§3a).
pub const MIN_ROW: f32 = 6.0;
pub const MAX_ROW: f32 = 48.0;

/// Ctrl+middle-drag zooms the key rows by [`ROW_ZOOM_STEP`] per [`ROW_ZOOM_PX`] of vertical movement (§3a).
pub const ROW_ZOOM_STEP: f32 = 1.15;
pub const ROW_ZOOM_PX: f32 = 12.0;

/// Vertical zoom: set the key row pitch, keeping the key at window y `y` in place (§3a). Rows stay whole pixels
/// (clamped to [`MIN_ROW`]..[`MAX_ROW`]) so the grid lines stay sharp.
pub fn set_rows(s: &mut State, grid: Rect, y: f32, row: f32) {
    let old = s.piano.row_h;
    let new = row.round().clamp(MIN_ROW, MAX_ROW);
    let at = (y - grid.y).clamp(0.0, grid.h);
    let rows = (at + s.piano.scroll_y) / old;
    s.piano.row_h = new;
    s.piano.scroll_y = rows * new - at;
    clamp_scroll(s, grid.h);
}

/// Time zoom by `notches` wheel notches from zoom `from` (px a beat: the zoom drawn, or where an eased zoom is going,
/// `crate::smooth`) around grid x `x`, which keeps the tick drawn there (§3a).
pub fn zoom_time(s: &mut State, g: &Geom, x: f32, from: f32, notches: f32) {
    let tick = g.tick_at(x);
    let p = &mut s.piano;
    p.px_per_beat = (from * 1.25f32.powf(notches)).clamp(6.0, 1600.0);
    let ppt = p.px_per_beat / f32::from(s.session.project.ppq.max(4));
    p.scroll_x = (tick - (x - g.grid.x) / ppt).max(0.0);
}

/// The grid's light rows from each tick on (spec: ui/piano-scale-highlighting.md §2, §6), as (tick, pitch classes with
/// bit `pc`), the first at tick 0: the Scale highlighting setting, then each key marker of the pattern from its tick.
/// With Note grid highlights off, every row is light.
pub fn highlight_spans(s: &State) -> Vec<(u32, u16)> {
    if !s.piano.highlights {
        return vec![(0, 0xFFF)];
    }
    scale_spans(s)
}

/// The scale's keys from each tick on, as [`highlight_spans`] whether Note grid highlights are on or not: what Snap
/// to scale snaps to (spec: ui/piano-scale-snap.md). Before the first key marker the setting shades (Haze's
/// choice: FL was not measured with a key marker after tick 0 alone).
pub fn scale_spans(s: &State) -> Vec<(u32, u16)> {
    let pat = s.session.project.pattern(s.pattern());
    let setting = s.session.project.scale_highlight.unwrap_or_default();
    let base = setting
        .light_keys()
        .unwrap_or_else(|| automatic(pat.map_or(&[][..], |p| &p.notes)));
    let mut keys: Vec<(u32, u16)> = pat
        .map_or(&[][..], |p| &p.markers)
        .iter()
        .filter_map(|m| Some((m.position, m.light_keys()?)))
        .collect();
    keys.sort_by_key(|&(at, _)| at);
    let mut v = vec![(0, base)];
    for (at, k) in keys {
        match v.last_mut() {
            Some(last) if last.0 == at => last.1 = k,
            _ => v.push((at, k)),
        }
    }
    v
}

/// Automatic's light rows for `notes` (spec: ui/piano-scale-highlighting.md §2): every row for none, else the scale
/// `model::detect_scale` finds (Haze's rule).
pub fn automatic(notes: &[Note]) -> u16 {
    let used = notes.iter().fold(0u16, |m, n| m | 1 << (n.key % 12));
    let first = notes
        .iter()
        .min_by_key(|n| (n.position, n.key))
        .map_or(0, |n| (n.key % 12) as u8);
    model::detect_scale(used, first).map_or(0xFFF, |(i, root)| model::scale_keys(i, root))
}

/// The pitch class the keyboard's root labels sit on (spec: ui/piano-scale-highlighting.md §4).
pub fn label_root(s: &State) -> u8 {
    s.session
        .project
        .scale_highlight
        .unwrap_or_default()
        .label_root()
}

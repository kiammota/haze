// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Canonical scrollbar geometry, high-visibility mode, and painting.

use std::sync::atomic::{AtomicBool, Ordering};

use theme::{Color, Palette};

use crate::{Canvas, Rect};
use super::{State, METRICS};

// ---------------------------------------------------------------- scrolling

/// Scroll thumb geometry: (offset along the track, thumb length).
pub fn thumb(track_len: f32, pos: f32, view: f32, total: f32) -> (f32, f32) {
    let total = total.max(view).max(1.0);
    let max = (total - view).max(0.0);
    let len =
        (view / total * track_len).clamp(METRICS.thumb_min.min(track_len), track_len.max(0.0));
    let off = if max > 0.0 {
        pos.clamp(0.0, max) / max * (track_len - len)
    } else {
        0.0
    };
    (off, len)
}

/// High visibility (the program's General ▸ Display setting; spec: ui/settings-choices.md "Display: PPI ruler, Force
/// refreshes, Thick lines, High visibility"): every scroll bar draws a light thumb and light arrows. The app sets it
/// from its setting before it paints; separately painted windows (plugin editors) follow.
static HIGH_VISIBILITY: AtomicBool = AtomicBool::new(false);

/// Turns high visibility on or off (`HIGH_VISIBILITY`).
pub fn set_high_visibility(on: bool) {
    HIGH_VISIBILITY.store(on, Ordering::Relaxed);
}

/// Whether high visibility is on (`HIGH_VISIBILITY`).
pub fn high_visibility() -> bool {
    HIGH_VISIBILITY.load(Ordering::Relaxed)
}

/// A scroll bar's thumb colour: the look's own, or with `high` (high visibility) a light grey, #b9bfc3 as measured
/// (in the Lemon look the same grey through the look's colour map, a neutral light grey); it lifts on hover / drag.
pub fn scroll_thumb(t: &Palette, st: State, high: bool) -> Color {
    if high {
        return t.s(0xb9bfc3).shade(if st.pressed {
            0.18
        } else if st.hover {
            0.1
        } else {
            0.0
        });
    }
    if st.pressed {
        t.overview.shade(0.18)
    } else if st.hover {
        t.overview.shade(0.12)
    } else {
        t.overview
    }
}

/// A scroll bar's arrow colour with `high` (high visibility): light, #adb3b7 as measured (the look's own light grey
/// in the Lemon look), the bright glyph colour on hover. `None` without it: the look's own arrows.
pub fn scroll_arrow(t: &Palette, st: State, high: bool) -> Option<Color> {
    high.then(|| {
        if st.hover || st.pressed {
            t.glyph
        } else {
            t.s(0xadb3b7)
        }
    })
}

/// Scroll bar: flat track, rounded thumb that lifts on hover / drag (`scroll_thumb`).
#[expect(
    clippy::too_many_arguments,
    reason = "The scrollbar painter takes its track, orientation, scroll range and state."
)]
pub fn scrollbar(
    c: &mut Canvas,
    t: &Palette,
    track: Rect,
    vertical: bool,
    pos: f32,
    view: f32,
    total: f32,
    st: State,
) {
    c.fill_rect(track, t.scrollbar);
    let len = if vertical { track.h } else { track.w };
    let (off, tl) = thumb(len, pos, view, total);
    let r = if vertical {
        Rect::new(track.x + 2.0, track.y + off, track.w - 4.0, tl)
    } else {
        Rect::new(track.x + off, track.y + 2.0, tl, track.h - 4.0)
    };
    c.fill_rrect(
        r,
        2.0_f32.min(r.w / 2.0).min(r.h / 2.0),
        scroll_thumb(t, st, high_visibility()),
    );
}

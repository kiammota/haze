// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Frame control geometry and hit testing.

use super::*;

/// "Bus 3" / "Master", as the title bar names the target.
pub fn track_name(t: u16) -> String {
    if t == 0 {
        "Master".into()
    } else {
        format!("Bus {t}")
    }
}

/// The RANGE box's live part and the TRACK box (window coordinates). Classic: FL's measured places, the PITCH knob
pub fn range_rect(dx: f32) -> Rect {
    Rect::new(470.0 + dx, 35.0, 28.0, 23.0)
}
pub fn track_rect(dx: f32) -> Rect {
    Rect::new(517.0 + dx, 35.0, 41.0, 23.0)
}
/// The whole RANGE box as drawn (runs on under the PITCH knob).
pub fn range_box(dx: f32) -> Rect {
    Rect::new(455.0 + dx, 35.0, 43.0, 23.0)
}

/// Strip controls that do nothing, with their rects: in an effect's window (there is no channel) ON, PAN, VOL, PITCH,
/// RANGE and TRACK.
pub fn strip_off(st: &State, w: f32) -> Vec<(Rect, &'static str)> {
    let dx = w - STRIP_RIGHT;
    let mut v = Vec::new();
    if !st.channel() {
        v.push((Rect::new(340.0 + dx, 38.0, 18.0, 18.0), "Effect on / off"));
        v.push((Rect::new(383.0 + dx - 14.0, 33.0, 28.0, 28.0), "Panning"));
        v.push((Rect::new(417.0 + dx - 14.0, 33.0, 28.0, 28.0), "Volume"));
        v.push((
            Rect::new(455.0 + dx - 14.0, 33.0, 28.0, 28.0),
            "Channel pitch",
        ));
        v.push((range_rect(dx), "Pitch range"));
        v.push((track_rect(dx), "Mixer track number"));
    }
    v
}

/// How far into a resizable frame's bottom-right corner it resizes both ways (logical px).
pub const CORNER: f32 = 16.0;

pub fn parts(st: &State) -> Vec<(Rect, Part)> {
    let (w, h) = st.size();
    let p = presets_rect(st);
    let mut v = Vec::new();
    if max_w(st) > 0.0 {
        v.push((Rect::new(w - 42.0, 7.0, 17.0, 17.0), Part::Maximize));
    }
    if st.resizable() {
        // The corner first (it overlaps both edges); below the title bar, so the close button stays a button.
        v.push((
            Rect::new(w - CORNER, h - CORNER, CORNER, CORNER),
            Part::Edge {
                right: true,
                bottom: true,
            },
        ));
        v.push((
            Rect::new(w - BORDER, TITLE_H, BORDER, h - TITLE_H),
            Part::Edge {
                right: true,
                bottom: false,
            },
        ));
        v.push((
            Rect::new(0.0, h - BORDER, w, BORDER),
            Part::Edge {
                right: false,
                bottom: true,
            },
        ));
    }
    v.extend([
        (Rect::new(w - 23.0, 7.0, 17.0, 17.0), Part::Close),
        (
            Rect::new(w - 42.0 - max_w(st), 7.0, 17.0, 17.0),
            Part::Minimize,
        ),
        (MENU_RECT, Part::Menu),
        (GEAR_RECT, Part::Gear),
        (
            Rect::new(p.right() - 33.0, p.y, 17.0, p.h),
            Part::PresetPrev,
        ),
        (
            Rect::new(p.right() - 16.0, p.y, 16.0, p.h),
            Part::PresetNext,
        ),
        (p, Part::Presets),
    ]);
    if st.strip {
        let dx = w - STRIP_RIGHT;
        for i in 0..=st.pages.len() {
            v.push((tab_rect(i), Part::Tab(i)));
        }
        v.extend(
            strip_off(st, w)
                .into_iter()
                .map(|(r, name)| (r, Part::Off(name))),
        );
        if st.channel() {
            v.push((Rect::new(340.0 + dx, 38.0, 18.0, 18.0), Part::On));
            for (i, x) in [383.0, 417.0, 455.0].into_iter().enumerate() {
                v.push((
                    Rect::new(x + dx - 14.0, 33.0, 28.0, 28.0),
                    Part::Knob(i as u8),
                ));
            }
            v.push((range_rect(dx), Part::Range));
            v.push((track_rect(dx), Part::Track));
        }
    }
    v.push((Rect::new(0.0, 0.0, w, TITLE_H), Part::Caption));
    v
}

pub fn part_at(st: &State, x: f32, y: f32) -> Option<Part> {
    parts(st)
        .into_iter()
        .find(|(r, _)| r.contains(x, y))
        .map(|(_, p)| p)
}

/// A resizable frame's edges (right, bottom) and where they are, for the resize cursors.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn edge_rects(st: &State) -> Vec<(Rect, bool, bool)> {
    parts(st)
        .into_iter()
        .filter_map(|(r, p)| match p {
            Part::Edge { right, bottom } => Some((r, right, bottom)),
            _ => None,
        })
        .collect()
}

pub const KNOBS: [Knob; 3] = [Knob::Pan, Knob::Vol, Knob::Pitch];

/// Cell of strip tab `i` (45 px wide from x 7, inside the strip's outline; the Misc tab is the one after the pages).
pub fn tab_rect(i: usize) -> Rect {
    Rect::new(7.0 + 45.0 * i as f32, TITLE_H + 1.0, 45.0, STRIP_H - 1.0)
}

/// The strip's right-hand controls (ON ... TRACK) are placed for a window this wide and move with its right edge.
pub const STRIP_RIGHT: f32 = 570.0;

/// The title bar's menu arrow and gear (always in the title bar, whether the strip is shown or not).
pub const MENU_RECT: Rect = Rect {
    x: 8.0,
    y: 5.0,
    w: 14.0,
    h: 21.0,
};
pub const GEAR_RECT: Rect = Rect {
    x: 24.0,
    y: 5.0,
    w: 21.0,
    h: 21.0,
};

/// The Presets box: right side of the title bar, left of minimize.
pub fn presets_rect(st: &State) -> Rect {
    Rect::new(
        st.size().0 - 49.0 - max_w(st) - PRESETS_W,
        6.0,
        PRESETS_W,
        19.0,
    )
}

/// The room the maximize button takes in the title bar: a resizable editor's frame has one.
pub fn max_w(st: &State) -> f32 {
    if st.resizable() { 19.0 } else { 0.0 }
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Mixer window (wide layout: strips plus the selected track's slot panel).
// spec: ui/main-window.md §7 (layout), ui/mixer.md (controls, hints, routing look); fader law: audio/gain-laws.md

use std::f32::consts::PI;

use ui::{Color, Font, Glyph, Rect};

use super::{led, resize_zones, window_body, window_buttons, FrameInfo};
use crate::knobs::KnobId;
use crate::app::{Action, Live, State, Ui, Win, TITLE_H};
use crate::meters;
use crate::mixer::{self as mx, MHit};
use crate::icons::{self, Icon};

/// The Wide layout's strip pitch (and the master strip's in every layout).
pub const STRIP_W: f32 = 44.0;

/// An insert strip's pitch in mixer layout `layout` (an index into `mixer::LAYOUTS`; spec: ui/mixer.md §6.4), or
/// `None` for a layout not drawn yet. Only Wide's 44 px was measured; the other widths are Haze's own choice
/// (Wide 2 and Wide 3 progressively wider). A wider strip keeps Wide's controls, centred in the extra room.
pub fn layout_strip_w(layout: u8) -> Option<f32> {
    match layout {
        mx::WIDE => Some(STRIP_W),
        mx::WIDE_2 => Some(52.0),
        mx::WIDE_3 => Some(60.0),
        mx::WIDE_ALT => Some(STRIP_W),
        _ => None,
    }
}

/// Height (unscaled) of the name row under the meter in an "alt" layout (Haze's choice, not measured).
pub const NAME_ROW: f32 = 18.0;

/// Whether mixer layout `layout` puts the track names under the peak meters (the "alt" layouts, spec §6.4).
pub fn names_under(layout: u8) -> bool {
    layout == mx::WIDE_ALT
}

/// The name row under an "alt" layout's meter: from the shortened meter's bottom `y0` to Wide's meter bottom `y1`,
/// across the strip less 2 px each side.
pub fn name_row(left: f32, w: f32, y0: f32, y1: f32) -> Rect {
    Rect::new(left + 2.0, y0 + 2.0, w - 4.0, y1 - y0 - 2.0)
}

/// The insert strips' pitch in the current mixer layout.
pub fn strip_w(s: &State) -> f32 {
    layout_strip_w(s.mixer.layout).unwrap_or(STRIP_W)
}
/// The gap a track's Separator puts before its strip (measured: 6 px).
pub const SEP_W: f32 = 6.0;
/// From the strips' left edge: the master strip's right edge, and the gap after it (and after the left-docked strips).
const MASTER_END: f32 = 88.0;
const MASTER_GAP: f32 = 9.0;

/// Where the inserts' strips are (spec: ui/mixer.md §6.1 "Group, Layout and CPU entries"). Per part (docked left,
/// middle, right) the tracks in track order, each with its x from the part's start and whether a separator's gap is
/// before it; and each part's width. A separator on a part's first strip adds no gap (Haze's choice).
pub struct Docks {
    pub parts: [Vec<(u16, f32, bool)>; 3],
    pub widths: [f32; 3],
    /// The insert strips' pitch (`strip_w`).
    pub w: f32,
}

pub fn docks(s: &State) -> Docks {
    let mut d = Docks { parts: Default::default(), widths: [0.0; 3], w: strip_w(s) };
    for n in 1..=mx::inserts(&s.session) {
        let (dock, sep) = mx::track(&s.session, n)
            .map_or((model::DOCK_MIDDLE, false), |m| (m.dock.min(model::DOCK_RIGHT), m.separator));
        let p = usize::from(dock);
        let gap = sep && !d.parts[p].is_empty();
        if gap {
            d.widths[p] += SEP_W;
        }
        d.parts[p].push((n, d.widths[p], gap));
        d.widths[p] += d.w;
    }
    d
}

/// Width of the right-hand effect slot panel in the Mixer window.
pub const PANEL_W: f32 = 221.0;

/// Strips viewport inside the mixer window rect `r`.
pub fn strips_rect(r: Rect) -> Rect {
    Rect::new(r.x, r.y, (r.w - PANEL_W - 7.0).max(0.0), r.h)
}

/// Geometry of the "+" add-track button `(button_rect, middle_area_right)` from the active mixer layout.
/// Used by rendering, hit-testing, scroll adjustment, and cursor repositioning as the single source of truth.
pub fn add_button_rect(s: &State, docks: &Docks) -> (Rect, f32) {
    let (r, _) = super::frame_rects(s, Win::Mixer, s.win_rect(Win::Mixer));
    let strips = strips_rect(r);
    let area = docks.area(strips);
    let ly = Ly::new(r);
    let px = area.x + docks.widths[1] - s.mixer_scroll + 14.0;
    let pb = Rect::new(px - 9.0, ly.y(HANDLE_0DB) - 9.0, 18.0, 18.0);
    (pb, area.right())
}

/// How far a strip of width `w` moves Wide's controls right (centring them; 0 at Wide).
pub fn inset(w: f32) -> f32 {
    (w - STRIP_W) / 2.0
}

impl Docks {
    /// The scrolling middle part: after the master, the left-docked strips and the gap, up to the right-docked strips.
    pub fn area(&self, strips: Rect) -> Rect {
        let x = strips.x + MASTER_END + MASTER_GAP + self.widths[0];
        Rect::new(x, strips.y, (strips.right() - self.widths[2] - x).max(0.0), strips.h)
    }

    /// Track `n`'s part (0 left, 1 middle, 2 right) and its x from the part's start.
    pub fn place(&self, n: u16) -> Option<(usize, f32)> {
        (0..3).find_map(|p| self.parts[p].iter().find(|e| e.0 == n).map(|e| (p, e.1)))
    }

    /// Track `n`'s strip's left edge (the master's too), the middle part scrolled by `scroll`.
    pub fn x(&self, n: u16, strips: Rect, scroll: f32) -> Option<f32> {
        if n == 0 {
            return Some(strips.x + 44.0);
        }
        let (p, off) = self.place(n)?;
        Some(match p {
            0 => strips.x + MASTER_END + off,
            1 => self.area(strips).x + off - scroll,
            _ => self.area(strips).right() + off,
        })
    }

    /// Whether track `n`'s strip scrolls (the middle part).
    pub fn scrolls(&self, n: u16) -> bool {
        self.place(n).is_some_and(|(p, _)| p == 1)
    }
}

/// A separator's gap before a strip at `left`: a lighter band with darker edges (measured: #282b2d, 1 px #1e2123).
fn separator(ui: &mut Ui, left: f32, top: f32, bottom: f32) {
    let r = Rect::new(left - SEP_W, top, SEP_W, bottom - top);
    ui.c.fill_rect(r, ui.t.s(0x1e2123));
    ui.c.fill_rect(r.inset(1.0), ui.t.s(0x282b2d));
}

/// Fader travel: value units per pixel (handle centre 618 at 0 dB = value 0.8, 970 at value 0).
pub const FADER_PER_PX: f64 = 1.0 / 440.0;
/// Fader change per wheel notch: 4 px of drag. Fitted to the one measurement (spec: ui/mixer.md §4): three notches up
/// from unity read `103%  0.8dB  1.09`, which puts a notch between 0.0088 and 0.0092.
pub const FADER_NOTCH: f64 = 4.0 * FADER_PER_PX;

/// Normalized fader position for exact 0.0 dB (`engine::laws::fader_gain(0.8) == 1.0`).
pub const FADER_DETENT_POS: f64 = 0.8;
/// Distance from 0 dB (normalized fader units, ~8.8 px at 1x scale) where resistance starts.
pub const FADER_DETENT_APPROACH: f64 = 0.020;
/// Entry half-width (~3.5 px at 1x scale) where the fader locks onto exact 0.0 dB.
pub const FADER_DETENT_ENTER: f64 = 0.008;
/// Breakaway half-width (~10.6 px at 1x scale); larger than `FADER_DETENT_ENTER` for hysteresis.
pub const FADER_DETENT_EXIT: f64 = 0.024;
/// Movement sensitivity factor inside the approach band (0..1; lower = firmer feel).
pub const FADER_DETENT_RESISTANCE: f64 = 0.25;

/// Applies a mechanical-style 0.0 dB detent with hysteresis during fader drags.
/// Acts purely in the UI interaction layer without altering `engine::laws::fader_gain`.
pub fn fader_detent(raw: f64, latched: &mut bool) -> f64 {
    let raw = raw.clamp(0.0, 1.0);
    let d = raw - FADER_DETENT_POS;
    let ad = d.abs();
    if *latched {
        if ad <= FADER_DETENT_EXIT {
            return FADER_DETENT_POS;
        }
        *latched = false;
        return (FADER_DETENT_POS + d.signum() * (ad - FADER_DETENT_EXIT)).clamp(0.0, 1.0);
    }
    if ad <= FADER_DETENT_ENTER {
        *latched = true;
        return FADER_DETENT_POS;
    }
    if ad < FADER_DETENT_APPROACH {
        let t = (ad - FADER_DETENT_ENTER) / (FADER_DETENT_APPROACH - FADER_DETENT_ENTER);
        let factor = FADER_DETENT_RESISTANCE + (1.0 - FADER_DETENT_RESISTANCE) * t;
        return (FADER_DETENT_POS + d.signum() * ad * factor).clamp(0.0, 1.0);
    }
    raw
}

// Vertical layout at the default 1080p window (spec §7): absolute y for a window top of 83;
// bottom-anchored values are offsets from the window bottom.
const HEAD_Y0: f32 = 107.0; // header numbers row
const HEAD_Y1: f32 = 127.0;
const METER_Y0: f32 = 130.0;
const METER_Y1: f32 = 453.0;
const PANEL_Y0: f32 = 128.0; // dark head panel behind meter, name, LED, pan
const PANEL_Y1: f32 = 508.0;
const LED_Y: f32 = 467.0;
const PAN_Y: f32 = 496.5;
const SEP_Y: f32 = 527.0;
const SWAP_Y: f32 = 545.0;
const RING_Y: f32 = 563.0;
const TRACK_Y0: f32 = 525.0;
const HANDLE_0DB: f32 = 618.0; // handle centre at 0 dB (value 0.8)

/// dB marks of the level scale and their measured y positions (number centres).
const SCALE: [(&str, f32); 17] = [
    ("3", 181.0),
    ("0", 241.0),
    ("3", 301.0),
    ("6", 360.0),
    ("9", 419.0),
    ("12", 479.0),
    ("15", 535.0),
    ("18", 588.0),
    ("21", 639.0),
    ("24", 686.0),
    ("27", 728.0),
    ("30", 766.0),
    ("33", 799.0),
    ("36", 826.0),
    ("39", 848.0),
    ("42", 866.0),
    ("45", 880.0),
];

/// The "C" column's marks as (label, reference y), top down: the default scale's `SCALE`, its first mark the "+3"; with
/// `alt` ("Alternate meter scale") 0, 3 … 30 at the heights the default law puts the levels `meters::ALTERNATE` maps
/// them to, with no +3 (spec: ui/settings-choices.md "Miscellaneous: seven more checks, Default template and Startup
/// project").
pub fn scale_marks(alt: bool, floor: f32) -> Vec<(&'static str, f32)> {
    if !alt {
        return SCALE.to_vec();
    }
    SCALE[1..].iter().zip(meters::ALTERNATE).map(|(&(m, _), (_, d))| (m, meters::law_y(d, floor, false))).collect()
}

/// Height of the mixer window the absolute y values above were measured at (1080p workspace).
const REF_H: f32 = 997.0;
/// Reference y of the window top.
const REF_TOP: f32 = 83.0;
/// Height of the parts that do not scale: header, head-panel controls and the bottom controls.
const FIXED_H: f32 = 218.0;

/// How much the mixer's stretchy parts (meter, level scale, fader) are scaled at window `r`:
/// 1 at the measured height; the rest of the strip keeps its size.
pub fn scale(r: Rect) -> f32 {
    ((r.h - FIXED_H) / (REF_H - FIXED_H)).max(0.2)
}

/// Maps the measured (absolute, window top 83) y values to the window `r`: the meter (130-453) and
/// the fader (525-981) scale, the controls between them and below them keep their size.
struct Ly {
    top: f32,
    k: f32,
}

impl Ly {
    fn new(r: Rect) -> Ly {
        Ly { top: r.y, k: scale(r) }
    }

    fn y(&self, abs: f32) -> f32 {
        let (m0, m1, f0, f1) = (130.0 - REF_TOP, 453.0 - REF_TOP, 525.0 - REF_TOP, 981.0 - REF_TOP);
        let ry = abs - REF_TOP;
        let k = self.k;
        let y = if ry < m0 {
            ry
        } else if ry < m1 {
            m0 + (ry - m0) * k
        } else if ry < f0 {
            m0 + (m1 - m0) * k + (ry - m1)
        } else if ry < f1 {
            m0 + (m1 - m0) * k + (f0 - m1) + (ry - f0) * k
        } else {
            m0 + (m1 - m0) * k + (f0 - m1) + (f1 - f0) * k + (ry - f1)
        };
        self.top + y
    }
}

pub fn fader_db_text(v: f64) -> String {
    let gain = engine::laws::fader_gain(v);
    if gain <= 0.0 { "-inf dB".into() } else { format!("{:+.1} dB", 20.0 * gain.log10()) }
}

fn fader_db_compact(v: f64) -> Option<String> {
    let gain = engine::laws::fader_gain(v);
    if gain <= 0.0 {
        Some("-inf".into())
    } else {
        let db = 20.0 * gain.log10();
        if db.abs() < 0.05 { None } else { Some(format!("{db:+.1}")) }
    }
}

/// Inverse of `dsp::mixer::eq_frequency`: maps Hz (10..16000) to normalized 0..1 graph x.
fn eq_freq_pos(hz: f32) -> f32 {
    let t = ((hz - 10.0) / 159.9).max(0.0) + 1.0;
    (t.ln() / 101f32.ln()).clamp(0.0, 1.0)
}

mod controls;
mod frame;
mod meter_view;
mod slots;
mod strip;
#[cfg(test)]
mod tests;

pub use controls::chevron;
use controls::{down_arrow, fader_handle, fader_marks, mixer_knob, send_knob};
pub use frame::paint;
use meter_view::{meter_bar, wave};
use slots::slot_panel;
use strip::strip;

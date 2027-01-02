// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Mixer window (wide layout: strips plus the selected track's slot panel).
// spec: ui/main-window.md §7 (layout), ui/mixer.md (controls, hints, routing look); fader law: audio/gain-laws.md

use ui::{Color, Font, Glyph, Rect};

use super::{led, resize_zones, window_body, window_buttons, FrameInfo};
use crate::knobs::KnobId;
use crate::app::{Action, Live, State, Ui, Win, TITLE_H};
use crate::meters;
use crate::mixer::{self as mx, MHit};
use crate::icons::{self, Icon};

/// The Wide layout's strip pitch (and the master strip's in every layout).
pub const STRIP_W: f32 = 66.0;
/// Neutral space on each side of a strip, inside its pitch.
pub const STRIP_INSET: f32 = 3.0;

/// An insert strip's pitch in mixer layout `layout` (an index into `mixer::LAYOUTS`; spec: ui/mixer.md §6.4), or
/// `None` for a layout not drawn yet. Wider layouts keep the same controls centred in the extra room.
pub fn layout_strip_w(layout: u8) -> Option<f32> {
    match layout {
        mx::WIDE => Some(STRIP_W),
        mx::WIDE_2 => Some(74.0),
        mx::WIDE_3 => Some(82.0),
        mx::WIDE_ALT => Some(STRIP_W),
        _ => None,
    }
}

/// The alternate layout places the meter to the left of the fader.
pub fn meter_left(layout: u8) -> bool {
    layout == mx::WIDE_ALT
}

/// The insert strips' pitch in the current mixer layout.
pub fn strip_w(s: &State) -> f32 {
    layout_strip_w(s.mixer.layout).unwrap_or(STRIP_W)
}
/// The gap a track's Separator puts before its strip (measured: 6 px).
pub const SEP_W: f32 = 6.0;
/// The master strip's position and right edge, followed by the gap after the left-docked strips.
const MASTER_X: f32 = 44.0;
const MASTER_END: f32 = MASTER_X + STRIP_W;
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
    let mut d = Docks {
        parts: Default::default(),
        widths: [0.0; 3],
        w: strip_w(s),
    };
    for n in 1..=mx::inserts(&s.session) {
        let (dock, sep) = mx::track(&s.session, n).map_or((model::DOCK_MIDDLE, false), |m| {
            (m.dock.min(model::DOCK_RIGHT), m.separator)
        });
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
    let px = area.x + docks.widths[1] - s.mixer_scroll + docks.w / 2.0;
    let pb = Rect::new(
        px - 9.0,
        FaderScale::new(s).y(&ly, FADER_DETENT_POS) - 9.0,
        18.0,
        18.0,
    );
    (pb, area.right())
}

/// How far a strip of width `w` moves Wide's controls right (centring them; 0 at Wide).
pub fn inset(w: f32) -> f32 {
    (w - STRIP_W) / 2.0
}

impl Docks {
    /// The scrolling middle part: after the master, the left-docked strips and the gap, up to the right-docked strips.
    pub fn area(&self, strips: Rect) -> Rect {
        let fixed_start = (strips.x + MASTER_END).min(strips.right());
        let right_start = (strips.right() - self.widths[2]).max(fixed_start);
        let x = (fixed_start + MASTER_GAP + self.widths[0]).min(right_start);
        Rect::new(x, strips.y, right_start - x, strips.h)
    }

    /// Track `n`'s part (0 left, 1 middle, 2 right) and its x from the part's start.
    pub fn place(&self, n: u16) -> Option<(usize, f32)> {
        (0..3).find_map(|p| self.parts[p].iter().find(|e| e.0 == n).map(|e| (p, e.1)))
    }

    /// Track `n`'s strip's left edge (the master's too), the middle part scrolled by `scroll`.
    pub fn x(&self, n: u16, strips: Rect, scroll: f32) -> Option<f32> {
        if n == 0 {
            return Some(strips.x + MASTER_X);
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
    ui.c.fill_rect(r, ui.t.splitter_dark);
    ui.c.fill_rect(r.inset(1.0), ui.t.splitter);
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

// Fixed rows surround the shared fader and meter area.
const HEADER_TOP: f32 = 24.0;
const HEADER_H: f32 = 26.0;
const LEVEL_TOP: f32 = 141.0;
const COMPACT_LEVEL_TOP: f32 = 102.0;
const PAN_READOUT_TOP: f32 = 100.0;
const DB_READOUT_TOP: f32 = 118.0;
const PAN_READOUT_H: f32 = 16.0;
const DB_READOUT_H: f32 = 18.0;
const FOOTER_H: f32 = 80.0;
/// Peak readout, stereo separation and channel switches below the fader.
const CHANNEL_CONTROLS_H: f32 = 85.0;
const MIN_LEVEL_H: f32 = 24.0;
pub(crate) const MIN_STRIP_H: f32 = COMPACT_LEVEL_TOP + MIN_LEVEL_H + CHANNEL_CONTROLS_H + FOOTER_H;
const HANDLE_MARGIN: f32 = 16.0;

/// The shared fader and meter travel, inset to leave room for the handle.
pub(crate) fn level_scale(levels: Rect) -> Rect {
    let margin = HANDLE_MARGIN.min(levels.h / 3.0);
    Rect::new(0.0, levels.y + margin, 0.0, levels.h - 2.0 * margin)
}
const SCALE_LABEL_H: f32 = 14.0;

/// Labelled ticks on the two supported meter scales.
fn scale_marks(alternate: bool) -> &'static [(&'static str, f32)] {
    if alternate {
        &[
            ("0 dB", 0.0),
            ("-3", -3.0),
            ("-6", -6.0),
            ("-9", -9.0),
            ("-12", -12.0),
            ("-15", -15.0),
            ("-18", -18.0),
            ("-21", -21.0),
            ("-24", -24.0),
            ("-27", -27.0),
            ("-30", -30.0),
        ]
    } else {
        &[
            ("+3", 3.0),
            ("0 dB", 0.0),
            ("-3", -3.0),
            ("-6", -6.0),
            ("-9", -9.0),
            ("-12", -12.0),
            ("-15", -15.0),
            ("-18", -18.0),
            ("-21", -21.0),
            ("-24", -24.0),
            ("-27", -27.0),
            ("-30", -30.0),
            ("-33", -33.0),
            ("-36", -36.0),
            ("-39", -39.0),
            ("-42", -42.0),
            ("-45", -45.0),
        ]
    }
}

/// Keep unity visible even when neighbouring labels must be omitted.
fn scale_labels(
    scale: Rect,
    floor: f32,
    alternate: bool,
) -> impl Iterator<Item = (&'static str, f32)> {
    let unity_y = level_y(scale, 0.0, floor, alternate);
    let mut last_y = f32::NEG_INFINITY;
    scale_marks(alternate)
        .iter()
        .filter_map(move |&(label, db)| {
            if db != 0.0 && db < floor {
                return None;
            }
            let y = level_y(scale, db, floor, alternate);
            if db != 0.0 && ((y - unity_y).abs() < SCALE_LABEL_H || y - last_y < SCALE_LABEL_H) {
                return None;
            }
            last_y = y;
            Some((label, y))
        })
}

struct Ly {
    top: f32,
    bottom: f32,
}

impl Ly {
    fn new(r: Rect) -> Self {
        Self {
            top: r.y,
            bottom: r.bottom(),
        }
    }

    fn compact(&self) -> bool {
        self.bottom - self.top < 365.0
    }

    fn header(&self, left: f32, width: f32) -> Rect {
        Rect::new(left, self.top + HEADER_TOP, width, HEADER_H)
    }

    fn pan_readout(&self, left: f32, width: f32) -> Rect {
        Rect::new(
            left + 2.0,
            self.top + PAN_READOUT_TOP,
            (width - 4.0).max(0.0),
            PAN_READOUT_H,
        )
    }

    fn db_readout(&self, left: f32, width: f32) -> Rect {
        let top = self.levels().y - (LEVEL_TOP - DB_READOUT_TOP);
        Rect::new(left + 2.0, top, (width - 4.0).max(0.0), DB_READOUT_H)
    }

    fn levels(&self) -> Rect {
        let top = self.top
            + if self.compact() {
                COMPACT_LEVEL_TOP
            } else {
                LEVEL_TOP
            };
        let bottom = self.bottom - FOOTER_H - CHANNEL_CONTROLS_H;
        Rect::new(0.0, top, 0.0, (bottom - top).max(0.0))
    }

    /// Leave room for the fader cap at both ends of the shared meter scale.
    fn level_scale(&self) -> Rect {
        level_scale(self.levels())
    }

    fn travel(&self) -> f32 {
        self.level_scale().h.max(1.0)
    }
}

/// The fader follows the same dB scale as the meter, including the alternate scale setting.
#[derive(Clone, Copy)]
struct FaderScale {
    floor: f32,
    alternate: bool,
}

impl FaderScale {
    fn new(s: &State) -> Self {
        Self {
            floor: s.mixer.meter_cfg.v[meters::k::FLOOR_DB],
            alternate: crate::prefs::check(&crate::prefs::ALTERNATE_METER_SCALE),
        }
    }

    fn y(self, ly: &Ly, value: f64) -> f32 {
        let gain = engine::laws::fader_gain(value);
        let db = if gain > 0.0 {
            (20.0 * gain.log10()) as f32
        } else {
            self.floor
        };
        level_y(ly.level_scale(), db, self.floor, self.alternate)
    }

    fn dragged(self, ly: &Ly, value: f64, delta_y: f32) -> f64 {
        let levels = ly.level_scale();
        let y = self.y(ly, value) + delta_y;
        let bottom = levels.bottom();
        let top = levels.y;
        if y >= bottom {
            return f64::from((bottom - y) / ly.travel());
        }
        if y <= top {
            return 1.0 + f64::from((top - y) / ly.travel());
        }
        let max_db = (20.0 * engine::laws::fader_gain(1.0).log10()) as f32;
        let db = meters::db_at(
            (levels.bottom() - y) / levels.h.max(1.0),
            self.floor,
            self.alternate,
        );
        engine::laws::fader_of_gain(10.0_f64.powf(f64::from(db.min(max_db)) / 20.0))
    }
}

/// Convert pointer movement through the displayed dB scale back to the audio fader law.
pub fn fader_drag_value(s: &State, value: f64, delta_y: f32, rate: f64) -> f64 {
    let (r, _) = super::frame_rects(s, Win::Mixer, s.win_rect(Win::Mixer));
    let mapped = FaderScale::new(s).dragged(&Ly::new(r), value, delta_y);
    (value + (mapped - value) * rate).clamp(0.0, 1.0)
}

/// Include the entire readout and the control's painted edges in a partial repaint.
pub fn control_damage(action: &Action, hit: Rect) -> Rect {
    let readout = match action {
        Action::Knob(KnobId::MixPan(_)) => {
            Rect::new(hit.cx() - 41.0, hit.bottom() + 1.0, 82.0, PAN_READOUT_H)
        }
        Action::Fader(_) => {
            // The fader sits 10 px off the strip centre in either layout.
            Rect::new(
                hit.cx() - 52.0,
                hit.y - (LEVEL_TOP - DB_READOUT_TOP),
                104.0,
                DB_READOUT_H,
            )
        }
        _ => return hit.outset(6.0),
    };
    hit.outset(5.0).union(&readout.outset(2.0))
}

/// The fader's handle-center travel in logical pixels, shared with drag interaction.
pub fn fader_travel(s: &State) -> f32 {
    let (r, _) = super::frame_rects(s, Win::Mixer, s.win_rect(Win::Mixer));
    Ly::new(r).travel()
}

pub fn fader_db_text(v: f64) -> String {
    let gain = engine::laws::fader_gain(v);
    if gain <= 0.0 {
        "—".into()
    } else {
        format!("{:+.1} dB", 20.0 * gain.log10())
    }
}

/// The fixed readout is empty at unity unless the fader is held.
fn fader_readout(v: f64, held: bool) -> Option<String> {
    let gain = engine::laws::fader_gain(v);
    if gain <= 0.0 {
        return Some("—".into());
    }
    let db = 20.0 * gain.log10();
    let rounded = (db * 10.0).round() / 10.0;
    if rounded == 0.0 {
        held.then(|| "0.0 dB".into())
    } else {
        Some(format!("{rounded:+.1} dB"))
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
use controls::{send_arrow, send_knob, source_socket};
pub use frame::paint;
use meter_view::{meter_bar, meter_grid, wave};
use slots::slot_panel;
use strip::{level_y, strip};

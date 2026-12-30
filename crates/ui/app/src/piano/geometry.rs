// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Default grid row pitch: 17 px of fill plus a 1 px separator (§3); the vertical zoom changes it (§3a).
pub const ROW: f32 = 18.0;
/// Highest key (B10); the lowest is 0 (C0) (§3).
pub const TOP_KEY: i32 = 131;
/// Distance from the keyboard's left edge to the note grid.
pub const KEYBOARD_OFFSET: f32 = 73.0;
/// Width of the black keys, measured from the keyboard's left edge.
pub const BLACK_KEY_WIDTH: f32 = 45.0;
/// Minimum width of a note on screen, in logical pixels.
pub(super) const NOTE_MIN_WIDTH: f32 = 3.0;

pub fn is_black_key(key: i32) -> bool {
    matches!(key.rem_euclid(12), 1 | 3 | 6 | 8 | 10)
}

/// Mapping between grid pixels and ticks / keys for one frame.
pub struct Geom {
    pub grid: Rect,
    pub ppt: f32,
    pub scroll_x: f32,
    pub scroll_y: f32,
    /// Key row pitch in pixels (§3a).
    pub row: f32,
    pub step: u32,
    /// Beat and bar of the pattern's grid at its start.
    pub beat: u32,
    pub bar: u32,
    /// The pattern's own bar grid, `(start, bar, beat)` per time-signature region (`Project::pattern_bars`): its
    /// time-signature markers set its bars and beats (3/8: a bar every 6 steps, spec: ui/pattern-time-signature.md §2).
    pub bars: Vec<(u32, u32, u32)>,
}

impl Geom {
    pub fn new(s: &State, grid: Rect) -> Geom {
        let ppq = u32::from(s.session.project.ppq.max(4));
        // A beat is the signature's note value: a quarter in 4/4, an eighth in 3/8.
        let bars: Vec<(u32, u32, u32)> = s
            .session
            .project
            .pattern_bars(s.pattern())
            .into_iter()
            .map(|(start, bar, (num, _))| (start, bar, (bar / u32::from(num.max(1))).max(1)))
            .collect();
        Geom {
            grid,
            ppt: s.piano.px_per_beat / ppq as f32,
            scroll_x: s.piano.scroll_x,
            scroll_y: s.piano.scroll_y,
            row: s.piano.row_h,
            step: ppq / 4,
            beat: bars[0].2,
            bar: bars[0].1,
            bars,
        }
    }

    /// Whether `tick` is on a bar line and on a beat line of the pattern's grid.
    pub fn line_at(&self, tick: u32) -> (bool, bool) {
        let &(start, bar, beat) = self
            .bars
            .iter()
            .rev()
            .find(|r| r.0 <= tick)
            .unwrap_or(&self.bars[0]);
        let d = tick.saturating_sub(start);
        (d % bar == 0, d % beat == 0)
    }

    /// Start, end and beat length of the bar containing a tick, including shortened signature bars.
    pub fn bar_at(&self, tick: u32) -> (u32, u32, u32) {
        let i = self.bars.partition_point(|r| r.0 <= tick).saturating_sub(1);
        let (start, bar, beat) = self.bars[i];
        let bar = bar.max(1);
        let at = start.saturating_add(tick.saturating_sub(start) / bar * bar);
        let end = self
            .bars
            .get(i + 1)
            .map_or(at.saturating_add(bar), |n| at.saturating_add(bar).min(n.0));
        (at, end.max(at.saturating_add(1)), beat.max(1))
    }

    /// 0-based bar index of `tick` on the pattern's bar grid.
    pub fn bar_index(&self, tick: u32) -> u32 {
        let mut count = 0u32;
        for (i, &(start, bar, _)) in self.bars.iter().enumerate() {
            let bar = bar.max(1);
            let next = self.bars.get(i + 1).map_or(u32::MAX, |r| r.0);
            if tick < next {
                return count + tick.saturating_sub(start) / bar;
            }
            let span = next.saturating_sub(start);
            count = count.saturating_add(span.div_ceil(bar));
        }
        count
    }

    /// The bar lines before `end` ticks, with their bar numbers from 1.
    pub fn bar_lines(&self, end: f32) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        for (i, &(start, bar, _)) in self.bars.iter().enumerate() {
            let next = self.bars.get(i + 1).map_or(u32::MAX, |r| r.0);
            let mut t = start;
            while t < next && (t as f32) < end {
                out.push((t, out.len() as u32 + 1));
                t = t.saturating_add(bar);
            }
        }
        out
    }

    pub fn x_of(&self, tick: f32) -> f32 {
        self.grid.x + (tick - self.scroll_x) * self.ppt
    }

    pub fn tick_at(&self, x: f32) -> f32 {
        self.scroll_x + (x - self.grid.x) / self.ppt
    }

    /// Top of `key`'s row (`row - 1` px of fill, then the separator).
    pub fn y_of(&self, key: i32) -> f32 {
        self.grid.y + (TOP_KEY - key) as f32 * self.row - self.scroll_y
    }

    pub fn key_at(&self, y: f32) -> i32 {
        TOP_KEY - ((y - self.grid.y + self.scroll_y) / self.row).floor() as i32
    }

    /// The key under the pointer on the keyboard. Beyond the black keys, each half of a
    /// black-key row belongs to the neighboring white key.
    pub fn keyboard_key_at(&self, x: f32, y: f32) -> i32 {
        let key = self.key_at(y);
        let black_end = self.grid.x - KEYBOARD_OFFSET + BLACK_KEY_WIDTH;
        let key = if is_black_key(key) && x >= black_end {
            if y < self.y_of(key) + self.row / 2.0 {
                key + 1
            } else {
                key - 1
            }
        } else {
            key
        };
        key.clamp(0, TOP_KEY)
    }

    /// Velocity increases toward the visible tip of the key being played.
    pub fn keyboard_velocity(&self, x: f32, key: i32) -> u8 {
        let left = self.grid.x - KEYBOARD_OFFSET;
        let width = if is_black_key(key) {
            BLACK_KEY_WIDTH
        } else {
            KEYBOARD_OFFSET
        };
        (1.0 + 126.0 * ((x - left) / width).clamp(0.0, 1.0)).round() as u8
    }

    /// Vertical extent of a white key, including its shoulders next to the black keys.
    pub fn white_key_span(&self, key: i32) -> (f32, f32) {
        let y = self.y_of(key);
        let top = y - if is_black_key(key + 1) {
            self.row / 2.0
        } else {
            0.0
        };
        let bottom = y
            + self.row
            + if is_black_key(key - 1) {
                self.row / 2.0
            } else {
                0.0
            };
        (top, bottom)
    }

    /// Where `y` is in its key row: 0 at the bottom edge, 1 at the top (Snap to scale, spec: ui/piano-scale-snap.md §2).
    pub fn key_frac(&self, y: f32) -> f32 {
        let r = (y - self.grid.y + self.scroll_y) / self.row;
        1.0 - (r - r.floor())
    }

    /// Keys with at least one visible pixel, lowest first.
    pub fn visible_keys(&self) -> (i32, i32) {
        let hi = self.key_at(self.grid.y).min(TOP_KEY);
        let lo = self.key_at(self.grid.bottom() - 0.01).max(0);
        (lo, hi)
    }

    /// The note fills its own pitch row, leaving the lower grid separator visible.
    pub fn note_rect(&self, n: &Note) -> Option<Rect> {
        let key = i32::from(n.key);
        if key > TOP_KEY {
            return None;
        }
        let len = if n.length == 0 { self.step } else { n.length };
        let x = self.x_of(n.position as f32);
        let w = (len as f32 * self.ppt).max(NOTE_MIN_WIDTH);
        Some(Rect::new(x, self.y_of(key), w, (self.row - 1.0).max(1.0)))
    }
}

/// What the event panel edits (spec: ui/piano-roll.md §7a, §7b). The first seven are note properties, the
/// last three edit the pattern's channel control points.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lane {
    Velocity,
    Pan,
    Release,
    Cutoff,
    Resonance,
    FinePitch,
    Repeat,
    ChanPan,
    ChanVolume,
    ChanPitch,
}

/// Cents spanned by the full height of the channel pitch lane (1.64 cents per pixel over 294 px; §7b).
pub(super) const PITCH_SPAN: f32 = 482.0;
/// The pitch lane scrolls over ±4800 cents; an arrow click moves its window by 455 cents (§7b).
pub const PITCH_RANGE: i32 = 4800;
pub const PITCH_STEP: i32 = 455;

/// Window centre limits: the window may not leave the range.
pub fn clamp_pitch_center(c: i32) -> i32 {
    let half = (PITCH_SPAN / 2.0) as i32;
    c.clamp(-(PITCH_RANGE - half), PITCH_RANGE - half)
}
/// Stored value of the top of the channel volume / pan lanes (§7b).
pub(super) const CTRL_MAX: i32 = 12800;

impl Lane {
    /// Menu order: note properties (the first `NOTE_LANES`), then channel controls.
    pub const ALL: [Lane; 10] = [
        Lane::Pan,
        Lane::Velocity,
        Lane::Release,
        Lane::Cutoff,
        Lane::Resonance,
        Lane::FinePitch,
        Lane::Repeat,
        Lane::ChanPan,
        Lane::ChanVolume,
        Lane::ChanPitch,
    ];
    pub const NOTE_LANES: usize = 7;
    /// Dimmed name over the panel.
    pub fn name(self) -> &'static str {
        match self {
            Lane::Velocity => "Velocity",
            Lane::Pan => "Pan",
            Lane::Release => "Release",
            Lane::Cutoff => "Filter cutoff",
            Lane::Resonance => "Filter resonance",
            Lane::FinePitch => "Fine pitch",
            Lane::Repeat => "Repeat",
            Lane::ChanPan => "Channel panning",
            Lane::ChanVolume => "Channel volume",
            Lane::ChanPitch => "Channel pitch",
        }
    }
    /// Entry in the Control menu.
    pub fn menu_name(self) -> &'static str {
        match self {
            Lane::Velocity => "Note velocity",
            Lane::Pan => "Note pan",
            Lane::Release => "Note release",
            Lane::Cutoff => "Note filter cutoff frequency",
            Lane::Resonance => "Note filter resonance (Q)",
            Lane::FinePitch => "Note fine pitch",
            Lane::Repeat => "Note repeat",
            Lane::ChanPan => "Channel panning",
            Lane::ChanVolume => "Channel volume",
            Lane::ChanPitch => "Channel pitch",
        }
    }
    /// Edits control points of the channel instead of note properties.
    pub fn is_channel(self) -> bool {
        matches!(self, Lane::ChanPan | Lane::ChanVolume | Lane::ChanPitch)
    }
    /// Parameter id of a channel lane in event 223 (spec: flp/events/patterns.md).
    pub fn param(self) -> Option<u16> {
        match self {
            Lane::ChanVolume => Some(ControlPoint::VOLUME),
            Lane::ChanPan => Some(ControlPoint::PAN),
            Lane::ChanPitch => Some(ControlPoint::PITCH),
            _ => None,
        }
    }
    pub fn get(self, n: &Note) -> u8 {
        match self {
            Lane::Velocity => n.velocity,
            Lane::Pan => n.pan,
            Lane::Release => n.release,
            Lane::Cutoff => n.mod_x,
            Lane::Resonance => n.mod_y,
            Lane::FinePitch => n.fine_pitch,
            Lane::Repeat => n.repeat,
            _ => 0,
        }
    }
    pub fn set(self, n: &mut Note, v: u8) {
        match self {
            Lane::Velocity => n.velocity = v,
            Lane::Pan => n.pan = v,
            Lane::Release => n.release = v,
            Lane::Cutoff => n.mod_x = v,
            Lane::Resonance => n.mod_y = v,
            Lane::FinePitch => n.fine_pitch = v,
            Lane::Repeat => n.repeat = v,
            _ => {}
        }
    }
    /// Value at the top of the panel: the property's full scale.
    pub fn scale(self) -> f32 {
        match self {
            Lane::Velocity | Lane::Pan | Lane::Release => 128.0,
            Lane::Cutoff | Lane::Resonance => 256.0,
            Lane::FinePitch => 240.0,
            Lane::Repeat => 14.0,
            _ => 1.0,
        }
    }
    pub fn max(self) -> f32 {
        self.scale().min(255.0)
    }
    /// Bipolar lanes draw their stem from the centre line.
    pub fn center(self) -> Option<u8> {
        match self {
            Lane::Pan => Some(64),
            Lane::Cutoff | Lane::Resonance => Some(128),
            Lane::FinePitch => Some(120),
            _ => None,
        }
    }
    pub fn y_of(self, panel: Rect, v: u8) -> f32 {
        panel.bottom() - f32::from(v) / self.scale() * panel.h
    }
    pub fn value_at(self, panel: Rect, y: f32) -> u8 {
        ((panel.bottom() - y) / panel.h * self.scale())
            .round()
            .clamp(0.0, self.max()) as u8
    }
    /// Channel lanes: the stored value at height `y` (volume, pan 0..=12800; pitch in cents).
    pub fn control_at(self, panel: Rect, y: f32, center: i32) -> i32 {
        match self {
            Lane::ChanPitch => {
                let v = center as f32 + (panel.y + panel.h / 2.0 - y) / panel.h * PITCH_SPAN;
                v.round().clamp(-(PITCH_RANGE as f32), PITCH_RANGE as f32) as i32
            }
            _ => ((panel.bottom() - y) / panel.h * CTRL_MAX as f32)
                .round()
                .clamp(0.0, CTRL_MAX as f32) as i32,
        }
    }
    /// Height of a stored channel-lane value.
    pub fn control_y(self, panel: Rect, v: i32, center: i32) -> f32 {
        match self {
            Lane::ChanPitch => panel.y + panel.h / 2.0 - (v - center) as f32 / PITCH_SPAN * panel.h,
            _ => panel.bottom() - v as f32 / CTRL_MAX as f32 * panel.h,
        }
    }
    /// Where the bars of a channel lane start: the bottom for volume, the middle line for pan, the zero
    /// line (possibly scrolled out of view) for pitch.
    pub fn control_base(self, panel: Rect, center: i32) -> f32 {
        match self {
            Lane::ChanVolume => panel.bottom(),
            Lane::ChanPitch => self.control_y(panel, 0, center),
            _ => panel.y + panel.h / 2.0,
        }
    }
}

/// Top of a velocity lollipop: `velocity / 128` of the panel height (§7).
pub fn velocity_y(panel: Rect, velocity: u8) -> f32 {
    panel.bottom() - f32::from(velocity) / 128.0 * panel.h
}

#[cfg(test)]
mod keyboard_tests {
    use super::*;

    #[test]
    fn velocity_reaches_full_scale_at_each_key_tip() {
        let app = crate::app::App::new(None);
        let g = Geom::new(&app.state, Rect::new(100.0, 40.0, 800.0, 500.0));
        let left = g.grid.x - KEYBOARD_OFFSET;
        for (key, width) in [(60, KEYBOARD_OFFSET), (61, BLACK_KEY_WIDTH)] {
            assert_eq!(g.keyboard_velocity(left, key), 1);
            assert_eq!(g.keyboard_velocity(left + width, key), 127);
            assert!(
                g.keyboard_velocity(left + width * 0.75, key)
                    > g.keyboard_velocity(left + width * 0.25, key)
            );
        }
    }

    #[test]
    fn keyboard_hit_testing_matches_white_shoulders_at_each_zoom() {
        let mut app = crate::app::App::new(None);
        let grid = Rect::new(100.0, 40.0, 800.0, 500.0);
        for row in [6.0, 10.0, 18.0, 30.0, 48.0] {
            app.state.piano.row_h = row;
            app.state.piano.scroll_y = 17.0;
            let g = Geom::new(&app.state, grid);
            let left = grid.x - KEYBOARD_OFFSET;
            let right = left + BLACK_KEY_WIDTH + 1.0;
            for key in 1..TOP_KEY {
                let y = g.y_of(key);
                if is_black_key(key) {
                    assert_eq!(g.keyboard_key_at(left + 4.0, y + row * 0.25), key);
                    assert_eq!(g.keyboard_key_at(right, y + row * 0.25), key + 1);
                    assert_eq!(g.keyboard_key_at(right, y + row * 0.75), key - 1);
                    let (lower_top, _) = g.white_key_span(key - 1);
                    let (_, upper_bottom) = g.white_key_span(key + 1);
                    assert_eq!(lower_top, upper_bottom);
                    assert_eq!(lower_top, y + row / 2.0);
                } else {
                    assert_eq!(g.keyboard_key_at(right, y + row / 2.0), key);
                }
            }
        }
    }
}

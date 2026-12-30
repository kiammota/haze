// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Arpeggiator and clip sequencer editor. Step selection is local to the
//! editor; every sound setting is a host-automatable parameter.

use plugkit::vals::Vals;
use theme::Palette;
use ui::{Canvas, Font, Rect};

use super::{Control, ControlKind};
use crate::sequencer::{Mode, DIRECTIONS, DIVISIONS, MODES, STEPS};

macro_rules! step_ids {
    ($prefix:literal) => {
        [
            concat!($prefix, "_on"),
            concat!($prefix, "_pitch"),
            concat!($prefix, "_velocity"),
            concat!($prefix, "_gate"),
        ]
    };
}

const STEP_IDS: [[&str; 4]; STEPS] = [
    step_ids!("seq_s01"),
    step_ids!("seq_s02"),
    step_ids!("seq_s03"),
    step_ids!("seq_s04"),
    step_ids!("seq_s05"),
    step_ids!("seq_s06"),
    step_ids!("seq_s07"),
    step_ids!("seq_s08"),
    step_ids!("seq_s09"),
    step_ids!("seq_s10"),
    step_ids!("seq_s11"),
    step_ids!("seq_s12"),
    step_ids!("seq_s13"),
    step_ids!("seq_s14"),
    step_ids!("seq_s15"),
    step_ids!("seq_s16"),
];

#[derive(Default)]
pub(super) struct State {
    step: usize,
}

fn row(b: Rect, index: usize, count: usize, y: f32, height: f32) -> Rect {
    let width = b.w / count as f32;
    Rect::new(
        b.x + index as f32 * width + 2.0,
        b.y + y,
        width - 4.0,
        height,
    )
}

type Spec = (&'static str, &'static str, ControlKind);

fn mode(vals: &Vals) -> Mode {
    Mode::from_index(vals.plain("seq_mode").round() as i32)
}

/// Only expose controls that the selected playback mode actually reads.
fn settings_controls(mode: Mode) -> Vec<Spec> {
    use ControlKind::{Choice, Knob};
    let mut controls = vec![("seq_mode", "Mode", Choice(MODES))];
    if mode == Mode::Off {
        return controls;
    }
    if mode == Mode::Arpeggiator {
        controls.extend([
            ("seq_direction", "Direction", Choice(DIRECTIONS)),
            ("seq_octaves", "Octaves", Knob),
        ]);
    }
    controls.extend([
        ("seq_division", "Division", Choice(DIVISIONS)),
        ("seq_gate", "Gate", Knob),
        ("seq_swing", "Swing", Knob),
    ]);
    if mode == Mode::Clip {
        controls.push(("seq_length", "Clip length", Knob));
    }
    controls
}

impl State {
    pub(super) fn controls(&self, b: Rect, vals: &Vals) -> Vec<Control> {
        use ControlKind::{Knob, Toggle};
        let mode = mode(vals);
        let specs = settings_controls(mode);
        let count = if mode == Mode::Off { 7 } else { specs.len() };
        let mut controls = Vec::with_capacity(specs.len() + usize::from(mode == Mode::Clip) * 4);
        for (i, (id, label, kind)) in specs.into_iter().enumerate() {
            controls.push(Control {
                id,
                label,
                kind,
                rect: row(b, i, count, 33.0, 86.0),
            });
        }
        if mode != Mode::Clip {
            return controls;
        }
        for (i, (label, kind)) in [
            ("Enabled", Toggle),
            ("Transpose", Knob),
            ("Velocity", Knob),
            ("Gate", Knob),
        ]
        .into_iter()
        .enumerate()
        {
            controls.push(Control {
                id: STEP_IDS[self.step][i],
                label,
                kind,
                rect: row(b, i, 4, 385.0, 112.0),
            });
        }
        controls
    }

    fn step_rect(b: Rect, index: usize) -> Rect {
        row(b, index, STEPS, 171.0, 161.0)
    }

    pub(super) fn click(&mut self, x: f32, y: f32, b: Rect, vals: &Vals) -> bool {
        if mode(vals) != Mode::Clip {
            return false;
        }
        if let Some(i) = (0..STEPS).find(|i| Self::step_rect(b, *i).contains(x, y)) {
            self.step = i;
            return true;
        }
        false
    }

    pub(super) fn paint(&self, c: &mut Canvas, t: &Palette, vals: &Vals, b: Rect) {
        let title = Font::new(12).bold();
        let small = Font::new(10).bold();
        c.text(title, b.x + 4.0, b.y + 5.0, t.text, "SEQUENCER");
        let mode = mode(vals);
        if mode != Mode::Clip {
            let panel = Rect::new(b.x, b.y + 143.0, b.w, 110.0);
            c.fill_rrect(panel, 5.0, t.sunken_dark);
            let (heading, description) = if mode == Mode::Arpeggiator {
                (
                    "ARPEGGIATOR",
                    "Hold notes to arpeggiate them. Direction and octaves control the note order.",
                )
            } else {
                (
                    "DIRECT PLAYBACK",
                    "Choose Arpeggiator or Clip to enable the sequencer.",
                )
            };
            c.text(title, panel.x + 12.0, panel.y + 12.0, t.text, heading);
            c.text(
                Font::new(11),
                panel.x + 12.0,
                panel.y + 37.0,
                t.text_dim,
                description,
            );
            return;
        }
        c.text(small, b.x + 4.0, b.y + 143.0, t.text_dim, "CLIP STEPS");
        let length = (vals.plain("seq_length") as usize).clamp(1, STEPS);
        for (i, ids) in STEP_IDS.iter().enumerate() {
            let r = Self::step_rect(b, i);
            let on = vals.plain(ids[0]) >= 0.5;
            let active = i == self.step;
            c.fill_rrect(
                r,
                2.0,
                if active {
                    t.accent.with_alpha(32)
                } else {
                    t.sunken_dark
                },
            );
            c.stroke_rrect(
                r,
                2.0,
                1.0,
                if active {
                    t.accent
                } else {
                    t.text.with_alpha(24)
                },
            );
            c.text_center(
                small,
                Rect::new(r.x, r.y + 4.0, r.w, 19.0),
                t.text,
                &format!("{:02}", i + 1),
            );
            let bar = Rect::new(r.x + r.w * 0.28, r.y + 28.0, r.w * 0.44, 87.0);
            c.fill_rrect(bar, 3.0, t.window_body);
            let height = bar.h * vals.plain(ids[2]).clamp(0.0, 1.0);
            if on && i < length && height > 0.0 {
                c.fill_rrect(
                    Rect::new(bar.x, bar.bottom() - height, bar.w, height),
                    3.0,
                    t.accent,
                );
            }
            c.text_center(
                small,
                Rect::new(r.x, r.bottom() - 26.0, r.w, 21.0),
                t.text_dim,
                &format!("{:+.0}", vals.plain(ids[1])),
            );
        }
        c.text(
            title,
            b.x + 4.0,
            b.y + 351.0,
            t.text,
            &format!("STEP {:02}", self.step + 1),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nih_plug::prelude::Params;

    #[test]
    fn every_step_selects_registered_parameters() {
        let params = crate::params::WaveParams::default();
        let map = params.param_map();
        let mut vals = Vals::new(&params, params.live.clone(), None);
        vals.edit_plain("seq_mode", 2.0);
        let b = super::super::BODY;
        let mut state = State::default();
        for (i, ids) in STEP_IDS.iter().enumerate().take(STEPS) {
            let r = State::step_rect(b, i);
            assert!(state.click(r.cx(), r.cy(), b, &vals));
            assert_eq!(state.step, i);
            let controls = state.controls(b, &vals);
            for &id in ids {
                assert!(map.iter().any(|(key, _, _)| key == id), "{id}");
                assert!(controls.iter().any(|c| c.id == id));
            }
            for c in controls {
                assert!(map.iter().any(|(key, _, _)| key == c.id), "{}", c.id);
                assert!(c.rect.bottom() <= b.bottom());
            }
        }
    }

    #[test]
    fn playback_modes_show_only_parameters_used_by_the_sequencer() {
        let params = crate::params::WaveParams::default();
        let mut vals = Vals::new(&params, params.live.clone(), None);
        let b = super::super::BODY;
        let mut state = State::default();
        let step = State::step_rect(b, 0);
        assert_eq!(
            state
                .controls(b, &vals)
                .iter()
                .map(|c| c.id)
                .collect::<Vec<_>>(),
            ["seq_mode"]
        );
        assert!(!state.click(step.cx(), step.cy(), b, &vals));

        vals.edit_plain("seq_mode", 1.0);
        let arp = state.controls(b, &vals);
        assert!(arp.iter().any(|c| c.id == "seq_direction"));
        assert!(arp.iter().any(|c| c.id == "seq_octaves"));
        assert!(
            !arp.iter()
                .any(|c| c.id == "seq_length" || c.id.starts_with("seq_s01_"))
        );
        assert!(!state.click(step.cx(), step.cy(), b, &vals));

        vals.edit_plain("seq_mode", 2.0);
        let clip = state.controls(b, &vals);
        assert!(clip.iter().any(|c| c.id == "seq_length"));
        assert!(clip.iter().any(|c| c.id == "seq_s01_pitch"));
        assert!(
            !clip
                .iter()
                .any(|c| c.id == "seq_direction" || c.id == "seq_octaves")
        );
        assert!(state.click(step.cx(), step.cy(), b, &vals));
    }
}

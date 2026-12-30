// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Shared geometry for the ADSR plot and its editable handles.
//! Time parameters use their normalized host values, matching the knob scale.

use plugkit::vals::Vals;
use ui::Rect;

use super::{rect, ENVELOPES};

const ATTACK_MIN: f32 = 0.07;
const DECAY_MIN: f32 = 0.06;
const RELEASE_MIN: f32 = 0.07;
const TIME_SPAN: f32 = 0.20;
const HIT_RADIUS: f32 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Attack,
    Decay,
    Release,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Handle {
    envelope: usize,
    stage: Stage,
}

#[derive(Clone, Copy)]
pub(super) struct Shape {
    pub attack: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
    pub curves: [f32; 3],
}

pub(super) fn plot(bounds: Rect, envelope: usize) -> Rect {
    let row = 42.0 + envelope as f32 * 180.0;
    rect(bounds, 10.0, row + 29.0, 187.0, 131.0)
}

impl Shape {
    pub(super) fn read(ids: [&str; 7], vals: &Vals) -> Self {
        Self {
            attack: ATTACK_MIN + vals.norm(ids[0]) * TIME_SPAN,
            decay: DECAY_MIN + vals.norm(ids[1]) * TIME_SPAN,
            sustain: vals.plain(ids[2]).clamp(0.0, 1.0),
            release: RELEASE_MIN + vals.norm(ids[3]) * TIME_SPAN,
            curves: [vals.plain(ids[4]), vals.plain(ids[5]), vals.plain(ids[6])],
        }
    }

    pub(super) fn handles(self, plot: Rect) -> [(f32, f32); 3] {
        [
            point(plot, self.attack, 1.0),
            point(plot, self.attack + self.decay, self.sustain),
            point(plot, 1.0 - self.release, self.sustain),
        ]
    }

    pub(super) fn sample(self, p: f32) -> f32 {
        use crate::matrix::curve;
        if p < self.attack {
            curve(p / self.attack, self.curves[0])
        } else if p < self.attack + self.decay {
            1.0 + (self.sustain - 1.0) * curve((p - self.attack) / self.decay, self.curves[1])
        } else if p < 1.0 - self.release {
            self.sustain
        } else {
            self.sustain * (1.0 - curve((p - (1.0 - self.release)) / self.release, self.curves[2]))
        }
    }
}

fn point(plot: Rect, x: f32, y: f32) -> (f32, f32) {
    (plot.x + plot.w * x, plot.bottom() - plot.h * y)
}

pub(super) fn hit(bounds: Rect, x: f32, y: f32, vals: &Vals) -> Option<Handle> {
    let mut nearest = None;
    let mut distance = HIT_RADIUS;
    for (envelope, ids) in ENVELOPES.iter().enumerate() {
        let plot = plot(bounds, envelope).inset(7.0);
        let handles = Shape::read(*ids, vals).handles(plot);
        for (stage, (px, py)) in [Stage::Attack, Stage::Decay, Stage::Release]
            .into_iter()
            .zip(handles)
        {
            let d = (x - px).hypot(y - py);
            if d <= distance {
                nearest = Some(Handle { envelope, stage });
                distance = d;
            }
        }
    }
    nearest
}

impl Handle {
    /// Begin and end exactly the parameters this handle edits.
    pub(super) fn ids(self) -> [Option<&'static str>; 2] {
        let ids = ENVELOPES[self.envelope];
        match self.stage {
            Stage::Attack => [Some(ids[0]), None],
            Stage::Decay => [Some(ids[1]), Some(ids[2])],
            Stage::Release => [Some(ids[3]), Some(ids[2])],
        }
    }

    pub(super) fn values(
        self,
        bounds: Rect,
        x: f32,
        y: f32,
        vals: &Vals,
    ) -> [Option<(&'static str, f32)>; 2] {
        let plot = plot(bounds, self.envelope).inset(7.0);
        let nx = ((x - plot.x) / plot.w).clamp(0.0, 1.0);
        let ny = ((plot.bottom() - y) / plot.h).clamp(0.0, 1.0);
        let ids = ENVELOPES[self.envelope];
        let attack = ATTACK_MIN + vals.norm(ids[0]) * TIME_SPAN;
        match self.stage {
            Stage::Attack => [
                Some((ids[0], ((nx - ATTACK_MIN) / TIME_SPAN).clamp(0.0, 1.0))),
                None,
            ],
            Stage::Decay => [
                Some((
                    ids[1],
                    ((nx - attack - DECAY_MIN) / TIME_SPAN).clamp(0.0, 1.0),
                )),
                Some((ids[2], ny)),
            ],
            Stage::Release => [
                Some((
                    ids[3],
                    ((1.0 - nx - RELEASE_MIN) / TIME_SPAN).clamp(0.0, 1.0),
                )),
                Some((ids[2], ny)),
            ],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_edit_the_expected_parameters_and_clamp_outside_the_plot() {
        let params = crate::params::WaveParams::default();
        let mut vals = Vals::new(&params, params.live.clone(), None);
        let bounds = Rect::new(18.0, 94.0, 1044.0, 584.0);
        for (envelope, ids) in ENVELOPES.iter().copied().enumerate() {
            let handles = Shape::read(ids, &vals).handles(plot(bounds, envelope).inset(7.0));
            for (index, (x, y)) in handles.into_iter().enumerate() {
                let handle = hit(bounds, x, y, &vals).expect("visible handle");
                let expected = match index {
                    0 => [Some(ids[0]), None],
                    1 => [Some(ids[1]), Some(ids[2])],
                    _ => [Some(ids[3]), Some(ids[2])],
                };
                assert_eq!(handle.ids(), expected);
                for (id, value) in handle.values(bounds, x, y, &vals).into_iter().flatten() {
                    assert!((value - vals.norm(id)).abs() < 1e-5);
                }
                let edits = handle.values(bounds, -10000.0, -10000.0, &vals);
                assert!(
                    edits
                        .into_iter()
                        .flatten()
                        .all(|(_, value)| (0.0..=1.0).contains(&value))
                );
            }
        }
        let handle = Handle {
            envelope: 1,
            stage: Stage::Decay,
        };
        for (id, value) in handle
            .values(bounds, 10000.0, -10000.0, &vals)
            .into_iter()
            .flatten()
        {
            vals.set(id, value);
        }
        assert_eq!(vals.norm(ENVELOPES[1][1]), 1.0);
        assert_eq!(vals.norm(ENVELOPES[1][2]), 1.0);
        assert!(hit(bounds, -100.0, -100.0, &vals).is_none());
    }
}

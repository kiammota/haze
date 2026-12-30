// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Effect-chain selection and editing across the 7 core effects and 5 extended
//! effects (Flanger, Bitcrusher, Stereo Enhancer, Multiband Compressor, FX Filter).
//! Both chains use automatable permutations so reordering never duplicates or hides a slot.

use plugkit::vals::Vals;
use theme::Palette;
use ui::{Canvas, Font, Rect};

use super::{Control, ControlKind};
use crate::effects::{self, ExtKind, Kind};

const W: f32 = 624.0;
const H: f32 = 584.0;
const DELAY_MODES: &[&str] = &["Stereo", "Ping-pong"];
const FX_FILTER_MODES: &[&str] = &["Low pass", "Band pass", "High pass", "Notch"];
const TOTAL_SLOTS: usize = effects::COUNT + effects::EXT_COUNT;

fn rect(b: Rect, x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(
        b.x + x * b.w / W,
        b.y + y * b.h / H,
        w * b.w / W,
        h * b.h / H,
    )
}

pub(super) fn name(kind: Kind) -> &'static str {
    match kind {
        Kind::Distortion => "Distortion",
        Kind::Chorus => "Chorus",
        Kind::Phaser => "Phaser",
        Kind::Delay => "Delay",
        Kind::Reverb => "Reverb",
        Kind::Eq => "Equalizer",
        Kind::Compressor => "Compressor",
    }
}

pub(super) fn ext_name(kind: ExtKind) -> &'static str {
    match kind {
        ExtKind::Flanger => "Flanger",
        ExtKind::Bitcrusher => "Bitcrusher",
        ExtKind::StereoEnhancer => "Stereo Enhancer",
        ExtKind::MultibandCompressor => "Multiband Comp",
        ExtKind::FxFilter => "FX Filter",
    }
}

pub(super) fn knobs(kind: Kind) -> &'static [(&'static str, &'static str, ControlKind)] {
    use ControlKind::{Choice, Knob};
    match kind {
        Kind::Distortion => &[
            ("fx_distortion-mix", "Mix", Knob),
            ("fx_distortion-drive", "Drive", Knob),
        ],
        Kind::Chorus => &[
            ("fx_chorus-mix", "Mix", Knob),
            ("fx_chorus-rate", "Rate", Knob),
            ("fx_chorus-depth", "Depth", Knob),
        ],
        Kind::Phaser => &[
            ("fx_phaser-mix", "Mix", Knob),
            ("fx_phaser-rate", "Rate", Knob),
            ("fx_phaser-depth", "Depth", Knob),
            ("fx_phaser-feedback", "Feedback", Knob),
        ],
        Kind::Delay => &[
            ("fx_delay-mix", "Mix", Knob),
            ("fx_delay-time", "Time", Knob),
            ("fx_delay-feedback", "Feedback", Knob),
            ("fx_delay-mode", "Routing", Choice(DELAY_MODES)),
        ],
        Kind::Reverb => &[
            ("fx_reverb-mix", "Mix", Knob),
            ("fx_reverb-size", "Size", Knob),
            ("fx_reverb-damping", "Damping", Knob),
        ],
        Kind::Eq => &[
            ("fx_eq-mix", "Mix", Knob),
            ("fx_eq-low", "Low", Knob),
            ("fx_eq-mid", "Mid", Knob),
            ("fx_eq-high", "High", Knob),
        ],
        Kind::Compressor => &[
            ("fx_compressor-mix", "Mix", Knob),
            ("fx_compressor-threshold", "Threshold", Knob),
            ("fx_compressor-ratio", "Ratio", Knob),
            ("fx_compressor-attack", "Attack", Knob),
            ("fx_compressor-release", "Release", Knob),
        ],
    }
}

pub(super) fn ext_knobs(kind: ExtKind) -> &'static [(&'static str, &'static str, ControlKind)] {
    use ControlKind::{Choice, Knob};
    match kind {
        ExtKind::Flanger => &[
            ("fx_flanger-mix", "Mix", Knob),
            ("fx_flanger-rate", "Rate", Knob),
            ("fx_flanger-depth", "Depth", Knob),
            ("fx_flanger-feedback", "Feedback", Knob),
        ],
        ExtKind::Bitcrusher => &[
            ("fx_crusher-mix", "Mix", Knob),
            ("fx_crusher-bits", "Bits", Knob),
            ("fx_crusher-downsample", "Downsample", Knob),
            ("fx_crusher-drive", "Drive", Knob),
        ],
        ExtKind::StereoEnhancer => &[
            ("fx_stereo-mix", "Mix", Knob),
            ("fx_stereo-width", "Width", Knob),
            ("fx_stereo-haas", "Haas", Knob),
            ("fx_stereo-mono-bass", "Mono Bass", Knob),
        ],
        ExtKind::MultibandCompressor => &[
            ("fx_mbcomp-mix", "Mix", Knob),
            ("fx_mbcomp-amount", "Amount", Knob),
            ("fx_mbcomp-low", "Low", Knob),
            ("fx_mbcomp-mid", "Mid", Knob),
            ("fx_mbcomp-high", "High", Knob),
        ],
        ExtKind::FxFilter => &[
            ("fx_filter-mix", "Mix", Knob),
            ("fx_filter-mode", "Mode", Choice(FX_FILTER_MODES)),
            ("fx_filter-cutoff", "Cutoff", Knob),
            ("fx_filter-resonance", "Resonance", Knob),
            ("fx_filter-drive", "Drive", Knob),
        ],
    }
}

#[cfg(test)]
pub(super) fn all_ids() -> impl Iterator<Item = &'static str> {
    Kind::ALL
        .into_iter()
        .flat_map(|kind| knobs(kind).iter().map(|(id, _, _)| *id))
        .chain(
            ExtKind::ALL
                .into_iter()
                .flat_map(|kind| ext_knobs(kind).iter().map(|(id, _, _)| *id)),
        )
}

#[derive(Default)]
pub(super) struct State {
    slot: usize,
}

impl State {
    fn slot_rect(i: usize, b: Rect) -> Rect {
        rect(b, 0.0, 34.0 + i as f32 * 37.5, 192.0, 34.0)
    }
    fn up(b: Rect) -> Rect {
        rect(b, 0.0, 492.0, 89.0, 38.0)
    }
    fn down(b: Rect) -> Rect {
        rect(b, 98.0, 492.0, 91.0, 38.0)
    }
    fn route_btn(b: Rect) -> Rect {
        rect(b, 0.0, 536.0, 189.0, 28.0)
    }

    pub(super) fn controls(&self, b: Rect, vals: &Vals) -> Vec<Control> {
        let items = if self.slot < effects::COUNT {
            let order = effects::order_from_index(vals.plain("fx_order") as i32);
            knobs(order[self.slot])
        } else {
            let ext_order = effects::ext_order_from_index(vals.plain("fx_ext-order") as i32);
            ext_knobs(ext_order[self.slot - effects::COUNT])
        };
        items
            .iter()
            .enumerate()
            .map(|(i, &(id, label, kind))| Control {
                id,
                label,
                kind,
                rect: rect(
                    b,
                    207.0 + (i % 2) as f32 * 209.0,
                    52.0 + (i / 2) as f32 * 140.0,
                    198.0,
                    130.0,
                ),
            })
            .collect()
    }

    /// None leaves the event for a parameter control. An empty list represents
    /// selection, while an order or routing change is returned as a host parameter edit.
    pub(super) fn click(
        &mut self,
        x: f32,
        y: f32,
        b: Rect,
        vals: &Vals,
    ) -> Option<Vec<(&'static str, f32)>> {
        for i in 0..TOTAL_SLOTS {
            if Self::slot_rect(i, b).contains(x, y) {
                self.slot = i;
                return Some(Vec::new());
            }
        }
        if Self::route_btn(b).contains(x, y) {
            let next = if vals.plain("fx_ext-route") >= 0.5 {
                0.0
            } else {
                1.0
            };
            return Some(vec![(
                "fx_ext-route",
                vals.plain_to_norm("fx_ext-route", next),
            )]);
        }
        let delta = if Self::up(b).contains(x, y) {
            -1
        } else if Self::down(b).contains(x, y) {
            1
        } else {
            return None;
        };
        if self.slot < effects::COUNT {
            let Some(next) = self
                .slot
                .checked_add_signed(delta)
                .filter(|next| *next < effects::COUNT)
            else {
                return Some(Vec::new());
            };
            let rank = vals.plain("fx_order") as i32;
            let mut order = effects::order_from_index(rank);
            order.swap(self.slot, next);
            self.slot = next;
            Some(vec![(
                "fx_order",
                vals.plain_to_norm("fx_order", effects::order_index(order) as f32),
            )])
        } else {
            let local = self.slot - effects::COUNT;
            let Some(next) = local
                .checked_add_signed(delta)
                .filter(|next| *next < effects::EXT_COUNT)
            else {
                return Some(Vec::new());
            };
            let rank = vals.plain("fx_ext-order") as i32;
            let mut order = effects::ext_order_from_index(rank);
            order.swap(local, next);
            self.slot = effects::COUNT + next;
            Some(vec![(
                "fx_ext-order",
                vals.plain_to_norm("fx_ext-order", effects::ext_order_index(order) as f32),
            )])
        }
    }

    pub(super) fn paint(&self, c: &mut Canvas, t: &Palette, vals: &Vals, b: Rect) {
        let small = Font::new(10).bold();
        let text = Font::new(11).bold();
        let order = effects::order_from_index(vals.plain("fx_order") as i32);
        let ext_order = effects::ext_order_from_index(vals.plain("fx_ext-order") as i32);
        let ext_pre = vals.plain("fx_ext-route") >= 0.5;
        c.text(small, b.x + 3.0, b.y + 7.0, t.text_dim, "EFFECT CHAIN (12)");
        c.text(
            small,
            rect(b, 207.0, 7.0, 1.0, 1.0).x,
            b.y + 7.0,
            t.text_dim,
            "EFFECT PARAMETERS",
        );

        for (i, kind) in order.into_iter().enumerate() {
            let r = Self::slot_rect(i, b);
            let selected = self.slot == i;
            c.fill_rrect(
                r,
                2.0,
                if selected {
                    t.sunken_dark.mix(t.window_body, 0.72)
                } else {
                    t.sunken_dark
                },
            );
            c.stroke_rrect(
                r,
                2.0,
                1.0,
                if selected {
                    t.accent
                } else {
                    t.text.with_alpha(26)
                },
            );
            let mix_id = knobs(kind)[0].0;
            let active = vals.plain(mix_id) > 0.0001;
            c.fill_rrect(
                Rect::new(r.x + 8.0, r.cy() - 3.0, 6.0, 6.0),
                3.0,
                if active { t.accent } else { t.text_dim },
            );
            c.text(text, r.x + 20.0, r.y + 9.0, t.text, name(kind));
        }
        for (j, kind) in ext_order.into_iter().enumerate() {
            let i = effects::COUNT + j;
            let r = Self::slot_rect(i, b);
            let selected = self.slot == i;
            c.fill_rrect(
                r,
                2.0,
                if selected {
                    t.sunken_dark.mix(t.window_body, 0.72)
                } else {
                    t.sunken_dark
                },
            );
            c.stroke_rrect(
                r,
                2.0,
                1.0,
                if selected {
                    t.accent
                } else {
                    t.text.with_alpha(26)
                },
            );
            let mix_id = ext_knobs(kind)[0].0;
            let active = vals.plain(mix_id) > 0.0001;
            c.fill_rrect(
                Rect::new(r.x + 8.0, r.cy() - 3.0, 6.0, 6.0),
                3.0,
                if active { t.accent } else { t.text_dim },
            );
            c.text(text, r.x + 20.0, r.y + 9.0, t.text, ext_name(kind));
        }
        let can_up = if self.slot < effects::COUNT {
            self.slot > 0
        } else {
            self.slot > effects::COUNT
        };
        let can_down = if self.slot < effects::COUNT {
            self.slot + 1 < effects::COUNT
        } else {
            self.slot + 1 < TOTAL_SLOTS
        };
        for (r, label, enabled) in [
            (Self::up(b), "Move up", can_up),
            (Self::down(b), "Move down", can_down),
        ] {
            c.fill_rrect(
                r,
                5.0,
                if enabled {
                    t.window_body
                } else {
                    t.sunken_dark
                },
            );
            c.text_center(small, r, if enabled { t.text } else { t.text_dim }, label);
        }
        let route_r = Self::route_btn(b);
        c.fill_rrect(route_r, 5.0, t.window_body);
        c.text_center(
            small,
            route_r,
            t.text,
            if ext_pre {
                "Extended: Pre-Core"
            } else {
                "Extended: Post-Core"
            },
        );

        let r = rect(b, 207.0, 488.0, 405.0, 76.0);
        c.fill_rrect(r, 6.0, t.sunken_dark);
        c.text(small, r.x + 10.0, r.y + 10.0, t.text_dim, "SIGNAL FLOW");
        let flow = if ext_pre {
            "Oscillators → Extended FX (5) → Core FX (7) → Output"
        } else {
            "Oscillators → Core FX (7) → Extended FX (5) → Output"
        };
        c.text(Font::new(12), r.x + 10.0, r.y + 32.0, t.text, flow);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effect_controls_are_unique_and_mixes_are_first() {
        let ids: Vec<_> = all_ids().collect();
        for (i, id) in ids.iter().enumerate() {
            assert!(!ids[..i].contains(id), "{id}");
        }
        for kind in Kind::ALL {
            assert!(knobs(kind)[0].0.ends_with("-mix"));
        }
        for kind in ExtKind::ALL {
            assert!(ext_knobs(kind)[0].0.ends_with("-mix"));
        }
    }

    #[test]
    fn reordering_preserves_all_effects() {
        let mut order = effects::order_from_index(0);
        order.swap(0, 6);
        let rank = effects::order_index(order);
        assert_eq!(effects::order_from_index(rank), order);
        assert_eq!(order[0], Kind::Compressor);
        assert_eq!(order[6], Kind::Distortion);
    }

    #[test]
    fn effect_controls_are_registered_and_reordering_updates_selection() {
        use nih_plug::prelude::Params;
        let params = crate::params::WaveParams::default();
        let registered: std::collections::HashSet<_> = params
            .param_map()
            .into_iter()
            .map(|(id, _, _)| id)
            .collect();
        for id in all_ids().chain(["fx_order", "fx_ext-order", "fx_ext-route"]) {
            assert!(registered.contains(id), "{id}");
        }
        let mut vals = Vals::new(&params, params.live.clone(), None);
        let mut state = State::default();
        let bounds = Rect::new(18.0, 94.0, W, H);
        assert_eq!(state.controls(bounds, &vals)[0].id, "fx_distortion-mix");
        let down = State::down(bounds);
        let edits = state.click(down.cx(), down.cy(), bounds, &vals).unwrap();
        assert_eq!(edits.len(), 1);
        vals.edit(edits[0].0, edits[0].1);
        assert_eq!(state.slot, 1);
        assert_eq!(state.controls(bounds, &vals)[0].id, "fx_distortion-mix");
        let first = State::slot_rect(0, bounds);
        state.click(first.cx(), first.cy(), bounds, &vals).unwrap();
        assert_eq!(state.controls(bounds, &vals)[0].id, "fx_chorus-mix");
    }
}

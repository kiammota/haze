// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Per-oscillator unison lanes, smoothing, and band-limited wavetable reads.

use dsp::wavetable::{Reader, Wavetable};
use crate::matrix;
use crate::modulation::Frame;
use crate::sources::voice::{SourceContext, SourceOsc};
use crate::sources::SourceMode;
use super::{
    finite_clamp, pan_gains, OscillatorBSettings, Settings, CONTROL_SMOOTH_SECONDS, MAX_UNISON,
};

const POSITION_SMOOTH_SECONDS: f64 = 0.012;

fn smooth(start: f32, target: f32, k: f32) -> f32 {
    if (target - start).abs() < 1e-6 {
        target
    } else {
        start + (target - start) * k
    }
}

fn lane_position(index: usize, count: usize) -> f32 {
    if count == 1 {
        0.0
    } else {
        2.0 * index as f32 / (count - 1) as f32 - 1.0
    }
}

#[derive(Clone, Copy)]
pub(super) struct OscControl {
    enabled: bool,
    octave: i32,
    semitone: i32,
    fine: f32,
    phase: f32,
    level: f32,
    pan: f32,
    pub(super) count: usize,
    detune: f32,
    spread: f32,
    position: f32,
    random_phase: f32,
    blend: f32,
}

pub(super) fn controls(s: &Settings, v: matrix::Values) -> [OscControl; 3] {
    let a = OscControl {
        enabled: s.osc_a.enabled,
        octave: s.osc_a.octave,
        semitone: s.osc_a.semitone,
        fine: s.osc_a.fine,
        phase: s.phase,
        level: s.osc_a.level,
        pan: s.osc_a.pan,
        count: s.unison,
        detune: s.detune,
        spread: s.spread,
        position: s.position + v.osc[0].position,
        random_phase: s.osc_a.random_phase,
        blend: s.osc_a.blend,
    };
    let other = |b: OscillatorBSettings, index: usize| OscControl {
        enabled: b.enabled,
        octave: b.octave,
        semitone: b.semitone,
        fine: b.fine,
        phase: b.phase,
        level: b.level,
        pan: b.pan,
        count: b.unison,
        detune: b.detune,
        spread: b.spread,
        position: if b.follow_position {
            a.position + v.osc[index].position
        } else {
            b.position + v.osc[index].position
        },
        random_phase: b.random_phase,
        blend: b.blend,
    };
    let mut result = [a, other(s.osc_b, 1), other(s.osc_c, 2)];
    for (i, c) in result.iter_mut().enumerate() {
        let m = v.osc[i];
        c.count = c.count.clamp(1, MAX_UNISON);
        c.level = if c.enabled {
            finite_clamp(c.level + m.gain, 0.0, 1.0, 0.0)
        } else {
            0.0
        };
        c.pan = finite_clamp(c.pan + m.pan, -1.0, 1.0, 0.0);
        c.detune = finite_clamp(c.detune + m.detune * 100.0, 0.0, 100.0, 0.0);
        c.spread = finite_clamp(c.spread + m.spread, 0.0, 1.0, 0.0);
        c.blend = finite_clamp(c.blend + m.blend, 0.0, 1.0, 1.0);
        c.position = finite_clamp(c.position, 0.0, 1.0, 0.0);
    }
    result
}

#[derive(Clone, Copy, Default)]
pub(super) struct OscState {
    pub(super) phases: [f64; MAX_UNISON],
    center_phase: f64,
    position: f32,
    gains: [f32; MAX_UNISON],
    cents: [f32; MAX_UNISON],
    pans: [f32; MAX_UNISON],
    center_gain: f32,
    center_pan: f32,
    source: SourceOsc,
}

/// The modulation oscillator follows the voice's base pitch, independently of
/// each oscillator's octave, tuning and unison detune.
#[derive(Clone, Copy)]
pub(super) struct Bandwidth {
    pub(super) factor: f64,
    pub(super) base_frequency: f64,
}

impl Bandwidth {
    fn reader_frequency(self, carrier: f64, rate: f64) -> f64 {
        if carrier >= rate * 0.5 {
            return carrier;
        }
        // The excess bandwidth may come from carrier-relative FM/warping or
        // base-relative PM/ring modulation. Scaling it by the larger frequency
        // bounds both, including when B/C are tuned below the voice base.
        let excess = (self.factor - 1.0).max(0.0) * carrier.max(self.base_frequency);
        (carrier + excess).min(rate * 0.499)
    }
}

fn random_unit(mut seed: u64) -> f64 {
    seed ^= seed >> 30;
    seed = seed.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    seed ^= seed >> 27;
    seed = seed.wrapping_mul(0x94d0_49bb_1331_11eb);
    seed ^= seed >> 31;
    (seed >> 11) as f64 * (1.0 / ((1u64 << 53) as f64))
}

impl OscState {
    pub(super) fn start(c: OscControl, domain: f32, serial: u64, index: usize) -> Self {
        let random = f64::from(finite_clamp(c.random_phase, 0.0, 1.0, 0.0));
        let phase = f64::from(finite_clamp(c.phase, 0.0, 1.0, 0.0));
        let phases = std::array::from_fn(|i| {
            let seed = serial
                .wrapping_mul(0x9e37_79b9_7f4a_7c15)
                .wrapping_add((index * (MAX_UNISON + 1) + i + 1) as u64);
            (phase + i as f64 * 0.173 + random * random_unit(seed)).rem_euclid(1.0)
        });
        let blend = if c.count == 1 { 1.0 } else { c.blend };
        let unison_norm = (c.count as f32).powf(0.65).max(1.0);
        let gains = std::array::from_fn(|i| {
            if i < c.count {
                c.level * blend * domain / unison_norm
            } else {
                0.0
            }
        });
        let cents = std::array::from_fn(|i| {
            if i < c.count {
                lane_position(i, c.count) * c.detune
            } else {
                0.0
            }
        });
        let pans = std::array::from_fn(|i| {
            if i < c.count {
                (c.pan + lane_position(i, c.count) * c.spread).clamp(-1.0, 1.0)
            } else {
                c.pan
            }
        });
        Self {
            phases,
            center_phase: phases[0],
            position: c.position,
            gains,
            cents,
            pans,
            center_gain: c.level * (1.0 - blend) * domain,
            center_pan: c.pan,
            source: SourceOsc::default(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn prepare<'a>(
        &mut self,
        c: OscControl,
        table: &'a Wavetable,
        base_start: f64,
        base_end: f64,
        pitch_start: f32,
        pitch_end: f32,
        domain: f32,
        bandwidth: Bandwidth,
        rate: f64,
        frames: usize,
        source: SourceContext<'a>,
    ) -> OscRender<'a> {
        self.source.prepare(source, c.position);
        if !c.enabled && self.center_gain == 0.0 && self.gains.iter().all(|gain| *gain == 0.0) {
            // A muted oscillator has no tail. Keep its controls ready for the next enable.
            self.position = c.position;
            self.cents = std::array::from_fn(|i| {
                if i < c.count {
                    lane_position(i, c.count) * c.detune
                } else {
                    0.0
                }
            });
            self.pans = std::array::from_fn(|i| {
                if i < c.count {
                    (c.pan + lane_position(i, c.count) * c.spread).clamp(-1.0, 1.0)
                } else {
                    c.pan
                }
            });
            self.center_pan = c.pan;
            return OscRender {
                lanes: std::array::from_fn(|_| LaneRender::silent()),
                center: LaneRender::silent(),
                source,
                position: [c.position; 2],
            };
        }
        let k = (1.0 - (-(frames as f64) / (rate * CONTROL_SMOOTH_SECONDS)).exp()) as f32;
        let position_start = self.position;
        let pk = (1.0 - (-(frames as f64) / (rate * POSITION_SMOOTH_SECONDS)).exp()) as f32;
        self.position += (c.position - self.position) * pk;
        let position_end = self.position;
        let blend = if c.count == 1 { 1.0 } else { c.blend };
        let pitch = f64::from(c.octave.clamp(-4, 4) * 12 + c.semitone.clamp(-12, 12))
            + f64::from(finite_clamp(c.fine, -100.0, 100.0, 0.0)) / 100.0;
        let frequency_start = base_start * 2.0_f64.powf((pitch + f64::from(pitch_start)) / 12.0);
        let frequency_end = if base_start == base_end && pitch_start == pitch_end {
            frequency_start
        } else {
            base_end * 2.0_f64.powf((pitch + f64::from(pitch_end)) / 12.0)
        };
        let lanes = std::array::from_fn(|i| {
            let gain_start = self.gains[i];
            let cents_start = self.cents[i];
            let pan_start = self.pans[i];
            let unison_norm = (c.count as f32).powf(0.65).max(1.0);
            let gain_target = if i < c.count {
                c.level * blend * domain / unison_norm
            } else {
                0.0
            };
            let cents_target = if i < c.count {
                lane_position(i, c.count) * c.detune
            } else {
                cents_start
            };
            let pan_target = if i < c.count {
                (c.pan + lane_position(i, c.count) * c.spread).clamp(-1.0, 1.0)
            } else {
                pan_start
            };
            self.gains[i] = smooth(gain_start, gain_target, k);
            self.cents[i] = smooth(cents_start, cents_target, k);
            self.pans[i] = smooth(pan_start, pan_target, k);
            let advance = c.enabled && i < c.count || gain_start != 0.0 || self.gains[i] != 0.0;
            if !advance {
                return LaneRender::silent();
            }
            let lane_start = frequency_start * 2.0_f64.powf(f64::from(cents_start) / 1200.0);
            let lane_end = if frequency_start == frequency_end && cents_start == self.cents[i] {
                lane_start
            } else {
                frequency_end * 2.0_f64.powf(f64::from(self.cents[i]) / 1200.0)
            };
            LaneRender::new(
                table,
                position_start,
                position_end,
                lane_start,
                lane_end,
                gain_start,
                self.gains[i],
                pan_start,
                self.pans[i],
                advance,
                bandwidth,
                rate,
            )
        });
        let center_gain = self.center_gain;
        let center_pan = self.center_pan;
        self.center_gain = smooth(center_gain, c.level * (1.0 - blend) * domain, k);
        self.center_pan = smooth(center_pan, c.pan, k);
        let center = LaneRender::new(
            table,
            position_start,
            position_end,
            frequency_start,
            frequency_end,
            center_gain,
            self.center_gain,
            center_pan,
            self.center_pan,
            c.enabled
                || center_gain != 0.0
                || self.center_gain != 0.0
                || lanes.iter().any(|lane| lane.advance),
            bandwidth,
            rate,
        );
        OscRender {
            lanes,
            center,
            source,
            position: [position_start, position_end],
        }
    }

    pub(super) fn sample(
        &mut self,
        plan: &OscRender<'_>,
        modulation: Frame,
        warp: Frame,
        mix: f32,
        rate: f64,
    ) -> [f32; 2] {
        if !plan.center.advance {
            return [0.0; 2];
        }
        if plan.source.settings.mode != SourceMode::Wavetable {
            let position = plan.position[0] + (plan.position[1] - plan.position[0]) * mix;
            let mut out = [0.0; 2];
            for (index, lane) in plan
                .lanes
                .iter()
                .enumerate()
                .chain(std::iter::once((MAX_UNISON, &plan.center)))
            {
                if !lane.advance {
                    continue;
                }
                let frequency = lane.frequency_at(mix) * modulation.frequency;
                let sample = self.source.sample(index, plan.source, frequency, position);
                let gain = lane.gain_at(mix) * modulation.ring as f32;
                let pan = lane.pan_at(mix);
                out[0] += sample[0] * gain * pan[0];
                out[1] += sample[1] * gain * pan[1];
            }
            self.source.advance();
            return self.source.finish(out);
        }
        let mut out = [0.0; 2];
        for (i, lane) in plan.lanes.iter().enumerate() {
            if !lane.advance {
                continue;
            }
            let (value, frequency) = lane.sample(self.phases[i], modulation, warp, mix);
            out[0] += value[0];
            out[1] += value[1];
            self.phases[i] =
                (self.phases[i] + frequency * modulation.frequency / rate).rem_euclid(1.0);
        }
        let (value, frequency) = plan.center.sample(self.center_phase, modulation, warp, mix);
        out[0] += value[0];
        out[1] += value[1];
        // Keep the center phase running while the oscillator sounds, even at blend=1.
        if plan.center.advance {
            self.center_phase =
                (self.center_phase + frequency * modulation.frequency / rate).rem_euclid(1.0);
        }
        self.source.finish(out)
    }
}

struct LaneRender<'a> {
    readers: Option<(Reader<'a>, Reader<'a>)>,
    advance: bool,
    frequency: [f64; 2],
    gain: [f32; 2],
    pan: [[f32; 2]; 2],
}

impl<'a> LaneRender<'a> {
    fn silent() -> Self {
        Self {
            readers: None,
            advance: false,
            frequency: [0.0; 2],
            gain: [0.0; 2],
            pan: [[1.0; 2]; 2],
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn new(
        table: &'a Wavetable,
        start: f32,
        end: f32,
        frequency_start: f64,
        frequency_end: f64,
        gain_start: f32,
        gain_end: f32,
        pan_start: f32,
        pan_end: f32,
        advance: bool,
        bandwidth: Bandwidth,
        rate: f64,
    ) -> Self {
        let max_frequency = frequency_start.max(frequency_end);
        let reader_frequency = bandwidth.reader_frequency(max_frequency, rate);
        let readers = if gain_start != 0.0 || gain_end != 0.0 {
            Some((
                table.reader(f64::from(start), reader_frequency, rate),
                table.reader(f64::from(end), reader_frequency, rate),
            ))
        } else {
            None
        };
        Self {
            readers,
            advance,
            frequency: [frequency_start, frequency_end],
            gain: [gain_start, gain_end],
            pan: [pan_gains(pan_start), pan_gains(pan_end)],
        }
    }

    pub(super) fn sample(
        &self,
        phase: f64,
        modulation: Frame,
        warp: Frame,
        mix: f32,
    ) -> ([f32; 2], f64) {
        let frequency = self.frequency_at(mix);
        let Some((from, to)) = &self.readers else {
            return ([0.0; 2], frequency);
        };
        let phase = warp.phase(modulation.phase(phase));
        let a = from.sample(phase);
        let value = (a + (to.sample(phase) - a) * mix) * modulation.ring as f32;
        let gain = self.gain_at(mix);
        let pan = self.pan_at(mix);
        ([value * gain * pan[0], value * gain * pan[1]], frequency)
    }

    fn frequency_at(&self, mix: f32) -> f64 {
        self.frequency[0] + (self.frequency[1] - self.frequency[0]) * f64::from(mix)
    }

    fn gain_at(&self, mix: f32) -> f32 {
        self.gain[0] + (self.gain[1] - self.gain[0]) * mix
    }

    fn pan_at(&self, mix: f32) -> [f32; 2] {
        std::array::from_fn(|ch| self.pan[0][ch] + (self.pan[1][ch] - self.pan[0][ch]) * mix)
    }
}

pub(super) struct OscRender<'a> {
    lanes: [LaneRender<'a>; MAX_UNISON],
    center: LaneRender<'a>,
    source: SourceContext<'a>,
    position: [f32; 2],
}

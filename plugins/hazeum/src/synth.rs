// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Polyphonic voice rendering. All callback state and scratch storage are fixed-size.

use std::f64::consts::TAU;

use dsp::wavetable::{Reader, Wavetable, TABLE_SIZE};

use crate::filter::{FilterBank, Prepared, PreparedBank};
use crate::matrix::{self, AdsrState, LfoClock, Matrix, SourceFrame, Step};
use crate::modulation::{self, Frame, Modulator};

pub const MAX_VOICES: usize = 32;
pub const MAX_UNISON: usize = 4;
/// Includes the independent center lane used by unison blend.
pub const MAX_RENDERED_UNISON_LANES: usize = MAX_VOICES * (MAX_UNISON + 1) * 3;
const CONTROL_FRAMES: usize = 16;
const CONTROL_SMOOTH_SECONDS: f64 = 0.005;
const POSITION_SMOOTH_SECONDS: f64 = 0.012;

#[derive(Clone, Copy, Debug)]
pub struct OscillatorExtras {
    pub enabled: bool,
    pub octave: i32,
    pub semitone: i32,
    pub fine: f32,
    pub level: f32,
    pub pan: f32,
    pub table: usize,
    pub random_phase: f32,
    pub blend: f32,
}

impl Default for OscillatorExtras {
    fn default() -> Self {
        Self {
            enabled: true,
            octave: 0,
            semitone: 0,
            fine: 0.0,
            level: 1.0,
            pan: 0.0,
            table: 0,
            random_phase: 0.0,
            blend: 1.0,
        }
    }
}

/// B and C retain the parameter contract of the original oscillator B patch.
#[derive(Clone, Copy, Debug)]
pub struct OscillatorBSettings {
    pub enabled: bool,
    pub octave: i32,
    pub semitone: i32,
    pub fine: f32,
    pub phase: f32,
    pub level: f32,
    pub pan: f32,
    pub unison: usize,
    /// Cents on either side of the center pitch.
    pub detune: f32,
    pub spread: f32,
    pub table: usize,
    pub follow_position: bool,
    pub position: f32,
    pub random_phase: f32,
    pub blend: f32,
}

impl Default for OscillatorBSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            octave: 0,
            semitone: 0,
            fine: 0.0,
            phase: 0.0,
            level: 0.2,
            pan: 0.0,
            unison: 1,
            detune: 12.0,
            spread: 0.5,
            table: 0,
            follow_position: true,
            position: 0.0,
            random_phase: 0.0,
            blend: 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SubShape {
    #[default]
    Sine,
    Triangle,
    Saw,
    Square,
}

impl SubShape {
    pub fn from_index(index: i32) -> Self {
        match index {
            1 => Self::Triangle,
            2 => Self::Saw,
            3 => Self::Square,
            _ => Self::Sine,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SubSettings {
    pub shape: SubShape,
    pub octave: i32,
    pub phase: f32,
    pub pan: f32,
}

impl Default for SubSettings {
    fn default() -> Self {
        Self { shape: SubShape::Sine, octave: -1, phase: 0.0, pan: 0.0 }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum VoiceMode {
    #[default]
    Poly,
    Mono,
    Legato,
}

impl VoiceMode {
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Self::Mono,
            2 => Self::Legato,
            _ => Self::Poly,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    // A's original controls remain the source of its position and unison settings.
    pub position: f32,
    pub unison: usize,
    pub detune: f32,
    pub spread: f32,
    pub phase: f32,
    pub sub: f32,
    pub noise: f32,
    pub level: f32,
    pub modulation: modulation::Settings,
    pub warp2: modulation::WarpSettings,
    pub matrix: matrix::Settings,
    pub filter: crate::filter::Settings,
    pub voice_mode: VoiceMode,
    pub glide: f32,
    pub osc_a: OscillatorExtras,
    pub osc_b: OscillatorBSettings,
    pub osc_c: OscillatorBSettings,
    pub sub_settings: SubSettings,
    pub noise_pan: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            position: 0.0,
            unison: 1,
            detune: 12.0,
            spread: 0.5,
            phase: 0.0,
            sub: 0.0,
            noise: 0.0,
            level: 0.2,
            modulation: Default::default(),
            warp2: Default::default(),
            matrix: Default::default(),
            filter: Default::default(),
            voice_mode: VoiceMode::Poly,
            glide: 0.0,
            osc_a: Default::default(),
            osc_b: Default::default(),
            osc_c: Default::default(),
            sub_settings: Default::default(),
            noise_pan: 0.0,
        }
    }
}

/// Borrowed snapshots remain valid for one render call, including during an oversampling fade.
#[derive(Clone, Copy)]
pub struct RenderContext<'a> {
    pub tables: [&'a Wavetable; 3],
    pub settings: &'a Settings,
    pub rate: f64,
    pub noise_scale: f32,
    pub tempo_bpm: f64,
}

/// Four original periodic frames, ordered from sine through triangle and saw to square.
pub fn factory_table() -> Wavetable {
    let frames: Vec<Vec<f32>> = (0..4)
        .map(|shape| {
            (0..TABLE_SIZE)
                .map(|i| {
                    let p = i as f64 / TABLE_SIZE as f64;
                    match shape {
                        0 => (TAU * p).sin() as f32,
                        1 => (1.0 - 4.0 * (p - 0.5).abs()) as f32,
                        2 => (2.0 * p - 1.0) as f32,
                        _ => {
                            if p < 0.5 {
                                1.0
                            } else {
                                -1.0
                            }
                        }
                    }
                })
                .collect()
        })
        .collect();
    Wavetable::from_frames(&frames.iter().map(Vec::as_slice).collect::<Vec<_>>()).expect("valid factory frames")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Note {
    pub channel: u8,
    pub key: u8,
    pub id: Option<i32>,
}

fn finite_clamp(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if value.is_finite() { value.clamp(min, max) } else { fallback }
}

fn smooth(start: f32, target: f32, k: f32) -> f32 {
    if (target - start).abs() < 1e-6 { target } else { start + (target - start) * k }
}

fn pan_gains(pan: f32) -> [f32; 2] {
    let pan = finite_clamp(pan, -1.0, 1.0, 0.0);
    [(1.0 - pan).sqrt(), (1.0 + pan).sqrt()]
}

fn lane_position(index: usize, count: usize) -> f32 {
    if count == 1 { 0.0 } else { 2.0 * index as f32 / (count - 1) as f32 - 1.0 }
}

#[derive(Clone, Copy)]
struct OscControl {
    enabled: bool,
    octave: i32,
    semitone: i32,
    fine: f32,
    phase: f32,
    level: f32,
    pan: f32,
    count: usize,
    detune: f32,
    spread: f32,
    position: f32,
    random_phase: f32,
    blend: f32,
}

fn controls(s: &Settings, v: matrix::Values) -> [OscControl; 3] {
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
        c.level = if c.enabled { finite_clamp(c.level + m.gain, 0.0, 1.0, 0.0) } else { 0.0 };
        c.pan = finite_clamp(c.pan + m.pan, -1.0, 1.0, 0.0);
        c.detune = finite_clamp(c.detune + m.detune * 100.0, 0.0, 100.0, 0.0);
        c.spread = finite_clamp(c.spread + m.spread, 0.0, 1.0, 0.0);
        c.blend = finite_clamp(c.blend + m.blend, 0.0, 1.0, 1.0);
        c.position = finite_clamp(c.position, 0.0, 1.0, 0.0);
    }
    result
}

#[derive(Clone, Copy, Default)]
struct OscState {
    phases: [f64; MAX_UNISON],
    center_phase: f64,
    position: f32,
    gains: [f32; MAX_UNISON],
    cents: [f32; MAX_UNISON],
    pans: [f32; MAX_UNISON],
    center_gain: f32,
    center_pan: f32,
}

/// The modulation oscillator follows the voice's base pitch, independently of
/// each oscillator's octave, tuning and unison detune.
#[derive(Clone, Copy)]
struct Bandwidth {
    factor: f64,
    base_frequency: f64,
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
    fn start(c: OscControl, domain: f32, serial: u64, index: usize) -> Self {
        let random = f64::from(finite_clamp(c.random_phase, 0.0, 1.0, 0.0));
        let phase = f64::from(finite_clamp(c.phase, 0.0, 1.0, 0.0));
        let phases = std::array::from_fn(|i| {
            let seed =
                serial.wrapping_mul(0x9e37_79b9_7f4a_7c15).wrapping_add((index * (MAX_UNISON + 1) + i + 1) as u64);
            (phase + i as f64 * 0.173 + random * random_unit(seed)).rem_euclid(1.0)
        });
        let blend = if c.count == 1 { 1.0 } else { c.blend };
        let gains = std::array::from_fn(|i| if i < c.count { c.level * blend * domain / c.count as f32 } else { 0.0 });
        let cents = std::array::from_fn(|i| if i < c.count { lane_position(i, c.count) * c.detune } else { 0.0 });
        let pans = std::array::from_fn(|i| {
            if i < c.count { (c.pan + lane_position(i, c.count) * c.spread).clamp(-1.0, 1.0) } else { c.pan }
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
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn prepare<'a>(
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
    ) -> OscRender<'a> {
        if !c.enabled && self.center_gain == 0.0 && self.gains.iter().all(|gain| *gain == 0.0) {
            // A muted oscillator has no tail. Keep its controls ready for the next enable.
            self.position = c.position;
            self.cents = std::array::from_fn(|i| if i < c.count { lane_position(i, c.count) * c.detune } else { 0.0 });
            self.pans = std::array::from_fn(|i| {
                if i < c.count { (c.pan + lane_position(i, c.count) * c.spread).clamp(-1.0, 1.0) } else { c.pan }
            });
            self.center_pan = c.pan;
            return OscRender { lanes: std::array::from_fn(|_| LaneRender::silent()), center: LaneRender::silent() };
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
            let gain_target = if i < c.count { c.level * blend * domain / c.count as f32 } else { 0.0 };
            let cents_target = if i < c.count { lane_position(i, c.count) * c.detune } else { cents_start };
            let pan_target =
                if i < c.count { (c.pan + lane_position(i, c.count) * c.spread).clamp(-1.0, 1.0) } else { pan_start };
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
            c.enabled || center_gain != 0.0 || self.center_gain != 0.0 || lanes.iter().any(|lane| lane.advance),
            bandwidth,
            rate,
        );
        OscRender { lanes, center }
    }

    fn sample(&mut self, plan: &OscRender<'_>, modulation: Frame, warp: Frame, mix: f32, rate: f64) -> [f32; 2] {
        if !plan.center.advance {
            return [0.0; 2];
        }
        let mut out = [0.0; 2];
        for (i, lane) in plan.lanes.iter().enumerate() {
            if !lane.advance {
                continue;
            }
            let (value, frequency) = lane.sample(self.phases[i], modulation, warp, mix);
            out[0] += value[0];
            out[1] += value[1];
            self.phases[i] = (self.phases[i] + frequency * modulation.frequency / rate).rem_euclid(1.0);
        }
        let (value, frequency) = plan.center.sample(self.center_phase, modulation, warp, mix);
        out[0] += value[0];
        out[1] += value[1];
        // Keep the center phase running while the oscillator sounds, even at blend=1.
        if plan.center.advance {
            self.center_phase = (self.center_phase + frequency * modulation.frequency / rate).rem_euclid(1.0);
        }
        out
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
        Self { readers: None, advance: false, frequency: [0.0; 2], gain: [0.0; 2], pan: [[1.0; 2]; 2] }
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

    fn sample(&self, phase: f64, modulation: Frame, warp: Frame, mix: f32) -> ([f32; 2], f64) {
        let frequency = self.frequency[0] + (self.frequency[1] - self.frequency[0]) * f64::from(mix);
        let Some((from, to)) = &self.readers else { return ([0.0; 2], frequency) };
        let phase = warp.phase(modulation.phase(phase));
        let a = from.sample(phase);
        let value = (a + (to.sample(phase) - a) * mix) * modulation.ring as f32;
        let gain = self.gain[0] + (self.gain[1] - self.gain[0]) * mix;
        let pan = std::array::from_fn::<_, 2, _>(|ch| self.pan[0][ch] + (self.pan[1][ch] - self.pan[0][ch]) * mix);
        ([value * gain * pan[0], value * gain * pan[1]], frequency)
    }
}

struct OscRender<'a> {
    lanes: [LaneRender<'a>; MAX_UNISON],
    center: LaneRender<'a>,
}

fn poly_blep(phase: f64, delta: f64) -> f64 {
    if delta <= 0.0 {
        return 0.0;
    }
    if phase < delta {
        let x = phase / delta;
        x + x - x * x - 1.0
    } else if phase > 1.0 - delta {
        let x = (phase - 1.0) / delta;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}

fn sub_sample(shape: SubShape, phase: f64, frequency: f64, rate: f64) -> f32 {
    if frequency >= rate * 0.5 {
        return 0.0;
    }
    let delta = (frequency / rate).clamp(0.0, 0.499);
    (match shape {
        SubShape::Sine => (TAU * phase).sin(),
        SubShape::Triangle => 1.0 - 4.0 * (phase - 0.5).abs(),
        SubShape::Saw => 2.0 * phase - 1.0 - poly_blep(phase, delta),
        SubShape::Square => {
            (if phase < 0.5 { 1.0 } else { -1.0 }) + poly_blep(phase, delta) - poly_blep((phase + 0.5).fract(), delta)
        }
    }) as f32
}

#[derive(Clone, Copy, Default)]
struct Voice {
    note: Option<Note>,
    serial: u64,
    velocity: f32,
    target_velocity: f32,
    pitch: f64,
    glide_remaining: f64,
    oscillators: [OscState; 3],
    sub_phase: f64,
    noise: u32,
    envelopes: [AdsrState; 3],
    filters: FilterBank,
    modulator: Modulator,
    warp2: Modulator,
    matrix: Matrix,
}

#[derive(Clone, Copy)]
struct VoiceContext<'a> {
    render: RenderContext<'a>,
    bend: f64,
    wheel: f32,
    clock: LfoClock,
    filters: PreparedBank,
}

impl Voice {
    fn start(note: Note, velocity: f32, serial: u64, s: &Settings) -> Self {
        let controls = controls(s, matrix::Values::default());
        let domain = controls[0].count as f32;
        let mut envelopes = [AdsrState::default(); 3];
        for env in &mut envelopes {
            env.note_on();
        }
        Self {
            note: Some(note),
            serial,
            velocity: finite_clamp(velocity, 0.0, 1.0, 0.0),
            target_velocity: finite_clamp(velocity, 0.0, 1.0, 0.0),
            pitch: f64::from(note.key),
            oscillators: std::array::from_fn(|i| OscState::start(controls[i], domain, serial, i)),
            sub_phase: f64::from(finite_clamp(s.sub_settings.phase, 0.0, 1.0, 0.0)).rem_euclid(1.0),
            noise: (serial as u32).wrapping_mul(747_796_405) | 1,
            envelopes,
            ..Self::default()
        }
    }

    fn release(&mut self) {
        for env in &mut self.envelopes {
            env.release();
        }
    }

    fn choke(&mut self) {
        for env in &mut self.envelopes {
            env.choke();
        }
    }

    fn render(&mut self, context: VoiceContext<'_>, left: &mut [f32], right: &mut [f32]) -> bool {
        let VoiceContext { render, mut clock, .. } = context;
        let s = render.settings;
        let note = self.note.expect("active voice");
        let modulated = self.matrix.active(&s.matrix) || (self.glide_remaining > 0.0 && s.glide > 0.0);
        if !modulated {
            let sources = self.sources(note, context, clock, 0);
            let step = self.matrix.advance(&s.matrix, sources, render.rate, left.len());
            return self.render_chunk(context, step, left, right);
        }
        for (left, right) in left.chunks_mut(CONTROL_FRAMES).zip(right.chunks_mut(CONTROL_FRAMES)) {
            let sources = self.sources(note, context, clock, left.len() / 2);
            let step = self.matrix.advance(&s.matrix, sources, render.rate, left.len());
            if self.render_chunk(context, step, left, right) {
                return true;
            }
            clock.advance(&s.matrix.lfos, render.tempo_bpm, render.rate, left.len());
        }
        false
    }

    fn sources(&self, note: Note, context: VoiceContext<'_>, clock: LfoClock, preview: usize) -> SourceFrame {
        let RenderContext { settings: s, rate, tempo_bpm, .. } = context.render;
        let mut envs = self.envelopes;
        for (env, settings) in envs.iter_mut().zip(&s.matrix.envelopes) {
            for _ in 0..preview {
                env.next(settings, rate as f32);
            }
        }
        SourceFrame {
            velocity: self.velocity,
            key: note.key,
            wheel: context.wheel,
            envelopes: envs.map(|env| env.level()),
            tempo_bpm,
            free_phases: clock.phases(),
        }
    }

    fn render_chunk(&mut self, context: VoiceContext<'_>, step: Step, left: &mut [f32], right: &mut [f32]) -> bool {
        let VoiceContext { render, bend, filters, .. } = context;
        let RenderContext { tables, settings: s, rate, noise_scale, .. } = render;
        let note = self.note.expect("active voice");
        let gliding = self.glide_remaining > 0.0 && s.glide.is_finite() && s.glide > 0.0;
        let pitch_start = if gliding { self.pitch } else { f64::from(note.key) };
        self.pitch = if gliding {
            let elapsed = left.len() as f64 / rate;
            let fraction = (elapsed / self.glide_remaining).min(1.0);
            self.glide_remaining = (self.glide_remaining - elapsed).max(0.0);
            pitch_start + (f64::from(note.key) - pitch_start) * fraction
        } else {
            self.glide_remaining = 0.0;
            f64::from(note.key)
        };
        let base = |pitch: f64, voice_pitch: f32| {
            440.0 * 2.0_f64.powf((pitch - 69.0 + bend + f64::from(voice_pitch) * 12.0) / 12.0)
        };
        let base_start = base(pitch_start, step.before.voice.pitch);
        let base_end = base(self.pitch, step.after.voice.pitch);
        let shared = step.after.shared;
        let mut modulation = s.modulation;
        modulation.depth = finite_clamp(modulation.depth + shared.mod_depth, 0.0, 1.0, 0.0);
        modulation.amount = finite_clamp(modulation.amount + shared.warp1, 0.0, 1.0, 0.0);
        modulation.ratio = finite_clamp(modulation.ratio * 2.0_f32.powf(shared.mod_ratio * 3.0), 0.125, 8.0, 1.0);
        self.modulator.set(modulation, rate);
        self.warp2.set(
            modulation::Settings {
                mode: modulation::Mode::Off,
                ratio: 1.0,
                depth: 0.0,
                warp: s.warp2.mode,
                amount: finite_clamp(s.warp2.amount + shared.warp2, 0.0, 1.0, 0.0),
            },
            rate,
        );
        let bandwidth = Bandwidth {
            factor: self.modulator.bandwidth() * self.warp2.bandwidth(),
            base_frequency: base_start.max(base_end),
        };
        let controls = controls(s, step.after);
        let domain = controls[0].count as f32;
        let pitch_offset = |v: matrix::OscValues| finite_clamp(v.pitch * 12.0 + v.fine, -13.0, 13.0, 0.0);
        let plans: [_; 3] = std::array::from_fn(|i| {
            // The control's fine tuning is applied in prepare; matrix offsets are semitones.
            self.oscillators[i].prepare(
                controls[i],
                tables[i],
                base_start,
                base_end,
                pitch_offset(step.before.osc[i]),
                pitch_offset(step.after.osc[i]),
                domain,
                bandwidth,
                rate,
                left.len(),
            )
        });
        let mut bank = filters;
        if step.after.filters.iter().any(|v| v.cutoff != 0.0 || v.resonance != 0.0) {
            let prepared = std::array::from_fn(|i| {
                let f = s.filter.filters[i];
                let m = step.after.filters[i];
                let cutoff = finite_clamp(f.cutoff * 2.0_f32.powf(m.cutoff * 4.0), 20.0, 20000.0, f.cutoff);
                let resonance = finite_clamp(f.resonance * 2.0_f32.powf(m.resonance * 2.0), 0.5, 20.0, f.resonance);
                Prepared::new(f.mode, cutoff, resonance, rate)
            });
            bank = PreparedBank::from_filters(prepared, s.filter.routing);
        }
        self.filters.set(bank);
        let velocity_start = self.velocity;
        let k = (1.0 - (-(left.len() as f64) / (rate * CONTROL_SMOOTH_SECONDS)).exp()) as f32;
        self.velocity += (self.target_velocity - self.velocity) * k;
        let velocity_end = self.velocity;
        let gain = |v: matrix::Values| {
            let level = finite_clamp(1.0 + v.voice.level, 0.0, 2.0, 1.0);
            let p = pan_gains(v.voice.pan);
            [level * p[0], level * p[1]]
        };
        let gain_start = gain(step.before);
        let gain_end = gain(step.after);
        let scale = s.level / domain;
        let n = left.len().max(1) as f32;
        let sub_pan = pan_gains(s.sub_settings.pan + step.after.mix.sub_pan);
        let noise_pan = pan_gains(s.noise_pan + step.after.mix.noise_pan);
        let sub_level = finite_clamp(s.sub + step.after.mix.sub_level, 0.0, 1.0, 0.0);
        let noise_level = finite_clamp(s.noise + step.after.mix.noise_level, 0.0, 1.0, 0.0) * noise_scale;
        let sub_ratio = 2.0_f64.powi(s.sub_settings.octave.clamp(-3, -1));
        for (j, (l, r)) in left.iter_mut().zip(right).enumerate() {
            let env = self.envelopes[0].next(&s.matrix.envelopes[0], rate as f32);
            if self.envelopes[0].is_done() {
                return true;
            }
            for i in 1..3 {
                self.envelopes[i].next(&s.matrix.envelopes[i], rate as f32);
            }
            let mix = j as f32 / n;
            let lerp = |a: f32, b: f32| a + (b - a) * mix;
            let base_frequency = base_start + (base_end - base_start) * f64::from(mix);
            let modulation = self.modulator.next(base_frequency, rate);
            let warp = self.warp2.next(base_frequency, rate);
            let mut sources = [[0.0; 2]; 5];
            for i in 0..3 {
                sources[i] = self.oscillators[i].sample(&plans[i], modulation, warp, mix, rate);
            }
            let sub =
                sub_sample(s.sub_settings.shape, self.sub_phase, base_frequency * sub_ratio, rate) * sub_level * domain;
            self.sub_phase = (self.sub_phase + base_frequency * sub_ratio / rate).rem_euclid(1.0);
            self.noise ^= self.noise << 13;
            self.noise ^= self.noise >> 17;
            self.noise ^= self.noise << 5;
            let noise = (self.noise as f64 / u32::MAX as f64 * 2.0 - 1.0) as f32 * noise_level * domain;
            sources[3] = [sub * sub_pan[0], sub * sub_pan[1]];
            sources[4] = [noise * noise_pan[0], noise * noise_pan[1]];
            let [a, b] = self.filters.process(sources);
            let velocity = lerp(velocity_start, velocity_end);
            *l += a * scale * velocity * env * lerp(gain_start[0], gain_end[0]);
            *r += b * scale * velocity * env * lerp(gain_start[1], gain_end[1]);
        }
        false
    }
}

#[derive(Clone, Copy)]
struct Held {
    note: Note,
    velocity: f32,
    serial: u64,
}

impl Note {
    fn matches(self, other: Self) -> bool {
        self.channel == other.channel && self.key == other.key && other.id.is_none_or(|id| self.id == Some(id))
    }
}

#[derive(Clone)]
pub struct Synth {
    voices: [Voice; MAX_VOICES],
    held: [Option<Held>; MAX_VOICES],
    mono: Option<usize>,
    mode: VoiceMode,
    serial: u64,
    bends: [f64; 16],
    wheels: [f32; 16],
    clock: LfoClock,
}

impl Default for Synth {
    fn default() -> Self {
        Self {
            voices: [Voice::default(); MAX_VOICES],
            held: [None; MAX_VOICES],
            mono: None,
            mode: VoiceMode::Poly,
            serial: 0,
            bends: [0.0; 16],
            wheels: [0.0; 16],
            clock: LfoClock::default(),
        }
    }
}

impl Synth {
    pub fn reset(&mut self) {
        self.voices.fill(Voice::default());
        self.held.fill(None);
        self.mono = None;
        self.mode = VoiceMode::Poly;
        self.serial = 0;
        self.bends.fill(0.0);
        self.wheels.fill(0.0);
        self.clock = LfoClock::default();
    }

    /// Copy fixed DSP state without constructing a large temporary synthesizer.
    pub fn copy_state_from(&mut self, other: &Self) {
        self.voices.copy_from_slice(&other.voices);
        self.held.copy_from_slice(&other.held);
        self.mono = other.mono;
        self.mode = other.mode;
        self.serial = other.serial;
        self.bends = other.bends;
        self.wheels = other.wheels;
        self.clock = other.clock;
    }

    /// Pitch bend is expressed in semitones and is independent on each MIDI channel.
    pub fn bend(&mut self, channel: u8, semitones: f64) {
        if let Some(bend) = self.bends.get_mut(usize::from(channel)) {
            *bend = if semitones.is_finite() { semitones.clamp(-48.0, 48.0) } else { 0.0 };
        }
    }

    /// MIDI modulation wheel, normalized to the unipolar range.
    pub fn wheel(&mut self, channel: u8, value: f32) {
        if let Some(wheel) = self.wheels.get_mut(usize::from(channel)) {
            *wheel = finite_clamp(value, 0.0, 1.0, 0.0);
        }
    }

    /// Apply live voice-mode changes and report any voices that no longer sound.
    pub fn set_mode(&mut self, mode: VoiceMode, mut ended: impl FnMut(Note)) {
        if mode == self.mode {
            return;
        }
        if self.mode == VoiceMode::Poly {
            let keep = self
                .voices
                .iter()
                .enumerate()
                .filter(|(_, v)| v.note.is_some())
                .max_by_key(|(_, v)| (u8::from(!v.envelopes[0].is_releasing_or_done()), v.serial))
                .map(|(i, _)| i);
            self.held.fill(None);
            let mut h = 0;
            for (i, voice) in self.voices.iter_mut().enumerate() {
                if let Some(note) = voice.note {
                    if !voice.envelopes[0].is_releasing_or_done() {
                        self.held[h] = Some(Held { note, velocity: voice.target_velocity, serial: voice.serial });
                        h += 1;
                    } else if Some(i) != keep {
                        ended(note);
                    }
                    if Some(i) != keep {
                        voice.note = None;
                    }
                }
            }
            self.mono = keep;
        } else if mode == VoiceMode::Poly {
            let sounding = self.mono.and_then(|i| self.voices[i].note);
            for held in self.held.iter_mut().filter_map(Option::take) {
                if Some(held.note) != sounding {
                    ended(held.note);
                }
            }
            self.mono = None;
        }
        self.mode = mode;
    }

    fn latest(&self) -> Option<Held> {
        self.held.iter().flatten().max_by_key(|h| h.serial).copied()
    }

    fn retarget(&mut self, index: usize, held: Held, s: &Settings, legato: bool) {
        let voice = &mut self.voices[index];
        let pitch = voice.pitch;
        if legato && !voice.envelopes[0].is_releasing_or_done() {
            voice.note = Some(held.note);
            voice.serial = held.serial;
            voice.target_velocity = held.velocity;
        } else if voice.envelopes[0].level() > 0.0 {
            voice.note = Some(held.note);
            voice.serial = held.serial;
            voice.target_velocity = held.velocity;
            for envelope in &mut voice.envelopes {
                envelope.retrigger();
            }
        } else {
            *voice = Voice::start(held.note, held.velocity, held.serial, s);
        }
        if s.glide.is_finite() && s.glide > 0.0 {
            voice.pitch = pitch;
            voice.glide_remaining = f64::from(s.glide);
        } else {
            voice.pitch = f64::from(held.note.key);
            voice.glide_remaining = 0.0;
        }
    }

    pub fn note_on(&mut self, note: Note, velocity: f32, s: &Settings, mut ended: impl FnMut(Note)) {
        self.set_mode(s.voice_mode, &mut ended);
        if velocity <= 0.0 {
            self.note_off(note, false, s, ended);
            return;
        }
        self.serial = self.serial.wrapping_add(1);
        if self.mode != VoiceMode::Poly {
            // Repeated note IDs replace the previous press.
            for h in &mut self.held {
                if h.is_some_and(|h| h.note == note) {
                    *h = None;
                }
            }
            let held = Held { note, velocity: velocity.clamp(0.0, 1.0), serial: self.serial };
            let slot = self
                .held
                .iter()
                .position(Option::is_none)
                .unwrap_or_else(|| self.held.iter().enumerate().min_by_key(|(_, h)| h.unwrap().serial).unwrap().0);
            let evicted = self.held[slot].replace(held);
            let sounding = self.mono.and_then(|i| self.voices[i].note);
            if let Some(old) = evicted
                && Some(old.note) != sounding
            {
                ended(old.note);
            }
            if let Some(index) = self.mono {
                if let Some(old) = sounding
                    && !self.held.iter().flatten().any(|h| h.note == old)
                    && old != note
                {
                    ended(old);
                }
                self.retarget(index, held, s, self.mode == VoiceMode::Legato);
            } else {
                let index = self.voices.iter().position(|v| v.note.is_none()).unwrap_or(0);
                self.voices[index] = Voice::start(note, velocity, self.serial, s);
                self.mono = Some(index);
            }
            return;
        }
        let index = self
            .voices
            .iter()
            .position(|v| v.note.is_none())
            .unwrap_or_else(|| self.voices.iter().enumerate().min_by_key(|(_, v)| v.serial).unwrap().0);
        if let Some(stolen) = self.voices[index].note {
            ended(stolen);
        }
        self.voices[index] = Voice::start(note, velocity, self.serial, s);
    }

    pub fn note_off(&mut self, note: Note, choke: bool, s: &Settings, mut ended: impl FnMut(Note)) {
        if self.mode != VoiceMode::Poly {
            let sounding = self.mono.and_then(|i| self.voices[i].note);
            for held in &mut self.held {
                if held.is_some_and(|h| h.note.matches(note)) {
                    let h = held.take().unwrap();
                    if Some(h.note) != sounding {
                        ended(h.note);
                    }
                }
            }
            if let Some(index) = self.mono
                && let Some(current) = self.voices[index].note
                && current.matches(note)
            {
                if let Some(next) = self.latest() {
                    ended(current);
                    self.retarget(index, next, s, self.mode == VoiceMode::Legato && !choke);
                } else if choke {
                    self.voices[index].choke();
                } else {
                    self.voices[index].release();
                }
            }
            return;
        }
        for voice in &mut self.voices {
            if voice.note.is_some_and(|n| n.matches(note)) {
                if choke {
                    voice.choke();
                } else {
                    voice.release();
                }
            }
        }
    }

    pub fn all_off(&mut self, channel: u8, choke: bool, s: &Settings, mut ended: impl FnMut(Note)) {
        if self.mode != VoiceMode::Poly {
            let held = self.held;
            for h in held.into_iter().flatten().filter(|h| h.note.channel == channel) {
                self.note_off(h.note, choke, s, &mut ended);
            }
            if let Some(index) = self.mono
                && let Some(note) = self.voices[index].note
                && note.channel == channel
            {
                self.note_off(note, choke, s, ended);
            }
            return;
        }
        for voice in &mut self.voices {
            if voice.note.is_some_and(|n| n.channel == channel) {
                if choke {
                    voice.choke();
                } else {
                    voice.release();
                }
            }
        }
    }

    pub fn render(&mut self, render: RenderContext<'_>, output: (&mut [f32], &mut [f32]), mut ended: impl FnMut(Note)) {
        let (left, right) = output;
        let s = render.settings;
        let rate = render.rate;
        assert_eq!(left.len(), right.len());
        if !rate.is_finite() || rate <= 0.0 {
            return;
        }
        self.set_mode(s.voice_mode, &mut ended);
        let filters = PreparedBank::new(s.filter, rate);
        for (index, voice) in self.voices.iter_mut().enumerate() {
            if let Some(note) = voice.note
                && voice.render(
                    VoiceContext {
                        render,
                        bend: self.bends.get(usize::from(note.channel)).copied().unwrap_or(0.0),
                        wheel: self.wheels.get(usize::from(note.channel)).copied().unwrap_or(0.0),
                        clock: self.clock,
                        filters,
                    },
                    left,
                    right,
                )
            {
                voice.note = None;
                if self.mono == Some(index) {
                    self.mono = None;
                }
                ended(note);
            }
        }
        self.clock.advance(&s.matrix.lfos, render.tempo_bpm, rate, left.len());
    }

    pub fn active(&self) -> bool {
        self.voices.iter().any(|v| v.note.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        let mut settings = Settings { detune: 20.0, spread: 1.0, ..Settings::default() };
        settings.matrix.envelopes[0] =
            matrix::Adsr { attack: 0.001, decay: 0.001, sustain: 1.0, release: 0.01, ..matrix::Adsr::default() };
        settings
    }

    fn render(
        synth: &mut Synth,
        table: &Wavetable,
        settings: &Settings,
        rate: f64,
        left: &mut [f32],
        right: &mut [f32],
        ended: impl FnMut(Note),
    ) {
        synth.render(
            RenderContext { tables: [table; 3], settings, rate, noise_scale: 1.0, tempo_bpm: 120.0 },
            (left, right),
            ended,
        );
    }

    #[test]
    fn note_release_ends_and_leaves_silence() {
        let table = factory_table();
        let mut synth = Synth::default();
        let note = Note { channel: 0, key: 69, id: Some(1) };
        synth.note_on(note, 1.0, &settings(), |_| {});
        let (mut l, mut r) = ([0.0; 1024], [0.0; 1024]);
        render(&mut synth, &table, &settings(), 48000.0, &mut l, &mut r, |_| {});
        assert!(l.iter().any(|x| x.abs() > 0.1));
        assert_eq!(l, r);
        synth.note_off(note, false, &settings(), |_| {});
        l.fill(0.0);
        r.fill(0.0);
        let mut ended = Vec::new();
        render(&mut synth, &table, &settings(), 48000.0, &mut l, &mut r, |n| ended.push(n));
        assert_eq!(ended, [note]);
        assert!(!synth.active());
        assert!(l[500..].iter().all(|x| *x == 0.0));
    }

    #[test]
    fn filter_changes_the_running_voice_without_retriggering() {
        let table = factory_table();
        let mut synth = Synth::default();
        let note = Note { channel: 0, key: 69, id: Some(1) };
        let mut s = settings();
        synth.note_on(note, 1.0, &s, |_| {});
        let (mut l, mut r) = (vec![0.0; 24000], vec![0.0; 24000]);
        render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |_| {});
        let rms = |v: &[f32]| (v.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / v.len() as f64).sqrt();
        let dry = rms(&l[12000..]);
        s.filter.filters[0].mode = crate::filter::Mode::LowPass;
        s.filter.filters[0].cutoff = 80.0;
        l.fill(0.0);
        r.fill(0.0);
        render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |_| {});
        let filtered = rms(&l[12000..]);
        assert!(filtered < dry * 0.04, "{filtered} vs {dry}");
        assert!(synth.active());
        assert_eq!(l, r);
    }

    #[test]
    fn ring_modulation_changes_the_rendered_spectrum_and_can_be_disabled_live() {
        let table = factory_table();
        let mut synth = Synth::default();
        let mut s = settings();
        let note = Note { channel: 0, key: 69, id: Some(1) };
        synth.note_on(note, 1.0, &s, |_| {});
        let (mut l, mut r) = (vec![0.0; 24000], vec![0.0; 24000]);
        let magnitude = |samples: &[f32], hz: f64| {
            let (re, im) = samples.iter().enumerate().fold((0.0, 0.0), |(re, im), (i, &v)| {
                let p = TAU * hz * i as f64 / 48000.0;
                (re + f64::from(v) * p.cos(), im + f64::from(v) * p.sin())
            });
            re.hypot(im) / samples.len() as f64
        };
        render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |_| {});
        let dry = magnitude(&l[12000..], 440.0);
        s.modulation = modulation::Settings { mode: modulation::Mode::Ring, depth: 1.0, ..Default::default() };
        l.fill(0.0);
        r.fill(0.0);
        render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |_| {});
        let fundamental = magnitude(&l[12000..], 440.0);
        let octave = magnitude(&l[12000..], 880.0);
        assert!(fundamental < dry * 0.01, "{fundamental} vs {dry}");
        assert!(octave > dry * 0.4, "{octave} vs {dry}");
        s.modulation.mode = modulation::Mode::Off;
        l.fill(0.0);
        r.fill(0.0);
        render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |_| {});
        assert!((magnitude(&l[12000..], 440.0) - dry).abs() < dry * 0.01);
        assert!(synth.active());
    }

    #[test]
    fn phase_warp_and_modulation_remain_finite_on_high_notes() {
        let table = factory_table();
        let mut synth = Synth::default();
        let s = Settings {
            unison: 4,
            modulation: modulation::Settings {
                mode: modulation::Mode::Frequency,
                ratio: 8.0,
                depth: 1.0,
                warp: modulation::Warp::Fold,
                amount: 1.0,
            },
            ..settings()
        };
        synth.note_on(Note { channel: 0, key: 127, id: None }, 1.0, &s, |_| {});
        let (mut l, mut r) = ([0.0; 1024], [0.0; 1024]);
        render(&mut synth, &table, &s, 8000.0, &mut l, &mut r, |_| {});
        assert!(l.iter().chain(&r).all(|v| v.is_finite()));
    }

    #[test]
    fn low_tuned_oscillators_reject_harmonics_that_modulate_above_nyquist() {
        // The voice base is A6 (1760 Hz), while B/C are four octaves lower.
        // The shared phase modulator still runs at 3520 Hz. A fourth-harmonic
        // table therefore has strong sidebands beyond the 48 kHz Nyquist.
        let wave: Vec<f32> = (0..TABLE_SIZE).map(|i| (TAU * 4.0 * i as f64 / TABLE_SIZE as f64).sin() as f32).collect();
        let table = Wavetable::from_frames(&[&wave]).unwrap();
        let magnitude = |samples: &[f32], hz: f64| {
            let (re, im) = samples.iter().enumerate().fold((0.0, 0.0), |(re, im), (i, &v)| {
                let p = TAU * hz * i as f64 / 48000.0;
                (re + f64::from(v) * p.cos(), im + f64::from(v) * p.sin())
            });
            re.hypot(im) / samples.len() as f64
        };
        for oscillator in [1, 2] {
            let mut s = settings();
            s.osc_a.enabled = false;
            let low = if oscillator == 1 { &mut s.osc_b } else { &mut s.osc_c };
            low.enabled = true;
            low.octave = -4;
            low.level = 1.0;
            let mut synth = Synth::default();
            synth.note_on(Note { channel: 0, key: 93, id: None }, 1.0, &s, |_| {});
            let (mut l, mut r) = (vec![0.0; 24000], vec![0.0; 24000]);
            render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |_| {});
            assert!(magnitude(&l[12000..], 440.0) > 0.05, "dry oscillator {oscillator} is inaudible");

            s.modulation =
                modulation::Settings { mode: modulation::Mode::Phase, ratio: 2.0, depth: 1.0, ..Default::default() };
            l.fill(0.0);
            r.fill(0.0);
            render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |_| {});
            // The seventh upper sideband is 25080 Hz and folds to 22920 Hz.
            let alias = magnitude(&l[12000..], 22920.0);
            assert!(alias < 1e-5, "oscillator {oscillator} aliases at {alias}");
        }
    }

    #[test]
    fn matrix_routes_pitch_and_pan_to_the_running_voice() {
        use crate::matrix::{Route, Source, Target};
        let table = factory_table();
        let mut synth = Synth::default();
        let mut s = settings();
        let note = Note { channel: 0, key: 69, id: Some(1) };
        synth.note_on(note, 1.0, &s, |_| {});
        let (mut l, mut r) = (vec![0.0; 24000], vec![0.0; 24000]);
        render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |_| {});
        s.matrix.routes[0] =
            Route { source: Source::Velocity, target: Target::Pitch, amount: 1.0, ..Default::default() };
        s.matrix.routes[1] = Route { source: Source::Velocity, target: Target::Pan, amount: 1.0, ..Default::default() };
        l.fill(0.0);
        r.fill(0.0);
        render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |_| {});
        let magnitude = |samples: &[f32], hz: f64| {
            let (re, im) = samples.iter().enumerate().fold((0.0, 0.0), |(re, im), (i, &v)| {
                let p = TAU * hz * i as f64 / 48000.0;
                (re + f64::from(v) * p.cos(), im + f64::from(v) * p.sin())
            });
            re.hypot(im) / samples.len() as f64
        };
        let octave = magnitude(&r[12000..], 880.0);
        assert!(octave > 0.07, "{octave}");
        assert!(magnitude(&r[12000..], 440.0) < octave * 0.01);
        assert!(l[12000..].iter().all(|x| x.abs() < 1e-5));
        assert!(synth.active());
    }

    #[test]
    fn lfo_modulates_rendered_level_and_stops_smoothly() {
        use crate::matrix::{Route, Source, Target};
        let table = factory_table();
        let mut synth = Synth::default();
        let mut s = settings();
        s.matrix.lfos[0].rate = matrix::LfoRate::Hz(5.0);
        s.matrix.routes[0] = Route { source: Source::Lfo1, target: Target::Level, amount: 0.9, ..Default::default() };
        synth.note_on(Note { channel: 0, key: 69, id: None }, 1.0, &s, |_| {});
        let (mut l, mut r) = (vec![0.0; 24000], vec![0.0; 24000]);
        render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |_| {});
        let rms = |v: &[f32]| (v.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / v.len() as f64).sqrt();
        let quiet = rms(&l[7100..8100]);
        let loud = rms(&l[2300..3300]);
        assert!(loud > quiet * 5.0, "{loud} vs {quiet}");
        s.matrix.routes[0] = Route::default();
        l.fill(0.0);
        r.fill(0.0);
        render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |_| {});
        let steady = rms(&l[12000..]);
        assert!((steady - 0.2 / 2.0_f64.sqrt()).abs() < 0.002, "{steady}");
    }

    #[test]
    fn legato_keeps_the_envelope_and_returns_to_the_previous_held_note() {
        let table = factory_table();
        let mut synth = Synth::default();
        let s = Settings { voice_mode: VoiceMode::Legato, ..settings() };
        let a = Note { channel: 0, key: 60, id: Some(1) };
        let b = Note { channel: 0, key: 67, id: Some(2) };
        let (mut l, mut r) = ([0.0; 1024], [0.0; 1024]);
        let mut ended = Vec::new();
        synth.note_on(a, 1.0, &s, |n| ended.push(n));
        render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |n| ended.push(n));
        let i = synth.mono.unwrap();
        let phase = synth.voices[i].oscillators[0].phases[0];
        let level = synth.voices[i].envelopes[0].level();
        synth.note_on(b, 1.0, &s, |n| ended.push(n));
        assert_eq!(synth.voices[i].oscillators[0].phases[0], phase);
        assert_eq!(synth.voices[i].envelopes[0].level(), level);
        l.fill(0.0);
        r.fill(0.0);
        render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |n| ended.push(n));
        assert!(l.iter().any(|v| v.abs() > 0.1));
        synth.note_off(b, false, &s, |n| ended.push(n));
        assert_eq!(ended, [b]);
        assert_eq!(synth.voices[i].note, Some(a));
        synth.note_off(a, false, &s, |n| ended.push(n));
        l.fill(0.0);
        r.fill(0.0);
        render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |n| ended.push(n));
        assert_eq!(ended, [b, a]);
        assert!(!synth.active());
        assert!(l[600..].iter().all(|v| *v == 0.0));
    }

    #[test]
    fn mono_retriggers_and_portamento_reaches_the_expected_pitch() {
        let table = factory_table();
        let mut synth = Synth::default();
        let s = Settings { voice_mode: VoiceMode::Mono, glide: 0.05, ..settings() };
        let a = Note { channel: 0, key: 60, id: Some(1) };
        let b = Note { channel: 0, key: 72, id: Some(2) };
        synth.note_on(a, 1.0, &s, |_| {});
        let (mut l, mut r) = (vec![0.0; 2400], vec![0.0; 2400]);
        render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |_| {});
        let i = synth.mono.unwrap();
        synth.note_on(b, 1.0, &s, |_| {});
        assert_eq!(synth.voices[i].envelopes[0].level(), 1.0);
        assert_eq!(synth.voices[i].pitch, 60.0);
        l.fill(0.0);
        r.fill(0.0);
        render(&mut synth, &table, &s, 48000.0, &mut l[..1200], &mut r[..1200], |_| {});
        assert!((synth.voices[i].pitch - 66.0).abs() < 1e-6);
        render(&mut synth, &table, &s, 48000.0, &mut l[1200..], &mut r[1200..], |_| {});
        assert!((synth.voices[i].pitch - 72.0).abs() < 1e-5);
        let crossings = l[1800..].windows(2).filter(|p| p[0] <= 0.0 && p[1] > 0.0).count();
        assert!((5..=7).contains(&crossings), "{crossings}");
    }

    #[test]
    fn releasing_a_suppressed_note_does_not_reactivate_it() {
        let table = factory_table();
        let mut synth = Synth::default();
        let s = Settings { voice_mode: VoiceMode::Legato, ..settings() };
        let a = Note { channel: 0, key: 60, id: Some(1) };
        let b = Note { channel: 0, key: 64, id: Some(2) };
        let mut ended = Vec::new();
        synth.note_on(a, 1.0, &s, |n| ended.push(n));
        synth.note_on(b, 1.0, &s, |n| ended.push(n));
        synth.note_off(a, false, &s, |n| ended.push(n));
        assert_eq!(ended, [a]);
        synth.note_off(b, false, &s, |n| ended.push(n));
        let (mut l, mut r) = ([0.0; 1024], [0.0; 1024]);
        render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |n| ended.push(n));
        assert_eq!(ended, [a, b]);
        assert!(!synth.active());
        assert!(l.iter().all(|v| *v == 0.0));
    }

    #[test]
    fn switching_voice_modes_preserves_held_notes_and_reports_terminated_notes() {
        let table = factory_table();
        let mut synth = Synth::default();
        let poly = settings();
        let mono = Settings { voice_mode: VoiceMode::Legato, ..poly };
        let a = Note { channel: 0, key: 60, id: Some(1) };
        let b = Note { channel: 0, key: 64, id: Some(2) };
        let c = Note { channel: 1, key: 67, id: Some(3) };
        let mut ended = Vec::new();
        for note in [a, b, c] {
            synth.note_on(note, 1.0, &poly, |n| ended.push(n));
        }
        let (mut l, mut r) = ([0.0; 1024], [0.0; 1024]);
        render(&mut synth, &table, &mono, 48000.0, &mut l, &mut r, |n| ended.push(n));
        assert!(ended.is_empty());
        assert_eq!(synth.voices.iter().filter(|v| v.note.is_some()).count(), 1);
        synth.note_off(c, false, &mono, |n| ended.push(n));
        assert_eq!(ended, [c]);
        assert_eq!(synth.voices[synth.mono.unwrap()].note, Some(b));
        synth.set_mode(VoiceMode::Poly, |n| ended.push(n));
        assert_eq!(ended, [c, a]);
        synth.note_off(b, false, &poly, |n| ended.push(n));
        l.fill(0.0);
        r.fill(0.0);
        render(&mut synth, &table, &poly, 48000.0, &mut l, &mut r, |n| ended.push(n));
        assert_eq!(ended, [c, a, b]);
        assert!(!synth.active());
    }

    #[test]
    fn unison_spreads_stereo_and_channels_release_independently() {
        let table = factory_table();
        let mut synth = Synth::default();
        let a = Note { channel: 0, key: 60, id: Some(3) };
        let b = Note { channel: 1, key: 60, id: Some(3) };
        let s = Settings { unison: 3, ..settings() };
        synth.note_on(a, 1.0, &s, |_| {});
        synth.note_on(b, 1.0, &s, |_| {});
        synth.all_off(0, true, &s, |_| {});
        let (mut l, mut r) = ([0.0; 1024], [0.0; 1024]);
        let mut ended = Vec::new();
        render(&mut synth, &table, &s, 48000.0, &mut l, &mut r, |n| ended.push(n));
        assert_eq!(ended, [a]);
        assert!(synth.active());
        assert!(l.iter().zip(r).any(|(l, r)| (*l - r).abs() > 0.01));
    }
}

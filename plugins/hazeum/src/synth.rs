// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Polyphonic voice rendering. All callback state and scratch storage are fixed-size.

use std::f64::consts::TAU;

use dsp::wavetable::{Wavetable, TABLE_SIZE};

use crate::filter::{FilterBank, Prepared, PreparedBank};
use crate::matrix::{self, AdsrState, LfoClock, Matrix, SourceFrame, Step};
use crate::modulation::{self, Modulator};
use crate::sources::voice::SourceContext;

pub const MAX_VOICES: usize = 32;
pub const MAX_UNISON: usize = 16;
/// Includes the independent center lane used by unison blend.
pub const MAX_RENDERED_UNISON_LANES: usize = MAX_VOICES * (MAX_UNISON + 1) * 3;
mod oscillator;
mod settings;
use oscillator::{controls, Bandwidth, OscState};
pub use settings::{OscillatorBSettings, OscillatorExtras, Settings, SubSettings, SubShape, VoiceMode};

const CONTROL_FRAMES: usize = 16;
const CONTROL_SMOOTH_SECONDS: f64 = 0.005;

/// Borrowed snapshots remain valid for one render call, including during an oversampling fade.
#[derive(Clone, Copy)]
pub struct RenderContext<'a> {
    pub tables: [&'a Wavetable; 3],
    pub spectra: [Option<&'a crate::sources::spectral::Spectrum>; 3],
    pub sources: Option<&'a crate::sources::SourceSnapshot>,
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
    Wavetable::from_frames(&frames.iter().map(Vec::as_slice).collect::<Vec<_>>())
        .expect("valid factory frames")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Note {
    pub channel: u8,
    pub key: u8,
    pub id: Option<i32>,
}

fn finite_clamp(value: f32, min: f32, max: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}

fn pan_gains(pan: f32) -> [f32; 2] {
    let pan = finite_clamp(pan, -1.0, 1.0, 0.0);
    [(1.0 - pan).sqrt(), (1.0 + pan).sqrt()]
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
            (if phase < 0.5 { 1.0 } else { -1.0 }) + poly_blep(phase, delta)
                - poly_blep((phase + 0.5).fract(), delta)
        }
    }) as f32
}

#[derive(Clone, Copy, Default)]
struct Voice {
    note: Option<Note>,
    serial: u64,
    velocity: f32,
    target_velocity: f32,
    random: f32,
    poly_pressure: f32,
    sustained: bool,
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
    pressure: f32,
    clock: LfoClock,
    filters: PreparedBank,
}

fn note_random(serial: u64) -> f32 {
    let mut z = serial.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    let unit = (z >> 40) as f32 * (1.0 / ((1u32 << 24) as f32));
    (unit * 2.0 - 1.0).clamp(-1.0, 1.0)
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
            random: note_random(serial),
            poly_pressure: 0.0,
            sustained: false,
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

    fn render(
        &mut self,
        context: VoiceContext<'_>,
        left: &mut [f32],
        right: &mut [f32],
        mut direct: Option<(&mut [f32], &mut [f32])>,
    ) -> bool {
        let VoiceContext {
            render, mut clock, ..
        } = context;
        let s = render.settings;
        let note = self.note.expect("active voice");
        let modulated =
            self.matrix.active(&s.matrix) || (self.glide_remaining > 0.0 && s.glide > 0.0);
        if !modulated {
            let sources = self.sources(note, context, clock, 0);
            let step = self
                .matrix
                .advance(&s.matrix, sources, render.rate, left.len());
            return self.render_chunk(context, step, left, right, direct);
        }
        for (index, (left, right)) in left
            .chunks_mut(CONTROL_FRAMES)
            .zip(right.chunks_mut(CONTROL_FRAMES))
            .enumerate()
        {
            let offset = index * CONTROL_FRAMES;
            let direct = direct.as_mut().map(|(l, r)| {
                (
                    &mut l[offset..offset + left.len()],
                    &mut r[offset..offset + left.len()],
                )
            });
            let sources = self.sources(note, context, clock, left.len() / 2);
            let step = self
                .matrix
                .advance(&s.matrix, sources, render.rate, left.len());
            if self.render_chunk(context, step, left, right, direct) {
                return true;
            }
            clock.advance(&s.matrix.lfos, render.tempo_bpm, render.rate, left.len());
        }
        false
    }

    fn sources(
        &self,
        note: Note,
        context: VoiceContext<'_>,
        clock: LfoClock,
        preview: usize,
    ) -> SourceFrame {
        let RenderContext {
            settings: s,
            rate,
            tempo_bpm,
            ..
        } = context.render;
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
            aftertouch: context.pressure.max(self.poly_pressure),
            random: self.random,
            envelopes: envs.map(|env| env.level()),
            tempo_bpm,
            free_phases: clock.phases(),
        }
    }

    fn render_chunk(
        &mut self,
        context: VoiceContext<'_>,
        step: Step,
        left: &mut [f32],
        right: &mut [f32],
        mut direct: Option<(&mut [f32], &mut [f32])>,
    ) -> bool {
        let VoiceContext {
            render,
            bend,
            filters,
            ..
        } = context;
        let RenderContext {
            tables,
            settings: s,
            rate,
            noise_scale,
            ..
        } = render;
        let note = self.note.expect("active voice");
        let gliding = self.glide_remaining > 0.0 && s.glide.is_finite() && s.glide > 0.0;
        let pitch_start = if gliding {
            self.pitch
        } else {
            f64::from(note.key)
        };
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
        modulation.ratio = finite_clamp(
            modulation.ratio * 2.0_f32.powf(shared.mod_ratio * 3.0),
            0.125,
            8.0,
            1.0,
        );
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
        let pitch_offset =
            |v: matrix::OscValues| finite_clamp(v.pitch * 12.0 + v.fine, -13.0, 13.0, 0.0);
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
                SourceContext {
                    settings: s.sources[i],
                    bank: render.sources.map(|sources| &sources.banks[i]),
                    spectrum: render.spectra[i],
                    revision: render.sources.map_or(0, |sources| sources.revisions[i]),
                    key: note.key,
                    velocity: self.target_velocity,
                    rate,
                },
            )
        });
        let mut bank = filters;
        if step
            .after
            .filters
            .iter()
            .any(|v| v.cutoff != 0.0 || v.resonance != 0.0)
        {
            let prepared = std::array::from_fn(|i| {
                let f = s.filter.filters[i];
                let m = step.after.filters[i];
                let cutoff = finite_clamp(
                    f.cutoff * 2.0_f32.powf(m.cutoff * 4.0),
                    20.0,
                    20000.0,
                    f.cutoff,
                );
                let resonance = finite_clamp(
                    f.resonance * 2.0_f32.powf(m.resonance * 2.0),
                    0.5,
                    20.0,
                    f.resonance,
                );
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
        let noise_level =
            finite_clamp(s.noise + step.after.mix.noise_level, 0.0, 1.0, 0.0) * noise_scale;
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
            let sub = sub_sample(
                s.sub_settings.shape,
                self.sub_phase,
                base_frequency * sub_ratio,
                rate,
            ) * sub_level
                * domain;
            self.sub_phase = (self.sub_phase + base_frequency * sub_ratio / rate).rem_euclid(1.0);
            self.noise ^= self.noise << 13;
            self.noise ^= self.noise >> 17;
            self.noise ^= self.noise << 5;
            let noise =
                (self.noise as f64 / u32::MAX as f64 * 2.0 - 1.0) as f32 * noise_level * domain;
            sources[3] = [sub * sub_pan[0], sub * sub_pan[1]];
            sources[4] = [noise * noise_pan[0], noise * noise_pan[1]];
            let [[a, b], [direct_a, direct_b]] = self.filters.process_buses(sources);
            let velocity = lerp(velocity_start, velocity_end);
            let gain_l = scale * velocity * env * lerp(gain_start[0], gain_end[0]);
            let gain_r = scale * velocity * env * lerp(gain_start[1], gain_end[1]);
            *l += (a + if direct.is_none() { direct_a } else { 0.0 }) * gain_l;
            *r += (b + if direct.is_none() { direct_b } else { 0.0 }) * gain_r;
            if let Some((dl, dr)) = &mut direct {
                dl[j] += direct_a * gain_l;
                dr[j] += direct_b * gain_r;
            }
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
        self.channel == other.channel
            && self.key == other.key
            && other.id.is_none_or(|id| self.id == Some(id))
    }
}

#[derive(Clone)]
pub struct Synth {
    // Allocate voice storage at construction. Alternative sources retain
    // fixed-size grain and spectral state, which must never live on the
    // callback's stack or be allocated when a note starts.
    voices: Box<[Voice]>,
    held: [Option<Held>; MAX_VOICES],
    mono: Option<usize>,
    mode: VoiceMode,
    serial: u64,
    bends: [f64; 16],
    wheels: [f32; 16],
    pressures: [f32; 16],
    sustain: [bool; 16],
    clock: LfoClock,
}

impl Default for Synth {
    fn default() -> Self {
        Self {
            voices: vec![Voice::default(); MAX_VOICES].into_boxed_slice(),
            held: [None; MAX_VOICES],
            mono: None,
            mode: VoiceMode::Poly,
            serial: 0,
            bends: [0.0; 16],
            wheels: [0.0; 16],
            pressures: [0.0; 16],
            sustain: [false; 16],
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
        self.pressures.fill(0.0);
        self.sustain.fill(false);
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
        self.pressures = other.pressures;
        self.sustain = other.sustain;
        self.clock = other.clock;
    }

    /// Pitch bend is expressed in semitones and is independent on each MIDI channel.
    pub fn bend(&mut self, channel: u8, semitones: f64) {
        if let Some(bend) = self.bends.get_mut(usize::from(channel)) {
            *bend = if semitones.is_finite() {
                semitones.clamp(-48.0, 48.0)
            } else {
                0.0
            };
        }
    }

    /// MIDI modulation wheel, normalized to the unipolar range.
    pub fn wheel(&mut self, channel: u8, value: f32) {
        if let Some(wheel) = self.wheels.get_mut(usize::from(channel)) {
            *wheel = finite_clamp(value, 0.0, 1.0, 0.0);
        }
    }

    /// MIDI channel aftertouch (channel pressure), normalized to [0, 1].
    pub fn aftertouch(&mut self, channel: u8, value: f32) {
        if let Some(pressure) = self.pressures.get_mut(usize::from(channel)) {
            *pressure = finite_clamp(value, 0.0, 1.0, 0.0);
        }
    }

    /// MIDI polyphonic key pressure for a specific note, normalized to [0, 1].
    pub fn poly_aftertouch(&mut self, channel: u8, key: u8, value: f32) {
        let value = finite_clamp(value, 0.0, 1.0, 0.0);
        for voice in &mut self.voices {
            if voice
                .note
                .is_some_and(|n| n.channel == channel && n.key == key)
            {
                voice.poly_pressure = value;
            }
        }
    }

    /// MIDI CC64 sustain pedal. Releasing the pedal releases all sustained voices on the channel.
    pub fn sustain(&mut self, channel: u8, down: bool) {
        let Some(pedal) = self.sustain.get_mut(usize::from(channel)) else {
            return;
        };
        if *pedal == down {
            return;
        }
        *pedal = down;
        if !down {
            for voice in &mut self.voices {
                if voice.sustained && voice.note.is_some_and(|n| n.channel == channel) {
                    voice.sustained = false;
                    voice.release();
                }
            }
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
                        self.held[h] = Some(Held {
                            note,
                            velocity: voice.target_velocity,
                            serial: voice.serial,
                        });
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

    pub fn note_on(
        &mut self,
        note: Note,
        velocity: f32,
        s: &Settings,
        mut ended: impl FnMut(Note),
    ) {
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
            let held = Held {
                note,
                velocity: velocity.clamp(0.0, 1.0),
                serial: self.serial,
            };
            let slot = self
                .held
                .iter()
                .position(Option::is_none)
                .unwrap_or_else(|| {
                    self.held
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, h)| h.unwrap().serial)
                        .unwrap()
                        .0
                });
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
                let index = self
                    .voices
                    .iter()
                    .position(|v| v.note.is_none())
                    .unwrap_or(0);
                self.voices[index] = Voice::start(note, velocity, self.serial, s);
                self.mono = Some(index);
            }
            return;
        }
        let index = self
            .voices
            .iter()
            .position(|v| v.note.is_none())
            .unwrap_or_else(|| {
                self.voices
                    .iter()
                    .enumerate()
                    .min_by(|(_, a), (_, b)| {
                        let a_rel = a.envelopes[0].is_releasing_or_done();
                        let b_rel = b.envelopes[0].is_releasing_or_done();
                        // Prefer stealing releasing voices first, then quietest releasing, then oldest.
                        b_rel
                            .cmp(&a_rel)
                            .then_with(|| {
                                if a_rel {
                                    a.envelopes[0].level().total_cmp(&b.envelopes[0].level())
                                } else {
                                    std::cmp::Ordering::Equal
                                }
                            })
                            .then_with(|| a.serial.cmp(&b.serial))
                    })
                    .unwrap()
                    .0
            });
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
        let pedal = self
            .sustain
            .get(usize::from(note.channel))
            .copied()
            .unwrap_or(false);
        for voice in &mut self.voices {
            if voice.note.is_some_and(|n| n.matches(note)) {
                if choke {
                    voice.sustained = false;
                    voice.choke();
                } else if pedal {
                    voice.sustained = true;
                } else {
                    voice.sustained = false;
                    voice.release();
                }
            }
        }
    }

    pub fn all_off(&mut self, channel: u8, choke: bool, s: &Settings, mut ended: impl FnMut(Note)) {
        if let Some(pedal) = self.sustain.get_mut(usize::from(channel)) {
            *pedal = false;
        }
        if self.mode != VoiceMode::Poly {
            let held = self.held;
            for h in held
                .into_iter()
                .flatten()
                .filter(|h| h.note.channel == channel)
            {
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

    /// Render a combined signal for clients without a post-synthesis effects chain.
    pub fn render(
        &mut self,
        render: RenderContext<'_>,
        output: (&mut [f32], &mut [f32]),
        ended: impl FnMut(Note),
    ) {
        self.render_internal(render, output, None, ended);
    }

    /// Render the filtered and direct buses separately, including voice gain and envelopes.
    pub fn render_routed(
        &mut self,
        render: RenderContext<'_>,
        output: (&mut [f32], &mut [f32]),
        direct: (&mut [f32], &mut [f32]),
        ended: impl FnMut(Note),
    ) {
        self.render_internal(render, output, Some(direct), ended);
    }

    fn render_internal(
        &mut self,
        render: RenderContext<'_>,
        output: (&mut [f32], &mut [f32]),
        mut direct: Option<(&mut [f32], &mut [f32])>,
        mut ended: impl FnMut(Note),
    ) {
        let (left, right) = output;
        if let Some((dl, dr)) = &direct {
            assert_eq!(left.len(), dl.len());
            assert_eq!(left.len(), dr.len());
        }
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
                        bend: self
                            .bends
                            .get(usize::from(note.channel))
                            .copied()
                            .unwrap_or(0.0),
                        wheel: self
                            .wheels
                            .get(usize::from(note.channel))
                            .copied()
                            .unwrap_or(0.0),
                        pressure: self
                            .pressures
                            .get(usize::from(note.channel))
                            .copied()
                            .unwrap_or(0.0),
                        clock: self.clock,
                        filters,
                    },
                    left,
                    right,
                    direct.as_mut().map(|(l, r)| (&mut **l, &mut **r)),
                )
            {
                voice.note = None;
                if self.mono == Some(index) {
                    self.mono = None;
                }
                ended(note);
            }
        }
        self.clock
            .advance(&s.matrix.lfos, render.tempo_bpm, rate, left.len());
    }

    pub fn active(&self) -> bool {
        self.voices.iter().any(|v| v.note.is_some())
    }

    /// Lock-free-friendly 128-bit mask of MIDI keys currently held/sounding across
    /// active voices (excluding releasing tails), used to mirror Piano Roll / MIDI
    /// playback on the editor's audition keyboard.
    pub fn active_note_mask(&self) -> u128 {
        let mut mask = 0u128;
        for voice in &self.voices {
            if let Some(note) = voice.note
                && !voice.envelopes[0].is_releasing_or_done()
            {
                mask |= 1u128 << (note.key & 127);
            }
        }
        mask
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod source_tests;

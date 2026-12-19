// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Polyphonic voice rendering. No heap allocation or locking occurs while rendering.

use std::f64::consts::TAU;

use dsp::wavetable::{Wavetable, TABLE_SIZE};

use crate::filter::{Filter, Mode, Prepared};
use crate::matrix::{self, Matrix, Step};
use crate::modulation::{self, Modulator};

pub const MAX_VOICES: usize = 32;
const MAX_UNISON: usize = 4;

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
    pub position: f32,
    pub unison: usize,
    pub detune: f32,
    pub spread: f32,
    pub phase: f32,
    pub sub: f32,
    pub noise: f32,
    pub attack: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
    pub level: f32,
    pub filter_mode: Mode,
    pub cutoff: f32,
    pub resonance: f32,
    pub modulation: modulation::Settings,
    pub matrix: matrix::Settings,
    pub voice_mode: VoiceMode,
    /// Portamento time in seconds, with zero disabling glide.
    pub glide: f32,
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

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Stage {
    #[default]
    Attack,
    Decay,
    Sustain,
    Retrigger,
    Release,
    End,
}

#[derive(Clone, Copy, Default)]
struct Envelope {
    stage: Stage,
    level: f32,
    release_level: f32,
}

impl Envelope {
    fn release(&mut self) {
        if self.stage != Stage::Release && self.stage != Stage::End {
            self.release_level = self.level;
            self.stage = Stage::Release;
        }
    }

    fn next(&mut self, s: Settings, rate: f32) -> f32 {
        match self.stage {
            Stage::Attack => {
                self.level += 1.0 / (s.attack.max(0.001) * rate);
                if self.level >= 1.0 {
                    self.level = 1.0;
                    self.stage = Stage::Decay;
                }
            }
            Stage::Decay => {
                let sustain = s.sustain.clamp(0.0, 1.0);
                self.level -= (1.0 - sustain) / (s.decay.max(0.001) * rate);
                if self.level <= sustain {
                    self.level = sustain;
                    self.stage = Stage::Sustain;
                }
            }
            Stage::Sustain => self.level = s.sustain.clamp(0.0, 1.0),
            Stage::Retrigger => {
                // Fade the previous note over 2 ms before starting the next attack.
                self.level -= self.release_level / (0.002 * rate);
                if self.level <= 0.0 {
                    self.level = 0.0;
                    self.stage = Stage::Attack;
                }
            }
            Stage::Release => {
                self.level -= self.release_level / (s.release.max(0.001) * rate);
                if self.level <= 0.0 || self.release_level <= 0.0 {
                    self.level = 0.0;
                    self.stage = Stage::End;
                }
            }
            Stage::End => {}
        }
        self.level
    }
}

#[derive(Clone, Copy, Default)]
struct Voice {
    note: Option<Note>,
    serial: u64,
    velocity: f32,
    target_velocity: f32,
    pitch: f64,
    glide_remaining: f64,
    phases: [f64; MAX_UNISON],
    sub_phase: f64,
    position: f32,
    noise: u32,
    envelope: Envelope,
    filter: Filter,
    modulator: Modulator,
    matrix: Matrix,
}

#[derive(Clone, Copy)]
struct VoiceContext<'a> {
    table: &'a Wavetable,
    s: Settings,
    rate: f64,
    bend: f64,
    filter: Prepared,
}

impl Voice {
    fn start(note: Note, velocity: f32, serial: u64, s: Settings) -> Self {
        Self {
            note: Some(note),
            serial,
            velocity: velocity.clamp(0.0, 1.0),
            target_velocity: velocity.clamp(0.0, 1.0),
            pitch: f64::from(note.key),
            phases: std::array::from_fn(|i| (f64::from(s.phase) + i as f64 * 0.173).rem_euclid(1.0)),
            position: s.position,
            noise: (serial as u32).wrapping_mul(747_796_405) | 1,
            ..Self::default()
        }
    }

    fn render(&mut self, context: VoiceContext<'_>, left: &mut [f32], right: &mut [f32]) -> bool {
        let VoiceContext { s, rate, filter, .. } = context;
        let note = self.note.expect("active voice");
        let gliding = self.glide_remaining > 0.0 && s.glide > 0.0;
        if !self.matrix.active(s.matrix) && !gliding {
            self.matrix.advance(s.matrix, self.velocity, note.key, rate, left.len());
            return self.render_chunk(context, Step::default(), left, right);
        }
        // A bounded control interval keeps the expensive filter and table
        // preparations out of the sample loop while retaining live modulation.
        for (left, right) in left.chunks_mut(16).zip(right.chunks_mut(16)) {
            let step = self.matrix.advance(s.matrix, self.velocity, note.key, rate, left.len());
            let v = step.after;
            let mut modulated = s;
            modulated.position = (s.position + v.position).clamp(0.0, 1.0);
            modulated.modulation.depth = (s.modulation.depth + v.depth).clamp(0.0, 1.0);
            modulated.modulation.amount = (s.modulation.amount + v.warp).clamp(0.0, 1.0);
            let filter = if v.cutoff != 0.0 {
                modulated.cutoff = (s.cutoff * 2.0_f32.powf(v.cutoff * 4.0)).clamp(20.0, 20000.0);
                Prepared::new(s.filter_mode, modulated.cutoff, s.resonance, rate)
            } else {
                filter
            };
            if self.render_chunk(VoiceContext { s: modulated, filter, ..context }, step, left, right) {
                return true;
            }
        }
        false
    }

    fn render_chunk(&mut self, context: VoiceContext<'_>, step: Step, left: &mut [f32], right: &mut [f32]) -> bool {
        let VoiceContext { table, s, rate, bend, filter } = context;
        self.filter.set(filter);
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
        let base = 440.0 * 2.0_f64.powf((pitch_start - 69.0 + bend + f64::from(step.before.pitch) * 12.0) / 12.0);
        let base_end = if step.before.pitch == step.after.pitch && pitch_start == self.pitch {
            base
        } else {
            440.0 * 2.0_f64.powf((self.pitch - 69.0 + bend + f64::from(step.after.pitch) * 12.0) / 12.0)
        };
        let count = s.unison.clamp(1, MAX_UNISON);
        let detune = |i: usize| if count == 1 { 0.0 } else { 2.0 * i as f64 / (count - 1) as f64 - 1.0 };
        let frequencies: [f64; MAX_UNISON] =
            std::array::from_fn(|i| base * 2.0_f64.powf(detune(i) * f64::from(s.detune) / 1200.0));
        let frequency_scale = base_end / base;
        self.modulator.set(s.modulation, rate);
        let bandwidth = self.modulator.bandwidth();
        let reader_frequency = |i: usize| {
            let max_frequency = frequencies[i] * frequency_scale.max(1.0);
            if max_frequency >= rate * 0.5 { max_frequency } else { (max_frequency * bandwidth).min(rate * 0.499) }
        };
        let target = s.position.clamp(0.0, 1.0);
        let start = self.position;
        let k = 1.0 - (-(left.len() as f64) / (rate * 0.012)).exp();
        let end = start + (target - start) * k as f32;
        let from: [_; MAX_UNISON] = std::array::from_fn(|i| table.reader(f64::from(start), reader_frequency(i), rate));
        let to: [_; MAX_UNISON] = std::array::from_fn(|i| table.reader(f64::from(end), reader_frequency(i), rate));
        let pan: [(f32, f32); MAX_UNISON] = std::array::from_fn(|i| {
            let p = (detune(i) as f32 * s.spread).clamp(-1.0, 1.0);
            ((1.0 - p).sqrt(), (1.0 + p).sqrt())
        });
        let velocity_start = self.velocity;
        let velocity_k = (1.0 - (-(left.len() as f64) / (rate * 0.005)).exp()) as f32;
        self.velocity += (self.target_velocity - self.velocity) * velocity_k;
        let velocity_end = self.velocity;
        let scale = s.level / count as f32;
        let n = left.len().max(1) as f32;
        let gains = |v: matrix::Values| {
            let g = 1.0 + v.level;
            [g * (1.0 - v.pan).sqrt(), g * (1.0 + v.pan).sqrt()]
        };
        let gain_start = gains(step.before);
        let gain_end = gains(step.after);
        for (j, (l, r)) in left.iter_mut().zip(right).enumerate() {
            let env = self.envelope.next(s, rate as f32);
            if self.envelope.stage == Stage::End {
                return true;
            }
            let mix = j as f32 / n;
            let lerp = |a: f32, b: f32| a + (b - a) * mix;
            let pitch_scale = f64::from(1.0 + (frequency_scale as f32 - 1.0) * mix);
            let modulation = self.modulator.next(base * pitch_scale, rate);
            let (mut a, mut b) = (0.0, 0.0);
            for i in 0..count {
                let phase = modulation.phase(self.phases[i]);
                let x = from[i].sample(phase);
                let y = to[i].sample(phase);
                let v = (x + (y - x) * mix) * modulation.ring as f32;
                a += v * pan[i].0;
                b += v * pan[i].1;
                self.phases[i] =
                    (self.phases[i] + frequencies[i] * pitch_scale * modulation.frequency / rate).rem_euclid(1.0);
            }
            let sub = (TAU * self.sub_phase).sin() as f32 * s.sub;
            self.sub_phase = (self.sub_phase + base * pitch_scale * 0.5 / rate).fract();
            self.noise ^= self.noise << 13;
            self.noise ^= self.noise >> 17;
            self.noise ^= self.noise << 5;
            let noise = (self.noise as f64 / u32::MAX as f64 * 2.0 - 1.0) as f32 * s.noise;
            let [a, b] = self.filter.process([
                a + sub * count as f32 + noise * count as f32,
                b + sub * count as f32 + noise * count as f32,
            ]);
            let velocity = lerp(velocity_start, velocity_end);
            *l += a * scale * velocity * env * lerp(gain_start[0], gain_end[0]);
            *r += b * scale * velocity * env * lerp(gain_start[1], gain_end[1]);
        }
        self.position = end;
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
    pub bend: f64,
}

impl Default for Synth {
    fn default() -> Self {
        Self {
            voices: [Voice::default(); MAX_VOICES],
            held: [None; MAX_VOICES],
            mono: None,
            mode: VoiceMode::Poly,
            serial: 0,
            bend: 0.0,
        }
    }
}

impl Synth {
    pub fn reset(&mut self) {
        *self = Self::default();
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
                .max_by_key(|(_, v)| {
                    (u8::from(v.envelope.stage != Stage::Release && v.envelope.stage != Stage::End), v.serial)
                })
                .map(|(i, _)| i);
            self.held.fill(None);
            let mut h = 0;
            for (i, voice) in self.voices.iter_mut().enumerate() {
                if let Some(note) = voice.note {
                    if !matches!(voice.envelope.stage, Stage::Release | Stage::End) {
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

    fn retarget(&mut self, index: usize, held: Held, s: Settings, legato: bool) {
        let voice = &mut self.voices[index];
        let pitch = voice.pitch;
        if legato && !matches!(voice.envelope.stage, Stage::Release | Stage::End) {
            voice.note = Some(held.note);
            voice.serial = held.serial;
            voice.target_velocity = held.velocity;
        } else if voice.envelope.level > 0.0 {
            voice.note = Some(held.note);
            voice.serial = held.serial;
            voice.target_velocity = held.velocity;
            voice.envelope.release_level = voice.envelope.level;
            voice.envelope.stage = Stage::Retrigger;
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

    pub fn note_on(&mut self, note: Note, velocity: f32, s: Settings, mut ended: impl FnMut(Note)) {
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

    pub fn note_off(&mut self, note: Note, choke: bool, s: Settings, mut ended: impl FnMut(Note)) {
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
                    self.voices[index].envelope.level = 0.0;
                    self.voices[index].envelope.stage = Stage::End;
                } else {
                    self.voices[index].envelope.release();
                }
            }
            return;
        }
        for voice in &mut self.voices {
            if voice.note.is_some_and(|n| n.matches(note)) {
                if choke {
                    voice.envelope.level = 0.0;
                    voice.envelope.stage = Stage::End;
                } else {
                    voice.envelope.release();
                }
            }
        }
    }

    pub fn all_off(&mut self, channel: u8, choke: bool, s: Settings, mut ended: impl FnMut(Note)) {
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
                    voice.envelope.level = 0.0;
                    voice.envelope.stage = Stage::End;
                } else {
                    voice.envelope.release();
                }
            }
        }
    }

    pub fn render(
        &mut self,
        table: &Wavetable,
        s: Settings,
        rate: f64,
        left: &mut [f32],
        right: &mut [f32],
        mut ended: impl FnMut(Note),
    ) {
        assert_eq!(left.len(), right.len());
        if !rate.is_finite() || rate <= 0.0 {
            return;
        }
        self.set_mode(s.voice_mode, &mut ended);
        let filter = Prepared::new(s.filter_mode, s.cutoff, s.resonance, rate);
        for (index, voice) in self.voices.iter_mut().enumerate() {
            if let Some(note) = voice.note
                && voice.render(VoiceContext { table, s, rate, bend: self.bend, filter }, left, right)
            {
                voice.note = None;
                if self.mono == Some(index) {
                    self.mono = None;
                }
                ended(note);
            }
        }
    }

    pub fn active(&self) -> bool {
        self.voices.iter().any(|v| v.note.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> Settings {
        Settings {
            position: 0.0,
            unison: 1,
            detune: 20.0,
            spread: 1.0,
            phase: 0.0,
            sub: 0.0,
            noise: 0.0,
            attack: 0.001,
            decay: 0.001,
            sustain: 1.0,
            release: 0.01,
            level: 0.2,
            filter_mode: Mode::Bypass,
            cutoff: 12000.0,
            resonance: 0.707,
            modulation: modulation::Settings::default(),
            matrix: matrix::Settings::default(),
            voice_mode: VoiceMode::Poly,
            glide: 0.0,
        }
    }

    #[test]
    fn note_release_ends_and_leaves_silence() {
        let table = factory_table();
        let mut synth = Synth::default();
        let note = Note { channel: 0, key: 69, id: Some(1) };
        synth.note_on(note, 1.0, settings(), |_| {});
        let (mut l, mut r) = ([0.0; 1024], [0.0; 1024]);
        synth.render(&table, settings(), 48000.0, &mut l, &mut r, |_| {});
        assert!(l.iter().any(|x| x.abs() > 0.1));
        assert_eq!(l, r);
        synth.note_off(note, false, settings(), |_| {});
        l.fill(0.0);
        r.fill(0.0);
        let mut ended = Vec::new();
        synth.render(&table, settings(), 48000.0, &mut l, &mut r, |n| ended.push(n));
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
        synth.note_on(note, 1.0, s, |_| {});
        let (mut l, mut r) = (vec![0.0; 24000], vec![0.0; 24000]);
        synth.render(&table, s, 48000.0, &mut l, &mut r, |_| {});
        let rms = |v: &[f32]| (v.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / v.len() as f64).sqrt();
        let dry = rms(&l[12000..]);
        s.filter_mode = Mode::LowPass;
        s.cutoff = 80.0;
        l.fill(0.0);
        r.fill(0.0);
        synth.render(&table, s, 48000.0, &mut l, &mut r, |_| {});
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
        synth.note_on(note, 1.0, s, |_| {});
        let (mut l, mut r) = (vec![0.0; 24000], vec![0.0; 24000]);
        let magnitude = |samples: &[f32], hz: f64| {
            let (re, im) = samples.iter().enumerate().fold((0.0, 0.0), |(re, im), (i, &v)| {
                let p = TAU * hz * i as f64 / 48000.0;
                (re + f64::from(v) * p.cos(), im + f64::from(v) * p.sin())
            });
            re.hypot(im) / samples.len() as f64
        };
        synth.render(&table, s, 48000.0, &mut l, &mut r, |_| {});
        let dry = magnitude(&l[12000..], 440.0);
        s.modulation = modulation::Settings { mode: modulation::Mode::Ring, depth: 1.0, ..Default::default() };
        l.fill(0.0);
        r.fill(0.0);
        synth.render(&table, s, 48000.0, &mut l, &mut r, |_| {});
        let fundamental = magnitude(&l[12000..], 440.0);
        let octave = magnitude(&l[12000..], 880.0);
        assert!(fundamental < dry * 0.01, "{fundamental} vs {dry}");
        assert!(octave > dry * 0.4, "{octave} vs {dry}");
        s.modulation.mode = modulation::Mode::Off;
        l.fill(0.0);
        r.fill(0.0);
        synth.render(&table, s, 48000.0, &mut l, &mut r, |_| {});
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
        synth.note_on(Note { channel: 0, key: 127, id: None }, 1.0, s, |_| {});
        let (mut l, mut r) = ([0.0; 1024], [0.0; 1024]);
        synth.render(&table, s, 8000.0, &mut l, &mut r, |_| {});
        assert!(l.iter().chain(&r).all(|v| v.is_finite()));
    }

    #[test]
    fn matrix_routes_pitch_and_pan_to_the_running_voice() {
        use crate::matrix::{Route, Source, Target};
        let table = factory_table();
        let mut synth = Synth::default();
        let mut s = settings();
        let note = Note { channel: 0, key: 69, id: Some(1) };
        synth.note_on(note, 1.0, s, |_| {});
        let (mut l, mut r) = (vec![0.0; 24000], vec![0.0; 24000]);
        synth.render(&table, s, 48000.0, &mut l, &mut r, |_| {});
        s.matrix.routes[0] = Route { source: Source::Velocity, target: Target::Pitch, amount: 1.0 };
        s.matrix.routes[1] = Route { source: Source::Velocity, target: Target::Pan, amount: 1.0 };
        l.fill(0.0);
        r.fill(0.0);
        synth.render(&table, s, 48000.0, &mut l, &mut r, |_| {});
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
        s.matrix.lfos[0].rate = 5.0;
        s.matrix.routes[0] = Route { source: Source::Lfo1, target: Target::Level, amount: 0.9 };
        synth.note_on(Note { channel: 0, key: 69, id: None }, 1.0, s, |_| {});
        let (mut l, mut r) = (vec![0.0; 24000], vec![0.0; 24000]);
        synth.render(&table, s, 48000.0, &mut l, &mut r, |_| {});
        let rms = |v: &[f32]| (v.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / v.len() as f64).sqrt();
        let quiet = rms(&l[7100..8100]);
        let loud = rms(&l[2300..3300]);
        assert!(loud > quiet * 5.0, "{loud} vs {quiet}");
        s.matrix.routes[0] = Route::default();
        l.fill(0.0);
        r.fill(0.0);
        synth.render(&table, s, 48000.0, &mut l, &mut r, |_| {});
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
        synth.note_on(a, 1.0, s, |n| ended.push(n));
        synth.render(&table, s, 48000.0, &mut l, &mut r, |n| ended.push(n));
        let i = synth.mono.unwrap();
        let phase = synth.voices[i].phases[0];
        let level = synth.voices[i].envelope.level;
        synth.note_on(b, 1.0, s, |n| ended.push(n));
        assert_eq!(synth.voices[i].phases[0], phase);
        assert_eq!(synth.voices[i].envelope.level, level);
        l.fill(0.0);
        r.fill(0.0);
        synth.render(&table, s, 48000.0, &mut l, &mut r, |n| ended.push(n));
        assert!(l.iter().any(|v| v.abs() > 0.1));
        synth.note_off(b, false, s, |n| ended.push(n));
        assert_eq!(ended, [b]);
        assert_eq!(synth.voices[i].note, Some(a));
        synth.note_off(a, false, s, |n| ended.push(n));
        l.fill(0.0);
        r.fill(0.0);
        synth.render(&table, s, 48000.0, &mut l, &mut r, |n| ended.push(n));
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
        synth.note_on(a, 1.0, s, |_| {});
        let (mut l, mut r) = (vec![0.0; 2400], vec![0.0; 2400]);
        synth.render(&table, s, 48000.0, &mut l, &mut r, |_| {});
        let i = synth.mono.unwrap();
        synth.note_on(b, 1.0, s, |_| {});
        assert!(synth.voices[i].envelope.stage == Stage::Retrigger);
        assert_eq!(synth.voices[i].envelope.level, 1.0);
        assert_eq!(synth.voices[i].pitch, 60.0);
        l.fill(0.0);
        r.fill(0.0);
        synth.render(&table, s, 48000.0, &mut l[..1200], &mut r[..1200], |_| {});
        assert!((synth.voices[i].pitch - 66.0).abs() < 1e-6);
        synth.render(&table, s, 48000.0, &mut l[1200..], &mut r[1200..], |_| {});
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
        synth.note_on(a, 1.0, s, |n| ended.push(n));
        synth.note_on(b, 1.0, s, |n| ended.push(n));
        synth.note_off(a, false, s, |n| ended.push(n));
        assert_eq!(ended, [a]);
        synth.note_off(b, false, s, |n| ended.push(n));
        let (mut l, mut r) = ([0.0; 1024], [0.0; 1024]);
        synth.render(&table, s, 48000.0, &mut l, &mut r, |n| ended.push(n));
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
            synth.note_on(note, 1.0, poly, |n| ended.push(n));
        }
        let (mut l, mut r) = ([0.0; 1024], [0.0; 1024]);
        synth.render(&table, mono, 48000.0, &mut l, &mut r, |n| ended.push(n));
        assert!(ended.is_empty());
        assert_eq!(synth.voices.iter().filter(|v| v.note.is_some()).count(), 1);
        synth.note_off(c, false, mono, |n| ended.push(n));
        assert_eq!(ended, [c]);
        assert_eq!(synth.voices[synth.mono.unwrap()].note, Some(b));
        synth.set_mode(VoiceMode::Poly, |n| ended.push(n));
        assert_eq!(ended, [c, a]);
        synth.note_off(b, false, poly, |n| ended.push(n));
        l.fill(0.0);
        r.fill(0.0);
        synth.render(&table, poly, 48000.0, &mut l, &mut r, |n| ended.push(n));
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
        synth.note_on(a, 1.0, s, |_| {});
        synth.note_on(b, 1.0, s, |_| {});
        synth.all_off(0, true, s, |_| {});
        let (mut l, mut r) = ([0.0; 1024], [0.0; 1024]);
        let mut ended = Vec::new();
        synth.render(&table, s, 48000.0, &mut l, &mut r, |n| ended.push(n));
        assert_eq!(ended, [a]);
        assert!(synth.active());
        assert!(l.iter().zip(r).any(|(l, r)| (*l - r).abs() > 0.01));
    }
}

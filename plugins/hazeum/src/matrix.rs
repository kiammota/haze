// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Bounded, per-voice modulation. All structures used by the renderer are Copy
//! and contain no allocations. The host supplies tempo and channel expression.

use std::f64::consts::TAU;

fn bounded(value: f32, low: f32, high: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(low, high)
    } else {
        fallback
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wave {
    #[default]
    Sine,
    Triangle,
    Ramp,
    Square,
}

impl Wave {
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Self::Triangle,
            2 => Self::Ramp,
            3 => Self::Square,
            _ => Self::Sine,
        }
    }

    pub fn sample(self, phase: f64) -> f32 {
        let phase = phase.rem_euclid(1.0);
        (match self {
            Self::Sine => (TAU * phase).sin(),
            Self::Triangle => 1.0 - 4.0 * (phase - 0.5).abs(),
            Self::Ramp => 2.0 * phase - 1.0,
            Self::Square => {
                if phase < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
        }) as f32
    }
}

/// A point on a periodic LFO curve. Curve controls the outgoing segment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
    pub curve: f32,
}

pub const MAX_POINTS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LfoPoints {
    pub len: u8,
    pub points: [Point; MAX_POINTS],
}

impl Default for LfoPoints {
    fn default() -> Self {
        let mut points = [Point::default(); MAX_POINTS];
        for (point, (x, y)) in points.iter_mut().zip([
            (0.0, 0.0),
            (0.25, 1.0),
            (0.5, 0.0),
            (0.75, -1.0),
            (1.0, 0.0),
        ]) {
            *point = Point { x, y, curve: 0.0 };
        }
        Self { len: 5, points }
    }
}

impl LfoPoints {
    /// Published curves have ordered, finite points and explicit cycle endpoints.
    pub fn validate(&self) -> Result<(), &'static str> {
        let n = usize::from(self.len);
        if !(2..=MAX_POINTS).contains(&n) {
            return Err("an LFO curve needs 2 to 16 points");
        }
        let points = &self.points[..n];
        if points[0].x != 0.0 || points[n - 1].x != 1.0 {
            return Err("LFO curve endpoints must be at 0 and 1");
        }
        if points.iter().any(|p| {
            !p.x.is_finite()
                || !p.y.is_finite()
                || !p.curve.is_finite()
                || !(0.0..=1.0).contains(&p.x)
                || !(-1.0..=1.0).contains(&p.y)
                || !(-1.0..=1.0).contains(&p.curve)
        }) || points.windows(2).any(|pair| pair[0].x >= pair[1].x)
        {
            return Err("LFO points must be finite, in range, and strictly ordered");
        }
        Ok(())
    }

    pub fn sample(&self, phase: f64) -> f32 {
        let n = usize::from(self.len).min(MAX_POINTS);
        if n < 2 || !phase.is_finite() {
            return 0.0;
        }
        let x = phase.rem_euclid(1.0) as f32;
        for pair in self.points[..n].windows(2) {
            let [a, b] = [pair[0], pair[1]];
            if x <= b.x {
                let span = b.x - a.x;
                if !span.is_finite() || span <= 0.0 {
                    return 0.0;
                }
                let t = ((x - a.x) / span).clamp(0.0, 1.0);
                return bounded(a.y + (b.y - a.y) * curve(t, a.curve), -1.0, 1.0, 0.0);
            }
        }
        0.0
    }
}

/// A monotone curve with exact endpoints, used for both LFO segments and ADSRs.
pub fn curve(t: f32, amount: f32) -> f32 {
    let c = bounded(amount, -1.0, 1.0, 0.0);
    t + c * t * (1.0 - t)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LfoShape {
    Builtin(Wave),
    Points(LfoPoints),
}

impl Default for LfoShape {
    fn default() -> Self {
        Self::Builtin(Wave::Sine)
    }
}

impl LfoShape {
    pub fn sample(&self, phase: f64) -> f32 {
        match self {
            Self::Builtin(wave) => wave.sample(phase),
            Self::Points(points) => points.sample(phase),
        }
    }
}

/// Musical duration of one LFO cycle, in quarter-note beats.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BeatDivision {
    Whole,
    Half,
    #[default]
    Quarter,
    Eighth,
    Sixteenth,
    ThirtySecond,
    SixtyFourth,
    HalfTriplet,
    QuarterTriplet,
    EighthTriplet,
    SixteenthTriplet,
    HalfDotted,
    QuarterDotted,
    EighthDotted,
    SixteenthDotted,
}

impl BeatDivision {
    pub fn from_index(i: i32) -> Self {
        match i {
            0 => Self::Whole,
            1 => Self::Half,
            2 => Self::Quarter,
            3 => Self::Eighth,
            4 => Self::Sixteenth,
            5 => Self::ThirtySecond,
            6 => Self::SixtyFourth,
            7 => Self::HalfTriplet,
            8 => Self::QuarterTriplet,
            9 => Self::EighthTriplet,
            10 => Self::SixteenthTriplet,
            11 => Self::HalfDotted,
            12 => Self::QuarterDotted,
            13 => Self::EighthDotted,
            14 => Self::SixteenthDotted,
            _ => Self::Quarter,
        }
    }

    pub fn beats(self) -> f64 {
        match self {
            Self::Whole => 4.0,
            Self::Half => 2.0,
            Self::Quarter => 1.0,
            Self::Eighth => 0.5,
            Self::Sixteenth => 0.25,
            Self::ThirtySecond => 0.125,
            Self::SixtyFourth => 0.0625,
            Self::HalfTriplet => 4.0 / 3.0,
            Self::QuarterTriplet => 2.0 / 3.0,
            Self::EighthTriplet => 1.0 / 3.0,
            Self::SixteenthTriplet => 1.0 / 6.0,
            Self::HalfDotted => 3.0,
            Self::QuarterDotted => 1.5,
            Self::EighthDotted => 0.75,
            Self::SixteenthDotted => 0.375,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LfoRate {
    Hz(f32),
    Sync(BeatDivision),
}

impl Default for LfoRate {
    fn default() -> Self {
        Self::Hz(1.0)
    }
}

impl LfoRate {
    pub fn hz(self, tempo_bpm: f64) -> f64 {
        match self {
            Self::Hz(hz) => f64::from(bounded(hz, 0.02, 40.0, 1.0)),
            Self::Sync(division) => {
                let bpm = if tempo_bpm.is_finite() && tempo_bpm > 0.0 {
                    tempo_bpm.clamp(1.0, 1000.0)
                } else {
                    120.0
                };
                bpm / 60.0 / division.beats()
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Retrigger {
    #[default]
    Note,
    Free,
}

impl Retrigger {
    pub fn from_index(i: i32) -> Self {
        if i == 1 { Self::Free } else { Self::Note }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lfo {
    pub shape: LfoShape,
    pub rate: LfoRate,
    pub depth: f32,
    pub retrigger: Retrigger,
}

impl Default for Lfo {
    fn default() -> Self {
        Self {
            shape: LfoShape::default(),
            rate: LfoRate::default(),
            depth: 1.0,
            retrigger: Retrigger::Note,
        }
    }
}

/// An instrument-wide free-running phase accumulator. Advance even during silence.
#[derive(Clone, Copy, Debug, Default)]
pub struct LfoClock {
    phases: [f64; 4],
}

impl LfoClock {
    pub fn phases(&self) -> [f64; 4] {
        self.phases
    }

    pub fn advance(&mut self, lfos: &[Lfo; 4], tempo_bpm: f64, rate: f64, frames: usize) {
        let rate = sample_rate(rate);
        for (phase, lfo) in self.phases.iter_mut().zip(lfos) {
            *phase = (*phase + lfo.rate.hz(tempo_bpm) * frames as f64 / rate).rem_euclid(1.0);
        }
    }
}

fn sample_rate(rate: f64) -> f64 {
    if rate.is_finite() && rate >= 8000.0 {
        rate
    } else {
        48000.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Adsr {
    pub attack: f32,
    pub decay: f32,
    pub sustain: f32,
    pub release: f32,
    /// Attack, decay, and release curvature, respectively.
    pub curves: [f32; 3],
}

impl Default for Adsr {
    fn default() -> Self {
        Self {
            attack: 0.008,
            decay: 0.18,
            sustain: 0.75,
            release: 0.22,
            curves: [0.0; 3],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Stage {
    Attack,
    Decay,
    Sustain,
    Retrigger,
    Release,
    #[default]
    End,
}

/// One envelope per voice. The amplitude envelope also controls voice lifetime.
#[derive(Clone, Copy, Debug, Default)]
pub struct AdsrState {
    stage: Stage,
    level: f32,
    start: f32,
    progress: f64,
}

impl AdsrState {
    pub fn note_on(&mut self) {
        *self = Self {
            stage: Stage::Attack,
            ..Self::default()
        };
    }

    /// Fade the old note over 2 ms before starting a new attack.
    pub fn retrigger(&mut self) {
        if self.level <= 0.0 {
            self.note_on();
        } else {
            self.begin(Stage::Retrigger);
        }
    }

    pub fn release(&mut self) {
        if self.stage != Stage::Release && self.stage != Stage::End {
            self.begin(Stage::Release);
        }
    }

    pub fn choke(&mut self) {
        *self = Self::default();
    }

    pub fn level(&self) -> f32 {
        self.level
    }
    pub fn is_done(&self) -> bool {
        self.stage == Stage::End
    }

    pub fn is_releasing_or_done(&self) -> bool {
        matches!(self.stage, Stage::Release | Stage::End)
    }

    fn begin(&mut self, stage: Stage) {
        self.stage = stage;
        self.start = self.level;
        self.progress = 0.0;
    }

    pub fn next(&mut self, settings: &Adsr, rate: f32) -> f32 {
        let rate = if rate.is_finite() && rate >= 8000.0 {
            rate
        } else {
            48000.0
        };
        let sustain = bounded(settings.sustain, 0.0, 1.0, 0.75);
        let (duration, bend, end) = match self.stage {
            Stage::Attack => (
                bounded(settings.attack, 0.001, 5.0, 0.008),
                settings.curves[0],
                1.0,
            ),
            Stage::Decay => (
                bounded(settings.decay, 0.001, 5.0, 0.18),
                settings.curves[1],
                sustain,
            ),
            Stage::Release => (
                bounded(settings.release, 0.001, 5.0, 0.22),
                settings.curves[2],
                0.0,
            ),
            Stage::Retrigger => (0.002, 0.0, 0.0),
            Stage::Sustain => {
                self.level = sustain;
                return self.level;
            }
            Stage::End => return 0.0,
        };
        self.progress = (self.progress + 1.0 / (f64::from(duration) * f64::from(rate))).min(1.0);
        self.level = self.start + (end - self.start) * curve(self.progress as f32, bend);
        if self.progress >= 1.0 {
            self.level = end;
            match self.stage {
                Stage::Attack => self.begin(Stage::Decay),
                Stage::Decay => self.begin(Stage::Sustain),
                Stage::Retrigger => self.begin(Stage::Attack),
                Stage::Release => self.begin(Stage::End),
                Stage::Sustain | Stage::End => unreachable!(),
            }
        }
        self.level
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Source {
    #[default]
    Off,
    Lfo1,
    Lfo2,
    Velocity,
    Key,
    Lfo3,
    Lfo4,
    Env1,
    Env2,
    Env3,
    Wheel,
    Macro1,
    Macro2,
    Macro3,
    Macro4,
    Aftertouch,
    Random,
}

impl Source {
    /// Original host parameter ordinals.
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Self::Lfo1,
            2 => Self::Lfo2,
            3 => Self::Velocity,
            4 => Self::Key,
            _ => Self::Off,
        }
    }

    pub fn from_v2_index(i: i32) -> Self {
        match i {
            5 => Self::Lfo3,
            6 => Self::Lfo4,
            7 => Self::Env1,
            8 => Self::Env2,
            9 => Self::Env3,
            10 => Self::Wheel,
            11 => Self::Macro1,
            12 => Self::Macro2,
            13 => Self::Macro3,
            14 => Self::Macro4,
            15 => Self::Aftertouch,
            16 => Self::Random,
            _ => Self::from_index(i),
        }
    }

    fn bipolar(self) -> bool {
        matches!(
            self,
            Self::Lfo1 | Self::Lfo2 | Self::Lfo3 | Self::Lfo4 | Self::Key | Self::Random
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Polarity {
    #[default]
    Native,
    Bipolar,
    Unipolar,
}

impl Polarity {
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Self::Bipolar,
            2 => Self::Unipolar,
            _ => Self::Native,
        }
    }

    fn convert(self, value: f32, bipolar: bool) -> f32 {
        match (self, bipolar) {
            (Self::Bipolar, false) => value * 2.0 - 1.0,
            (Self::Unipolar, true) => (value + 1.0) * 0.5,
            _ => value,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OscId {
    A,
    B,
    C,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OscParam {
    Position,
    Pitch,
    Fine,
    Gain,
    Pan,
    Detune,
    Spread,
    Blend,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterId {
    A,
    B,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterParam {
    Cutoff,
    Resonance,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SharedParam {
    ModDepth,
    Warp1,
    ModRatio,
    Warp2,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MixParam {
    SubLevel,
    SubPan,
    NoiseLevel,
    NoisePan,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Target {
    #[default]
    Off,
    // Original destinations retain their original semantics.
    Position,
    Pitch,
    Level,
    Pan,
    Cutoff,
    ModDepth,
    Warp,
    Osc(OscId, OscParam),
    Filter(FilterId, FilterParam),
    Shared(SharedParam),
    Mix(MixParam),
}

impl Target {
    pub fn from_index(i: i32) -> Self {
        match i {
            1 => Self::Position,
            2 => Self::Pitch,
            3 => Self::Level,
            4 => Self::Pan,
            5 => Self::Cutoff,
            6 => Self::ModDepth,
            7 => Self::Warp,
            _ => Self::Off,
        }
    }

    /// Stable, contiguous V2 host ordinals. The first eight retain V1 semantics.
    pub fn from_v2_index(i: i32) -> Self {
        use FilterId::B as FilterB;
        use FilterParam::{Cutoff, Resonance};
        use OscId::{A, B, C};
        use OscParam::{Blend, Detune, Fine, Gain, Pan, Pitch, Position, Spread};
        match i {
            8 => Self::Osc(A, Pitch),
            9 => Self::Osc(A, Fine),
            10 => Self::Osc(A, Gain),
            11 => Self::Osc(A, Pan),
            12 => Self::Osc(A, Detune),
            13 => Self::Osc(A, Spread),
            14 => Self::Osc(A, Blend),
            15 => Self::Osc(B, Position),
            16 => Self::Osc(B, Pitch),
            17 => Self::Osc(B, Fine),
            18 => Self::Osc(B, Gain),
            19 => Self::Osc(B, Pan),
            20 => Self::Osc(B, Detune),
            21 => Self::Osc(B, Spread),
            22 => Self::Osc(B, Blend),
            23 => Self::Osc(C, Position),
            24 => Self::Osc(C, Pitch),
            25 => Self::Osc(C, Fine),
            26 => Self::Osc(C, Gain),
            27 => Self::Osc(C, Pan),
            28 => Self::Osc(C, Detune),
            29 => Self::Osc(C, Spread),
            30 => Self::Osc(C, Blend),
            31 => Self::Shared(SharedParam::ModRatio),
            32 => Self::Shared(SharedParam::Warp2),
            33 => Self::Filter(FilterId::A, Resonance),
            34 => Self::Filter(FilterB, Cutoff),
            35 => Self::Filter(FilterB, Resonance),
            36 => Self::Mix(MixParam::SubLevel),
            37 => Self::Mix(MixParam::SubPan),
            38 => Self::Mix(MixParam::NoiseLevel),
            39 => Self::Mix(MixParam::NoisePan),
            _ => Self::from_index(i),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Route {
    pub source: Source,
    pub target: Target,
    /// Bipolar depth in normalized destination units.
    pub amount: f32,
    pub polarity: Polarity,
}

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub lfos: [Lfo; 4],
    pub envelopes: [Adsr; 3],
    pub macros: [f32; 4],
    pub routes: [Route; 16],
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lfos: [Lfo::default(); 4],
            envelopes: [Adsr::default(); 3],
            macros: [0.0; 4],
            routes: [Route::default(); 16],
        }
    }
}

impl Settings {
    pub fn active(&self) -> bool {
        self.routes.iter().any(|r| {
            r.source != Source::Off
                && r.target != Target::Off
                && r.amount.is_finite()
                && r.amount != 0.0
        })
    }
}

/// Inputs measured at the midpoint of the control interval. Free phases are
/// measured at the start of the interval and advanced to the midpoint here.
#[derive(Clone, Copy, Debug)]
pub struct SourceFrame {
    pub velocity: f32,
    pub key: u8,
    pub wheel: f32,
    pub aftertouch: f32,
    pub random: f32,
    pub envelopes: [f32; 3],
    pub tempo_bpm: f64,
    pub free_phases: [f64; 4],
}

impl Default for SourceFrame {
    fn default() -> Self {
        Self {
            velocity: 0.0,
            key: 60,
            wheel: 0.0,
            aftertouch: 0.0,
            random: 0.0,
            envelopes: [0.0; 3],
            tempo_bpm: 120.0,
            free_phases: [0.0; 4],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OscValues {
    pub position: f32,
    pub pitch: f32,
    pub fine: f32,
    pub gain: f32,
    pub pan: f32,
    pub detune: f32,
    pub spread: f32,
    pub blend: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FilterValues {
    pub cutoff: f32,
    pub resonance: f32,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VoiceValues {
    pub pitch: f32,
    pub level: f32,
    pub pan: f32,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SharedValues {
    pub mod_depth: f32,
    pub warp1: f32,
    pub mod_ratio: f32,
    pub warp2: f32,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MixValues {
    pub sub_level: f32,
    pub sub_pan: f32,
    pub noise_level: f32,
    pub noise_pan: f32,
}

/// Normalized offsets. Each destination is clamped after summing all routes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Values {
    pub osc: [OscValues; 3],
    pub filters: [FilterValues; 2],
    pub voice: VoiceValues,
    pub shared: SharedValues,
    pub mix: MixValues,
}

impl Values {
    fn add(&mut self, target: Target, value: f32) {
        use Target::*;
        match target {
            Off => {}
            Position => self.osc[0].position += value,
            Pitch => self.voice.pitch += value,
            Level => self.voice.level += value,
            Pan => self.voice.pan += value,
            Cutoff => self.filters[0].cutoff += value,
            ModDepth => self.shared.mod_depth += value,
            Warp => self.shared.warp1 += value,
            Osc(id, param) => {
                let osc = &mut self.osc[match id {
                    OscId::A => 0,
                    OscId::B => 1,
                    OscId::C => 2,
                }];
                match param {
                    OscParam::Position => osc.position += value,
                    OscParam::Pitch => osc.pitch += value,
                    OscParam::Fine => osc.fine += value,
                    OscParam::Gain => osc.gain += value,
                    OscParam::Pan => osc.pan += value,
                    OscParam::Detune => osc.detune += value,
                    OscParam::Spread => osc.spread += value,
                    OscParam::Blend => osc.blend += value,
                }
            }
            Filter(id, param) => {
                let filter = &mut self.filters[match id {
                    FilterId::A => 0,
                    FilterId::B => 1,
                }];
                match param {
                    FilterParam::Cutoff => filter.cutoff += value,
                    FilterParam::Resonance => filter.resonance += value,
                }
            }
            Shared(param) => match param {
                SharedParam::ModDepth => self.shared.mod_depth += value,
                SharedParam::Warp1 => self.shared.warp1 += value,
                SharedParam::ModRatio => self.shared.mod_ratio += value,
                SharedParam::Warp2 => self.shared.warp2 += value,
            },
            Mix(param) => match param {
                MixParam::SubLevel => self.mix.sub_level += value,
                MixParam::SubPan => self.mix.sub_pan += value,
                MixParam::NoiseLevel => self.mix.noise_level += value,
                MixParam::NoisePan => self.mix.noise_pan += value,
            },
        }
    }

    fn fields_mut(&mut self) -> [&mut f32; 39] {
        let [a, b, c] = &mut self.osc;
        let [fa, fb] = &mut self.filters;
        [
            &mut a.position,
            &mut a.pitch,
            &mut a.fine,
            &mut a.gain,
            &mut a.pan,
            &mut a.detune,
            &mut a.spread,
            &mut a.blend,
            &mut b.position,
            &mut b.pitch,
            &mut b.fine,
            &mut b.gain,
            &mut b.pan,
            &mut b.detune,
            &mut b.spread,
            &mut b.blend,
            &mut c.position,
            &mut c.pitch,
            &mut c.fine,
            &mut c.gain,
            &mut c.pan,
            &mut c.detune,
            &mut c.spread,
            &mut c.blend,
            &mut fa.cutoff,
            &mut fa.resonance,
            &mut fb.cutoff,
            &mut fb.resonance,
            &mut self.voice.pitch,
            &mut self.voice.level,
            &mut self.voice.pan,
            &mut self.shared.mod_depth,
            &mut self.shared.warp1,
            &mut self.shared.mod_ratio,
            &mut self.shared.warp2,
            &mut self.mix.sub_level,
            &mut self.mix.sub_pan,
            &mut self.mix.noise_level,
            &mut self.mix.noise_pan,
        ]
    }

    fn smooth_to(&mut self, mut target: Self, k: f32) {
        for (value, t) in self.fields_mut().into_iter().zip(target.fields_mut()) {
            let t = t.clamp(-1.0, 1.0);
            *value = if (t - *value).abs() < 1e-6 {
                t
            } else {
                *value + (t - *value) * k
            };
        }
    }

    fn active(&self) -> bool {
        let mut copy = *self;
        copy.fields_mut().into_iter().any(|v| *v != 0.0)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Step {
    pub before: Values,
    pub after: Values,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Matrix {
    phases: [f64; 4],
    current: Values,
}

impl Matrix {
    pub fn active(&self, settings: &Settings) -> bool {
        settings.active() || self.current.active()
    }

    /// Advance all note LFOs even without routes. Source values are evaluated
    /// at the interval midpoint and destination offsets use a 4 ms smoother.
    pub fn advance(
        &mut self,
        settings: &Settings,
        sources: SourceFrame,
        rate: f64,
        frames: usize,
    ) -> Step {
        let rate = sample_rate(rate);
        let has_routes = settings.active();
        let mut lfos = [0.0; 4];
        for (i, lfo) in settings.lfos.iter().enumerate() {
            let delta = lfo.rate.hz(sources.tempo_bpm) * frames as f64 / rate;
            let start = match lfo.retrigger {
                Retrigger::Note => self.phases[i],
                Retrigger::Free => sources.free_phases[i],
            };
            let middle = (if start.is_finite() { start } else { 0.0 }) + 0.5 * delta;
            if has_routes {
                lfos[i] = lfo.shape.sample(middle);
            }
            self.phases[i] = (self.phases[i] + delta).rem_euclid(1.0);
        }
        if !has_routes && !self.current.active() {
            return Step::default();
        }
        let mut target = Values::default();
        for route in &settings.routes {
            if route.source == Source::Off
                || route.target == Target::Off
                || !route.amount.is_finite()
                || route.amount == 0.0
            {
                continue;
            }
            let value = match route.source {
                Source::Off => 0.0,
                Source::Lfo1 => lfos[0],
                Source::Lfo2 => lfos[1],
                Source::Lfo3 => lfos[2],
                Source::Lfo4 => lfos[3],
                Source::Velocity => bounded(sources.velocity, 0.0, 1.0, 0.0),
                Source::Key => ((f32::from(sources.key) - 60.0) / 60.0).clamp(-1.0, 1.0),
                Source::Env1 => bounded(sources.envelopes[0], 0.0, 1.0, 0.0),
                Source::Env2 => bounded(sources.envelopes[1], 0.0, 1.0, 0.0),
                Source::Env3 => bounded(sources.envelopes[2], 0.0, 1.0, 0.0),
                Source::Wheel => bounded(sources.wheel, 0.0, 1.0, 0.0),
                Source::Macro1 => bounded(settings.macros[0], 0.0, 1.0, 0.0),
                Source::Macro2 => bounded(settings.macros[1], 0.0, 1.0, 0.0),
                Source::Macro3 => bounded(settings.macros[2], 0.0, 1.0, 0.0),
                Source::Macro4 => bounded(settings.macros[3], 0.0, 1.0, 0.0),
                Source::Aftertouch => bounded(sources.aftertouch, 0.0, 1.0, 0.0),
                Source::Random => bounded(sources.random, -1.0, 1.0, 0.0),
            };
            let value = route.polarity.convert(value, route.source.bipolar());
            let depth = match route.source {
                Source::Lfo1 => settings.lfos[0].depth,
                Source::Lfo2 => settings.lfos[1].depth,
                Source::Lfo3 => settings.lfos[2].depth,
                Source::Lfo4 => settings.lfos[3].depth,
                _ => 1.0,
            };
            target.add(
                route.target,
                value * bounded(depth, 0.0, 1.0, 1.0) * route.amount.clamp(-1.0, 1.0),
            );
        }
        let before = self.current;
        let k = (1.0 - (-(frames as f64) / (rate * 0.004)).exp()) as f32;
        self.current.smooth_to(target, k);
        Step {
            before,
            after: self.current,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settle(matrix: &mut Matrix, settings: &Settings, source: SourceFrame) -> Values {
        for _ in 0..1000 {
            matrix.advance(settings, source, 48_000.0, 16);
        }
        matrix.current
    }

    #[test]
    fn routing_uses_all_slots_polarities_and_smoothly_removes_modulation() {
        let mut settings = Settings::default();
        settings.macros[3] = 0.75;
        settings.routes[15] = Route {
            source: Source::Macro4,
            target: Target::Osc(OscId::C, OscParam::Fine),
            amount: -0.5,
            polarity: Polarity::Bipolar,
        };
        let mut matrix = Matrix::default();
        let first = matrix.advance(&settings, SourceFrame::default(), 48_000.0, 16);
        assert_eq!(first.before.osc[2].fine, 0.0);
        assert!(first.after.osc[2].fine < 0.0 && first.after.osc[2].fine > -0.25);
        assert_eq!(
            settle(&mut matrix, &settings, SourceFrame::default()).osc[2].fine,
            -0.25
        );
        settings.routes[15] = Route::default();
        assert!(matrix.active(&settings));
        assert_eq!(
            settle(&mut matrix, &settings, SourceFrame::default()).osc[2].fine,
            0.0
        );
        assert!(!matrix.active(&settings));
    }

    #[test]
    fn legacy_and_v2_destinations_share_the_same_accumulators() {
        let mut settings = Settings::default();
        let mut matrix = Matrix::default();
        settings.routes[0] = Route {
            source: Source::Velocity,
            target: Target::from_index(1),
            amount: 0.25,
            ..Route::default()
        };
        settings.routes[1] = Route {
            source: Source::Velocity,
            target: Target::Osc(OscId::A, OscParam::Position),
            amount: 0.5,
            ..Route::default()
        };
        settings.routes[2] = Route {
            source: Source::Velocity,
            target: Target::from_index(5),
            amount: 0.75,
            ..Route::default()
        };
        settings.routes[3] = Route {
            source: Source::Velocity,
            target: Target::Filter(FilterId::A, FilterParam::Cutoff),
            amount: 0.75,
            ..Route::default()
        };
        let values = settle(
            &mut matrix,
            &settings,
            SourceFrame {
                velocity: 1.0,
                ..SourceFrame::default()
            },
        );
        assert_eq!(values.osc[0].position, 0.75);
        assert_eq!(values.filters[0].cutoff, 1.0);
        assert_eq!(Target::from_v2_index(39), Target::Mix(MixParam::NoisePan));
        assert_eq!(Source::from_v2_index(14), Source::Macro4);
        assert_eq!(Target::from_index(8), Target::Off);
        assert_eq!(Source::from_index(5), Source::Off);
    }

    #[test]
    fn sync_free_and_retriggered_lfos_use_the_same_time_base() {
        let mut settings = Settings::default();
        settings.lfos[0].rate = LfoRate::Sync(BeatDivision::Quarter);
        settings.lfos[1].rate = LfoRate::Sync(BeatDivision::EighthTriplet);
        settings.lfos[1].retrigger = Retrigger::Free;
        settings.routes[0] = Route {
            source: Source::Lfo2,
            target: Target::Pan,
            amount: 1.0,
            ..Route::default()
        };
        let mut clock = LfoClock::default();
        clock.advance(&settings.lfos, 120.0, 48_000.0, 6_000);
        let phases = clock.phases();
        assert!((phases[0] - 0.25).abs() < 1e-12);
        assert!((phases[1] - 0.75).abs() < 1e-12);
        let frame = SourceFrame {
            tempo_bpm: 120.0,
            free_phases: phases,
            ..SourceFrame::default()
        };
        let mut fresh = Matrix::default();
        let mut old = Matrix::default();
        old.advance(&Settings::default(), frame, 48_000.0, 6_000);
        let a = fresh.advance(&settings, frame, 48_000.0, 16);
        let b = old.advance(&settings, frame, 48_000.0, 16);
        // All voices read the same instrument-wide free phase, even when their
        // note-local LFOs have advanced by different amounts.
        let mut other = Matrix::default();
        other.advance(&Settings::default(), frame, 48_000.0, 12_345);
        let c = other.advance(&settings, frame, 48_000.0, 16);
        assert_eq!(a.after.voice.pan, c.after.voice.pan);
        assert!(a.after.voice.pan < 0.0 && b.after.voice.pan < 0.0);
        assert_eq!(LfoRate::Sync(BeatDivision::Quarter).hz(f64::NAN), 2.0);
    }

    #[test]
    fn note_lfos_advance_in_silence_and_ignore_block_boundaries() {
        let mut settings = Settings::default();
        settings.lfos[0].rate = LfoRate::Hz(2.0);
        settings.lfos[1].rate = LfoRate::Hz(3.0);
        let mut whole = Matrix::default();
        let mut split = Matrix::default();
        whole.advance(&settings, SourceFrame::default(), 48_000.0, 1234);
        for n in [200, 300, 734] {
            split.advance(&settings, SourceFrame::default(), 48_000.0, n);
        }
        for (a, b) in whole.phases.iter().zip(split.phases) {
            assert!((a - b).abs() < 1e-12);
        }
        assert_ne!(whole.phases[0], whole.phases[1]);
    }

    #[test]
    fn envelopes_have_independent_curves_release_and_retrigger() {
        let linear = Adsr {
            attack: 0.01,
            decay: 0.01,
            sustain: 0.4,
            release: 0.01,
            ..Adsr::default()
        };
        let curved = Adsr {
            curves: [1.0, 0.0, -1.0],
            ..linear
        };
        let mut a = AdsrState::default();
        let mut b = AdsrState::default();
        assert!(a.is_done());
        a.note_on();
        b.note_on();
        for _ in 0..240 {
            a.next(&linear, 48_000.0);
            b.next(&curved, 48_000.0);
        }
        assert!((a.level() - 0.5).abs() < 1e-5);
        assert!(b.level() > a.level() + 0.2);
        a.release();
        b.release();
        let release_start = a.level();
        for _ in 0..120 {
            a.next(&linear, 48_000.0);
        }
        assert!((a.level() - release_start * 0.75).abs() < 1e-5);
        a.retrigger();
        for _ in 0..1200 {
            a.next(&linear, 48_000.0);
        }
        assert!((a.level() - 0.4).abs() < 1e-5);
        a.release();
        for _ in 0..481 {
            a.next(&linear, 48_000.0);
        }
        assert!(a.is_done());
        b.choke();
        assert!(b.is_done());
    }

    #[test]
    fn custom_lfo_segments_validate_and_apply_curvature() {
        let mut points = LfoPoints::default();
        points.points[0].curve = 1.0;
        assert!(points.validate().is_ok());
        assert!((points.sample(0.125) - 0.75).abs() < 1e-6);
        assert_eq!(points.sample(1.0), points.sample(0.0));
        points.points[1].x = 0.0;
        assert!(points.validate().is_err());
        points.points[1].x = f32::NAN;
        assert!(points.validate().is_err());
        points.len = u8::MAX;
        assert!(points.validate().is_err());
    }

    #[test]
    fn invalid_controls_cannot_poison_the_matrix() {
        let mut settings = Settings::default();
        settings.lfos[0].rate = LfoRate::Hz(f32::NAN);
        settings.lfos[0].depth = f32::NAN;
        settings.routes[0] = Route {
            source: Source::Lfo1,
            target: Target::Pitch,
            amount: f32::NAN,
            ..Route::default()
        };
        settings.routes[1] = Route {
            source: Source::Velocity,
            target: Target::Level,
            amount: 1.0,
            ..Route::default()
        };
        let mut matrix = Matrix::default();
        let values = settle(
            &mut matrix,
            &settings,
            SourceFrame {
                velocity: f32::NAN,
                ..SourceFrame::default()
            },
        );
        assert_eq!(values, Values::default());
        assert!(!matrix.active(&Settings::default()));
    }

    #[test]
    fn aftertouch_and_random_sources_modulate_targets_cleanly() {
        let mut settings = Settings::default();
        settings.routes[0] = Route {
            source: Source::Aftertouch,
            target: Target::Cutoff,
            amount: 0.5,
            polarity: Polarity::Native,
        };
        settings.routes[1] = Route {
            source: Source::Random,
            target: Target::Pan,
            amount: 0.4,
            polarity: Polarity::Native,
        };
        let mut matrix = Matrix::default();
        let frame = SourceFrame {
            aftertouch: 0.8,
            random: -0.5,
            ..SourceFrame::default()
        };
        let values = settle(&mut matrix, &settings, frame);
        assert!((values.filters[0].cutoff - 0.4).abs() < 1e-4);
        assert!((values.voice.pan - (-0.2)).abs() < 1e-4);
        assert_eq!(Source::from_v2_index(15), Source::Aftertouch);
        assert_eq!(Source::from_v2_index(16), Source::Random);
    }
}

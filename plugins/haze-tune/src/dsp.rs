// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Period estimation and pitch-synchronous overlap-add for a single vocal source.

const MIN_HZ: f32 = 55.0;
const ANALYSIS_HZ: f32 = 8000.0;
const CORRELATION_SIZE: usize = 192;
const GRAINS: usize = 32;

pub const SCALE_MASKS: [u16; 8] = [0xfff, 0xab5, 0x5ad, 0x9ad, 0x6ad, 0x295, 0x4a9, 0xfff];

pub fn note_mask(key: i32, scale: i32, enabled: u16) -> u16 {
    let mask = SCALE_MASKS[scale as usize];
    ((mask << key) | (mask >> (12 - key))) & enabled & 0xfff
}

pub fn nearest(pitch: f32, mask: u16) -> Option<f32> {
    if mask == 0 {
        return None;
    }
    let center = pitch.round() as i32;
    (center - 6..=center + 6)
        .filter(|note| mask & (1 << note.rem_euclid(12)) != 0)
        .min_by(|a, b| {
            (*a as f32 - pitch)
                .abs()
                .total_cmp(&(*b as f32 - pitch).abs())
        })
        .map(|note| note as f32)
}

#[derive(Clone, Copy)]
pub struct Settings {
    pub mask: u16,
    pub bypass: u16,
    /// Aggressive mode snaps to the target without flex, humanize, or vibrato preservation.
    pub aggressive: bool,
    pub retune_ms: f32,
    pub humanize: f32,
    pub flex: f32,
    pub formant: f32,
    pub preserve: bool,
    pub transpose: f32,
    pub register: i32,
    pub minimum_hz: f32,
    pub tracking: f32,
    pub vibrato: f32,
    pub mix: f32,
    pub reference: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Pitch {
    pub input: f32,
    pub output: f32,
    pub target: f32,
    /// Normalized periodicity of the detected fundamental, from zero to one.
    pub confidence: f32,
}

#[derive(Clone, Copy, Default)]
struct Grain {
    center: f64,
    source: f64,
    width: f32,
    speed: f32,
    /// A grain can be scheduled late when the window width changes.
    start: f64,
    fade: f32,
}

/// All storage is reserved at construction. Frames use the same read positions in both channels.
pub struct Tune {
    rate: f32,
    latency: usize,
    hop: usize,
    frames: usize,
    ring: Vec<[f32; 2]>,
    analysis: Vec<f32>,
    power: Vec<f32>,
    index_mask: usize,
    low: f32,
    dc: f32,
    envelope: f32,
    filter: f32,
    dc_filter: f32,
    attack: f32,
    release: f32,
    mix_follow: f32,
    voice: f32,
    target_voice: f32,
    shift_hold: usize,
    tracked: Option<(f32, f32)>,
    pending: Option<(f32, usize)>,
    unstable_hops: usize,
    mix: f32,
    period: f32,
    correction: f32,
    ratio: f32,
    formant_ratio: f32,
    target: Option<f32>,
    sustained: f32,
    pitch_center: f32,
    epoch: Option<f64>,
    phase_offset: f64,
    next_grain: Option<f64>,
    grains: [Grain; GRAINS],
    grain_index: usize,
}

impl Tune {
    pub fn new(rate: f32) -> Self {
        let latency = (rate * 0.035).ceil() as usize;
        let capacity = (latency * 4 + 16).next_power_of_two();
        let coefficient = |seconds: f32| 1.0 - (-1.0 / (rate * seconds)).exp();
        Self {
            rate,
            latency,
            hop: (rate * 0.004).round().max(1.0) as usize,
            frames: 0,
            ring: vec![[0.0; 2]; capacity],
            analysis: vec![0.0; capacity],
            power: vec![0.0; capacity],
            index_mask: capacity - 1,
            low: 0.0,
            dc: 0.0,
            envelope: 0.0,
            filter: 1.0 - (-std::f32::consts::TAU * 1800.0 / rate).exp(),
            dc_filter: coefficient(0.008),
            attack: coefficient(0.0006),
            release: coefficient(0.018),
            mix_follow: coefficient(0.002),
            voice: 0.0,
            target_voice: 0.0,
            shift_hold: 0,
            tracked: None,
            pending: None,
            unstable_hops: 0,
            mix: 0.0,
            period: rate / 180.0,
            correction: 0.0,
            ratio: 1.0,
            formant_ratio: 1.0,
            target: None,
            sustained: 0.0,
            pitch_center: 0.0,
            epoch: None,
            phase_offset: 0.0,
            next_grain: None,
            grains: [Grain::default(); GRAINS],
            grain_index: 0,
        }
    }

    pub fn latency(&self) -> usize {
        self.latency
    }

    pub fn reset(&mut self) {
        self.ring.fill([0.0; 2]);
        self.analysis.fill(0.0);
        self.power.fill(0.0);
        self.frames = 0;
        self.low = 0.0;
        self.dc = 0.0;
        self.envelope = 0.0;
        self.voice = 0.0;
        self.target_voice = 0.0;
        self.shift_hold = 0;
        self.tracked = None;
        self.pending = None;
        self.unstable_hops = 0;
        self.mix = 0.0;
        self.period = self.rate / 180.0;
        self.correction = 0.0;
        self.ratio = 1.0;
        self.formant_ratio = 1.0;
        self.target = None;
        self.sustained = 0.0;
        self.pitch_center = 0.0;
        self.epoch = None;
        self.phase_offset = 0.0;
        self.next_grain = None;
        self.grains.fill(Grain::default());
        self.grain_index = 0;
    }

    fn estimate(&self, time: i64, settings: Settings) -> Option<(f32, f32)> {
        let step = (self.rate / ANALYSIS_HZ).round().max(1.0) as i64;
        let rate = self.rate / step as f32;
        let (min_hz, max_hz): (f32, f32) = match settings.register {
            1 => (155.0, 1100.0),
            2 => (90.0, 800.0),
            3 => (MIN_HZ, 425.0),
            _ => (MIN_HZ, 1100.0),
        };
        let min_lag = (rate / max_hz).floor().max(2.0) as usize;
        let max_lag =
            ((rate / min_hz.max(settings.minimum_hz)).ceil() as usize).min(CORRELATION_SIZE - 2);
        if min_lag > max_lag {
            return None;
        }
        let count = (rate * 0.013).round() as i64;
        let at = |i: i64| self.analysis[i as usize & self.index_mask];
        let start = time - (count / 2 - max_lag as i64 / 3) * step;
        let mut reference = [0.0; 160];
        let mut energy = 0.0;
        for (i, sample) in reference[..count as usize].iter_mut().enumerate() {
            *sample = at(start + i as i64 * step);
            energy += *sample * *sample;
        }
        if energy < count as f32 * 1e-8 {
            return None;
        }
        let mut score = [0.0; CORRELATION_SIZE];
        let mut best = 0.0f32;
        for (lag, score) in score
            .iter_mut()
            .enumerate()
            .take(max_lag + 2)
            .skip(min_lag - 1)
        {
            let mut dot = 0.0;
            let mut delayed_energy = 0.0;
            for (i, sample) in reference[..count as usize].iter().enumerate() {
                let other = at(start + (i as i64 - lag as i64) * step);
                dot += sample * other;
                delayed_energy += other * other;
            }
            *score = 2.0 * dot / (energy + delayed_energy);
            best = best.max(*score);
        }
        let threshold = (0.86 - settings.tracking * 0.32).max(best * 0.91);
        let lag = (min_lag..=max_lag).find(|&i| {
            score[i] >= threshold && score[i] >= score[i - 1] && score[i] > score[i + 1]
        })?;
        let [a, b, c] = [score[lag - 1], score[lag], score[lag + 1]];
        let offset = (0.5 * (a - c) / (a - 2.0 * b + c)).clamp(-0.5, 0.5);
        Some(((lag as f32 + offset) * step as f32, b))
    }

    /// Require a large pitch jump to persist before moving the synthesis grid.
    /// Short correlation peaks from consonants and competing harmonics can
    /// otherwise send the grains between unrelated periods on every hop.
    fn track(&mut self, estimate: Option<(f32, f32)>) -> Option<(f32, f32)> {
        let distance = |a: f32, b: f32| (12.0 * (a / b).log2()).abs();
        let Some((period, confidence)) = estimate else {
            self.pending = None;
            self.unstable_hops = self.unstable_hops.saturating_add(1);
            if self.unstable_hops >= 3 {
                self.tracked = None;
            }
            return None;
        };
        let Some((previous, previous_confidence)) = self.tracked else {
            self.tracked = Some((period, confidence));
            self.pending = None;
            self.unstable_hops = 0;
            return self.tracked;
        };
        if distance(period, previous) <= 5.0 {
            self.tracked = Some((period, confidence));
            self.pending = None;
            self.unstable_hops = 0;
            return self.tracked;
        }
        self.unstable_hops = self.unstable_hops.saturating_add(1);
        let count = self
            .pending
            .filter(|(p, _)| distance(period, *p) <= 2.0)
            .map_or(1, |(_, n)| n + 1);
        self.pending = Some((period, count));
        if count >= 3 {
            self.tracked = Some((period, confidence));
            self.pending = None;
            self.unstable_hops = 0;
            self.tracked
        } else if self.unstable_hops < 3 {
            Some((previous, previous_confidence))
        } else {
            None
        }
    }

    fn analyze(&mut self, time: i64, settings: Settings, manual: Option<f32>) -> Pitch {
        let estimate = self.estimate(time, settings);
        let Some((period, confidence)) = self.track(estimate) else {
            self.target = None;
            self.target_voice = 0.0;
            self.shift_hold = 0;
            return Pitch::default();
        };
        self.period = period;
        let input = 69.0 + 12.0 * (self.rate / (period * settings.reference)).log2();
        if settings.bypass & (1 << (input.round() as i32).rem_euclid(12)) != 0 {
            self.target = None;
            self.target_voice = 0.0;
            self.correction = 0.0;
            self.shift_hold = 0;
            return Pitch {
                input,
                output: input,
                target: input,
                confidence: confidence.clamp(0.0, 1.0),
            };
        }
        let target = match manual {
            Some(n) if n < 0.0 => nearest(input, 1 << (-1.0 - n) as u32),
            Some(n) => Some(n),
            None => nearest(input, settings.mask),
        };
        if self.target.is_none() {
            self.pitch_center = input;
        }
        let dt = self.hop as f32 / self.rate;
        self.pitch_center += (input - self.pitch_center) * (1.0 - (-dt / 0.075).exp());
        if self.target != target {
            self.sustained = 0.0;
        }
        self.sustained += dt;
        self.target = target;
        let error = target.map_or(0.0, |target| target - input);
        let flex = if settings.aggressive {
            0.0
        } else {
            settings.flex * 0.49
        };
        let strength = if flex > 0.0 {
            (error.abs() / flex).min(1.0).powi(2)
        } else {
            1.0
        };
        let vibrato = if settings.aggressive {
            0.0
        } else {
            (input - self.pitch_center).clamp(-0.65, 0.65) * settings.vibrato
        };
        let goal =
            (error + if target.is_some() { vibrato } else { 0.0 }) * strength + settings.transpose;
        let human_ms = if settings.aggressive {
            0.0
        } else {
            230.0 * settings.humanize * ((self.sustained - 0.085) * 4.0).clamp(0.0, 1.0)
        };
        let retune_ms = if settings.aggressive {
            settings.retune_ms * 0.1
        } else {
            settings.retune_ms
        };
        let tau = (retune_ms + human_ms) * 0.001;
        let speed = if tau > 0.0 {
            1.0 - (-dt / tau).exp()
        } else {
            1.0
        };
        self.correction += (goal.clamp(-24.0, 24.0) - self.correction) * speed;
        self.ratio = (self.correction / 12.0).exp2();
        self.formant_ratio =
            (settings.formant / 12.0).exp2() * if settings.preserve { 1.0 } else { self.ratio };
        // Automatic estimates on an already tuned voice can wobble by a few
        // cents. Preserve small intentional transpose and manual adjustments.
        let threshold = if settings.transpose != 0.0 || manual.is_some() {
            0.005
        } else {
            0.03
        };
        let shifted =
            self.correction.abs() > threshold || (self.formant_ratio - 1.0).abs() > 0.0005;
        // A correction crossing zero must not switch to the dry path while
        // the synthesis phase is still displaced from it. Keep the grain grid
        // running across short crossings and release it smoothly on bypass.
        if shifted {
            self.shift_hold = (self.rate * 0.060 / self.hop as f32).ceil() as usize;
        } else if target.is_none() {
            self.shift_hold = 0;
        } else {
            self.shift_hold = self.shift_hold.saturating_sub(1);
        }
        self.target_voice = if shifted || self.shift_hold > 0 {
            ((confidence - 0.49) * 3.8).clamp(0.0, 1.0)
        } else {
            0.0
        };
        Pitch {
            input,
            output: input + self.correction,
            target: target.unwrap_or(input) + settings.transpose,
            confidence: confidence.clamp(0.0, 1.0),
        }
    }

    fn grain(&mut self, center: f64, width: f32, speed: f32, now: f64) {
        // Never replace a grain while it still contributes to the output. Sudden
        // pitch changes can temporarily increase the number of overlapping grains.
        let Some(slot) = (0..GRAINS)
            .map(|i| (self.grain_index + i) % GRAINS)
            .find(|&i| {
                self.grains[i].width == 0.0
                    || self.grains[i].center + f64::from(self.grains[i].width) <= now
            })
        else {
            return;
        };
        let period = f64::from(self.period);
        let predicted = self.epoch.map_or(center, |e| {
            e + ((center - self.phase_offset - e) / period).round() * period
        });
        // Keep the phase grid anchored to the waveform. The strongest positive slope near a
        // predicted rising crossing is much less sensitive to vibrato than integrating F0.
        let init = self.epoch.is_none();
        let radius = if init { 0.52 } else { 0.18 } * period;
        let mut best_distance = f64::INFINITY;
        let mut source = predicted;
        for k in (predicted - radius).floor() as i64..=(predicted + radius).ceil() as i64 {
            let a = self.analysis[k as usize & self.index_mask];
            let b = self.analysis[(k + 1) as usize & self.index_mask];
            if a <= 0.0 && b > 0.0 {
                let crossing = k as f64 + f64::from(-a / (b - a));
                let distance = (crossing - predicted).abs();
                if distance < best_distance {
                    best_distance = distance;
                    source = crossing;
                }
            }
        }
        // Anchor the synthesis phase to the unshifted signal on entry. A
        // zero-crossing alone has an arbitrary offset from the dry path.
        if init {
            self.phase_offset = center - source;
        }
        self.epoch = Some(source);
        let source = source + self.phase_offset;
        // If the support grew since the preceding grain, this one may have
        // been scheduled inside its window. Fade it in from zero at insertion.
        let late = (f64::from(width) - (center - now)).max(0.0);
        let fade = late.min(f64::from(self.rate) * 0.003) as f32;
        self.grains[slot] = Grain {
            source,
            center,
            width,
            speed,
            start: now,
            fade,
        };
        self.grain_index = (slot + 1) % GRAINS;
    }

    fn read(&self, at: f64) -> [f32; 2] {
        if at < 0.0 {
            return [0.0; 2];
        }
        let at = at.min(self.frames.saturating_sub(1) as f64);
        let frame = at.floor();
        let fraction = (at - frame) as f32;
        let i = frame as usize;
        let a = self.ring[i & self.index_mask];
        let b = self.ring[(i + 1) & self.index_mask];
        [
            a[0] + fraction * (b[0] - a[0]),
            a[1] + fraction * (b[1] - a[1]),
        ]
    }

    /// Returns delayed audio and a contour point on analysis hops.
    pub fn process(
        &mut self,
        input: [f32; 2],
        settings: Settings,
        manual: Option<f32>,
    ) -> ([f32; 2], Option<Pitch>) {
        let input = input.map(|x| if x.is_finite() { x } else { 0.0 });
        let i = self.frames & self.index_mask;
        let mono = (input[0] + input[1]) * 0.5;
        self.low += (mono - self.low) * self.filter;
        self.dc += (self.low - self.dc) * self.dc_filter;
        self.analysis[i] = self.low - self.dc;
        let level = mono.abs();
        let transient = (level > 0.004 && level > 5.0 * self.envelope) as u8 as f32;
        self.envelope += (level - self.envelope)
            * if level > self.envelope {
                self.attack
            } else {
                self.release
            };
        self.power[i] = transient;
        self.ring[i] = input;
        self.frames += 1;
        if self.frames <= self.latency {
            return ([0.0; 2], None);
        }
        let time = (self.frames - 1 - self.latency) as i64;
        let pitch = (time % self.hop as i64 == 0).then(|| self.analyze(time, settings, manual));
        let dry = self.ring[time as usize & self.index_mask];
        self.mix += (settings.mix - self.mix) * self.mix_follow;
        let transient = self.power[time as usize & self.index_mask];
        let target = self.target_voice * (1.0 - transient);
        let follow = if target < self.voice {
            if transient > 0.0 && self.target_voice > 0.0 {
                self.attack
            } else {
                self.release
            }
        } else {
            self.mix_follow
        };
        self.voice += (target - self.voice) * follow;
        let now = time as f64;
        if self.voice <= 0.0001 && self.target_voice == 0.0 {
            self.next_grain = None;
            self.epoch = None;
            return (dry, pitch);
        }
        let output_period = self.period / self.ratio;
        // A fixed synthesis lookahead keeps scheduled centers sample accurate as the period changes.
        // The grain read stays within the 35 ms signal delay even at the lowest supported F0.
        let speed = self.formant_ratio.clamp(0.5, 2.0);
        let width = (self.period / speed)
            .max(output_period * 0.87)
            .min(self.rate * 0.022);
        let next = self.next_grain.unwrap_or(now);
        if next <= now + f64::from(width.min(self.rate * 0.013)) {
            self.grain(next, width, speed, now);
            self.next_grain = Some(next + f64::from(output_period.max(2.0)));
        }

        let mut wet = [0.0; 2];
        let mut weight = 0.0;
        for grain in &self.grains {
            let offset = (now - grain.center) as f32;
            if offset.abs() < grain.width {
                let phase = offset / grain.width;
                let fade = if grain.fade > 0.0 {
                    let t = ((now - grain.start) as f32 / grain.fade).clamp(0.0, 1.0);
                    t * t * (3.0 - 2.0 * t)
                } else {
                    1.0
                };
                let w = (1.0 - phase * phase).powi(2) * fade;
                let x = self.read(grain.source + f64::from(offset * grain.speed));
                wet[0] += x[0] * w;
                wet[1] += x[1] * w;
                weight += w;
            }
        }
        // At startup or after a gap, a lone grain may have almost zero
        // window weight. Fade from dry while coverage grows.
        let coverage = (weight / 0.25).clamp(0.0, 1.0);
        let mix = self.mix * self.voice * coverage * coverage * (3.0 - 2.0 * coverage);
        let output = if weight > 1e-8 {
            [
                dry[0] + mix * (wet[0] / weight - dry[0]),
                dry[1] + mix * (wet[1] / weight - dry[1]),
            ]
        } else {
            dry
        };
        (output, pitch)
    }
}

#[cfg(test)]
#[path = "dsp_tests.rs"]
mod tests;

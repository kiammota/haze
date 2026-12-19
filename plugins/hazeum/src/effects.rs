// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Stereo post-synthesis chorus and feedback delay. All storage is prepared
//! when the host configures the sample rate.

use std::f64::consts::TAU;

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub chorus_mix: f32,
    pub chorus_rate: f32,
    pub chorus_depth: f32,
    pub delay_mix: f32,
    pub delay_time: f32,
    pub delay_feedback: f32,
    pub ping_pong: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            chorus_mix: 0.0,
            chorus_rate: 0.8,
            chorus_depth: 0.5,
            delay_mix: 0.0,
            delay_time: 0.25,
            delay_feedback: 0.35,
            ping_pong: false,
        }
    }
}

impl Settings {
    fn sanitized(self) -> Self {
        let defaults = Self::default();
        let limit = |x: f32, fallback: f32, lo: f32, hi: f32| {
            if x.is_finite() { x.clamp(lo, hi) } else { fallback }
        };
        Self {
            chorus_mix: limit(self.chorus_mix, defaults.chorus_mix, 0.0, 1.0),
            chorus_rate: limit(self.chorus_rate, defaults.chorus_rate, 0.1, 5.0),
            chorus_depth: limit(self.chorus_depth, defaults.chorus_depth, 0.0, 1.0),
            delay_mix: limit(self.delay_mix, defaults.delay_mix, 0.0, 1.0),
            delay_time: limit(self.delay_time, defaults.delay_time, 0.01, 1.5),
            delay_feedback: limit(self.delay_feedback, defaults.delay_feedback, 0.0, 0.9),
            ..self
        }
    }
}

struct Line {
    frames: Vec<[f32; 2]>,
    write: usize,
    valid: usize,
}

impl Line {
    fn new(max_samples: usize) -> Self {
        Self { frames: vec![[0.0; 2]; max_samples + 3], write: 0, valid: 0 }
    }

    fn clear(&mut self) {
        // Old samples are inaccessible until overwritten.
        self.write = 0;
        self.valid = 0;
    }

    fn read(&self, ch: usize, delay: f32) -> f32 {
        let delay = delay.clamp(1.0, (self.frames.len() - 2) as f32);
        let whole = delay as usize;
        let frac = delay - whole as f32;
        let sample = |ago: usize| {
            if ago > self.valid {
                return 0.0;
            }
            let index = (self.write + self.frames.len() - ago) % self.frames.len();
            self.frames[index][ch]
        };
        let a = sample(whole);
        a + frac * (sample(whole + 1) - a)
    }

    fn push(&mut self, frame: [f32; 2]) {
        self.frames[self.write] = frame;
        self.write = (self.write + 1) % self.frames.len();
        self.valid = (self.valid + 1).min(self.frames.len() - 1);
    }
}

/// Chorus followed by a stereo or ping-pong delay. Parameter changes are
/// smoothed at the audio rate and bypass clears history without zeroing buffers.
pub struct Effects {
    rate: f32,
    step: f32,
    current: Settings,
    target: Settings,
    phase: f64,
    chorus: Line,
    delay: Line,
    tail: usize,
}

impl Effects {
    pub fn new(rate: f64, settings: Settings) -> Self {
        let rate = rate.clamp(8000.0, 384000.0) as f32;
        let settings = settings.sanitized();
        Self {
            rate,
            step: 1.0 - (-1.0 / (rate * 0.01)).exp(),
            current: settings,
            target: settings,
            phase: 0.0,
            chorus: Line::new((rate * 0.016).ceil() as usize),
            delay: Line::new((rate * 1.5).ceil() as usize),
            tail: 0,
        }
    }

    pub fn reset(&mut self, settings: Settings) {
        self.current = settings.sanitized();
        self.target = self.current;
        self.phase = 0.0;
        self.chorus.clear();
        self.delay.clear();
        self.tail = 0;
    }

    pub fn set(&mut self, settings: Settings) {
        self.target = settings.sanitized();
    }

    pub fn active(&self) -> bool {
        self.tail != 0
    }

    pub fn process(&mut self, mut input: [f32; 2]) -> [f32; 2] {
        let s = &mut self.current;
        let t = self.target;
        if s.chorus_mix == 0.0 && s.delay_mix == 0.0 && t.chorus_mix == 0.0 && t.delay_mix == 0.0 {
            *s = t;
            self.chorus.clear();
            self.delay.clear();
            self.tail = 0;
            return input;
        }
        let step = self.step;
        s.chorus_mix += step * (t.chorus_mix - s.chorus_mix);
        s.chorus_rate += step * (t.chorus_rate - s.chorus_rate);
        s.chorus_depth += step * (t.chorus_depth - s.chorus_depth);
        s.delay_mix += step * (t.delay_mix - s.delay_mix);
        s.delay_time += step * (t.delay_time - s.delay_time);
        s.delay_feedback += step * (t.delay_feedback - s.delay_feedback);
        s.ping_pong = t.ping_pong;
        self.tail = self.tail.saturating_sub(1);

        if s.chorus_mix > 1e-5 || t.chorus_mix > 0.0 {
            let phase = self.phase * TAU;
            let modulation = 0.006 * s.chorus_depth * phase.sin() as f32;
            let wet = [
                self.chorus.read(0, (0.008 + modulation) * self.rate),
                self.chorus.read(1, (0.008 - modulation) * self.rate),
            ];
            self.chorus.push(input);
            self.phase = (self.phase + f64::from(s.chorus_rate / self.rate)).fract();
            if input.iter().any(|x| x.abs() > 1e-7) {
                self.tail = self.tail.max((self.rate * 0.016).ceil() as usize);
            }
            for ch in 0..2 {
                input[ch] += s.chorus_mix * (wet[ch] - input[ch]);
            }
        } else {
            self.chorus.clear();
            s.chorus_mix = 0.0;
        }

        if s.delay_mix > 1e-5 || t.delay_mix > 0.0 {
            let samples = s.delay_time * self.rate;
            let wet = [self.delay.read(0, samples), self.delay.read(1, samples)];
            let feedback = if s.ping_pong { [wet[1], wet[0]] } else { wet };
            self.delay.push(std::array::from_fn(|ch| input[ch] + s.delay_feedback * feedback[ch]));
            if input.iter().chain(wet.iter()).any(|x| x.abs() > 1e-7) {
                self.tail = self.tail.max((samples.ceil() as usize).saturating_add(2));
            }
            for ch in 0..2 {
                input[ch] += s.delay_mix * (wet[ch] - input[ch]);
            }
        } else {
            self.delay.clear();
            s.delay_mix = 0.0;
        }
        input
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bypass_is_exact_and_reset_removes_delayed_audio() {
        let mut fx = Effects::new(8000.0, Settings::default());
        for i in 0..1000 {
            let x = [i as f32 * 0.001, -0.25];
            assert_eq!(fx.process(x), x);
        }
        assert!(!fx.active());
        let settings = Settings { delay_mix: 1.0, delay_time: 0.01, ..Settings::default() };
        fx.reset(settings);
        fx.process([1.0, -1.0]);
        fx.reset(settings);
        for _ in 0..200 {
            assert_eq!(fx.process([0.0; 2]), [0.0; 2]);
        }
        assert!(!fx.active());
    }

    #[test]
    fn ping_pong_delay_has_exact_timing_feedback_and_tail() {
        let settings =
            Settings { delay_mix: 1.0, delay_time: 0.01, delay_feedback: 0.5, ping_pong: true, ..Settings::default() };
        let mut fx = Effects::new(8000.0, settings);
        let output: Vec<_> = (0..4000).map(|i| fx.process(if i == 0 { [1.0, 0.0] } else { [0.0; 2] })).collect();
        for (i, expected) in [(80, [1.0, 0.0]), (160, [0.0, 0.5]), (240, [0.25, 0.0])] {
            for ch in 0..2 {
                assert!((output[i][ch] - expected[ch]).abs() < 1e-5, "{i}: {:?}", output[i]);
            }
        }
        assert!(!fx.active());
    }

    #[test]
    fn chorus_modulates_stereo_and_live_mix_is_smoothed() {
        let settings = Settings { chorus_mix: 1.0, chorus_rate: 3.0, chorus_depth: 1.0, ..Settings::default() };
        let mut fx = Effects::new(8000.0, settings);
        let mut difference = 0.0;
        for i in 0..8000 {
            let x = (TAU * 440.0 * i as f64 / 8000.0).sin() as f32 * 0.2;
            let y = fx.process([x, x]);
            difference += (y[0] - y[1]).abs();
        }
        assert!(difference > 100.0, "stereo difference {difference}");
        fx.reset(Settings::default());
        fx.set(settings);
        let first = fx.process([1.0, 1.0]);
        assert!(first[0] > 0.98 && first[0] < 1.0, "{first:?}");
    }

    #[test]
    fn invalid_automation_values_remain_finite() {
        let mut fx = Effects::new(384000.0, Settings::default());
        fx.set(Settings {
            chorus_mix: f32::NAN,
            chorus_rate: f32::INFINITY,
            chorus_depth: f32::NEG_INFINITY,
            delay_mix: 2.0,
            delay_time: f32::NAN,
            delay_feedback: 100.0,
            ..Settings::default()
        });
        for _ in 0..1000 {
            assert!(fx.process([0.1, -0.1]).iter().all(|x| x.is_finite()));
        }
    }
}

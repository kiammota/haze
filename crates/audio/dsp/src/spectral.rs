// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Streaming, stereo-linked spectral dynamics using weighted overlap-add.
//! The detector may use the main input or a separate stereo sidechain.

use std::f64::consts::PI;

use crate::fft::Fft;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Downward,
    Upward,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub enabled: bool,
    pub mode: Mode,
    pub threshold_db: f32,
    pub range_db: f32,
    pub ratio: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub low_hz: f32,
    pub high_hz: f32,
    /// Half-width of the moving average as a fraction of the bin index.
    pub smoothing: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: Mode::Downward,
            threshold_db: -18.0,
            range_db: 12.0,
            ratio: 4.0,
            attack_ms: 10.0,
            release_ms: 100.0,
            low_hz: 20.0,
            high_hz: 20000.0,
            smoothing: 0.01,
        }
    }
}

impl Settings {
    fn sanitized(self, rate: f32) -> Self {
        let finite = |v: f32, default: f32| if v.is_finite() { v } else { default };
        let low_hz = finite(self.low_hz, 20.0).clamp(0.0, rate * 0.5);
        let high_hz = finite(self.high_hz, rate * 0.5).clamp(low_hz, rate * 0.5);
        Self {
            threshold_db: finite(self.threshold_db, -18.0).clamp(-100.0, 0.0),
            range_db: finite(self.range_db, 12.0).clamp(0.0, 48.0),
            ratio: finite(self.ratio, 4.0).clamp(1.0, 20.0),
            attack_ms: finite(self.attack_ms, 10.0).clamp(0.1, 2000.0),
            release_ms: finite(self.release_ms, 100.0).clamp(1.0, 5000.0),
            low_hz,
            high_hz,
            smoothing: finite(self.smoothing, 0.01).clamp(0.0, 0.25),
            ..self
        }
    }
}

struct Scratch {
    re: Vec<f32>,
    im: Vec<f32>,
}

impl Scratch {
    fn new(n: usize) -> Self {
        Self {
            re: vec![0.0; n],
            im: vec![0.0; n],
        }
    }

    fn analyze(&mut self, fft: &Fft, ring: &[f32], window: &[f32], start: usize) {
        let mask = ring.len() - 1;
        for (i, (&w, sample)) in window.iter().zip(&mut self.re).enumerate() {
            *sample = ring[(start + i) & mask] * w;
        }
        self.im.fill(0.0);
        fft.run(&mut self.re, &mut self.im);
    }

    fn power(&self, bin: usize) -> f32 {
        self.re[bin] * self.re[bin] + self.im[bin] * self.im[bin]
    }
}

/// Fixed-latency overlap-add processor. All storage and FFT tables are
/// allocated in `new`; `process` performs no allocation or locking.
pub struct Spectral {
    rate: f32,
    n: usize,
    hop: usize,
    position: usize,
    elapsed: usize,
    bypassed: bool,
    warm: usize,
    fft: Fft,
    window: Vec<f32>,
    window_sum: f32,
    input: [Vec<f32>; 2],
    side: [Vec<f32>; 2],
    output: [Vec<f32>; 2],
    main_fft: [Scratch; 2],
    side_fft: [Scratch; 2],
    gain_db: Vec<f32>,
    prefix: Vec<f64>,
    settings: Settings,
}

impl Spectral {
    pub fn new(rate: f32, size: usize) -> Self {
        assert!(size >= 64 && size.is_power_of_two());
        let rate = if rate.is_finite() && rate > 0.0 {
            rate
        } else {
            48000.0
        };
        // Square-root periodic Hann, with a quarter-window hop. The squared
        // windows sum to two for each sample of the steady-state stream.
        let window: Vec<f32> = (0..size)
            .map(|i| (PI * (i as f64 + 0.5) / size as f64).sin() as f32)
            .collect();
        let window_sum = window.iter().sum();
        let bins = size / 2 + 1;
        Self {
            rate,
            n: size,
            hop: size / 4,
            position: 0,
            elapsed: 0,
            bypassed: false,
            warm: 0,
            fft: Fft::new(size),
            window,
            window_sum,
            input: std::array::from_fn(|_| vec![0.0; size]),
            side: std::array::from_fn(|_| vec![0.0; size]),
            output: std::array::from_fn(|_| vec![0.0; size]),
            main_fft: std::array::from_fn(|_| Scratch::new(size)),
            side_fft: std::array::from_fn(|_| Scratch::new(size)),
            gain_db: vec![0.0; bins],
            prefix: vec![0.0; bins + 1],
            settings: Settings::default().sanitized(rate),
        }
    }

    pub fn latency(&self) -> usize {
        self.n
    }

    /// Dry signal at the same timeline position as the next processed frame.
    pub fn delayed_input(&self) -> [f32; 2] {
        [self.input[0][self.position], self.input[1][self.position]]
    }

    pub fn set(&mut self, settings: Settings) {
        self.settings = settings.sanitized(self.rate);
    }

    pub fn reset(&mut self) {
        self.position = 0;
        self.elapsed = 0;
        self.bypassed = false;
        self.warm = 0;
        for ring in self
            .input
            .iter_mut()
            .chain(&mut self.side)
            .chain(&mut self.output)
        {
            ring.fill(0.0);
        }
        self.gain_db.fill(0.0);
        self.prefix.fill(0.0);
    }

    /// Produce one stereo frame. `None` selects the main input as detector.
    pub fn process(&mut self, input: [f32; 2], sidechain: Option<[f32; 2]>) -> [f32; 2] {
        if self.bypassed {
            self.bypassed = false;
            self.warm = self.n + 128;
        }
        let p = self.position;
        let wet = [self.output[0][p], self.output[1][p]];
        // While the overlap-add windows refill, use the exactly aligned dry
        // signal. The final 128 samples crossfade to the complete WOLA stream.
        let dry = self.delayed_input();
        let out = if self.warm == 0 {
            wet
        } else {
            let mix = if self.warm > 128 {
                0.0
            } else {
                1.0 - self.warm as f32 / 128.0
            };
            self.warm -= 1;
            std::array::from_fn(|ch| dry[ch] + mix * (wet[ch] - dry[ch]))
        };
        self.push(input, sidechain);
        if self.elapsed == 0 {
            self.render(sidechain.is_some());
        }
        out
    }

    /// Return the latency-aligned dry signal without running FFTs. Call once
    /// per frame during bypass so the input history stays warm.
    pub fn capture(&mut self, input: [f32; 2], sidechain: Option<[f32; 2]>) -> [f32; 2] {
        if !self.bypassed {
            self.bypassed = true;
            self.warm = 0;
            for ring in &mut self.output {
                ring.fill(0.0);
            }
            self.gain_db.fill(0.0);
        }
        let dry = self.delayed_input();
        self.push(input, sidechain);
        dry
    }

    fn push(&mut self, input: [f32; 2], sidechain: Option<[f32; 2]>) {
        let p = self.position;
        let side = sidechain.unwrap_or(input);
        for ch in 0..2 {
            self.output[ch][p] = 0.0;
            self.input[ch][p] = if input[ch].is_finite() {
                input[ch]
            } else {
                0.0
            };
            self.side[ch][p] = if side[ch].is_finite() { side[ch] } else { 0.0 };
        }
        self.position = (p + 1) & (self.n - 1);
        self.elapsed += 1;
        if self.elapsed == self.hop {
            self.elapsed = 0;
        }
    }

    fn render(&mut self, external: bool) {
        for ch in 0..2 {
            self.main_fft[ch].analyze(&self.fft, &self.input[ch], &self.window, self.position);
            if external && self.settings.enabled {
                self.side_fft[ch].analyze(&self.fft, &self.side[ch], &self.window, self.position);
            }
        }
        let settings = self.settings;
        let bins = self.n / 2 + 1;
        self.prefix[0] = 0.0;
        for k in 0..bins {
            let hz = k as f32 * self.rate / self.n as f32;
            let amount = if settings.enabled && hz >= settings.low_hz && hz <= settings.high_hz {
                let detector = if external {
                    &self.side_fft
                } else {
                    &self.main_fft
                };
                let scale = (if k == 0 || k == self.n / 2 { 1.0 } else { 2.0 }) / self.window_sum;
                let power = (detector[0].power(k) + detector[1].power(k)) * 0.5 * scale * scale;
                let db = 10.0 * power.max(1e-20).log10();
                match settings.mode {
                    Mode::Downward => -((db - settings.threshold_db).max(0.0)
                        * (1.0 - 1.0 / settings.ratio))
                        .min(settings.range_db),
                    // Do not raise the noise floor or an empty signal.
                    Mode::Upward if db > -100.0 => ((settings.threshold_db - db).max(0.0)
                        * (1.0 - 1.0 / settings.ratio))
                        .min(settings.range_db),
                    Mode::Upward => 0.0,
                }
            } else {
                0.0
            };
            self.prefix[k + 1] = self.prefix[k] + f64::from(amount);
        }
        let attack = 1.0 - (-(self.hop as f32) / (settings.attack_ms * self.rate * 0.001)).exp();
        let release = 1.0 - (-(self.hop as f32) / (settings.release_ms * self.rate * 0.001)).exp();
        for k in 0..bins {
            let radius = (k as f32 * settings.smoothing).round() as usize;
            let a = k.saturating_sub(radius);
            let b = (k + radius + 1).min(bins);
            let target = ((self.prefix[b] - self.prefix[a]) / (b - a) as f64) as f32;
            let coefficient = if target.abs() > self.gain_db[k].abs() {
                attack
            } else {
                release
            };
            self.gain_db[k] += coefficient * (target - self.gain_db[k]);
            if self.gain_db[k].abs() < 1e-6 {
                self.gain_db[k] = 0.0;
            }
        }
        // Calculate each gain once and apply it to both conjugate bins.
        for k in 0..bins {
            if self.gain_db[k] == 0.0 {
                continue;
            }
            let gain = 10.0_f32.powf(self.gain_db[k] * 0.05);
            for ch in 0..2 {
                self.main_fft[ch].re[k] *= gain;
                self.main_fft[ch].im[k] *= gain;
                if k != 0 && k != self.n / 2 {
                    self.main_fft[ch].re[self.n - k] *= gain;
                    self.main_fft[ch].im[self.n - k] *= gain;
                }
            }
        }
        for ch in 0..2 {
            let scratch = &mut self.main_fft[ch];
            self.fft.inverse(&mut scratch.re, &mut scratch.im);
            for i in 0..self.n {
                let p = (self.position + i) & (self.n - 1);
                self.output[ch][p] += scratch.re[i] * self.window[i] * 0.5;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::TAU;

    const RATE: f32 = 48_000.0;

    fn tone(hz: f64, i: usize) -> f32 {
        (TAU * hz * i as f64 / f64::from(RATE)).sin() as f32
    }

    fn amplitude(signal: &[f32], hz: f64) -> f64 {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, &x) in signal.iter().enumerate() {
            let (s, c) = (TAU * hz * i as f64 / f64::from(RATE)).sin_cos();
            re += f64::from(x) * c;
            im += f64::from(x) * s;
        }
        2.0 * re.hypot(im) / signal.len() as f64
    }

    #[test]
    fn unity_reconstructs_with_exact_latency_and_reset_clears_tails() {
        for n in [256, 1024, 2048] {
            let mut p = Spectral::new(RATE, n);
            let input: Vec<_> = (0..20_000)
                .map(|i| [0.3 * tone(731.0, i), 0.5 * tone(3211.0, i)])
                .collect();
            for i in 0..input.len() + n {
                let frame = input.get(i).copied().unwrap_or([0.0; 2]);
                let out = p.process(frame, None);
                let expected = i
                    .checked_sub(p.latency())
                    .and_then(|k| input.get(k))
                    .copied()
                    .unwrap_or([0.0; 2]);
                for ch in 0..2 {
                    assert!(
                        (out[ch] - expected[ch]).abs() < 2e-5,
                        "n={n} i={i} {out:?} {expected:?}"
                    );
                }
            }
            p.process([1.0, 1.0], None);
            p.reset();
            for _ in 0..2 * n {
                assert_eq!(p.process([0.0; 2], None), [0.0; 2]);
            }
        }
    }

    #[test]
    fn spectral_dynamics_attenuate_a_selected_frequency_without_ducking_another() {
        let mut p = Spectral::new(RATE, 1024);
        p.set(Settings {
            enabled: true,
            threshold_db: -25.0,
            range_db: 18.0,
            ratio: 20.0,
            attack_ms: 1.0,
            release_ms: 30.0,
            low_hz: 1000.0,
            high_hz: 2500.0,
            smoothing: 0.0,
            ..Settings::default()
        });
        let mut output = Vec::new();
        for i in 0..48_000 {
            let x = 0.4 * tone(1500.0, i) + 0.4 * tone(6000.0, i);
            let y = p.process([x, x], None);
            if i >= 36_000 {
                output.push(y[0]);
            }
        }
        let selected = 20.0 * (amplitude(&output, 1500.0) / 0.4).log10();
        let untouched = 20.0 * (amplitude(&output, 6000.0) / 0.4).log10();
        assert!(selected < -10.0, "selected {selected} dB");
        assert!(untouched.abs() < 0.2, "untouched {untouched} dB");
    }

    #[test]
    fn external_sidechain_controls_the_spectrum_without_being_mixed_in() {
        let settings = Settings {
            enabled: true,
            threshold_db: -20.0,
            range_db: 18.0,
            ratio: 20.0,
            attack_ms: 1.0,
            release_ms: 30.0,
            low_hz: 1000.0,
            high_hz: 2500.0,
            smoothing: 0.0,
            ..Settings::default()
        };
        let (mut internal, mut external) = (Spectral::new(RATE, 1024), Spectral::new(RATE, 1024));
        internal.set(settings);
        external.set(settings);
        let (mut a, mut b) = (Vec::new(), Vec::new());
        for i in 0..48_000 {
            let x = 0.05 * tone(1500.0, i);
            let side = 0.9 * tone(1500.0, i);
            let y = internal.process([x, x], None)[0];
            let z = external.process([x, x], Some([side, side]))[0];
            if i >= 36_000 {
                a.push(y);
                b.push(z);
            }
        }
        let change = 20.0 * (amplitude(&b, 1500.0) / amplitude(&a, 1500.0)).log10();
        assert!(change < -10.0, "sidechain attenuation {change} dB");
        for i in 0..4096 {
            let side = tone(1500.0, i);
            let y = external.process([0.0; 2], Some([side, side]));
            assert!(y.iter().all(|v| v.abs() < 0.1));
        }
        for _ in 0..2048 {
            external.process([0.0; 2], Some([1.0; 2]));
        }
        assert_eq!(external.process([0.0; 2], Some([1.0; 2])), [0.0; 2]);
    }

    #[test]
    fn upward_mode_raises_quiet_bins_without_boosting_silence() {
        let mut p = Spectral::new(RATE, 1024);
        p.set(Settings {
            enabled: true,
            mode: Mode::Upward,
            threshold_db: -12.0,
            range_db: 12.0,
            ratio: 4.0,
            attack_ms: 1.0,
            release_ms: 20.0,
            low_hz: 1000.0,
            high_hz: 2500.0,
            smoothing: 0.0,
        });
        let mut out = Vec::new();
        for i in 0..48_000 {
            let x = 0.03 * tone(1500.0, i);
            let y = p.process([x, x], None);
            if i >= 36_000 {
                out.push(y[0]);
            }
        }
        let gain = 20.0 * (amplitude(&out, 1500.0) / 0.03).log10();
        assert!(gain > 9.0 && gain < 12.2, "upward gain {gain} dB");
        p.reset();
        for _ in 0..4096 {
            assert_eq!(p.process([0.0; 2], None), [0.0; 2]);
        }
    }

    #[test]
    fn bypass_capture_primes_reentry_without_a_gap_or_level_step() {
        let mut p = Spectral::new(RATE, 1024);
        for i in 0..12_000 {
            let x = [tone(713.0, i) * 0.4, tone(2131.0, i) * 0.3];
            if (3000..6000).contains(&i) || (8000..9000).contains(&i) {
                p.capture(x, None);
            } else {
                let out = p.process(x, None);
                let expected = if i < 1024 {
                    [0.0; 2]
                } else {
                    [tone(713.0, i - 1024) * 0.4, tone(2131.0, i - 1024) * 0.3]
                };
                for ch in 0..2 {
                    assert!(
                        (out[ch] - expected[ch]).abs() < 2e-5,
                        "{i} {out:?} {expected:?}"
                    );
                }
            }
        }
    }
}

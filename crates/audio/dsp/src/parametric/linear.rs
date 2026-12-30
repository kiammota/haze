// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Windowed linear-phase stereo EQ with uniform partitioned convolution.
//! Kernel design is a control-thread operation. Streaming uses preallocated
//! storage and a fixed latency, including the convolution block delay.

use std::f64::consts::PI;

use crate::fft::Fft;

use super::{Band, Routing, valid_rate};

const FADE_HOPS: usize = 4;
const MAX_MATRIX_GAIN: f64 = 1e6;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Spec {
    rate_bits: u64,
    hop: usize,
    fft: usize,
    bins: usize,
    center: usize,
    taps: usize,
    parts: usize,
    design: usize,
}

impl Spec {
    fn for_rate(rate: f64) -> Self {
        // Keep the impulse duration and frequency resolution similar across
        // sample rates. The block length scales too, keeping partition count
        // constant and avoiding quadratic convolution cost at high rates.
        let exponent = (valid_rate(rate) / 48000.0).log2().round().clamp(-3.0, 3.0) as i32;
        let scale = |n: usize| {
            if exponent < 0 {
                n >> -exponent
            } else {
                n << exponent
            }
        };
        let hop = scale(512);
        let fft = 2 * hop;
        let center = scale(65536);
        let taps = 2 * center + 1;
        Self {
            rate_bits: valid_rate(rate).to_bits(),
            hop,
            fft,
            bins: fft / 2 + 1,
            center,
            taps,
            parts: taps.div_ceil(hop),
            design: scale(262144),
        }
    }
}

type Matrix = [[f64; 2]; 2];
type Bin = (f32, f32);
const IDENTITY: Matrix = [[1.0, 0.0], [0.0, 1.0]];

fn routed(gain: f64, route: Routing) -> Matrix {
    let a = (gain + 1.0) * 0.5;
    let b = (gain - 1.0) * 0.5;
    match route {
        Routing::Stereo => [[gain, 0.0], [0.0, gain]],
        Routing::Left => [[gain, 0.0], [0.0, 1.0]],
        Routing::Right => [[1.0, 0.0], [0.0, gain]],
        Routing::Mid => [[a, b], [b, a]],
        Routing::Side => [[a, -b], [-b, a]],
    }
}

fn cascade(a: Matrix, b: Matrix) -> Matrix {
    std::array::from_fn(|i| std::array::from_fn(|j| b[i][0] * a[0][j] + b[i][1] * a[1][j]))
}

/// Four partitioned FIRs, one for each input/output channel pair.
pub struct LinearKernel {
    spec: Spec,
    spectra: [Vec<Bin>; 4],
    active: [Vec<bool>; 4],
}

impl LinearKernel {
    fn empty(spec: Spec) -> Self {
        Self {
            spec,
            spectra: std::array::from_fn(|_| vec![(0.0, 0.0); spec.parts * spec.bins]),
            active: std::array::from_fn(|_| vec![false; spec.parts]),
        }
    }

    fn unity(spec: Spec) -> Self {
        let mut result = Self::empty(spec);
        let part = spec.center / spec.hop;
        for path in [0, 3] {
            result.spectra[path][part * spec.bins..(part + 1) * spec.bins].fill((1.0, 0.0));
            result.active[path][part] = true;
        }
        result
    }

    /// Design symmetric, windowed impulses from the bands' magnitudes.
    /// This can take substantial time and must run off the audio callback.
    pub fn design(rate: f64, bands: &[Band]) -> Self {
        Self::design_until(rate, bands, || false).expect("uncancelled kernel design")
    }

    /// Design a kernel on a worker, returning early when its request is obsolete.
    pub fn design_until(rate: f64, bands: &[Band], cancelled: impl Fn() -> bool) -> Option<Self> {
        if cancelled() {
            return None;
        }
        let rate = valid_rate(rate);
        let spec = Spec::for_rate(rate);
        let solo = bands.iter().any(|b| b.enabled && b.solo);
        let responses: Vec<_> = bands
            .iter()
            .filter(|b| b.enabled && (!solo || b.solo))
            .map(|b| (b.response(rate), b.routing))
            .collect();
        if responses.is_empty() {
            return Some(Self::unity(spec));
        }
        let mut matrix: Vec<Matrix> = Vec::with_capacity(spec.design / 2 + 1);
        for k in 0..=spec.design / 2 {
            if k % 256 == 0 && cancelled() {
                return None;
            }
            let frequency = rate * k as f64 / spec.design as f64;
            let mut m = responses.iter().fold(IDENTITY, |sum, (response, route)| {
                // Bound extreme cascades before multiplying the routing matrices.
                let gain = 10.0_f64.powf(response.db(frequency).clamp(-120.0, 120.0) / 20.0);
                cascade(sum, routed(gain, *route))
            });
            let peak = m.iter().flatten().map(|v| v.abs()).fold(0.0_f64, f64::max);
            if !peak.is_finite() {
                matrix.push(IDENTITY);
                continue;
            }
            if peak > MAX_MATRIX_GAIN {
                for value in m.iter_mut().flatten() {
                    *value *= MAX_MATRIX_GAIN / peak;
                }
            }
            matrix.push(m);
        }
        let design_fft = Fft::new(spec.design);
        let partition_fft = Fft::new(spec.fft);
        let (mut re, mut im) = (vec![0.0_f32; spec.design], vec![0.0_f32; spec.design]);
        let (mut pr, mut pi) = (vec![0.0_f32; spec.fft], vec![0.0_f32; spec.fft]);
        let mut result = Self::empty(spec);
        for path in 0..4 {
            if cancelled() {
                return None;
            }
            let (out, input) = (path / 2, path % 2);
            if matrix.iter().all(|m| m[out][input].abs() < 1e-12) {
                continue;
            }
            re.fill(0.0);
            im.fill(0.0);
            for k in 0..=spec.design / 2 {
                re[k] = matrix[k][out][input] as f32;
                if k > 0 && k < spec.design / 2 {
                    re[spec.design - k] = re[k];
                }
            }
            design_fft.inverse(&mut re, &mut im);
            for part in 0..spec.parts {
                if part % 16 == 0 && cancelled() {
                    return None;
                }
                pr.fill(0.0);
                pi.fill(0.0);
                let mut peak = 0.0_f32;
                for (i, dst) in pr.iter_mut().take(spec.hop).enumerate() {
                    let tap = part * spec.hop + i;
                    if tap >= spec.taps {
                        break;
                    }
                    let offset = tap as isize - spec.center as isize;
                    let source = offset.rem_euclid(spec.design as isize) as usize;
                    // Keep the central 80% unattenuated. A full Hann window
                    // shortens the impulse and loses narrow low-frequency gain.
                    let distance = offset.unsigned_abs() as f64 / spec.center as f64;
                    let window = if distance <= 0.8 {
                        1.0
                    } else {
                        0.5 + 0.5 * (PI * (distance - 0.8) / 0.2).cos()
                    };
                    *dst = re[source] * window as f32;
                    peak = peak.max(dst.abs());
                }
                // Negligible partitions need not participate in convolution.
                if peak < 1e-10 {
                    continue;
                }
                partition_fft.run(&mut pr, &mut pi);
                result.active[path][part] = true;
                for k in 0..spec.bins {
                    result.spectra[path][part * spec.bins + k] = (pr[k], pi[k]);
                }
            }
        }
        Some(result)
    }

    fn copy_from(&mut self, other: &Self) -> bool {
        if self.spec != other.spec {
            return false;
        }
        for (dst, src) in self.spectra.iter_mut().zip(&other.spectra) {
            dst.copy_from_slice(src);
        }
        for (dst, src) in self.active.iter_mut().zip(&other.active) {
            dst.copy_from_slice(src);
        }
        true
    }
}

/// Stereo overlap-save convolution. Kernel changes crossfade over four
/// blocks. No memory is allocated by process, capture, or set_kernel.
pub struct LinearPhase {
    spec: Spec,
    fft: Fft,
    current: LinearKernel,
    previous: LinearKernel,
    queued: LinearKernel,
    pending: bool,
    fade: usize,
    history: [Vec<Bin>; 2],
    history_head: usize,
    input: [Vec<f32>; 2],
    overlap: [Vec<f32>; 2],
    block_pos: usize,
    re: Vec<f32>,
    im: Vec<f32>,
    output: [Vec<f32>; 2],
    old_output: [Vec<f32>; 2],
}

impl LinearPhase {
    pub fn new(rate: f64) -> Self {
        let spec = Spec::for_rate(rate);
        Self {
            spec,
            fft: Fft::new(spec.fft),
            current: LinearKernel::unity(spec),
            previous: LinearKernel::unity(spec),
            queued: LinearKernel::unity(spec),
            pending: false,
            fade: 0,
            history: std::array::from_fn(|_| vec![(0.0, 0.0); spec.parts * spec.bins]),
            history_head: 0,
            input: std::array::from_fn(|_| vec![0.0; spec.hop]),
            overlap: std::array::from_fn(|_| vec![0.0; spec.hop]),
            block_pos: 0,
            re: vec![0.0; spec.fft],
            im: vec![0.0; spec.fft],
            output: std::array::from_fn(|_| vec![0.0; spec.hop]),
            old_output: std::array::from_fn(|_| vec![0.0; spec.hop]),
        }
    }

    pub fn latency(&self) -> usize {
        self.spec.hop + self.spec.center
    }

    pub fn latency_at(rate: f64) -> usize {
        let spec = Spec::for_rate(rate);
        spec.hop + spec.center
    }

    pub fn block_size(&self) -> usize {
        self.spec.hop
    }

    pub fn set_kernel(&mut self, kernel: &LinearKernel) -> bool {
        let copied = self.queued.copy_from(kernel);
        self.pending |= copied;
        copied
    }

    /// Exchange ownership with a control-thread kernel without copying or
    /// freeing its storage on the audio thread. The caller retains the old
    /// queued kernel and can release it off the audio thread.
    pub fn swap_kernel(&mut self, kernel: &mut LinearKernel) -> bool {
        if self.spec != kernel.spec {
            return false;
        }
        std::mem::swap(&mut self.queued, kernel);
        self.pending = true;
        true
    }

    pub fn snap_kernel(&mut self, kernel: &LinearKernel) -> bool {
        if self.current.copy_from(kernel) {
            self.pending = false;
            self.fade = 0;
            true
        } else {
            false
        }
    }

    pub fn reset(&mut self) {
        // The queued kernel is the most recently accepted design. A reset may
        // arrive before the next hop (or during a previous crossfade).
        if self.pending {
            std::mem::swap(&mut self.current, &mut self.queued);
        }
        for ch in 0..2 {
            self.history[ch].fill((0.0, 0.0));
            self.input[ch].fill(0.0);
            self.overlap[ch].fill(0.0);
            self.output[ch].fill(0.0);
        }
        self.history_head = 0;
        self.block_pos = 0;
        self.fade = 0;
        self.pending = false;
    }

    fn render(
        fft: &Fft,
        history: &[Vec<Bin>; 2],
        head: usize,
        kernel: &LinearKernel,
        re: &mut [f32],
        im: &mut [f32],
        output: &mut [Vec<f32>; 2],
    ) {
        let spec = kernel.spec;
        for (out, block) in output.iter_mut().enumerate() {
            re.fill(0.0);
            im.fill(0.0);
            for (input, channel) in history.iter().enumerate() {
                let path = 2 * out + input;
                for part in 0..spec.parts {
                    if !kernel.active[path][part] {
                        continue;
                    }
                    let index = (head + spec.parts - part) % spec.parts;
                    let signal = &channel[index * spec.bins..(index + 1) * spec.bins];
                    let filter = &kernel.spectra[path][part * spec.bins..(part + 1) * spec.bins];
                    for (k, (&(xr, xi), &(hr, hi))) in signal.iter().zip(filter).enumerate() {
                        re[k] += xr * hr - xi * hi;
                        im[k] += xr * hi + xi * hr;
                    }
                }
            }
            for k in 1..spec.hop {
                re[spec.fft - k] = re[k];
                im[spec.fft - k] = -im[k];
            }
            fft.inverse(re, im);
            block.copy_from_slice(&re[spec.hop..]);
        }
    }

    fn next_block(&mut self, render: bool) {
        let spec = self.spec;
        for ch in 0..2 {
            self.re[..spec.hop].copy_from_slice(&self.overlap[ch]);
            self.re[spec.hop..].copy_from_slice(&self.input[ch]);
            self.overlap[ch].copy_from_slice(&self.input[ch]);
            self.im.fill(0.0);
            self.fft.run(&mut self.re, &mut self.im);
            let dest = &mut self.history[ch]
                [self.history_head * spec.bins..(self.history_head + 1) * spec.bins];
            for (k, value) in dest.iter_mut().enumerate() {
                *value = (self.re[k], self.im[k]);
            }
        }
        if self.pending && self.fade == 0 {
            std::mem::swap(&mut self.current, &mut self.previous);
            std::mem::swap(&mut self.current, &mut self.queued);
            self.pending = false;
            self.fade = FADE_HOPS;
        }
        if render {
            Self::render(
                &self.fft,
                &self.history,
                self.history_head,
                &self.current,
                &mut self.re,
                &mut self.im,
                &mut self.output,
            );
            if self.fade > 0 {
                Self::render(
                    &self.fft,
                    &self.history,
                    self.history_head,
                    &self.previous,
                    &mut self.re,
                    &mut self.im,
                    &mut self.old_output,
                );
                let start = (FADE_HOPS - self.fade) * spec.hop;
                for ch in 0..2 {
                    for i in 0..spec.hop {
                        let mix = (start + i + 1) as f32 / (FADE_HOPS * spec.hop) as f32;
                        self.output[ch][i] = self.old_output[ch][i]
                            + mix * (self.output[ch][i] - self.old_output[ch][i]);
                    }
                }
                self.fade -= 1;
            }
        } else {
            self.output[0].fill(0.0);
            self.output[1].fill(0.0);
            // No output is audible while capturing. The next rendered
            // block can start directly with the latest kernel.
            self.fade = 0;
        }
        self.history_head = (self.history_head + 1) % spec.parts;
    }

    fn advance(&mut self, input: [f32; 2], render: bool) -> [f32; 2] {
        let result = [
            self.output[0][self.block_pos],
            self.output[1][self.block_pos],
        ];
        for (ch, &value) in input.iter().enumerate() {
            self.input[ch][self.block_pos] = value;
        }
        self.block_pos += 1;
        if self.block_pos == self.spec.hop {
            self.block_pos = 0;
            self.next_block(render);
        }
        result
    }

    pub fn process(&mut self, input: [f32; 2]) -> [f32; 2] {
        self.advance(input, true)
    }

    /// Keep input history warm without computing the convolution.
    pub fn capture(&mut self, input: [f32; 2]) {
        self.advance(input, false);
    }
}

impl Default for LinearPhase {
    fn default() -> Self {
        Self::new(48000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parametric::Shape;
    use std::f64::consts::TAU;

    #[test]
    fn reset_keeps_the_latest_queued_kernel_even_during_a_crossfade() {
        let band = Band {
            enabled: true,
            frequency: 1000.0,
            gain_db: 12.0,
            q: 1.0,
            ..Band::default()
        };
        let kernel = LinearKernel::design(48000.0, &[band]);
        for during_fade in [false, true] {
            let mut eq = LinearPhase::new(48000.0);
            if during_fade {
                eq.set_kernel(&LinearKernel::design(
                    48000.0,
                    &[Band {
                        gain_db: -6.0,
                        ..band
                    }],
                ));
                for _ in 0..eq.block_size() {
                    eq.process([0.0; 2]);
                }
                assert!(eq.fade > 0);
            }
            assert!(eq.set_kernel(&kernel));
            eq.reset();
            assert!((kernel_gain(&eq.current, 48000.0, 1000.0) - 12.0).abs() < 0.1);
            let (mut input, mut output) = (0.0_f64, 0.0_f64);
            for i in 0..eq.latency() + 8192 {
                let x = (TAU * 1000.0 * i as f64 / 48000.0).sin() as f32 * 0.1;
                let y = eq.process([x, x])[0];
                if i >= eq.latency() + 4096 {
                    input += f64::from(x).powi(2);
                    output += f64::from(y).powi(2);
                }
            }
            let db = 10.0 * (output / input).log10();
            assert!((db - 12.0).abs() < 0.2, "{during_fade}: {db} dB");
        }
    }

    #[test]
    fn unity_has_the_reported_latency_and_reset_clears_history() {
        let mut eq = LinearPhase::new(48000.0);
        let latency = eq.latency();
        for i in 0..latency + 2048 {
            let input = if i == 0 { [1.0, -0.5] } else { [0.0; 2] };
            let output = eq.process(input);
            let expected = if i == latency { [1.0, -0.5] } else { [0.0; 2] };
            for ch in 0..2 {
                assert!((output[ch] - expected[ch]).abs() < 1e-6, "{i}: {output:?}");
            }
        }
        eq.process([1.0; 2]);
        eq.reset();
        for _ in 0..latency + 2048 {
            assert!(eq.process([0.0; 2]).iter().all(|v| v.abs() < 1e-6));
        }
    }

    #[test]
    fn impulse_is_symmetric_and_left_routing_preserves_right() {
        let band = Band {
            enabled: true,
            shape: Shape::Bell,
            routing: Routing::Left,
            frequency: 1000.0,
            gain_db: 12.0,
            q: 1.0,
            ..Band::default()
        };
        let mut eq = LinearPhase::new(48000.0);
        eq.snap_kernel(&LinearKernel::design(48000.0, &[band]));
        let output: Vec<_> = (0..2 * eq.spec.center + 2 * eq.spec.hop + 1)
            .map(|i| eq.process(if i == 0 { [1.0, 1.0] } else { [0.0; 2] }))
            .collect();
        let center = eq.latency();
        for offset in 0..=eq.spec.center {
            assert!((output[center - offset][0] - output[center + offset][0]).abs() < 2e-6);
        }
        assert!((output[center][1] - 1.0).abs() < 1e-6);
        assert!(
            output
                .iter()
                .enumerate()
                .all(|(i, x)| i == center || x[1].abs() < 1e-6)
        );
    }

    #[test]
    fn measures_narrow_and_low_frequency_bands() {
        for (frequency, q) in [
            (40.0, 0.707),
            (40.0, 10.0),
            (100.0, 10.0),
            (1000.0, 24.0),
            (1000.0, 1.0),
            (20.0, 24.0),
        ] {
            let band = Band {
                enabled: true,
                frequency,
                gain_db: 12.0,
                q,
                ..Band::default()
            };
            let mut eq = LinearPhase::new(48000.0);
            eq.snap_kernel(&LinearKernel::design(48000.0, &[band]));
            let (mut input, mut output) = (0.0_f64, 0.0_f64);
            for i in 0..262144 {
                let x = (TAU * frequency * i as f64 / 48000.0).sin() as f32 * 0.1;
                let y = eq.process([x, x])[0];
                if i >= 196608 {
                    input += f64::from(x).powi(2);
                    output += f64::from(y).powi(2);
                }
            }
            let db = 10.0 * (output / input).log10();
            assert!((db - 12.0).abs() < 1.0, "{frequency} Hz Q {q}: {db} dB");
        }
    }

    #[test]
    fn extreme_cascades_remain_finite() {
        let band = Band {
            enabled: true,
            frequency: 1000.0,
            gain_db: 36.0,
            q: 0.1,
            ..Band::default()
        };
        let mut eq = LinearPhase::new(48000.0);
        eq.snap_kernel(&LinearKernel::design(48000.0, &[band; 24]));
        for i in 0..2 * eq.latency() {
            let y = eq.process(if i == 0 { [0.1; 2] } else { [0.0; 2] });
            assert!(y.iter().all(|v| v.is_finite()), "{i}: {y:?}");
        }
    }

    fn kernel_gain(kernel: &LinearKernel, rate: f64, frequency: f64) -> f64 {
        let spec = kernel.spec;
        let fft = Fft::new(spec.fft);
        let (mut re, mut im) = (vec![0.0; spec.fft], vec![0.0; spec.fft]);
        let (mut real, mut imag) = (0.0, 0.0);
        for part in 0..spec.parts {
            if !kernel.active[0][part] {
                continue;
            }
            for (k, &(r, i)) in kernel.spectra[0][part * spec.bins..(part + 1) * spec.bins]
                .iter()
                .enumerate()
            {
                re[k] = r;
                im[k] = i;
            }
            for k in 1..spec.hop {
                re[spec.fft - k] = re[k];
                im[spec.fft - k] = -im[k];
            }
            fft.inverse(&mut re, &mut im);
            for (i, &sample) in re[..spec.hop].iter().enumerate() {
                let phase = TAU * frequency * (part * spec.hop + i) as f64 / rate;
                let (s, c) = phase.sin_cos();
                real += f64::from(sample) * c;
                imag += f64::from(sample) * s;
            }
        }
        20.0 * real.hypot(imag).max(1e-15).log10()
    }

    #[test]
    fn kernel_response_is_measured_at_multiple_sample_rates() {
        for rate in [44100.0, 48000.0, 96000.0, 192000.0] {
            let band = Band {
                enabled: true,
                frequency: 20.0,
                gain_db: 12.0,
                q: 24.0,
                ..Band::default()
            };
            let kernel = LinearKernel::design(rate, &[band]);
            let gain = kernel_gain(&kernel, rate, band.frequency);
            assert!((gain - 12.0).abs() < 1.0, "{rate} Hz, 20 Hz/Q24: {gain} dB");
        }
    }

    #[test]
    fn mismatched_kernel_is_rejected_without_changing_the_stream() {
        let mut eq = LinearPhase::new(48000.0);
        let mut other = LinearKernel::design(44100.0, &[]);
        assert!(!eq.set_kernel(&other));
        assert!(!eq.snap_kernel(&other));
        assert!(!eq.swap_kernel(&mut other));
        for i in 0..eq.latency() + 2 * eq.spec.hop {
            let y = eq.process(if i == 0 { [1.0, 0.0] } else { [0.0; 2] });
            let expected = if i == eq.latency() { 1.0 } else { 0.0 };
            assert!((y[0] - expected).abs() < 1e-6);
        }
    }

    #[test]
    fn obsolete_designs_can_be_cancelled() {
        let calls = std::cell::Cell::new(0);
        let band = Band {
            enabled: true,
            gain_db: 12.0,
            ..Band::default()
        };
        let kernel = LinearKernel::design_until(48000.0, &[band], || {
            calls.set(calls.get() + 1);
            calls.get() >= 3
        });
        assert!(kernel.is_none());
    }

    #[test]
    fn kernel_changes_are_crossfaded() {
        let band = Band {
            enabled: true,
            frequency: 1000.0,
            gain_db: 12.0,
            q: 1.0,
            ..Band::default()
        };
        let mut eq = LinearPhase::new(48000.0);
        eq.snap_kernel(&LinearKernel::design(48000.0, &[band]));
        let mut previous = 0.0_f32;
        for i in 0..210000 {
            if i == 200000 {
                assert!(eq.swap_kernel(&mut LinearKernel::design(48000.0, &[])));
            }
            let x = (TAU * 1000.0 * i as f64 / 48000.0).sin() as f32 * 0.1;
            let y = eq.process([x, x])[0];
            if (200000..205000).contains(&i) {
                assert!((y - previous).abs() < 0.065, "step at {i}");
            }
            previous = y;
        }
    }

    /// Run with `cargo test -p dsp linear_benchmark -- --ignored --nocapture`.
    #[test]
    #[ignore = "machine-dependent performance measurement"]
    fn linear_benchmark() {
        let rate = 48000.0;
        let bands = [
            Band {
                enabled: true,
                frequency: 40.0,
                gain_db: 12.0,
                q: 10.0,
                ..Band::default()
            },
            Band {
                enabled: true,
                frequency: 1000.0,
                gain_db: -6.0,
                q: 2.0,
                routing: Routing::Mid,
                ..Band::default()
            },
        ];
        let start = std::time::Instant::now();
        let kernel = LinearKernel::design(rate, &bands);
        let design_time = start.elapsed();
        let parts = kernel.active.iter().flatten().filter(|&&v| v).count();
        let mut eq = LinearPhase::new(rate);
        eq.snap_kernel(&kernel);
        let start = std::time::Instant::now();
        let mut checksum = 0.0_f64;
        for i in 0..240000 {
            let x = (TAU * 440.0 * i as f64 / rate).sin() as f32 * 0.1;
            checksum += f64::from(eq.process([x, -x])[0]);
        }
        let elapsed = start.elapsed();
        eprintln!(
            "design {design_time:?}, {parts} active partitions, 5s audio {elapsed:?}, latency {} samples, checksum {checksum}",
            eq.latency()
        );
    }
}

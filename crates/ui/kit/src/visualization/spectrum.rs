// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use dsp::fft::Fft;

/// Map a normalized horizontal position to a logarithmic frequency.
pub fn log_frequency(position: f32, low: f32, high: f32) -> f32 {
    low * (high / low).powf(position.clamp(0.0, 1.0))
}

/// Reusable Hann-windowed amplitude spectrum. Rebuilding is needed only when
/// the analysis size changes. All storage belongs to the UI thread.
pub struct Spectrum {
    fft: Fft,
    window: Vec<f32>,
    re: Vec<f32>,
    im: Vec<f32>,
    magnitudes: Vec<f32>,
}

impl Spectrum {
    pub fn new(size: usize) -> Self {
        assert!(size >= 2 && size.is_power_of_two());
        Self {
            fft: Fft::new(size),
            window: (0..size)
                .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / size as f32).cos())
                .collect(),
            re: vec![0.0; size],
            im: vec![0.0; size],
            magnitudes: vec![0.0; size / 2 + 1],
        }
    }

    pub fn size(&self) -> usize {
        self.re.len()
    }

    /// A full-scale, bin-centred sine measures one at its fundamental.
    pub fn analyze(&mut self, samples: &[f32]) -> bool {
        if samples.len() != self.size() {
            return false;
        }
        for ((re, &sample), &window) in self.re.iter_mut().zip(samples).zip(&self.window) {
            *re = if sample.is_finite() {
                sample * window
            } else {
                0.0
            };
        }
        self.im.fill(0.0);
        self.fft.run(&mut self.re, &mut self.im);
        let n = self.size() as f32;
        for (i, m) in self.magnitudes.iter_mut().enumerate() {
            let scale = if i == 0 || i == self.re.len() / 2 {
                2.0 / n
            } else {
                4.0 / n
            };
            *m = self.re[i].hypot(self.im[i]) * scale;
        }
        true
    }

    pub fn magnitudes(&self) -> &[f32] {
        &self.magnitudes
    }

    /// Peak for wide frequency bands, interpolated magnitude for narrow ones.
    pub fn band(&self, low: f32, high: f32, rate: f32) -> f32 {
        if !rate.is_finite() || rate <= 0.0 || !low.is_finite() || !high.is_finite() {
            return 0.0;
        }
        let per_bin = rate / self.size() as f32;
        let last = self.magnitudes.len() - 1;
        let a = (low.max(0.0) / per_bin) as usize;
        let b = (high.max(low).max(0.0) / per_bin).ceil() as usize;
        let (a, b) = (a.min(last), b.min(last));
        if b > a + 1 {
            self.magnitudes[a..b].iter().copied().fold(0.0, f32::max)
        } else {
            let bin = ((low + high) * 0.5 / per_bin).clamp(0.0, last as f32);
            let i = bin as usize;
            let t = bin - i as f32;
            self.magnitudes[i] + (self.magnitudes[(i + 1).min(last)] - self.magnitudes[i]) * t
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sine_amplitude_and_log_bands_are_preserved() {
        let n = 4096;
        let rate = 48000.0;
        let bin = 128;
        let samples: Vec<_> = (0..n)
            .map(|i| 0.5 * (std::f32::consts::TAU * bin as f32 * i as f32 / n as f32).sin())
            .collect();
        let mut spectrum = Spectrum::new(n);
        assert!(spectrum.analyze(&samples));
        assert!((spectrum.magnitudes()[bin] - 0.5).abs() < 1e-4);
        let hz = bin as f32 * rate / n as f32;
        assert!(spectrum.band(hz - 20.0, hz + 20.0, rate) > 0.49);
        assert!(spectrum.band(100.0, 200.0, rate) < 1e-4);
        assert_eq!(log_frequency(0.0, 20.0, 20000.0), 20.0);
        assert!(!spectrum.analyze(&samples[..100]));
    }
}

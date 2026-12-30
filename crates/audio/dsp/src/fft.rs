// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Shared radix-2 FFT for offline table construction and signal analysis.

/// An in-place radix-2 complex FFT of a fixed power-of-two size, its twiddles computed once.
pub struct Fft {
    n: usize,
    cos: Vec<f32>,
    sin: Vec<f32>,
}

impl Fft {
    pub fn new(n: usize) -> Fft {
        assert!(
            n >= 2 && n.is_power_of_two(),
            "FFT size must be a power of two >= 2"
        );
        let a = |k: usize| -2.0 * std::f64::consts::PI * k as f64 / n as f64;
        Fft {
            n,
            cos: (0..n / 2).map(|k| a(k).cos() as f32).collect(),
            sin: (0..n / 2).map(|k| a(k).sin() as f32).collect(),
        }
    }

    /// Transform exactly one complex block in place.
    pub fn run(&self, re: &mut [f32], im: &mut [f32]) {
        assert_eq!(re.len(), self.n);
        assert_eq!(im.len(), self.n);
        let n = self.n;
        let bits = n.trailing_zeros();
        for i in 0..n {
            let j = i.reverse_bits() >> (usize::BITS - bits);
            if j > i {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= n {
            let step = n / len;
            for s in (0..n).step_by(len) {
                for k in 0..len / 2 {
                    let (c, si) = (self.cos[k * step], self.sin[k * step]);
                    let (u, v) = (s + k, s + k + len / 2);
                    let tr = re[v] * c - im[v] * si;
                    let ti = re[v] * si + im[v] * c;
                    re[v] = re[u] - tr;
                    im[v] = im[u] - ti;
                    re[u] += tr;
                    im[u] += ti;
                }
            }
            len *= 2;
        }
    }

    /// Inverse transform, including the 1/N normalization.
    pub fn inverse(&self, re: &mut [f32], im: &mut [f32]) {
        assert_eq!(re.len(), self.n);
        assert_eq!(im.len(), self.n);
        for v in im.iter_mut() {
            *v = -*v;
        }
        self.run(re, im);
        let scale = 1.0 / self.n as f32;
        for (r, i) in re.iter_mut().zip(im.iter_mut()) {
            *r *= scale;
            *i *= -scale;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complex_roundtrip_preserves_signal() {
        let fft = Fft::new(64);
        let (mut re, mut im): (Vec<f32>, Vec<f32>) = (
            (0..64).map(|i| (i as f32 * 0.37).sin()).collect(),
            (0..64).map(|i| (i as f32 * 0.19).cos()).collect(),
        );
        let (original_re, original_im) = (re.clone(), im.clone());
        fft.run(&mut re, &mut im);
        fft.inverse(&mut re, &mut im);
        for ((r, i), (a, b)) in re.iter().zip(&im).zip(original_re.iter().zip(&original_im)) {
            assert!((r - a).abs() < 1e-5 && (i - b).abs() < 1e-5);
        }
    }
}

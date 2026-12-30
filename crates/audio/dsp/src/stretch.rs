// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Time stretching and pitch shifting. Uses Signalsmith Stretch (`native-stretch`, enabled by default);
//! builds without a C++ toolchain can disable default features to use the portable WSOLA fallback.

#[cfg(feature = "native-stretch")]
#[path = "stretch/native.rs"]
mod native;
#[cfg(feature = "native-stretch")]
pub use native::{whole, whole_formant, Stream};

#[cfg(not(feature = "native-stretch"))]
mod portable {
    use std::collections::VecDeque;
    use std::f64::consts::TAU;

    pub fn whole(
        left: &[f32],
        right: &[f32],
        rate: u32,
        frames: usize,
        transpose: f64,
    ) -> (Vec<f32>, Vec<f32>) {
        whole_formant(left, right, rate, frames, transpose, None)
    }

    pub fn whole_formant(
        left: &[f32],
        right: &[f32],
        rate: u32,
        frames: usize,
        transpose: f64,
        _formant: Option<f64>,
    ) -> (Vec<f32>, Vec<f32>) {
        let n = left.len().min(right.len());
        if frames == 0 || n == 0 {
            return (vec![0.0; frames], vec![0.0; frames]);
        }
        let transpose = if transpose.is_finite() {
            transpose.clamp(0.125, 8.0)
        } else {
            1.0
        };
        let lead = (rate.max(1) as usize * 3 / 20).max(1);
        if n >= lead && frames >= 128 {
            return render_stream(left, right, rate, frames, transpose);
        }
        let pitched_n = ((n as f64 / transpose).round() as usize).max(1);
        let mut pitched_l = Vec::with_capacity(pitched_n);
        let mut pitched_r = Vec::with_capacity(pitched_n);
        for i in 0..pitched_n {
            let at = (i as f64 * transpose).min((n - 1) as f64);
            let a = at.floor() as usize;
            let b = (a + 1).min(n - 1);
            let f = (at - a as f64) as f32;
            pitched_l.push(left[a] + (left[b] - left[a]) * f);
            pitched_r.push(right[a] + (right[b] - right[a]) * f);
        }
        wsola(&pitched_l, &pitched_r, frames, rate)
    }

    fn render_stream(
        left: &[f32],
        right: &[f32],
        rate: u32,
        frames: usize,
        transpose: f64,
    ) -> (Vec<f32>, Vec<f32>) {
        let n = left.len().min(right.len());
        let mut stream = Stream::new(rate);
        stream.set_transpose(transpose);
        let lead = stream.lead();
        let mut ahead = Vec::with_capacity(lead * 2);
        for i in 0..lead {
            ahead.extend_from_slice(&[
                left.get(i).copied().unwrap_or(0.0),
                right.get(i).copied().unwrap_or(0.0),
            ]);
        }
        let speed = n as f64 / frames as f64;
        stream.start(&ahead, speed);
        let (mut output_l, mut output_r) = (Vec::with_capacity(frames), Vec::with_capacity(frames));
        let (mut input, mut out_l, mut out_r) = (Vec::new(), vec![0.0; 128], vec![0.0; 128]);
        let (mut at, mut owed) = (lead, 0.0);
        while output_l.len() < frames {
            let count = (frames - output_l.len()).min(128);
            owed += count as f64 * speed;
            let input_n = owed.floor() as usize;
            owed -= input_n as f64;
            input.clear();
            input.reserve(input_n.saturating_mul(2));
            for i in at..at.saturating_add(input_n) {
                input.extend_from_slice(&[
                    left.get(i).copied().unwrap_or(0.0),
                    right.get(i).copied().unwrap_or(0.0),
                ]);
            }
            at = at.saturating_add(input_n);
            stream.process(&input, &mut out_l[..count], &mut out_r[..count]);
            output_l.extend_from_slice(&out_l[..count]);
            output_r.extend_from_slice(&out_r[..count]);
        }
        (output_l, output_r)
    }

    fn wsola(left: &[f32], right: &[f32], frames: usize, rate: u32) -> (Vec<f32>, Vec<f32>) {
        let input_n = left.len().min(right.len());
        let window = ((rate.max(1) as usize / 40).clamp(128, 2048) + 1) & !1;
        let hop = window / 2;
        let search = (window / 8).max(8);
        let ratio = input_n as f64 / frames as f64;
        let (mut out_l, mut out_r, mut weights) =
            (vec![0.0; frames], vec![0.0; frames], vec![0.0f32; frames]);
        let mut out_at = 0usize;
        let mut previous = None;
        while out_at < frames {
            let expected = (out_at as f64 * ratio).round() as usize;
            let input_at = if previous.is_some() {
                best_match(
                    (left, right),
                    (&out_l, &out_r),
                    out_at,
                    expected,
                    search,
                    window,
                    frames,
                )
            } else {
                0
            };
            let count = window.min(frames - out_at);
            for i in 0..count {
                let src = input_at.saturating_add(i).min(input_n.saturating_sub(1));
                let weight = 0.5 - 0.5 * (TAU * i as f64 / (window - 1) as f64).cos();
                let weight = weight as f32;
                let dst = out_at + i;
                out_l[dst] += left[src] * weight;
                out_r[dst] += right[src] * weight;
                weights[dst] += weight;
            }
            previous = Some(input_at);
            out_at = out_at.saturating_add(hop);
        }
        for i in 0..frames {
            if weights[i] > 1e-6 {
                out_l[i] /= weights[i];
                out_r[i] /= weights[i];
            }
        }
        (out_l, out_r)
    }

    fn best_match(
        (left, right): (&[f32], &[f32]),
        (out_l, out_r): (&[f32], &[f32]),
        out_at: usize,
        expected: usize,
        search: usize,
        window: usize,
        frames: usize,
    ) -> usize {
        let input_n = left.len().min(right.len());
        let radius = search.min(expected);
        let first = expected.saturating_sub(radius);
        let last = expected
            .saturating_add(search)
            .min(input_n.saturating_sub(1));
        let overlap = (window / 2).min(frames.saturating_sub(out_at));
        let mut best = expected.min(input_n.saturating_sub(1));
        let mut best_score = f64::NEG_INFINITY;
        for candidate in first..=last {
            let mut dot = 0.0f64;
            let (mut aa, mut bb) = (0.0f64, 0.0f64);
            for i in (0..overlap).step_by(4) {
                let dst = out_at + i;
                let src = candidate.saturating_add(i).min(input_n.saturating_sub(1));
                let a = f64::from(out_l[dst] + out_r[dst]);
                let b = f64::from(left[src] + right[src]);
                dot += a * b;
                aa += a * a;
                bb += b * b;
            }
            let score = dot / (aa * bb).sqrt().max(1e-12);
            if score > best_score {
                best_score = score;
                best = candidate;
            }
        }
        best
    }

    /// Portable streaming fallback. It uses overlapped grains for time stretching; the optional native feature provides
    /// the higher-quality pitch and formant processing.
    pub struct Stream {
        rate: u32,
        input: VecDeque<[f32; 2]>,
        cursor: usize,
        tail: Vec<[f32; 2]>,
        transpose: f64,
    }

    impl Stream {
        pub fn new(rate: u32) -> Self {
            let rate = rate.max(1);
            Self {
                rate,
                input: VecDeque::with_capacity(rate as usize / 5),
                cursor: 0,
                tail: Vec::with_capacity(rate as usize / 30),
                transpose: 1.0,
            }
        }

        pub fn rate(&self) -> u32 {
            self.rate
        }

        pub fn lead(&self) -> usize {
            (self.rate as usize * 3 / 20).max(1)
        }

        pub fn delay(&self) -> usize {
            0
        }

        pub fn history(&self) -> usize {
            0
        }

        pub fn interval(&self) -> usize {
            (self.rate as f64 * 0.03).round() as usize
        }

        pub fn start(&mut self, ahead: &[f32], _speed: f64) {
            self.input.clear();
            self.input.extend(ahead.as_chunks::<2>().0.iter().copied());
            self.cursor = 0;
            self.tail.clear();
        }

        pub fn set_transpose(&mut self, factor: f64) {
            self.transpose = if factor.is_finite() {
                factor.clamp(0.125, 8.0)
            } else {
                1.0
            };
        }

        pub fn set_formant(&mut self, _preserve: bool) {}

        pub fn process(&mut self, input: &[f32], left: &mut [f32], right: &mut [f32]) {
            self.input.extend(input.as_chunks::<2>().0.iter().copied());
            let n = left.len().min(right.len());
            let segment_frames = n.saturating_mul(2);
            let last_start = self.input.len().saturating_sub(
                ((segment_frames.saturating_sub(1) as f64 * self.transpose).ceil() as usize)
                    .saturating_add(1),
            );
            let expected = self.cursor.min(last_start);
            let radius = (self.rate as usize / 100).max(8);
            let first = expected.saturating_sub(radius);
            let last = expected.saturating_add(radius).min(last_start);
            let mut start = expected;
            let mut best = f64::NEG_INFINITY;
            if self.tail.len() == n && first <= last {
                for candidate in first..=last {
                    let mut dot = 0.0f64;
                    let (mut aa, mut bb) = (0.0f64, 0.0f64);
                    for i in (0..n).step_by(4) {
                        let sample = self.read(candidate as f64 + i as f64 * self.transpose);
                        let a = f64::from(self.tail[i][0] + self.tail[i][1]);
                        let b = f64::from(sample[0] + sample[1]);
                        dot += a * b;
                        aa += a * a;
                        bb += b * b;
                    }
                    let score = dot / (aa * bb).sqrt().max(1e-12);
                    if score > best {
                        best = score;
                        start = candidate;
                    }
                }
            }
            for i in 0..n {
                let sample = self.read(start as f64 + i as f64 * self.transpose);
                let sample = if self.tail.len() == n {
                    let t = (i as f32 + 0.5) / n.max(1) as f32;
                    let old = self.tail[i];
                    [
                        old[0] * (1.0 - t) + sample[0] * t,
                        old[1] * (1.0 - t) + sample[1] * t,
                    ]
                } else {
                    sample
                };
                left[i] = sample[0];
                right[i] = sample[1];
            }
            self.tail.clear();
            for i in 0..n {
                self.tail
                    .push(self.read(start as f64 + (n + i) as f64 * self.transpose));
            }
            let supplied = input.len() / 2;
            self.cursor = self.cursor.saturating_add(supplied);
            let discard = self.cursor.saturating_sub(segment_frames);
            for _ in 0..discard {
                self.input.pop_front();
            }
            self.cursor -= discard;
        }

        fn read(&self, at: f64) -> [f32; 2] {
            let a = at.floor() as usize;
            let b = a.saturating_add(1);
            let f = (at - a as f64) as f32;
            let a = self.input.get(a).copied().unwrap_or([0.0, 0.0]);
            let b = self.input.get(b).copied().unwrap_or(a);
            [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f]
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn sine(hz: f64, frames: usize, rate: u32) -> Vec<f32> {
            (0..frames)
                .map(|i| (TAU * hz * i as f64 / f64::from(rate)).sin() as f32 * 0.5)
                .collect()
        }

        fn frequency(samples: &[f32], rate: u32) -> f64 {
            let crossings: Vec<_> = samples
                .windows(2)
                .enumerate()
                .filter(|(_, s)| s[0] < 0.0 && s[1] >= 0.0)
                .map(|(i, _)| i)
                .collect();
            let count = crossings.len();
            (count - 1) as f64 * f64::from(rate) / (crossings[count - 1] - crossings[0]) as f64
        }

        #[test]
        fn whole_stretches_without_changing_pitch_and_shifts_when_requested() {
            let rate = 48000;
            let input = sine(440.0, rate as usize, rate);
            let (stretched, _) = whole(&input, &input, rate, input.len() * 2, 1.0);
            assert_eq!(stretched.len(), input.len() * 2);
            assert!((frequency(&stretched[24000..72000], rate) - 440.0).abs() < 3.0);
            let (shifted, _) = whole(&input, &input, rate, input.len(), 2.0);
            assert!((frequency(&shifted[12000..36000], rate) - 880.0).abs() < 5.0);
        }

        #[test]
        fn whole_handles_empty_and_very_short_buffers() {
            assert!(whole(&[], &[], 44100, 0, 1.0).0.is_empty());
            for frames in [1, 8, 2000] {
                let input = sine(220.0, 8, 44100);
                let (left, right) = whole(&input, &input, 44100, frames, 1.0);
                assert_eq!((left.len(), right.len()), (frames, frames));
                assert!(left.iter().chain(&right).all(|x| x.is_finite()));
            }
        }

        #[test]
        fn stream_keeps_output_available_with_pitch_and_rate_changes() {
            let rate = 48000;
            let mono = sine(440.0, rate as usize * 2, rate);
            let stereo: Vec<_> = mono.iter().flat_map(|&x| [x, x]).collect();
            let mut stream = Stream::new(rate);
            let transpose = 2f64.powf(1.0 / 12.0);
            stream.set_transpose(transpose);
            let lead = stream.lead();
            let speed = 1.0;
            let (start, mut skip) = (3360usize, 1440usize);
            stream.start(&stereo[start * 2..(start + lead) * 2], speed);
            let (mut at, mut owed) = (start + lead, 0.0);
            let (mut left, mut right) = (vec![0.0; 128], vec![0.0; 128]);
            let mut output = Vec::new();
            for _ in 0..400 {
                owed += 128.0 * speed;
                let count = owed as usize;
                owed -= count as f64;
                let end = (at + count).min(mono.len());
                stream.process(&stereo[at * 2..end * 2], &mut left, &mut right);
                at = end;
                let dropped = skip.min(left.len());
                skip -= dropped;
                output.extend_from_slice(&left[dropped..]);
            }
            assert!(output[20_000..40_000].iter().all(|x| x.is_finite()));
            let measured = frequency(&output[20_000..40_000], rate);
            assert!(
                (measured - 440.0 * transpose).abs() < 3.0,
                "measured {measured} Hz"
            );
        }
    }
}

#[cfg(not(feature = "native-stretch"))]
pub use portable::{whole, whole_formant, Stream};

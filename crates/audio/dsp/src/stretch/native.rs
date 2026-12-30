// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

#![cfg(feature = "native-stretch")]

//! Time stretching and pitch shifting: Haze's stretcher wherever a project asks for one of FL Studio's own
//! stretch methods, which are proprietary. Built directly on vendored Signalsmith Stretch C++ headers (MIT licence,
//! Signalsmith Audio) via a minimal manual C ABI wrapper compiled with `cc` (no `bindgen` or `libclang`).
//!
//! - [`whole`]: a whole buffer at once, to a given length and pitch (the methods that stretch a sample before it
//!   plays).
//! - [`Stream`]: a stretch that runs while a voice plays (the realtime methods), its pitch free to move.
//!
// spec: audio/time-stretch.md

use ffi::Stretch;

mod ffi {
    use core::ffi::{c_double, c_float, c_int};
    use core::ptr::NonNull;

    #[repr(C)]
    struct RawStretch {
        _private: [u8; 0],
    }

    unsafe extern "C" {
        fn haze_signalsmith_create_preset_default(
            channel_count: c_int,
            sample_rate: c_float,
        ) -> *mut RawStretch;
        fn haze_signalsmith_destroy(handle: *mut RawStretch);
        fn haze_signalsmith_reset(handle: *mut RawStretch);
        fn haze_signalsmith_input_latency(handle: *const RawStretch) -> usize;
        fn haze_signalsmith_output_latency(handle: *const RawStretch) -> usize;
        fn haze_signalsmith_set_transpose_factor(
            handle: *mut RawStretch,
            multiplier: c_float,
            tonality_limit: c_float,
        );
        fn haze_signalsmith_set_formant_factor(
            handle: *mut RawStretch,
            multiplier: c_float,
            compensate_pitch: c_int,
        );
        fn haze_signalsmith_seek(
            handle: *mut RawStretch,
            input: *const c_float,
            input_frames: usize,
            playback_rate: c_double,
        );
        fn haze_signalsmith_process(
            handle: *mut RawStretch,
            input: *const c_float,
            input_frames: usize,
            output: *mut c_float,
            output_frames: usize,
        );
        fn haze_signalsmith_flush(
            handle: *mut RawStretch,
            output: *mut c_float,
            output_frames: usize,
        );
        #[cfg(test)]
        fn haze_signalsmith_exact(
            handle: *mut RawStretch,
            input: *const c_float,
            input_frames: usize,
            output: *mut c_float,
            output_frames: usize,
        ) -> bool;
    }

    pub(super) struct Stretch {
        inner: NonNull<RawStretch>,
        channels: usize,
    }

    // SignalsmithStretch<float> owns only heap buffers and value state with no thread-local state.
    unsafe impl Send for Stretch {}

    impl Stretch {
        pub(super) fn preset_default(channels: u32, sample_rate: u32) -> Self {
            assert!(channels > 0, "channel count must be positive");
            let ptr = unsafe {
                haze_signalsmith_create_preset_default(channels as c_int, sample_rate as c_float)
            };
            let inner = NonNull::new(ptr).expect("signalsmith stretch allocation failed");
            Self {
                inner,
                channels: channels as usize,
            }
        }

        pub(super) fn reset(&mut self) {
            unsafe { haze_signalsmith_reset(self.inner.as_ptr()) }
        }

        pub(super) fn input_latency(&self) -> usize {
            unsafe { haze_signalsmith_input_latency(self.inner.as_ptr()) }
        }

        pub(super) fn output_latency(&self) -> usize {
            unsafe { haze_signalsmith_output_latency(self.inner.as_ptr()) }
        }

        pub(super) fn set_transpose_factor(
            &mut self,
            multiplier: f32,
            tonality_limit: Option<f32>,
        ) {
            unsafe {
                haze_signalsmith_set_transpose_factor(
                    self.inner.as_ptr(),
                    multiplier,
                    tonality_limit.unwrap_or(0.0),
                );
            }
        }

        pub(super) fn set_formant_factor(&mut self, multiplier: f32, compensate_pitch: bool) {
            unsafe {
                haze_signalsmith_set_formant_factor(
                    self.inner.as_ptr(),
                    multiplier,
                    c_int::from(compensate_pitch),
                );
            }
        }

        pub(super) fn seek(&mut self, input: &[f32], playback_rate: f64) {
            debug_assert_eq!(input.len() % self.channels, 0);
            unsafe {
                haze_signalsmith_seek(
                    self.inner.as_ptr(),
                    input.as_ptr(),
                    input.len() / self.channels,
                    playback_rate,
                );
            }
        }

        pub(super) fn process(&mut self, input: &[f32], output: &mut [f32]) {
            debug_assert_eq!(input.len() % self.channels, 0);
            debug_assert_eq!(output.len() % self.channels, 0);
            unsafe {
                haze_signalsmith_process(
                    self.inner.as_ptr(),
                    input.as_ptr(),
                    input.len() / self.channels,
                    output.as_mut_ptr(),
                    output.len() / self.channels,
                );
            }
        }

        pub(super) fn flush(&mut self, output: &mut [f32]) {
            debug_assert_eq!(output.len() % self.channels, 0);
            unsafe {
                haze_signalsmith_flush(
                    self.inner.as_ptr(),
                    output.as_mut_ptr(),
                    output.len() / self.channels,
                );
            }
        }

        #[cfg(test)]
        pub(super) fn exact(&mut self, input: &[f32], output: &mut [f32]) -> bool {
            debug_assert_eq!(input.len() % self.channels, 0);
            debug_assert_eq!(output.len() % self.channels, 0);
            unsafe {
                haze_signalsmith_exact(
                    self.inner.as_ptr(),
                    input.as_ptr(),
                    input.len() / self.channels,
                    output.as_mut_ptr(),
                    output.len() / self.channels,
                )
            }
        }
    }

    impl Drop for Stretch {
        fn drop(&mut self) {
            unsafe { haze_signalsmith_destroy(self.inner.as_ptr()) }
        }
    }
}

/// Stretches the stereo buffer `left` / `right` (`rate` Hz) to `frames` frames with its pitch multiplied by
/// `transpose`. The result starts where the input starts: the stretcher's latency is taken out.
pub fn whole(
    left: &[f32],
    right: &[f32],
    rate: u32,
    frames: usize,
    transpose: f64,
) -> (Vec<f32>, Vec<f32>) {
    whole_formant(left, right, rate, frames, transpose, None)
}

/// `whole`, with the formants kept where they were (corrected for the transposition) and then moved by `formant`
/// (a frequency factor, 1 = kept), when it is set.
pub fn whole_formant(
    left: &[f32],
    right: &[f32],
    rate: u32,
    frames: usize,
    transpose: f64,
    formant: Option<f64>,
) -> (Vec<f32>, Vec<f32>) {
    let n = left.len().min(right.len());
    if frames == 0 || n == 0 {
        return (vec![0.0; frames], vec![0.0; frames]);
    }
    let mut st = Stretch::preset_default(2, rate.max(1));
    st.set_transpose_factor(transpose as f32, None);
    if let Some(f) = formant {
        st.set_formant_factor(f as f32, true);
    }
    // The stretcher needs an output of at least twice its latency: a shorter one is made from the input padded with
    // silence in proportion (the same ratio), and the padding's part of the output is cut off.
    let out_n = frames.max(2 * st.output_latency() + 1);
    let in_n = if out_n > frames {
        ((n as f64 * out_n as f64 / frames as f64).round() as usize).max(n)
    } else {
        n
    };
    let mut input = vec![0.0f32; in_n * 2];
    for i in 0..n {
        input[2 * i] = left[i];
        input[2 * i + 1] = right[i];
    }
    let mut out = vec![0.0f32; out_n * 2];
    exact(&mut st, &input, &mut out);
    let l = out.iter().step_by(2).take(frames).copied().collect();
    let r = out
        .iter()
        .skip(1)
        .step_by(2)
        .take(frames)
        .copied()
        .collect();
    (l, r)
}

/// Signalsmith Stretch's `exact` (the whole of `input` into the whole of `out`, latency taken out; interleaved
/// stereo; `out` at least twice the output latency), step by step as the library does it, but with the first input
/// latency's worth of input it seeks on zero-padded: the library reads that many frames whatever the input's length,
/// so a sample shorter than it (a one-shot of a few ms) was read past its end, heard as garbage on every hit or a
/// crash.
fn exact(st: &mut Stretch, input: &[f32], out: &mut [f32]) {
    let (n, frames) = (input.len() / 2, out.len() / 2);
    let (lat_in, lat_out) = (st.input_latency(), st.output_latency());
    debug_assert!(
        frames >= 2 * lat_out,
        "the output is at least twice the latency"
    );
    // Start positioned on the centre of the input.
    let mut head = vec![0.0f32; lat_in * 2];
    let m = n.min(lat_in) * 2;
    head[..m].copy_from_slice(&input[..m]);
    st.seek(&head, n as f64 / frames as f64);
    // Then the input after that, `n` frames of it, silence past its end.
    let mut rest = vec![0.0f32; n * 2];
    if n > lat_in {
        rest[..(n - lat_in) * 2].copy_from_slice(&input[lat_in * 2..]);
    }
    st.process(&rest, &mut *out);
    // Fold the first bit of the output back onto itself, then shift everything along by the output latency.
    for i in 0..(frames - lat_out).min(lat_out) {
        for c in 0..2 {
            out[(i + lat_out) * 2 + c] -= out[(lat_out - 1 - i) * 2 + c];
        }
    }
    out.copy_within(lat_out * 2.., 0);
    // The final chunk.
    st.flush(&mut out[(frames - lat_out) * 2..]);
}

/// A stretch that runs while a voice plays: stereo frames in, stereo frames out, in any amounts per call, the pitch
/// free to change between calls. After [`Stream::start`] the first [`Stream::delay`] frames out belong to the time
/// before the starting point and are dropped by the caller; from then on output frame `k` belongs to the input
/// `k * speed` frames after the starting point.
pub struct Stream {
    st: Stretch,
    rate: u32,
    out: Vec<f32>,
    formant: bool,
}

impl Stream {
    /// A stretcher for audio at `rate` Hz.
    pub fn new(rate: u32) -> Stream {
        Stream {
            st: Stretch::preset_default(2, rate.max(1)),
            rate,
            out: Vec::with_capacity(512),
            formant: false,
        }
    }

    /// The rate it was made for.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Frames from the starting point on that [`Stream::start`] reads ahead.
    pub fn lead(&self) -> usize {
        self.st.input_latency()
    }

    /// Output frames after [`Stream::start`] that come before the starting point.
    pub fn delay(&self) -> usize {
        self.st.output_latency()
    }

    /// Frames before the starting point that [`Stream::start`] can take as well (the input it has heard: its block
    /// and one interval in all, the lead included).
    pub fn history(&self) -> usize {
        ((f64::from(self.rate) * 0.15).ceil() as usize).saturating_sub(self.lead())
    }

    /// Output frames between two analyses (30 ms at the default settings).
    pub fn interval(&self) -> usize {
        (f64::from(self.rate) * 0.03).round() as usize
    }

    /// Starts afresh at a starting point: `ahead` holds the first [`Stream::lead`] frames from it on (interleaved
    /// stereo), after up to [`Stream::history`] frames before it; `speed` is the input frames per output frame to
    /// come. Input then goes on from the frame after `ahead`.
    pub fn start(&mut self, ahead: &[f32], speed: f64) {
        self.st.reset();
        self.st.seek(ahead, speed);
    }

    /// Multiplies the pitch by `factor` from the next frames on.
    pub fn set_transpose(&mut self, factor: f64) {
        self.st.set_transpose_factor(factor as f32, None);
    }

    /// Enables or disables formant preservation (Stretch Pro).
    pub fn set_formant(&mut self, preserve: bool) {
        if self.formant != preserve {
            self.formant = preserve;
            self.st.set_formant_factor(1.0, preserve);
        }
    }

    /// Feeds `input` (interleaved stereo) and writes `left.len()` frames out.
    pub fn process(&mut self, input: &[f32], left: &mut [f32], right: &mut [f32]) {
        let n = left.len().min(right.len());
        if self.out.len() < n * 2 {
            self.out.resize(n * 2, 0.0);
        }
        let out = &mut self.out[..n * 2];
        self.st.process(&input[..input.len() / 2 * 2], &mut *out);
        for i in 0..n {
            left[i] = out[2 * i];
            right[i] = out[2 * i + 1];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    fn sine(hz: f64, secs: f64, rate: u32) -> Vec<f32> {
        (0..(secs * f64::from(rate)) as usize)
            .map(|i| ((2.0 * PI * hz * i as f64 / f64::from(rate)).sin() * 0.5) as f32)
            .collect()
    }

    /// Frequency from the rising zero crossings of `x`.
    fn freq(x: &[f32], rate: u32) -> f64 {
        let ups: Vec<usize> = x
            .windows(2)
            .enumerate()
            .filter(|(_, w)| w[0] < 0.0 && w[1] >= 0.0)
            .map(|(i, _)| i)
            .collect();
        let (a, b) = (ups[0], ups[ups.len() - 1]);
        (ups.len() - 1) as f64 * f64::from(rate) / (b - a) as f64
    }

    fn rms(x: &[f32]) -> f64 {
        (x.iter().map(|&v| f64::from(v) * f64::from(v)).sum::<f64>() / x.len() as f64).sqrt()
    }

    #[test]
    fn whole_changes_the_length_and_keeps_the_pitch_and_level() {
        let rate = 48000;
        let s = sine(440.0, 1.0, rate);
        let (l, r) = whole(&s, &s, rate, 96000, 1.0);
        assert_eq!((l.len(), r.len()), (96000, 96000));
        let mid = &l[24000..72000];
        assert!((freq(mid, rate) - 440.0).abs() < 2.0, "{}", freq(mid, rate));
        let db = 20.0 * (rms(mid) / rms(&s[12000..36000])).log10();
        assert!(db.abs() < 1.5, "level {db} dB");
    }

    #[test]
    fn whole_shifts_the_pitch_at_the_same_length() {
        let rate = 44100;
        let s = sine(440.0, 1.0, rate);
        let up = 2f64.powf(7.0 / 12.0);
        let (l, _) = whole(&s, &s, rate, s.len(), up);
        assert_eq!(l.len(), s.len());
        let f = freq(&l[11025..33075], rate);
        assert!((f - 440.0 * up).abs() < 3.0, "{f}");
    }

    #[test]
    fn whole_handles_samples_shorter_than_its_latency() {
        let rate = 44100;
        let s = sine(1000.0, 0.05, rate);
        let (l, _) = whole(&s, &s, rate, 2 * s.len(), 1.0);
        assert_eq!(l.len(), 2 * s.len());
        assert!(rms(&l[1000..3000]) > 0.1, "the sound is there");
        let (l, _) = whole(&s, &s, rate, 0, 1.0);
        assert!(l.is_empty());
    }

    /// `exact` gives the library's own result wherever that one is safe (an input at least its input latency long).
    #[test]
    fn exact_matches_the_library_on_long_inputs() {
        for (rate, n, frames, t) in [
            (44100u32, 44100usize, 88200usize, 1.0f32),
            (48000, 30000, 12000, 1.3),
            (22050, 9000, 9000, 0.8),
        ] {
            let s = sine(330.0, n as f64 / f64::from(rate), rate);
            let input: Vec<f32> = s.iter().flat_map(|&v| [v, -v]).collect();
            let run = |ours: bool| {
                let mut st = Stretch::preset_default(2, rate);
                st.set_transpose_factor(t, None);
                assert!(n >= st.input_latency());
                let mut out = vec![0.0f32; frames * 2];
                if ours {
                    exact(&mut st, &input, &mut out);
                } else {
                    assert!(st.exact(&input, &mut out));
                }
                out
            };
            // The library is not bit-exact from run to run, and differs more on some platforms (a single sample up to
            // about 0.006 on Linux): the difference's RMS against the signal's.
            let (a, b) = (run(true), run(false));
            let rms = |v: &mut dyn Iterator<Item = f32>| {
                let (sum, n) = v.fold((0.0f64, 0usize), |(s, n), x| {
                    (s + f64::from(x) * f64::from(x), n + 1)
                });
                (sum / n.max(1) as f64).sqrt()
            };
            let d = rms(&mut a.iter().zip(&b).map(|(p, q)| p - q)) / rms(&mut b.iter().copied());
            assert!(
                d < 0.01,
                "rate {rate}, {n} -> {frames}: relative RMS difference {d}"
            );
        }
    }

    /// A sample shorter than the stretcher's input latency, stretched long (a one-shot of a few ms fitted to a beat):
    /// the stretcher used to read past the sample's end (garbage on every hit, or a crash). Many times over, so a read
    /// past the end would show.
    #[test]
    fn whole_handles_samples_shorter_than_its_input_latency() {
        for rate in [22050, 44100, 48000] {
            for n in [1usize, 8, 100, 480, 2000] {
                let s: Vec<f32> = sine(220.0, n as f64 / f64::from(rate), rate)
                    .into_iter()
                    .chain(std::iter::repeat(0.25))
                    .take(n)
                    .collect();
                for frames in [n, 4 * n, 22150, 88600] {
                    let (l, r) = whole(&s, &s, rate, frames, 1.0);
                    assert_eq!((l.len(), r.len()), (frames, frames));
                    let peak = l.iter().chain(&r).fold(0.0f32, |m, v| {
                        if v.is_finite() {
                            m.max(v.abs())
                        } else {
                            f32::INFINITY
                        }
                    });
                    assert!(
                        peak < 2.0,
                        "rate {rate}, {n} frames to {frames}: peak {peak}"
                    );
                }
            }
        }
    }

    #[test]
    fn stream_stretches_while_it_runs() {
        let rate = 48000;
        let s = sine(440.0, 2.0, rate);
        let st: Vec<f32> = s.iter().flat_map(|&v| [v, v]).collect();
        let mut x = Stream::new(rate);
        // Half speed, a fifth up.
        let speed = 0.5;
        x.set_transpose(1.5);
        let lead = x.lead();
        x.start(&st[..lead * 2], speed);
        let (mut at, mut owed) = (lead, 0.0);
        let mut out = Vec::new();
        let (mut l, mut r) = (vec![0.0; 128], vec![0.0; 128]);
        for _ in 0..400 {
            owed += 128.0 * speed;
            let k = owed as usize;
            owed -= k as f64;
            let end = (at + k).min(s.len());
            x.process(&st[at * 2..end * 2], &mut l, &mut r);
            at = end;
            out.extend_from_slice(&l);
        }
        let out = &out[x.delay()..];
        let f = freq(&out[20000..40000], rate);
        assert!((f - 660.0).abs() < 4.0, "{f}");
        assert!(rms(&out[20000..40000]) > 0.25, "level kept");
    }

    #[test]
    fn whole_preserves_low_end_energy_and_transient_crest() {
        let rate = 48_000u32;
        let len = rate as usize;
        // 55 Hz sub-bass body plus a realistic band-limited percussive transient (~10 ms decay) at 0.25 s.
        let mut sig = sine(55.0, 1.0, rate);
        let hit_at = len / 4;
        for (k, s) in sig[hit_at..hit_at + 960].iter_mut().enumerate() {
            let t = f64::from(k as u32) / f64::from(rate);
            let env = (-f64::from(k as u32) / 240.0).exp();
            let punch = (std::f64::consts::TAU * 900.0 * t).sin() * 0.55
                + (std::f64::consts::TAU * 1800.0 * t).sin() * 0.45;
            *s += (0.55 * env * punch) as f32;
        }
        let target_frames = (len as f64 * 1.25) as usize;
        let (l, _) = whole(&sig, &sig, rate, target_frames, 2f64.powf(2.0 / 12.0));
        assert_eq!(l.len(), target_frames);
        assert!(
            l.iter().all(|v| v.is_finite() && v.abs() <= 1.25),
            "finite and bounded output"
        );
        // Verify low-end RMS remains within 2 dB during pitch+time stretch.
        let sub_in = rms(&sig[rate as usize / 2..rate as usize * 3 / 4]);
        let sub_out = rms(&l[target_frames / 2..target_frames * 3 / 4]);
        let sub_db = 20.0 * (sub_out / sub_in).log10();
        assert!(sub_db.abs() < 2.0, "sub-bass level shift {sub_db:+.2} dB");
        // Verify transient peak near scaled attack timestamp exceeds sustained bass floor.
        let scaled_hit = (hit_at as f64 * 1.25) as usize;
        let attack_peak = l[scaled_hit.saturating_sub(1536)..(scaled_hit + 1536).min(l.len())]
            .iter()
            .fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(
            attack_peak > 0.65,
            "transient crest too attenuated: {attack_peak}"
        );
    }
}

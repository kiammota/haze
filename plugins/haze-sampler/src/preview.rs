// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Lightweight projection of the source waveform while a processed sample is being rebuilt.
//! The final waveform always comes from the same processed sample that voices play.

use engine::Sample;
use model::SampleFx;
use ui::kit::waveform::Pyramid;

use crate::{
    fx,
    params::{self, FxKey, Live, SamplerParams},
};

/// Read-only waveform source. Disk summaries are used only while a new sample is being built.
pub trait Audio {
    fn frames(&self) -> usize;
    fn rate(&self) -> u32;
    fn at(&self, frame: usize, right: bool) -> f32;
    fn exact(&self) -> bool;
}

impl Audio for Sample {
    fn frames(&self) -> usize {
        self.frames().min(self.right.len())
    }
    fn rate(&self) -> u32 {
        self.rate
    }
    fn at(&self, frame: usize, right: bool) -> f32 {
        let side = if right { &self.right } else { &self.left };
        side.get(frame).copied().unwrap_or(0.0)
    }
    fn exact(&self) -> bool {
        true
    }
}

impl Audio for crate::stream::Summary {
    fn frames(&self) -> usize {
        self.peaks.stereo.frames
    }
    fn rate(&self) -> u32 {
        self.tones.rate
    }
    fn at(&self, frame: usize, right: bool) -> f32 {
        let side = if right { &self.right } else { &self.left };
        if side.is_empty() {
            return 0.0;
        }
        let x = frame as f64 / self.step.max(1) as f64;
        let a = (x.floor() as usize).min(side.len() - 1);
        let b = (a + 1).min(side.len() - 1);
        side[a] + (side[b] - side[a]) * (x - a as f64).clamp(0.0, 1.0) as f32
    }
    fn exact(&self) -> bool {
        self.step == 1
    }
}

/// Root-note playback timing. Realtime stretch changes duration without changing the source waveform.
#[derive(Clone, Copy, Debug)]
pub struct Playback {
    pub seconds: f64,
    pub cents: i32,
    pub realtime: bool,
}

impl Playback {
    pub fn new(params: &SamplerParams, frames: usize, rate: u32, tempo: f64) -> Self {
        let mode = params.ts_mode.live();
        let duration = frames as f64 / f64::from(rate.max(1));
        let remaining = 1.0 - f64::from(params.start_offset.live().clamp(0.0, 1.0));
        let fine = f64::from(params.fine.live());
        let ratio = if mode == 0 || params::stretch_realtime(mode) {
            let time = params
                .ts_seconds(tempo)
                .filter(|_| duration > 0.0)
                .map_or(1.0, |s| s / duration);
            (time * params::mul_of(params.ts_mul.live())).max(1e-3)
        } else {
            1.0
        };
        let realtime = params::stretch_realtime(mode);
        let pitch = if mode == 0 {
            fine - 1200.0 * ratio.log2()
        } else {
            fine + params::ts_cents(params.ts_pitch.live())
        };
        let speed = if realtime {
            1.0
        } else {
            2.0f64.powf(fine / 1200.0)
        };
        Self {
            seconds: duration * remaining * ratio / speed,
            cents: pitch.round() as i32,
            realtime,
        }
    }
}

/// Per-channel and stereo extrema for a sample. Constructed on the sample build worker.
#[derive(Debug)]
pub struct Peaks {
    pub left: Pyramid,
    pub right: Pyramid,
    pub stereo: Pyramid,
    pub stereo_channels: bool,
}

impl Peaks {
    pub fn new(sample: &Sample) -> Self {
        const PER: usize = 64;
        let frames = sample.left.len().min(sample.right.len());
        let count = frames.div_ceil(PER);
        let (mut left, mut right, mut stereo) = (
            Vec::with_capacity(count),
            Vec::with_capacity(count),
            Vec::with_capacity(count),
        );
        let mut stereo_channels = false;
        for (l, r) in sample.left[..frames]
            .chunks(PER)
            .zip(sample.right[..frames].chunks(PER))
        {
            let (mut a, mut b) = ((f32::MAX, f32::MIN), (f32::MAX, f32::MIN));
            for (&x, &y) in l.iter().zip(r) {
                stereo_channels |= x != y;
                let x = if x.is_finite() { x } else { 0.0 };
                let y = if y.is_finite() { y } else { 0.0 };
                a = (a.0.min(x), a.1.max(x));
                b = (b.0.min(y), b.1.max(y));
            }
            left.push(a);
            right.push(b);
            stereo.push((a.0.min(b.0), a.1.max(b.1)));
        }
        Self {
            left: Pyramid::new(frames, PER, left),
            right: Pyramid::new(frames, PER, right),
            stereo: Pyramid::new(frames, PER, stereo),
            stereo_channels,
        }
    }

    pub fn from_bins(
        frames: usize,
        per: usize,
        left: Vec<(f32, f32)>,
        right: Vec<(f32, f32)>,
    ) -> Self {
        let stereo_channels = left != right;
        let stereo = left
            .iter()
            .zip(&right)
            .map(|(&(a, b), &(c, d))| (a.min(c), b.max(d)))
            .collect();
        Self {
            left: Pyramid::new(frames, per, left),
            right: Pyramid::new(frames, per, right),
            stereo: Pyramid::new(frames, per, stereo),
            stereo_channels,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Preview {
    source_start: usize,
    source_end: usize,
    source_frames: usize,
    output_frames: usize,
    output_rate: u32,
    visible_start: usize,
    visible_end: usize,
    reverse: bool,
    fade_in: u16,
    fade_out: u16,
    boost: f32,
    clip: bool,
    polarity: bool,
    swap: bool,
    fade_stereo: bool,
    gain: f32,
    crossfade: Option<(usize, usize, usize)>,
}

impl Preview {
    /// Project the common edits without copying or processing the complete source on the UI thread.
    /// Stretch previews represent timing and amplitude; the processed sample supplies the exact stretched signal.
    pub fn new(
        sample: &dyn Audio,
        peaks: &Pyramid,
        key: &FxKey,
        source: &fx::Source,
    ) -> Option<Self> {
        let n = sample.frames();
        let (a, b) = fx::cut_range(n, key.fx.start(), key.fx.length())?;
        let ratio = if key.stretch {
            key.ratio_for((b - a + 1) as f64 / f64::from(sample.rate().max(1)))
        } else {
            1.0
        };
        // The played sample converts very low-rate files to the host rate before stretching.
        let rate = if sample.rate() < 8000 {
            key.rate.max(1)
        } else {
            sample.rate()
        };
        let converted = ((b - a + 1) as f64 * f64::from(rate) / f64::from(sample.rate().max(1)))
            .round_ties_even();
        let frames = ((converted * ratio).round() as usize).clamp(1, u32::MAX as usize);
        let mut p = Self {
            source_start: a,
            source_end: b,
            source_frames: n,
            output_frames: frames,
            output_rate: rate,
            visible_start: 0,
            visible_end: frames,
            reverse: key.fx.flags & SampleFx::REVERSE != 0,
            fade_in: key.fx.fade_in,
            fade_out: key.fx.fade_out,
            boost: 1.0 + f32::from(key.fx.boost) / 16.0,
            clip: key.fx.flags & SampleFx::CLIP != 0,
            polarity: key.fx.polarity,
            swap: key.fx.flags & SampleFx::SWAP != 0,
            fade_stereo: key.fx.flags & SampleFx::FADE_STEREO != 0,
            gain: 1.0,
            crossfade: None,
        };
        if key.fx.normalize {
            // Bound the work even for long recordings. Each range uses the peak hierarchy.
            let mut peak = 0.0f32;
            for i in 0..128usize {
                let lo = frames.saturating_mul(i) / 128;
                let hi = frames.saturating_mul(i + 1) / 128;
                if let Some((a, b)) = p.range_untrimmed(sample, peaks, lo, hi, 2) {
                    peak = peak.max(a.abs()).max(b.abs());
                }
            }
            if peak > 0.0 && (1.0 / peak).is_finite() {
                p.gain = 1.0 / peak;
            }
        }
        let map_frame = |i: usize| {
            ((i.saturating_sub(a)) as f64 * frames.saturating_sub(1) as f64 / (b - a).max(1) as f64)
                .round()
                .clamp(0.0, frames.saturating_sub(1) as f64) as usize
        };
        let mut looped = if let Some((start, end)) = key.knob_loop {
            let x = (f64::from(start.clamp(0.0, 1.0)) * frames as f64).floor() as usize;
            let y = (f64::from(end.clamp(0.0, 1.0)) * frames as f64).floor() as usize;
            (y >= x + 2).then(|| (x, y - 1))
        } else {
            source.file_loop.and_then(|(x, y)| {
                let (x, y) = (x as usize, y as usize);
                (x >= a && x <= b && y >= x).then(|| (map_frame(x), map_frame(y.min(b))))
            })
        };
        if p.reverse && key.fx.loop_follows_reverse {
            looped = looped.map(|(a, b)| (frames - 1 - b, frames - 1 - a));
        }
        if key.fx.crossfade > 0 {
            let (a, b) = looped.unwrap_or((0, frames - 1));
            let len = ((b - a + 1) as u64 * u64::from(key.fx.crossfade) / 2048) as usize;
            if len > 0 && len <= b + 1 {
                p.crossfade = Some((a, b, len));
                looped = Some(((a + len).min(b), b));
            }
        }
        if key.fx.trim > 0 {
            let threshold = key.fx.trim as f32 / 32768.0;
            let active = |a, b| {
                p.range_untrimmed(sample, peaks, a, b, 2)
                    .is_some_and(|(lo, hi)| lo.abs().max(hi.abs()) >= threshold)
            };
            if !active(0, frames) {
                p.visible_start = looped.map_or(frames - 1, |(a, _)| a);
                p.visible_end = looped.map_or(frames, |(_, b)| b + 1);
            } else {
                // Search for the first and last non-silent frames without scanning the whole file.
                let (mut lo, mut hi) = (0, frames);
                while hi - lo > 1 {
                    let mid = lo + (hi - lo) / 2;
                    if active(lo, mid) { hi = mid } else { lo = mid }
                }
                let first = lo.min(looped.map_or(frames - 1, |(a, _)| a));
                let (mut lo, mut hi) = (0, frames);
                while hi - lo > 1 {
                    let mid = lo + (hi - lo) / 2;
                    if active(mid, hi) { lo = mid } else { hi = mid }
                }
                let last = lo.max(looped.map_or(first, |(_, b)| b)).min(frames - 1);
                p.visible_start = first.min(last);
                p.visible_end = last + 1;
            }
        }
        Some(p)
    }

    pub fn frames(&self) -> usize {
        self.visible_end.saturating_sub(self.visible_start)
    }

    pub fn rate(&self) -> u32 {
        self.output_rate
    }

    /// Original source interval, for the overview's selection markers.
    pub fn source_range(&self) -> (f64, f64) {
        (
            self.source_start as f64 / self.source_frames.max(1) as f64,
            (self.source_end + 1) as f64 / self.source_frames.max(1) as f64,
        )
    }

    /// Source frames needed by this visible output interval, including interpolation's next frame.
    pub fn source_bounds(&self, start: f64, length: f64) -> (usize, usize) {
        let last = self.output_frames.saturating_sub(1) as f64;
        let a = self.source_at((start + self.visible_start as f64).clamp(0.0, last));
        let b = self.source_at((start + length + self.visible_start as f64).clamp(0.0, last));
        (
            a.min(b).floor() as usize,
            (a.max(b).ceil() as usize + 2).min(self.source_frames),
        )
    }

    fn source_at(&self, frame: f64) -> f64 {
        let t = (frame / self.output_frames.saturating_sub(1).max(1) as f64).clamp(0.0, 1.0);
        let t = if self.reverse { 1.0 - t } else { t };
        self.source_start as f64 + t * (self.source_end - self.source_start) as f64
    }

    fn level(&self, frame: f64) -> f32 {
        let t = frame / self.output_frames.saturating_sub(1).max(1) as f64;
        let a = (1.0 - (1.0 - t) * f64::from(self.fade_in) / 256.0).max(0.0);
        let b = (1.0 - t * f64::from(self.fade_out) / 256.0).max(0.0);
        (a * b * f64::from(self.boost) * f64::from(self.gain)) as f32
    }

    fn base_sample(&self, sample: &dyn Audio, frame: f64, right: bool) -> f32 {
        let read = |position: f64| {
            let right = right ^ self.swap;
            let position = position.clamp(0.0, sample.frames().saturating_sub(1) as f64);
            let a = position.floor() as usize;
            let b = (a + 1).min(sample.frames().saturating_sub(1));
            let t = (position - a as f64) as f32;
            let (a, b) = (sample.at(a, right), sample.at(b, right));
            a + (b - a) * t
        };
        let mut v = read(self.source_at(frame)) * self.level(frame) / self.gain;
        if self.clip {
            v = v.clamp(-1.0, 1.0);
        }
        if self.fade_stereo {
            let t = (frame / self.output_frames.saturating_sub(1).max(1) as f64).clamp(0.0, 1.0);
            let t = if right ^ self.swap { 1.0 - t } else { t };
            v *= (t * std::f64::consts::FRAC_PI_2).cos() as f32;
        }
        if self.polarity {
            v = -v;
        }
        v *= self.gain;
        v
    }

    fn untrimmed_sample(&self, sample: &dyn Audio, frame: f64, right: bool) -> f32 {
        let mut v = self.base_sample(sample, frame, right);
        if let Some((a, b, len)) = self.crossfade
            && frame >= (b + 1 - len) as f64
            && frame <= b as f64
        {
            let k = frame - (b + 1 - len) as f64;
            let t = (k / len as f64) as f32;
            let from = self.base_sample(sample, a as f64 + k, right);
            v = v * (1.0 - t) + from * t;
        }
        v
    }

    pub fn sample_at(&self, sample: &dyn Audio, frame: f64, channel: u8) -> f32 {
        let frame = (frame + self.visible_start as f64)
            .clamp(0.0, self.output_frames.saturating_sub(1) as f64);
        match channel {
            0 => self.untrimmed_sample(sample, frame, false),
            1 => self.untrimmed_sample(sample, frame, true),
            _ => {
                0.5 * (self.untrimmed_sample(sample, frame, false)
                    + self.untrimmed_sample(sample, frame, true))
            }
        }
    }

    fn range_untrimmed(
        &self,
        sample: &dyn Audio,
        peaks: &Pyramid,
        a: usize,
        b: usize,
        channel: u8,
    ) -> Option<(f32, f32)> {
        let b = b.min(self.output_frames);
        if a >= b {
            return None;
        }
        let mut result = (f32::MAX, f32::MIN);
        let mut include = |lo: f32, hi: f32| {
            result.0 = result.0.min(lo);
            result.1 = result.1.max(hi);
        };
        // Small windows retain every transient and the actual fade/crossfade values.
        if b - a <= 128 {
            for i in a..b {
                let (l, r) = (
                    self.untrimmed_sample(sample, i as f64, false),
                    self.untrimmed_sample(sample, i as f64, true),
                );
                match channel {
                    0 => include(l, l),
                    1 => include(r, r),
                    _ => include(l.min(r), l.max(r)),
                }
            }
        } else {
            // Use conservative extrema for a handful of subranges. This keeps work independent of file length.
            for i in 0..4 {
                let lo = a + (b - a) * i / 4;
                let hi = a + (b - a) * (i + 1) / 4;
                if lo >= hi {
                    continue;
                }
                let (x, y) = (self.source_at(lo as f64), self.source_at((hi - 1) as f64));
                let first = x.min(y).floor() as usize;
                let end = (x.max(y).ceil() as usize + 1).min(sample.frames());
                let source_channel = if self.swap && channel < 2 {
                    channel ^ 1
                } else {
                    channel
                };
                if let Some((low, high)) = raw_range(sample, peaks, first, end, source_channel) {
                    let g = self.level(lo as f64).max(self.level((hi - 1) as f64));
                    let mut a = low.min(0.0) * g;
                    let mut b = high.max(0.0) * g;
                    if self.clip {
                        a = a.max(-self.gain);
                        b = b.min(self.gain);
                    }
                    if self.polarity {
                        (a, b) = (-b, -a);
                    }
                    include(a, b);
                }
                // A loop crossfade is a convex mix, so include the source interval it can blend in.
                if let Some((start, end, len)) = self.crossfade
                    && hi > end + 1 - len
                    && lo <= end
                {
                    let x = self.source_at(start as f64);
                    let y = self.source_at((start + len - 1) as f64);
                    if let Some((low, high)) = raw_range(
                        sample,
                        peaks,
                        x.min(y).floor() as usize,
                        (x.max(y).ceil() as usize + 1).min(sample.frames()),
                        source_channel,
                    ) {
                        let g = self.boost * self.gain;
                        include(low.min(0.0) * g, high.max(0.0) * g);
                    }
                }
            }
        }
        (result.0 <= result.1).then_some(result)
    }

    pub fn range(
        &self,
        sample: &dyn Audio,
        peaks: &Pyramid,
        a: usize,
        b: usize,
    ) -> Option<(f32, f32)> {
        let a = a.min(self.frames()).saturating_add(self.visible_start);
        let b = b.min(self.frames()).saturating_add(self.visible_start);
        self.range_untrimmed(sample, peaks, a, b, 2)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        canvas: &mut ui::Canvas,
        sample: &dyn Audio,
        peaks: &Peaks,
        channel: u8,
        area: ui::Rect,
        (start, length): (f64, f64),
        amplitude: f32,
        width: f32,
        colour: ui::Color,
    ) {
        let step = length / f64::from(area.w.max(1.0));
        if step / f64::from(canvas.scale.max(1.0)) < 1.0 {
            ui::kit::waveform::draw_samples(
                canvas,
                area,
                f64::from(area.x),
                self.frames(),
                start,
                step,
                amplitude,
                width,
                colour,
                |frame| self.sample_at(sample, frame, channel),
            );
        } else {
            let pyramid = match channel {
                0 if self.swap => &peaks.right,
                0 => &peaks.left,
                1 if self.swap => &peaks.left,
                1 => &peaks.right,
                _ => &peaks.stereo,
            };
            ui::kit::waveform::draw(
                canvas,
                area,
                f64::from(area.x),
                self.frames(),
                1,
                self.frames(),
                None,
                start,
                step,
                amplitude,
                width,
                |_| 1.0,
                colour,
                None,
                |a, b| {
                    let a = a.min(self.frames()).saturating_add(self.visible_start);
                    let b = b.min(self.frames()).saturating_add(self.visible_start);
                    self.range_untrimmed(sample, pyramid, a, b, channel)
                },
            );
        }
    }
}

fn raw_range(
    sample: &dyn Audio,
    peaks: &Pyramid,
    start: usize,
    end: usize,
    channel: u8,
) -> Option<(f32, f32)> {
    let end = end.min(sample.frames());
    if start >= end {
        return None;
    }
    let mut result = (f32::MAX, f32::MIN);
    let mut add = |lo: f32, hi: f32| {
        result.0 = result.0.min(lo);
        result.1 = result.1.max(hi);
    };
    let per = peaks.per.max(1);
    if !sample.exact() {
        return peaks.range(start / per, end.div_ceil(per));
    }
    let first = start.div_ceil(per).saturating_mul(per).min(end);
    let last = (end / per * per).max(first);
    for i in (start..first).chain(last..end) {
        let (l, r) = (sample.at(i, false), sample.at(i, true));
        match channel {
            0 => add(l, l),
            1 => add(r, r),
            _ => add(l.min(r), l.max(r)),
        }
    }
    if first < last
        && let Some((lo, hi)) = peaks.range(first / per, last / per)
    {
        add(lo, hi);
    }
    (result.0 <= result.1).then_some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn signal(n: usize) -> Sample {
        let left: Vec<_> = (0..n)
            .map(|i| ((i * 37 % 101) as f32 / 50.0 - 1.0) * 0.6)
            .collect();
        let right = left.iter().map(|x| x * -0.7).collect();
        Sample {
            rate: 48_000,
            left,
            right,
        }
    }

    fn compare(key: FxKey, sample: &Sample, skip_edges: usize) {
        let peaks = Peaks::new(sample);
        let preview = Preview::new(sample, &peaks.stereo, &key, &fx::Source::default()).unwrap();
        let built = fx::build(sample, &fx::Source::default(), &key);
        assert_eq!(preview.frames(), built.sample.frames(), "duration");
        for i in skip_edges..preview.frames().saturating_sub(skip_edges) {
            for (channel, side) in [(0, &built.sample.left), (1, &built.sample.right)] {
                let value = preview.sample_at(sample, i as f64, channel);
                assert!(
                    (value - side[i]).abs() < 2e-5,
                    "frame {i}, channel {channel}: {value} != {}",
                    side[i]
                );
            }
        }
    }

    #[test]
    fn projected_fades_reverse_crossfade_and_normalize_match_the_played_sample() {
        let sample = signal(1024);
        let key = FxKey {
            fx: SampleFx {
                flags: SampleFx::REVERSE | SampleFx::SWAP | SampleFx::FADE_STEREO,
                fade_in: 192,
                fade_out: 128,
                boost: 16,
                normalize: true,
                crossfade: 512,
                polarity: true,
                ..Default::default()
            },
            ..FxKey::neutral()
        };
        compare(key, &sample, 0);
    }

    #[test]
    fn cuts_and_silence_trim_match_played_lengths() {
        let mut sample = signal(2048);
        sample.left[..200].fill(0.0);
        sample.right[..200].fill(0.0);
        sample.left[1800..].fill(0.0);
        sample.right[1800..].fill(0.0);
        let key = FxKey {
            fx: SampleFx {
                trim: 100,
                flags: SampleFx::REVERSE,
                ..Default::default()
            },
            ..FxKey::neutral()
        };
        compare(key, &sample, 0);
        let cut = FxKey {
            fx: SampleFx {
                start_bits: 0.25f64.to_bits(),
                length_bits: 0.75f64.to_bits(),
                ..Default::default()
            },
            ..FxKey::neutral()
        };
        // The DSP applies a short declick to the cut edges.
        compare(cut, &sample, 220);
    }

    #[test]
    fn stretch_preview_changes_duration_without_allocating_a_stretched_sample() {
        let sample = signal(4800);
        let peaks = Peaks::new(&sample);
        let key = FxKey {
            stretch: true,
            ratio: 2.0,
            ..FxKey::neutral()
        };
        let preview = Preview::new(&sample, &peaks.stereo, &key, &fx::Source::default()).unwrap();
        assert_eq!(preview.frames(), 9600);
        assert_eq!(preview.source_range(), (0.0, 1.0));
        assert!(preview.range(&sample, &peaks.stereo, 0, 9600).is_some());
    }

    #[test]
    fn low_rate_files_and_stereo_channels_follow_the_played_sample() {
        let sample = Sample {
            rate: 6000,
            left: vec![0.2; 1024],
            right: vec![-0.7; 1024],
        };
        let peaks = Peaks::new(&sample);
        let key = FxKey {
            rate: 48_000,
            ..FxKey::neutral()
        };
        let preview = Preview::new(&sample, &peaks.stereo, &key, &fx::Source::default()).unwrap();
        assert_eq!(preview.frames(), 8192);
        assert_eq!(preview.rate(), 48_000);
        assert_eq!(
            preview
                .range_untrimmed(&sample, &peaks.left, 0, 512, 0)
                .unwrap(),
            (0.0, 0.2)
        );
        assert_eq!(
            preview
                .range_untrimmed(&sample, &peaks.right, 0, 512, 1)
                .unwrap(),
            (-0.7, 0.0)
        );
    }

    #[test]
    fn disk_preview_requests_the_source_window_after_cuts_reverse_and_stretch() {
        let sample = signal(48_000);
        let peaks = Peaks::new(&sample);
        let key = FxKey {
            fx: SampleFx {
                start_bits: 0.25f64.to_bits(),
                length_bits: 0.5f64.to_bits(),
                flags: SampleFx::REVERSE,
                ..Default::default()
            },
            stretch: true,
            ratio: 2.0,
            ..FxKey::neutral()
        };
        let preview = Preview::new(&sample, &peaks.stereo, &key, &fx::Source::default()).unwrap();
        let (first, end) = preview.source_bounds(1000.0, 200.0);
        assert!(first > 29_000 && end < 30_100, "{first}..{end}");
        let x = preview.source_at(1000.0);
        let y = preview.source_at(1200.0);
        assert!(first as f64 <= x.min(y) && end as f64 > x.max(y).ceil());
    }

    #[test]
    fn live_edits_and_undo_use_projection_until_the_played_sample_is_ready() {
        use nih_plug::prelude::Param;
        use crate::{editor::Shown, view::ViewState};
        let shared = Arc::new(crate::Shared::default());
        let params = SamplerParams::default();
        let raw = Arc::new(signal(1024));
        shared.set_loaded(Some(raw.clone()), "", fx::Source::default(), None, &params);
        for on in [true, false, true] {
            let p = &params.fx_reverse;
            let value = if on { 1.0 } else { 0.0 };
            params::live_set(
                params::param_addr(p.as_ptr()),
                value,
                p.unmodulated_normalized_value(),
            );
            let shown = Shown::live(&shared, &params, &ViewState::default(), None);
            if let Shown::Live {
                sample,
                preview: Some(preview),
                ..
            } = shown
            {
                let expected = if on { raw.left[1023] } else { raw.left[0] };
                assert_eq!(preview.sample_at(sample.as_ref(), 0.0, 0), expected);
            } else {
                panic!("the current edit must be visible before the build");
            }
            shared.precompute(&params);
            assert!(matches!(
                Shown::live(&shared, &params, &ViewState::default(), None),
                Shown::Live { preview: None, .. }
            ));
        }
    }
}

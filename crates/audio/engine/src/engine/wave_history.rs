// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Fixed-duration peak bins for the mixer waveform display.

pub const BINS: usize = 8192;

pub struct History {
    bins: [[f32; 2]; BINS],
}

impl Default for History {
    fn default() -> Self {
        Self {
            bins: [[0.0; 2]; BINS],
        }
    }
}

impl History {
    /// Capture the signed stereo envelope after the fader and mute, on the audio clock.
    pub fn capture(&mut self, mut frame: u64, bin_frames: u64, mut samples: &[f32]) {
        while samples.len() >= 2 {
            let bin = (frame / bin_frames) as usize % BINS;
            let offset = frame % bin_frames;
            if offset == 0 {
                self.bins[bin] = [samples[0]; 2];
            }
            let n = (bin_frames - offset).min((samples.len() / 2) as u64) as usize;
            let (part, rest) = samples.split_at(n * 2);
            let peak = &mut self.bins[bin];
            for &sample in part {
                peak[0] = peak[0].min(sample);
                peak[1] = peak[1].max(sample);
            }
            frame += n as u64;
            samples = rest;
        }
    }

    pub fn bin(&self, index: u64) -> [f32; 2] {
        self.bins[index as usize % BINS]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffer_boundaries_do_not_change_peaks() {
        let samples: Vec<_> = (0..83)
            .flat_map(|n| [n as f32 / 100.0, -(n as f32) / 200.0])
            .collect();
        let mut whole = History::default();
        whole.capture(0, 10, &samples);
        let mut split = History::default();
        let mut frame = 0;
        for part in samples.chunks(6) {
            split.capture(frame, 10, part);
            frame += (part.len() / 2) as u64;
        }
        for i in 0..9 {
            assert_eq!(whole.bin(i), split.bin(i));
        }
        assert_eq!(whole.bin(0), [-0.045, 0.09]);
    }
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 adaster98
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Shared activity indicator preferences and level smoothing.

/// Display style shared by Channel Rack and Playlist activity indicators.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ActivityMode {
    /// FL Studio-style vertical volume/peak meter with floating peak-hold line.
    #[default]
    PeakMeter,
    /// FL Studio-style full-height luminous activity light.
    ActivityLight,
}

/// Smoothed levels and peak holds, indexed by the source's position.
#[derive(Debug, Default)]
pub struct Levels {
    pub levels: Vec<f32>,
    pub peaks: Vec<f32>,
    hold: Vec<f32>,
    at: Option<std::time::Instant>,
}

impl Levels {
    pub fn get(&self, index: usize) -> (f32, f32) {
        (self.levels.get(index).copied().unwrap_or(0.0), self.peaks.get(index).copied().unwrap_or(0.0))
    }

    pub fn fading(&self) -> bool {
        self.levels.iter().chain(&self.peaks).any(|&v| v > 0.0)
    }

    /// Advance the meter using peaks from the audio engine.
    pub fn update(&mut self, peaks: &[f32], now: std::time::Instant) -> bool {
        const FALL_TAU: f32 = 0.085;
        const HOLD_SECS: f32 = 0.65;
        const PEAK_FALL_TAU: f32 = 0.22;
        let dt = self.at.map_or(1.0 / 60.0, |t| now.saturating_duration_since(t).as_secs_f32()).clamp(0.0, 0.25);
        self.at = Some(now);
        let len = self.levels.len().max(peaks.len());
        self.levels.resize(len, 0.0);
        self.peaks.resize(len, 0.0);
        self.hold.resize(len, 0.0);
        let fall = (-dt / FALL_TAU).exp();
        let peak_fall = (-dt / PEAK_FALL_TAU).exp();
        let mut changed = false;
        for i in 0..len {
            let target = peaks.get(i).copied().unwrap_or(0.0).clamp(0.0, 2.0);
            let prev = self.levels[i];
            let next = if target >= prev {
                target
            } else {
                let decayed = prev * fall;
                if decayed < 0.001 { 0.0 } else { decayed }
            };
            changed |= (next - prev).abs() >= 0.001 || (next == 0.0 && prev != 0.0);
            self.levels[i] = next;
            let prev_peak = self.peaks[i];
            let next_peak = if target >= prev_peak && target > 0.001 {
                self.hold[i] = HOLD_SECS;
                target
            } else if self.hold[i] > 0.0 {
                self.hold[i] = (self.hold[i] - dt).max(0.0);
                prev_peak
            } else {
                let decayed = prev_peak * peak_fall;
                if decayed < 0.001 { 0.0 } else { decayed }
            };
            changed |= (next_peak - prev_peak).abs() >= 0.001 || (next_peak == 0.0 && prev_peak != 0.0);
            self.peaks[i] = next_peak;
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn levels_hold_peaks_and_fade_after_silence() {
        let mut levels = Levels::default();
        let now = Instant::now();
        assert!(levels.update(&[0.5, 0.0], now));
        assert_eq!(levels.get(0), (0.5, 0.5));
        levels.update(&[], now + Duration::from_millis(100));
        let (level, peak) = levels.get(0);
        assert!(level < 0.5 && peak == 0.5);
        for step in 2..100 {
            levels.update(&[], now + Duration::from_millis(step * 100));
        }
        assert!(!levels.fading());
    }
}

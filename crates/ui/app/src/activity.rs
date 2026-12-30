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

/// The shared visual activation threshold in dBFS. Preferences are read live.
pub fn threshold_db() -> Option<f32> {
    crate::prefs::check(&crate::prefs::ACTIVITY_THRESHOLD)
        .then(|| -f32::from(crate::prefs::number(&crate::prefs::ACTIVATION_WINDOW)))
}

/// Smoothed levels and peak holds, indexed by the source's position.
#[derive(Debug, Default)]
pub struct Levels {
    pub levels: Vec<f32>,
    pub peaks: Vec<f32>,
    hold: Vec<f32>,
    open: Vec<bool>,
    quiet: Vec<f32>,
    at: Option<std::time::Instant>,
}

impl Levels {
    pub fn get(&self, index: usize) -> (f32, f32) {
        (
            self.levels.get(index).copied().unwrap_or(0.0),
            self.peaks.get(index).copied().unwrap_or(0.0),
        )
    }

    pub fn fading(&self) -> bool {
        self.levels.iter().chain(&self.peaks).any(|&v| v > 0.0)
    }

    /// Advance the visual envelope using rendered audio peaks. `threshold_db` is a dBFS
    /// opening threshold, or `None` to respond to every nonzero sample.
    pub fn update(
        &mut self,
        peaks: &[f32],
        now: std::time::Instant,
        threshold_db: Option<f32>,
    ) -> bool {
        self.update_peaks(peaks.iter().copied(), now, threshold_db)
    }

    /// Advance from stereo track peaks without allocating a mono buffer.
    pub fn update_stereo(
        &mut self,
        peaks: &[[f32; 2]],
        now: std::time::Instant,
        threshold_db: Option<f32>,
    ) -> bool {
        self.update_peaks(
            peaks.iter().map(|p| p[0].abs().max(p[1].abs())),
            now,
            threshold_db,
        )
    }

    fn update_peaks(
        &mut self,
        mut peaks: impl ExactSizeIterator<Item = f32>,
        now: std::time::Instant,
        threshold_db: Option<f32>,
    ) -> bool {
        const ATTACK_SECS: f32 = 0.025;
        const RELEASE_SECS: f32 = 0.240;
        const HYSTERESIS_DB: f32 = 3.0;
        const HOLD_SECS: f32 = 0.65;
        // Exponential envelopes reach 95% of their target in the specified time.
        const SETTLE: f32 = 3.0;
        let elapsed = self.at.map_or(1.0 / 60.0, |t| {
            now.saturating_duration_since(t).as_secs_f32()
        });
        // A dormant meter has not been processing frames. Start a new attack on the current frame.
        let dt = if elapsed > 0.1 && !self.fading() {
            1.0 / 60.0
        } else {
            elapsed.min(0.25)
        };
        self.at = Some(now);
        let len = self.levels.len().max(peaks.len());
        self.levels.resize(len, 0.0);
        self.peaks.resize(len, 0.0);
        self.hold.resize(len, 0.0);
        self.open.resize(len, false);
        self.quiet.resize(len, 0.0);
        let threshold = threshold_db.map(|db| 10.0_f32.powf(db / 20.0));
        let hysteresis = 10.0_f32.powf(-HYSTERESIS_DB / 20.0);
        let attack = (-SETTLE * dt / ATTACK_SECS).exp();
        let release = (-SETTLE * dt / RELEASE_SECS).exp();
        let mut changed = false;
        for i in 0..len {
            let input = peaks.next().unwrap_or(0.0);
            let input = if input.is_finite() {
                input.clamp(0.0, 2.0)
            } else {
                0.0
            };
            let limit = threshold.map_or(0.0, |t| if self.open[i] { t * hysteresis } else { t });
            self.open[i] = input > 0.0 && input >= limit;
            let target = if self.open[i] { input } else { 0.0 };
            self.quiet[i] = if self.open[i] {
                0.0
            } else {
                (self.quiet[i] + dt).min(RELEASE_SECS)
            };
            let prev = self.levels[i];
            let factor = if target > prev { attack } else { release };
            let next = if !self.open[i] && self.quiet[i] >= RELEASE_SECS {
                0.0
            } else {
                target + (prev - target) * factor
            };
            changed |= (next - prev).abs() >= 0.0001 || (next == 0.0 && prev != 0.0);
            self.levels[i] = next;
            let prev_peak = self.peaks[i];
            let next_peak = if !self.open[i] {
                self.hold[i] = 0.0;
                if self.quiet[i] >= RELEASE_SECS {
                    0.0
                } else {
                    prev_peak * release
                }
            } else if target >= prev_peak {
                self.hold[i] = HOLD_SECS;
                target + (prev_peak - target) * attack
            } else if self.hold[i] > 0.0 {
                self.hold[i] = (self.hold[i] - dt).max(0.0);
                prev_peak
            } else {
                prev_peak * release
            };
            changed |=
                (next_peak - prev_peak).abs() >= 0.0001 || (next_peak == 0.0 && prev_peak != 0.0);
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
    fn threshold_hysteresis_and_envelopes_follow_audio_time() {
        let mut levels = Levels::default();
        let now = Instant::now();
        let amp = |db: f32| 10.0_f32.powf(db / 20.0);
        assert!(!levels.update(&[amp(-60.0)], now, Some(-30.0)));
        assert_eq!(levels.get(0), (0.0, 0.0));
        levels.update(&[amp(-30.0)], now + Duration::from_millis(10), Some(-30.0));
        let (attack, peak_attack) = levels.get(0);
        assert!(attack > 0.0 && attack < amp(-30.0));
        assert!(peak_attack > 0.0 && peak_attack < amp(-30.0));
        levels.update(&[amp(-32.0)], now + Duration::from_millis(20), Some(-30.0));
        assert!(levels.open[0], "the 3 dB hysteresis keeps the gate open");
        levels.update(&[amp(-34.0)], now + Duration::from_millis(30), Some(-30.0));
        assert!(!levels.open[0]);
        let before = levels.get(0).0;
        levels.update(&[], now + Duration::from_millis(150), Some(-30.0));
        assert!(levels.get(0).0 > 0.0 && levels.get(0).0 < before);
        levels.update(&[], now + Duration::from_millis(280), Some(-30.0));
        assert!(!levels.fading());
        levels.update(&[amp(-60.0), 0.0], now + Duration::from_millis(300), None);
        assert!(levels.get(0).0 > 0.0 && levels.get(1) == (0.0, 0.0));
    }

    #[test]
    fn envelope_is_independent_of_frame_rate() {
        let now = Instant::now();
        let run = |step: u64| {
            let mut levels = Levels::default();
            levels.update(&[], now, Some(-30.0));
            for ms in (step..=100).step_by(step as usize) {
                levels.update(&[0.5], now + Duration::from_millis(ms), Some(-30.0));
            }
            for ms in ((100 + step)..=200).step_by(step as usize) {
                levels.update(&[], now + Duration::from_millis(ms), Some(-30.0));
            }
            levels.get(0).0
        };
        assert!((run(5) - run(20)).abs() < 0.001);
    }

    #[test]
    fn attack_restarts_smoothly_after_a_long_idle() {
        let now = Instant::now();
        let mut levels = Levels::default();
        levels.update(&[], now, Some(-30.0));
        levels.update(&[0.5], now + Duration::from_secs(10), Some(-30.0));
        let level = levels.get(0).0;
        assert!(level > 0.0 && level < 0.5);
    }

    #[test]
    fn stereo_activity_uses_the_loudest_channel_and_the_threshold() {
        let mut levels = Levels::default();
        let now = Instant::now();
        levels.update_stereo(&[[0.001, 0.0], [0.0, -0.5]], now, Some(-30.0));
        assert_eq!(levels.get(0), (0.0, 0.0));
        assert!(levels.get(1).0 > 0.0);
    }
}

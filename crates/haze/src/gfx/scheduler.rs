// Copyright (C) 2026 Haze contributors
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Adaptive frame scheduling and animation pacing for the Haze Graphics Backend.
//!
//! Supports arbitrary monitor refresh rates (60, 75, 100, 120, 144, 165, 240, 360+ Hz)
//! detected from the windowing system, prioritizes user input, suspends to `Wait` when
//! idle, and detects missed frame deadlines.

use std::time::{Duration, Instant};

/// Active animation pacing must not fall below 60 FPS when the monitor can present that quickly.
pub const MIN_ACTIVE_FRAME_INTERVAL: Duration = Duration::from_nanos(16_666_666);

/// Fallback frame interval when the OS/compositor does not report a monitor refresh rate.
pub const DEFAULT_FRAME_INTERVAL: Duration = MIN_ACTIVE_FRAME_INTERVAL;

/// Minimum gap between the end of one presented frame and the next `request_redraw`.
/// Windows dispatches `WM_PAINT` ahead of child windows and `WM_TIMER`; keeping a small
/// breathing gap prevents starving docked/detached plugin editor windows.
pub const DEFAULT_IDLE_GAP: Duration = Duration::from_millis(4);

/// Lower bound for refresh intervals so ultra-high refresh / VRR displays (360–540 Hz)
/// are not artificially capped at 250 Hz while still avoiding busy-spin loops.
const MIN_REFRESH_INTERVAL: Duration = Duration::from_micros(1_850); // ~540 Hz

/// Upper bound so low-refresh / power-saving displays (e.g. 24–30 Hz) remain sane.
const MAX_REFRESH_INTERVAL: Duration = Duration::from_millis(50); // 20 Hz

/// Result of querying the scheduler for the next frame deadline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameDecision {
    /// No visual damage or active animation; event loop should sleep (`ControlFlow::Wait`).
    Idle,
    /// Render and present immediately (e.g., input response or deadline already reached).
    RenderNow,
    /// Wait until the returned instant (`ControlFlow::WaitUntil`) before requesting redraw.
    WaitUntil(Instant),
}

/// Tracks active animations and applies the user's animation refresh-rate cap
/// without allowing it to lower supported displays below 60 FPS.
#[derive(Debug, Default)]
pub struct AnimationScheduler {
    active: bool,
}

impl AnimationScheduler {
    pub fn set_active(&mut self, active: bool) {
        self.active = active;
    }

    /// Returns the effective pacing interval combining monitor refresh with the animation cap.
    pub fn pace(&self, monitor_interval: Duration, anim_cap: Duration) -> Duration {
        if self.active {
            monitor_interval.max(anim_cap.min(MIN_ACTIVE_FRAME_INTERVAL))
        } else {
            monitor_interval
        }
    }
}

/// Adaptive frame scheduler driven by the active monitor's refresh rate and visual damage.
#[derive(Debug)]
pub struct FrameScheduler {
    refresh_hz: f32,
    refresh_interval: Duration,
    /// Pace selected by the last pending-frame decision, retained after clearing that request for miss accounting.
    scheduled_interval: Duration,
    idle_gap: Duration,
    last_frame_start: Instant,
    last_presented: Instant,
    pending: bool,
    input_urgent: bool,
    pointer_motion: bool,
    missed_frames: u64,
    pub animations: AnimationScheduler,
}

impl FrameScheduler {
    pub fn new(now: Instant) -> Self {
        Self {
            refresh_hz: 60.0,
            refresh_interval: DEFAULT_FRAME_INTERVAL,
            scheduled_interval: DEFAULT_FRAME_INTERVAL,
            idle_gap: DEFAULT_IDLE_GAP,
            last_frame_start: now,
            last_presented: now,
            pending: false,
            input_urgent: false,
            pointer_motion: false,
            missed_frames: 0,
            animations: AnimationScheduler::default(),
        }
    }

    /// Updates target pacing from the monitor's reported refresh rate in millihertz.
    /// Returns `true` if the refresh rate changed.
    pub fn set_refresh_rate_millihertz(&mut self, mhz: Option<u32>) -> bool {
        let (hz, interval) = match mhz.filter(|&m| m > 0) {
            Some(m) => {
                let hz = m as f32 / 1000.0;
                // Target ~96% of one refresh period so OS timer wake jitter lands before VSync.
                let interval = Duration::from_secs_f64(960.0 / f64::from(m))
                    .clamp(MIN_REFRESH_INTERVAL, MAX_REFRESH_INTERVAL);
                (hz, interval)
            }
            None => (60.0, DEFAULT_FRAME_INTERVAL),
        };
        let changed = (self.refresh_hz - hz).abs() > 0.1 || self.refresh_interval != interval;
        self.refresh_hz = hz;
        self.refresh_interval = interval;
        // Scale minimum plugin-window breathing gap down smoothly on 240+ Hz displays.
        self.idle_gap = if hz >= 200.0 {
            Duration::from_millis(2)
        } else {
            DEFAULT_IDLE_GAP
        };
        changed
    }

    pub fn refresh_hz(&self) -> f32 {
        self.refresh_hz
    }

    #[cfg(test)]
    pub fn refresh_interval(&self) -> Duration {
        self.refresh_interval
    }

    pub fn missed_frames(&self) -> u64 {
        self.missed_frames
    }

    pub fn mark_pending(&mut self, urgent_input: bool) {
        self.pending = true;
        if urgent_input {
            self.input_urgent = true;
        }
    }

    pub fn is_pending(&self) -> bool {
        self.pending
    }

    /// Coalesce drag motion to the next monitor-paced frame, independently of animation caps.
    pub fn mark_pointer_motion(&mut self) {
        self.pending = true;
        self.pointer_motion = true;
    }

    pub fn clear_pending(&mut self) {
        self.pending = false;
        self.input_urgent = false;
        self.pointer_motion = false;
    }

    /// Records the start of a paint pass and checks whether the previous frame overran its budget.
    pub fn begin_frame(&mut self, now: Instant, has_damage: bool) {
        if has_damage {
            let elapsed = now.saturating_duration_since(self.last_frame_start);
            // Only count a miss when actively scheduling continuous frames (not after idle sleep).
            let miss_threshold = self.scheduled_interval.mul_f32(1.75);
            if elapsed > miss_threshold && elapsed < Duration::from_millis(250) {
                self.missed_frames += 1;
            }
            self.last_frame_start = now;
        }
    }

    /// Records completion of frame presentation.
    pub fn end_frame(&mut self, now: Instant) {
        self.last_presented = now;
    }

    /// Computes whether to render now, wait until a deadline, or stay idle.
    pub fn decide(
        &mut self,
        now: Instant,
        anim_cap: Duration,
        monitor_dirty: bool,
    ) -> FrameDecision {
        if !self.pending {
            return FrameDecision::Idle;
        }
        let paced = if self.pointer_motion {
            self.refresh_interval
        } else {
            self.animations.pace(self.refresh_interval, anim_cap)
        };
        self.scheduled_interval = paced;
        let next = if self.input_urgent || monitor_dirty {
            self.last_presented + self.idle_gap
        } else {
            (self.last_frame_start + paced).max(self.last_presented + self.idle_gap)
        };
        if now >= next {
            FrameDecision::RenderNow
        } else {
            FrameDecision::WaitUntil(next)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adapts_to_common_and_high_refresh_rates() {
        let now = Instant::now();
        let mut s = FrameScheduler::new(now);
        for (mhz, expected_hz) in [
            (60_000, 60.0),
            (75_000, 75.0),
            (100_000, 100.0),
            (120_000, 120.0),
            (144_000, 144.0),
            (165_000, 165.0),
            (240_000, 240.0),
            (360_000, 360.0),
        ] {
            s.set_refresh_rate_millihertz(Some(mhz));
            assert!((s.refresh_hz() - expected_hz).abs() < 0.01);
            let target_ms = 960.0 / f64::from(expected_hz);
            let actual_ms = s.refresh_interval.as_secs_f64() * 1000.0;
            assert!(
                (actual_ms - target_ms).abs() < 0.05,
                "hz={expected_hz} actual={actual_ms}"
            );
        }
    }

    #[test]
    fn active_animation_never_caps_supported_monitors_below_sixty_fps() {
        for mhz in [60_000, 120_000, 144_000, 240_000] {
            let now = Instant::now();
            let mut s = FrameScheduler::new(now);
            s.set_refresh_rate_millihertz(Some(mhz));
            s.animations.set_active(true);
            let interval = s.refresh_interval;
            assert_eq!(
                s.animations.pace(interval, Duration::from_millis(25)),
                MIN_ACTIVE_FRAME_INTERVAL,
                "{mhz} Hz"
            );
            assert_eq!(
                s.animations
                    .pace(interval, Duration::from_secs_f64(1.0 / 60.0)),
                MIN_ACTIVE_FRAME_INTERVAL
            );
            assert_eq!(
                s.animations.pace(interval, Duration::ZERO),
                interval,
                "{mhz} Hz keeps the monitor rate"
            );

            s.mark_pending(false);
            assert_eq!(
                s.decide(now, Duration::from_millis(25), false),
                FrameDecision::WaitUntil(now + MIN_ACTIVE_FRAME_INTERVAL),
                "slow animation cap on {mhz} Hz"
            );
            s.clear_pending();
            s.mark_pending(false);
            assert_eq!(
                s.decide(now, Duration::ZERO, false),
                FrameDecision::WaitUntil(now + interval),
                "Ultrasmooth target on {mhz} Hz"
            );
        }
    }

    #[test]
    fn monitor_changes_retarget_active_deadlines_and_low_refresh_is_a_hardware_limit() {
        let t0 = Instant::now();
        let mut s = FrameScheduler::new(t0);
        s.animations.set_active(true);
        s.set_refresh_rate_millihertz(Some(120_000));
        s.mark_pending(false);
        assert_eq!(
            s.decide(t0, Duration::ZERO, false),
            FrameDecision::WaitUntil(t0 + s.refresh_interval)
        );
        s.clear_pending();

        assert!(s.set_refresh_rate_millihertz(Some(30_000)));
        assert_eq!(
            s.animations
                .pace(s.refresh_interval, Duration::from_millis(25)),
            s.refresh_interval,
            "a 30 Hz display cannot present at 60 FPS"
        );
        s.mark_pending(false);
        assert_eq!(
            s.decide(t0, Duration::from_millis(25), false),
            FrameDecision::WaitUntil(t0 + s.refresh_interval)
        );

        assert!(s.set_refresh_rate_millihertz(Some(240_000)));
        assert_eq!(s.refresh_hz(), 240.0);
        assert_eq!(
            s.animations.pace(s.refresh_interval, Duration::ZERO),
            s.refresh_interval
        );
        assert_eq!(
            s.decide(t0, Duration::ZERO, false),
            FrameDecision::WaitUntil(t0 + s.refresh_interval),
            "a monitor change retargets the pending deadline"
        );
        assert!(s.set_refresh_rate_millihertz(None));
        assert_eq!(
            s.refresh_interval, MIN_ACTIVE_FRAME_INTERVAL,
            "unknown refresh uses a 60 Hz fallback"
        );
        assert_eq!(
            s.decide(t0, Duration::from_millis(25), false),
            FrameDecision::WaitUntil(t0 + MIN_ACTIVE_FRAME_INTERVAL)
        );
    }

    #[test]
    fn idle_when_not_pending_and_wakes_immediately_after_gap() {
        let t0 = Instant::now();
        let mut s = FrameScheduler::new(t0);
        assert_eq!(s.decide(t0, Duration::ZERO, false), FrameDecision::Idle);

        s.mark_pending(true);
        assert!(matches!(
            s.decide(t0, Duration::ZERO, false),
            FrameDecision::WaitUntil(_)
        ));
        assert_eq!(
            s.decide(t0 + Duration::from_millis(5), Duration::ZERO, false),
            FrameDecision::RenderNow
        );
    }

    #[test]
    fn active_animation_without_pending_damage_stays_idle() {
        let t0 = Instant::now();
        let mut s = FrameScheduler::new(t0);
        s.set_refresh_rate_millihertz(Some(240_000));
        s.animations.set_active(true);
        assert_eq!(
            s.decide(
                t0 + Duration::from_secs(10),
                Duration::from_millis(25),
                false
            ),
            FrameDecision::Idle
        );
    }

    #[test]
    fn drag_motion_is_paced_by_the_monitor_even_with_slow_animations() {
        let now = Instant::now();
        for mhz in [60_000, 100_000, 144_000] {
            let mut s = FrameScheduler::new(now);
            s.set_refresh_rate_millihertz(Some(mhz));
            s.animations.set_active(true);
            s.mark_pointer_motion();
            let deadline = now + s.refresh_interval;
            assert_eq!(
                s.decide(now, Duration::from_millis(100), false),
                FrameDecision::WaitUntil(deadline)
            );
            assert_eq!(
                s.decide(deadline, Duration::from_millis(100), false),
                FrameDecision::RenderNow
            );
            s.clear_pending();
            assert_eq!(
                s.decide(deadline, Duration::ZERO, false),
                FrameDecision::Idle
            );
        }
    }

    #[test]
    fn detects_missed_frame_during_active_rendering() {
        let t0 = Instant::now();
        let mut s = FrameScheduler::new(t0);
        s.set_refresh_rate_millihertz(Some(120_000));
        s.animations.set_active(true);
        let slow_cap = Duration::from_millis(25);
        s.begin_frame(t0, true);
        assert_eq!(s.missed_frames(), 0);
        s.mark_pending(false);
        assert_eq!(
            s.decide(t0 + Duration::from_millis(25), slow_cap, false),
            FrameDecision::RenderNow
        );
        s.clear_pending();
        // A 25 ms Less smooth frame is not a miss against the effective 60 FPS floor.
        s.begin_frame(t0 + Duration::from_millis(25), true);
        assert_eq!(s.missed_frames(), 0);
        // A 35 ms gap exceeds 1.75 × 16.67 ms.
        s.mark_pending(false);
        s.decide(t0 + Duration::from_millis(60), slow_cap, false);
        s.clear_pending();
        s.begin_frame(t0 + Duration::from_millis(60), true);
        assert_eq!(s.missed_frames(), 1);
    }
}

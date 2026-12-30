// Copyright (C) 2026 Haze contributors
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Lightweight frame timing and telemetry for the Haze Graphics Backend.

use std::time::{Duration, Instant};

/// Snapshot of rendering telemetry with negligible overhead during normal operation.
#[derive(Debug, Clone, Copy, Default)]
pub struct MetricsSnapshot {
    pub fps: f32,
    pub frame_ms: f32,
    pub paint_ms: f32,
    pub present_ms: f32,
    pub gpu_ms: Option<f32>,
    pub refresh_hz: f32,
    pub rendered_frames: u64,
    pub missed_frames: u64,
    pub damage_rects: usize,
    pub damage_pixels: u64,
    pub surface_bytes: usize,
}

/// Collects rolling timing statistics across frames without allocations.
#[derive(Debug, Default)]
pub struct FrameMetrics {
    rendered_frames: u64,
    last_frame_ms: f32,
    avg_frame_ms: f32,
    last_paint_ms: f32,
    last_present_ms: f32,
    last_damage_rects: usize,
    last_damage_pixels: u64,
    window_start: Option<Instant>,
    window_frames: u32,
    fps: f32,
}

impl FrameMetrics {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record_frame(
        &mut self,
        paint: Duration,
        present: Duration,
        finished_at: Instant,
        damage_rects: usize,
        damage_pixels: u64,
    ) {
        let paint_ms = paint.as_secs_f32() * 1000.0;
        let present_ms = present.as_secs_f32() * 1000.0;
        let total_ms = paint_ms + present_ms;
        self.rendered_frames += 1;
        self.last_paint_ms = paint_ms;
        self.last_present_ms = present_ms;
        self.last_frame_ms = total_ms;
        self.avg_frame_ms = if self.rendered_frames == 1 {
            total_ms
        } else {
            self.avg_frame_ms * 0.85 + total_ms * 0.15
        };
        self.last_damage_rects = damage_rects;
        self.last_damage_pixels = damage_pixels;

        let start = *self.window_start.get_or_insert(finished_at);
        self.window_frames += 1;
        let elapsed = finished_at.saturating_duration_since(start).as_secs_f32();
        if elapsed >= 0.5 {
            self.fps = self.window_frames as f32 / elapsed;
            self.window_start = Some(finished_at);
            self.window_frames = 0;
        }
    }

    pub fn snapshot(
        &self,
        refresh_hz: f32,
        missed_frames: u64,
        surface_bytes: usize,
    ) -> MetricsSnapshot {
        MetricsSnapshot {
            fps: self.fps,
            frame_ms: self.last_frame_ms,
            paint_ms: self.last_paint_ms,
            present_ms: self.last_present_ms,
            gpu_ms: None,
            refresh_hz,
            rendered_frames: self.rendered_frames,
            missed_frames,
            damage_rects: self.last_damage_rects,
            damage_pixels: self.last_damage_pixels,
            surface_bytes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_rolling_frame_times_and_fps() {
        let mut m = FrameMetrics::new();
        let t0 = Instant::now();
        m.record_frame(
            Duration::from_millis(2),
            Duration::from_millis(1),
            t0,
            2,
            1024,
        );
        m.record_frame(
            Duration::from_millis(2),
            Duration::from_millis(1),
            t0 + Duration::from_millis(600),
            1,
            512,
        );
        let snap = m.snapshot(144.0, 0, 1024 * 4);
        assert_eq!(snap.rendered_frames, 2);
        assert_eq!(snap.damage_rects, 1);
        assert!(snap.fps > 2.0 && snap.fps < 4.5);
        assert_eq!(snap.gpu_ms, None);
    }
}

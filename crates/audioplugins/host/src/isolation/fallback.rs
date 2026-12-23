// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Click-free fallback transition smoother for isolated audio plugins.
//!
//! When an isolated plugin crashes, stalls, or recovers:
//! - Instruments fade smoothly from their last rendered output sample to silence (0.0),
//!   and fade smoothly back in upon recovery.
//! - Effects crossfade smoothly from their last rendered wet sample into the dry input
//!   signal (bypass), and crossfade smoothly back into wet output upon recovery.
//!
//! Zero heap allocations, O(1) state, strictly real-time safe.

/// Default de-click ramp length in frames (~1.33 ms at 48 kHz).
pub const FADE_FRAMES: u32 = 64;

#[derive(Debug, Clone, Copy)]
pub struct FallbackSmoother {
    last_out: [f32; 2],
    in_fallback: bool,
    fade_pos: u32,
    fade_len: u32,
}

impl Default for FallbackSmoother {
    fn default() -> Self {
        Self::new(FADE_FRAMES)
    }
}

impl FallbackSmoother {
    pub fn new(fade_len: u32) -> Self {
        Self {
            last_out: [0.0, 0.0],
            in_fallback: false,
            fade_pos: fade_len,
            fade_len: fade_len.max(1),
        }
    }

    /// Reset state (e.g. on activation).
    pub fn reset(&mut self) {
        self.last_out = [0.0, 0.0];
        self.in_fallback = false;
        self.fade_pos = self.fade_len;
    }

    /// Arm a click-free crossfade from `last_out` into the next wet block (e.g. when a queued
    /// `RESET` emerges from the worker pipeline after a stop/reset while a reverb tail was ringing).
    pub fn arm_transition(&mut self) {
        self.in_fallback = false;
        self.fade_pos = 0;
    }

    /// Apply fallback audio to `left` / `right`:
    /// - `effect == false`: smooth ramp from `last_out` to silence (0.0).
    /// - `effect == true`: smooth crossfade from `last_out` to dry input (`left`, `right`).
    pub fn apply_fallback(&mut self, left: &mut [f32], right: &mut [f32], effect: bool) {
        let frames = left.len().min(right.len());
        if frames == 0 {
            return;
        }
        if !self.in_fallback {
            self.in_fallback = true;
            self.fade_pos = 0;
        }
        let fade_len = self.fade_len;
        if self.fade_pos >= fade_len {
            if !effect {
                left[..frames].fill(0.0);
                right[..frames].fill(0.0);
                self.last_out = [0.0, 0.0];
            } else {
                self.last_out = [left[frames - 1], right[frames - 1]];
            }
            return;
        }
        let start = self.last_out;
        for i in 0..frames {
            if self.fade_pos < fade_len {
                let t = (self.fade_pos as f32 + 1.0) / (fade_len as f32);
                let inv = 1.0 - t;
                if effect {
                    left[i] = start[0] * inv + left[i] * t;
                    right[i] = start[1] * inv + right[i] * t;
                } else {
                    left[i] = start[0] * inv;
                    right[i] = start[1] * inv;
                }
                self.fade_pos += 1;
            } else if !effect {
                left[i] = 0.0;
                right[i] = 0.0;
            }
        }
        self.last_out = [left[frames - 1], right[frames - 1]];
    }

    /// Apply active (wet) audio to `left` / `right`, smoothing any transition out of fallback.
    /// For effects, `dry_l` / `dry_r` carry the dry input buffer for crossfading.
    pub fn apply_wet(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        dry: Option<(&[f32], &[f32])>,
    ) {
        let frames = left.len().min(right.len());
        if frames == 0 {
            return;
        }
        if self.in_fallback {
            self.in_fallback = false;
            self.fade_pos = 0;
        }
        let fade_len = self.fade_len;
        if self.fade_pos < fade_len {
            let start = self.last_out;
            for i in 0..frames {
                if self.fade_pos < fade_len {
                    let t = (self.fade_pos as f32 + 1.0) / (fade_len as f32);
                    let inv = 1.0 - t;
                    let (base_l, base_r) = match dry {
                        Some((dl, dr)) if i < dl.len() && i < dr.len() => (dl[i], dr[i]),
                        _ => (start[0], start[1]),
                    };
                    left[i] = base_l * inv + left[i] * t;
                    right[i] = base_r * inv + right[i] * t;
                    self.fade_pos += 1;
                } else {
                    break;
                }
            }
        }
        self.last_out = [left[frames - 1], right[frames - 1]];
    }
}

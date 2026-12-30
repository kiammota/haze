// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Lightweight, lock-free real-time audio diagnostics.
//!
//! The audio thread records only O(1) atomic updates in [`AudioDiagnostics::record_tick`] with
//! zero allocations, zero locks, and zero extra clock syscalls. All ratio calculations and
//! snapshot formatting happen off the audio thread via [`AudioDiagnostics::snapshot`].

use std::sync::atomic::{AtomicU64, Ordering};

/// Aggregated snapshot of real-time audio performance and stability metrics.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DiagnosticsSnapshot {
    /// Total live ticks rendered since creation or last reset.
    pub ticks: u64,
    /// Duration of the most recent live tick, in microseconds.
    pub last_tick_us: u64,
    /// Mean duration across all recorded live ticks, in microseconds.
    pub avg_tick_us: u64,
    /// Worst-case tick duration observed, in microseconds.
    pub peak_tick_us: u64,
    /// Maximum absolute delta between consecutive tick durations (timing jitter), in microseconds.
    pub max_jitter_us: u64,
    /// Mean absolute delta between consecutive tick durations, in microseconds.
    pub avg_jitter_us: u64,
    /// Mean CPU budget utilization (`elapsed / budget`, 0.0..∞; > 1.0 indicates overrun).
    pub avg_budget_ratio: f32,
    /// Peak CPU budget utilization observed (`max(elapsed / budget)`).
    pub peak_budget_ratio: f32,
    /// Number of live ticks whose execution time exceeded their real-time audio budget.
    pub over_budget_ticks: u64,
    /// Number of hosted plugin ticks skipped due to contention (`try_lock` miss).
    pub missed_plugin_ticks: u64,
    /// Peak observed depth of the lock-free `mixer_midi` queue.
    pub peak_midi_queue_depth: u64,
    /// Last recorded number of active sampler voices.
    pub active_voices: u64,
}

/// Lock-free real-time telemetry accumulator owned by [`crate::Engine`].
#[derive(Default)]
pub struct AudioDiagnostics {
    ticks: AtomicU64,
    last_tick_us: AtomicU64,
    total_tick_us: AtomicU64,
    peak_tick_us: AtomicU64,
    total_jitter_us: AtomicU64,
    max_jitter_us: AtomicU64,
    /// Budget utilization scaled by 10_000 (basis points: 10_000 == 100% of block budget).
    total_budget_bp: AtomicU64,
    peak_budget_bp: AtomicU64,
    over_budget_ticks: AtomicU64,
    missed_plugin_ticks: AtomicU64,
    peak_midi_queue_depth: AtomicU64,
    active_voices: AtomicU64,
}

impl AudioDiagnostics {
    /// Creates a zeroed diagnostics accumulator.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records one completed live tick on the audio thread.
    ///
    /// Wait-free, O(1), zero allocations, and zero syscalls.
    #[inline]
    pub fn record_tick(
        &self,
        elapsed_us: u64,
        budget_us: u64,
        missed_delta: u64,
        midi_queue_depth: usize,
        active_voices: usize,
    ) {
        let prev_ticks = self.ticks.fetch_add(1, Ordering::Relaxed);
        let prev_us = self.last_tick_us.swap(elapsed_us, Ordering::Relaxed);
        self.total_tick_us.fetch_add(elapsed_us, Ordering::Relaxed);
        self.peak_tick_us.fetch_max(elapsed_us, Ordering::Relaxed);

        if prev_ticks > 0 {
            let jitter = elapsed_us.abs_diff(prev_us);
            self.total_jitter_us.fetch_add(jitter, Ordering::Relaxed);
            self.max_jitter_us.fetch_max(jitter, Ordering::Relaxed);
        }

        if let Some(budget_bp) = elapsed_us.saturating_mul(10_000).checked_div(budget_us) {
            self.total_budget_bp.fetch_add(budget_bp, Ordering::Relaxed);
            self.peak_budget_bp.fetch_max(budget_bp, Ordering::Relaxed);
            if elapsed_us > budget_us {
                self.over_budget_ticks.fetch_add(1, Ordering::Relaxed);
            }
        }

        if missed_delta > 0 {
            self.missed_plugin_ticks
                .fetch_add(missed_delta, Ordering::Relaxed);
        }
        self.peak_midi_queue_depth
            .fetch_max(midi_queue_depth as u64, Ordering::Relaxed);
        self.active_voices
            .store(active_voices as u64, Ordering::Relaxed);
    }

    /// Computes an aggregated snapshot (intended for control/UI/diagnostic threads).
    pub fn snapshot(&self) -> DiagnosticsSnapshot {
        let ticks = self.ticks.load(Ordering::Relaxed);
        let total_tick_us = self.total_tick_us.load(Ordering::Relaxed);
        let total_jitter_us = self.total_jitter_us.load(Ordering::Relaxed);
        let total_budget_bp = self.total_budget_bp.load(Ordering::Relaxed);
        let jitter_samples = ticks.saturating_sub(1);
        DiagnosticsSnapshot {
            ticks,
            last_tick_us: self.last_tick_us.load(Ordering::Relaxed),
            avg_tick_us: total_tick_us.checked_div(ticks).unwrap_or(0),
            peak_tick_us: self.peak_tick_us.load(Ordering::Relaxed),
            max_jitter_us: self.max_jitter_us.load(Ordering::Relaxed),
            avg_jitter_us: total_jitter_us.checked_div(jitter_samples).unwrap_or(0),
            avg_budget_ratio: total_budget_bp.checked_div(ticks).unwrap_or(0) as f32 / 10_000.0,
            peak_budget_ratio: self.peak_budget_bp.load(Ordering::Relaxed) as f32 / 10_000.0,
            over_budget_ticks: self.over_budget_ticks.load(Ordering::Relaxed),
            missed_plugin_ticks: self.missed_plugin_ticks.load(Ordering::Relaxed),
            peak_midi_queue_depth: self.peak_midi_queue_depth.load(Ordering::Relaxed),
            active_voices: self.active_voices.load(Ordering::Relaxed),
        }
    }

    /// Resets all accumulated counters and peaks.
    pub fn reset(&self) {
        self.ticks.store(0, Ordering::Relaxed);
        self.last_tick_us.store(0, Ordering::Relaxed);
        self.total_tick_us.store(0, Ordering::Relaxed);
        self.peak_tick_us.store(0, Ordering::Relaxed);
        self.total_jitter_us.store(0, Ordering::Relaxed);
        self.max_jitter_us.store(0, Ordering::Relaxed);
        self.total_budget_bp.store(0, Ordering::Relaxed);
        self.peak_budget_bp.store(0, Ordering::Relaxed);
        self.over_budget_ticks.store(0, Ordering::Relaxed);
        self.missed_plugin_ticks.store(0, Ordering::Relaxed);
        self.peak_midi_queue_depth.store(0, Ordering::Relaxed);
        self.active_voices.store(0, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_budget_jitter_peaks_and_overruns_lock_free() {
        let diag = AudioDiagnostics::new();
        diag.record_tick(200, 1_000, 0, 2, 4);
        diag.record_tick(500, 1_000, 1, 5, 6);
        diag.record_tick(1_200, 1_000, 0, 3, 8);

        let snap = diag.snapshot();
        assert_eq!(snap.ticks, 3);
        assert_eq!(snap.last_tick_us, 1_200);
        assert_eq!(snap.avg_tick_us, 633);
        assert_eq!(snap.peak_tick_us, 1_200);
        assert_eq!(snap.max_jitter_us, 700); // |1200 - 500|
        assert_eq!(snap.avg_jitter_us, 500); // (300 + 700) / 2
        assert!((snap.peak_budget_ratio - 1.2).abs() < 1e-4);
        assert_eq!(snap.over_budget_ticks, 1);
        assert_eq!(snap.missed_plugin_ticks, 1);
        assert_eq!(snap.peak_midi_queue_depth, 5);
        assert_eq!(snap.active_voices, 8);

        diag.reset();
        assert_eq!(diag.snapshot(), DiagnosticsSnapshot::default());
    }
}

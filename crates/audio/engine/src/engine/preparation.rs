// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Detached plugin preparation handshake between the audio thread and control thread.

use super::*;

/// A detached set of hosted plugins. Preparation may allocate and must run outside the audio callback.
pub struct PluginPreparation {
    pub(super) max_frames: usize,
    pub(super) instruments: Vec<SharedInstrument>,
    pub(super) effects: Vec<crate::instrument::SharedEffect>,
    pub(super) request: Arc<PreparationRequest>,
}

/// The render thread requests background preparation only after observing a change while it
/// already owns the plugin. An idle worker must never poll the live plugin mutexes.
#[derive(Default)]
pub(super) struct PreparationRequest {
    pub(super) pending: AtomicBool,
    pub(super) unsupported: AtomicU32,
}

impl PreparationRequest {
    pub(super) fn observe(&self, pending: bool, delay: u32) {
        if pending {
            self.pending.store(true, Ordering::Release);
        }
        if delay as usize > MAX_PREPARED_PLUGIN_DELAY {
            self.unsupported.fetch_max(delay, Ordering::Relaxed);
        }
    }
}

/// Bound for a plugin's delay storage. Each plugin reserves only its reported delay plus a small margin.
pub(super) const MAX_PREPARED_PLUGIN_DELAY: usize = 1_920_000;

pub(super) fn plugin_delay_capacity(delay: u32, max_frames: usize) -> usize {
    (delay as usize)
        .saturating_add(max_frames.min(4096))
        .min(MAX_PREPARED_PLUGIN_DELAY)
}

/// Playback tempo can be automated down to 10 BPM, halved and nudged slower. Two extra frames cover clock rounding.
pub(super) fn max_tick_frames(rate: u32, ppq: u16, steps: u16, tempo: f64) -> usize {
    let lowest = if tempo.is_finite() && tempo > 0.0 {
        tempo.min(10.0)
    } else {
        10.0
    };
    let bpm = lowest * f64::from(steps.max(1)) / 4.0 * (1.0 - NUDGE) * 0.5;
    Clock::new(rate, ppq, bpm).nominal().saturating_add(2)
}

impl PluginPreparation {
    /// Consume a request published by rendering, without touching any plugin mutex.
    pub fn take_request(&self) -> (bool, u32) {
        (
            self.request.pending.swap(false, Ordering::AcqRel),
            self.request.unsupported.swap(0, Ordering::AcqRel),
        )
    }
    /// Whether a plugin reported a larger buffer or delay than it has prepared.
    pub fn needs_prepare(&self) -> bool {
        self.instruments.iter().any(|i| {
            i.try_lock().is_ok_and(|i| {
                i.needs_prepare() && i.required_delay() as usize <= MAX_PREPARED_PLUGIN_DELAY
            })
        }) || self.effects.iter().any(|f| {
            f.try_lock().is_ok_and(|f| {
                f.needs_prepare_fx() && f.required_delay_fx() as usize <= MAX_PREPARED_PLUGIN_DELAY
            })
        })
    }

    /// A plugin requested more delay storage than the supported limit.
    pub fn unsupported_delay(&self) -> Option<u32> {
        self.instruments
            .iter()
            .filter_map(|i| i.try_lock().ok().map(|i| i.required_delay()))
            .chain(
                self.effects
                    .iter()
                    .filter_map(|f| f.try_lock().ok().map(|f| f.required_delay_fx())),
            )
            .filter(|&delay| delay as usize > MAX_PREPARED_PLUGIN_DELAY)
            .max()
    }

    /// Prepare available plugins. Busy ones remain pending for a later call.
    pub fn prepare(&self) {
        crate::rt::assert_control_thread("PluginPreparation::prepare");
        for inst in &self.instruments {
            if let Ok(mut inst) = inst.try_lock()
                && inst.needs_prepare()
                && inst.required_delay() as usize <= MAX_PREPARED_PLUGIN_DELAY
            {
                let delay = plugin_delay_capacity(inst.required_delay(), self.max_frames);
                inst.prepare(self.max_frames, delay);
            }
        }
        for fx in &self.effects {
            if let Ok(mut fx) = fx.try_lock()
                && fx.needs_prepare_fx()
                && fx.required_delay_fx() as usize <= MAX_PREPARED_PLUGIN_DELAY
            {
                let delay = plugin_delay_capacity(fx.required_delay_fx(), self.max_frames);
                fx.prepare_fx(self.max_frames, delay);
            }
        }
    }
}

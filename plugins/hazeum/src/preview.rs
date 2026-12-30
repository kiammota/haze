// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Per-instance keyboard audition. The editor publishes one held key and the
//! audio callback owns a separate renderer, so preview cannot steal host voices.

use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};

use crate::oversample::{Factor, Renderer};
use crate::sequencer::{self, Sequencer, Settings as SequenceSettings};
use crate::synth::{Note, RenderContext};

const RELEASED: u8 = 128;
const BLOCK: usize = 64;

/// The editor's currently held MIDI key. Updates are observed at block boundaries.
pub struct PreviewKey(AtomicU8);

impl Default for PreviewKey {
    fn default() -> Self {
        Self(AtomicU8::new(RELEASED))
    }
}

impl PreviewKey {
    pub fn set(&self, key: Option<u8>) {
        self.0.store(
            key.filter(|key| *key < RELEASED).unwrap_or(RELEASED),
            Ordering::Release,
        );
    }

    fn get(&self) -> Option<u8> {
        let key = self.0.load(Ordering::Acquire);
        (key < RELEASED).then_some(key)
    }
}

/// Lock-free 128-bit MIDI note activity bitmask published by the audio callback
/// so the editor's audition keyboard mirrors live Piano Roll, MIDI, and arp notes.
#[derive(Default)]
pub struct ActiveNotes {
    lo: AtomicU64,
    hi: AtomicU64,
}

impl ActiveNotes {
    pub fn store(&self, mask: u128) {
        self.lo.store(mask as u64, Ordering::Relaxed);
        self.hi.store((mask >> 64) as u64, Ordering::Relaxed);
    }

    pub fn clear(&self) {
        self.store(0);
    }

    pub fn snapshot(&self) -> u128 {
        u128::from(self.lo.load(Ordering::Relaxed))
            | (u128::from(self.hi.load(Ordering::Relaxed)) << 64)
    }
}

/// Independent, preallocated audio state for the editor's audition keyboard.
pub struct PreviewRenderer {
    renderer: Box<Renderer>,
    held: Option<u8>,
    sequence: Sequencer,
    mode: sequencer::Mode,
}

impl PreviewRenderer {
    pub fn new(factor: Factor) -> Self {
        Self {
            renderer: Box::new(Renderer::new(factor)),
            held: None,
            sequence: Sequencer::default(),
            mode: sequencer::Mode::Off,
        }
    }

    pub fn reset(&mut self, factor: Factor) {
        self.renderer.reset(factor);
        self.held = None;
        self.sequence.reset();
        self.mode = sequencer::Mode::Off;
    }

    pub fn active(&self) -> bool {
        self.held.is_some() || self.sequence.running() || self.renderer.active()
    }

    /// Add audition audio to an existing stereo block. All scratch is stack
    /// storage, and key changes use the same envelopes and oversampling as MIDI.
    pub fn mix(
        &mut self,
        key: &PreviewKey,
        factor: Factor,
        context: RenderContext<'_>,
        settings: &SequenceSettings,
        output: (&mut [f32], &mut [f32]),
        direct: (&mut [f32], &mut [f32]),
    ) {
        let (left, right) = output;
        let (direct_left, direct_right) = direct;
        let desired = key.get();
        self.renderer.set_factor(factor);
        self.renderer.set_mode(context.settings.voice_mode, |_| {});
        if self.mode != settings.mode {
            self.sequence.set_mode(settings.mode, |action| {
                sequencer::dispatch(&mut self.renderer, context.settings, action, |_| {});
            });
            self.mode = settings.mode;
            self.held = None;
        }
        let note = |key| Note {
            channel: 0,
            key,
            id: None,
        };
        if self.held != desired {
            if let Some(previous) = self.held {
                self.sequence.note_off(note(previous), false, |action| {
                    sequencer::dispatch(&mut self.renderer, context.settings, action, |_| {});
                });
            }
            if let Some(next) = desired {
                self.sequence.note_on(note(next), 0.8, |action| {
                    sequencer::dispatch(&mut self.renderer, context.settings, action, |_| {});
                });
            }
            self.held = desired;
        }
        if !self.active() {
            return;
        }
        for (index, (left, right)) in left
            .chunks_mut(BLOCK)
            .zip(right.chunks_mut(BLOCK))
            .enumerate()
        {
            let (mut l, mut r, mut dl, mut dr) =
                ([0.0; BLOCK], [0.0; BLOCK], [0.0; BLOCK], [0.0; BLOCK]);
            let n = left.len();
            self.sequence.render_routed(
                &mut self.renderer,
                context,
                settings,
                (&mut l[..n], &mut r[..n]),
                (&mut dl[..n], &mut dr[..n]),
                |_, _| {},
            );
            let offset = index * BLOCK;
            for i in 0..n {
                direct_left[offset + i] += dl[i];
                direct_right[offset + i] += dr[i];
            }
            for (dst, sample) in left.iter_mut().zip(&l[..n]) {
                *dst += sample;
            }
            for (dst, sample) in right.iter_mut().zip(&r[..n]) {
                *dst += sample;
            }
        }
    }
}

#[cfg(test)]
mod tests;

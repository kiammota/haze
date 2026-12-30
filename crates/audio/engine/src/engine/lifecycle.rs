// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Safe release of held instrument notes when an engine is paused or dropped.

use super::{Engine, InstrumentRelease, ReleaseAction};
use crate::instrument::Instrument;

impl InstrumentRelease {
    /// Deliver a release with the instrument already locked by its audio worker.
    pub(super) fn send(self, inst: &mut dyn Instrument) {
        match self.action {
            ReleaseAction::Off => inst.note_off(0, self.key),
            ReleaseAction::Choke => inst.choke(0, self.key),
            ReleaseAction::VoiceChoke(id) => inst.voice_choke(0, self.key, id),
            ReleaseAction::VoiceKill(id) => {
                inst.voice_gain(0, id, 0.0);
                inst.voice_choke(0, self.key, id);
            }
            ReleaseAction::Reset => inst.reset(),
        }
    }
}

/// Notes still held on instruments end when the engine goes away (stop, or a new song).
impl Drop for Engine {
    fn drop(&mut self) {
        self.send_held_offs();
        self.set_plugins_offline(false);
    }
}

impl Engine {
    /// Deliver a release directly outside the audio callback, or defer it to the next instrument block.
    pub(super) fn release_or_queue(&mut self, release: InstrumentRelease, deferred: bool) {
        if deferred {
            Self::push_deferred_release(&mut self.deferred_releases, &self.channels, release);
        } else {
            self.send_release(release);
        }
    }

    fn send_release(&self, release: InstrumentRelease) {
        if let Some(Ok(mut inst)) = self
            .channels
            .get(release.channel)
            .and_then(|ch| ch.instrument.0.as_ref())
            .map(|i| i.lock())
        {
            release.send(&mut *inst);
        }
    }

    /// A note off to its instrument for every note held there: scheduled notes that have not ended, live notes, and
    /// voices whose notes have not ended.
    pub(super) fn send_held_offs(&self) {
        for &release in &self.deferred_releases {
            self.send_release(release);
        }
        self.visit_held_releases(|release| self.send_release(release));
    }

    /// Copy the releases into the audio worker's queue without locking a hosted instrument.
    pub(super) fn queue_held_offs(&mut self) {
        let mut releases = std::mem::take(&mut self.deferred_releases);
        self.visit_held_releases(|release| {
            Self::push_deferred_release(&mut releases, &self.channels, release)
        });
        self.deferred_releases = releases;
    }

    /// The queue is preallocated. If it fills, reset all hosted instruments before their next block.
    fn push_deferred_release(
        queue: &mut Vec<InstrumentRelease>,
        channels: &[super::ChannelState],
        release: InstrumentRelease,
    ) {
        if channels
            .get(release.channel)
            .is_none_or(|c| c.instrument.0.is_none())
            || queue
                .last()
                .is_some_and(|r| matches!(r.action, ReleaseAction::Reset))
        {
            return;
        }
        if queue.len() < queue.capacity() {
            queue.push(release);
        } else {
            queue.clear();
            for channel in channels
                .iter()
                .enumerate()
                .filter_map(|(c, ch)| ch.instrument.0.is_some().then_some(c))
            {
                queue.push(InstrumentRelease {
                    channel,
                    key: 0,
                    action: ReleaseAction::Reset,
                });
            }
        }
    }

    fn visit_held_releases(&self, mut visit: impl FnMut(InstrumentRelease)) {
        // The key each note was given to its instrument as (moved by the channel pitch, `InstTuning`).
        let sent = |c: usize, key: u8| self.inst_tuning.get(c).map_or(key, |t| t.sent(key));
        for v in self.keyboard_voices.iter().rev() {
            visit(InstrumentRelease {
                channel: v.channel,
                key: sent(v.channel, v.key),
                action: ReleaseAction::VoiceKill(v.id),
            });
        }
        // Audio clips end with a choke of their voice: a note off would leave a sample without an envelope playing.
        for &(_, c, key, voice, _, _) in &self.inst_offs {
            if let Some(v) = voice {
                visit(InstrumentRelease {
                    channel: c,
                    key: sent(c, key),
                    action: ReleaseAction::VoiceChoke(v),
                });
            }
        }
        // A note is held in both lists: one note off each. A key held twice gets two. Fixed-size
        // counters keep the pause fade's audio callback free of temporary heap allocations.
        for c in 0..self.channels.len() {
            let mut notes = [0usize; 128];
            let mut voices = [0usize; 128];
            for &(_, ch, key, voice, _, _) in &self.inst_offs {
                if ch == c && voice.is_none() {
                    notes[usize::from(key)] += 1;
                }
            }
            for &(ch, key, end) in &self.sounding {
                if ch == c
                    && end == u64::MAX
                    && !self
                        .keyboard_voices
                        .iter()
                        .any(|v| v.channel == ch && u16::from(v.key) == key)
                {
                    notes[usize::from(key.min(127))] += 1;
                }
            }
            if let Some(v) = self.note_voices.get(c) {
                for key in v.held_keys() {
                    voices[usize::from(key)] += 1;
                }
            }
            for key in 0..128 {
                for _ in 0..notes[key].max(voices[key]) {
                    visit(InstrumentRelease {
                        channel: c,
                        key: sent(c, key as u8),
                        action: ReleaseAction::Off,
                    });
                }
            }
        }
    }
}

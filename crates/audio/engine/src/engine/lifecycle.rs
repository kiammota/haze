// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Safe release of held instrument notes when an engine is dropped.

use super::Engine;

/// Notes still held on instruments end when the engine goes away (stop, or a new song).
impl Drop for Engine {
    fn drop(&mut self) {
        self.send_held_offs();
    }
}

impl Engine {
    /// A note off to its instrument for every note held there: scheduled notes that have not ended, live notes, and
    /// voices whose notes have not ended.
    pub(super) fn send_held_offs(&self) {
        // The key each note was given to its instrument as (moved by the channel pitch, `InstTuning`).
        let sent = |c: usize, key: u8| self.inst_tuning.get(c).map_or(key, |t| t.sent(key));
        for v in self.keyboard_voices.iter().rev() {
            if let Some(Ok(mut inst)) =
                self.channels.get(v.channel).and_then(|ch| ch.instrument.0.as_ref()).map(|i| i.lock())
            {
                inst.voice_gain(0, v.id, 0.0);
                inst.voice_choke(0, sent(v.channel, v.key), v.id);
            }
        }
        // Audio clips a hosted instrument plays end with a choke of their voice: a note off would leave a sample
        // without a volume envelope playing on.
        for &(_, c, key, voice, _) in &self.inst_offs {
            if let (Some(v), Some(Ok(mut inst))) =
                (voice, self.channels.get(c).and_then(|ch| ch.instrument.0.as_ref()).map(|i| i.lock()))
            {
                inst.voice_choke(0, sent(c, key), v);
            }
        }
        let mut notes: Vec<(usize, u8)> =
            self.inst_offs.iter().filter(|o| o.3.is_none()).map(|&(_, c, key, _, _)| (c, key)).collect();
        notes.extend(
            self.sounding
                .iter()
                .filter(|s| {
                    s.2 == u64::MAX && !self.keyboard_voices.iter().any(|v| v.channel == s.0 && u16::from(v.key) == s.1)
                })
                .map(|&(c, key, _)| (c, key.min(127) as u8)),
        );
        // Voices whose notes have not ended (a mono voice sounds under its first key).
        let mut voices: Vec<(usize, u8)> = Vec::new();
        for (c, v) in self.note_voices.iter().enumerate() {
            voices.extend(v.held_keys().map(|key| (c, key)));
        }
        // A note is held in both lists: one note off each. A key held twice (a clip's note still sounding as the next
        // clip starts the same key) gets two, or its second voice rings on.
        let count = |v: &[(usize, u8)], k: (usize, u8)| v.iter().filter(|&&x| x == k).count();
        let mut keys: Vec<(usize, u8)> = notes.iter().chain(&voices).copied().collect();
        keys.sort_unstable();
        keys.dedup();
        let held = keys.into_iter().flat_map(|k| std::iter::repeat_n(k, count(&notes, k).max(count(&voices, k))));
        for (c, key) in held {
            if let Some(Ok(mut inst)) = self.channels.get(c).and_then(|ch| ch.instrument.0.as_ref()).map(|i| i.lock()) {
                inst.note_off(0, sent(c, key));
            }
        }
    }
}

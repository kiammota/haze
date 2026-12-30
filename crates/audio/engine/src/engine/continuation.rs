// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Hot-swap playback continuation when rebuilding an engine for an edited project.

use super::*;

impl Engine {
    /// Take over playback from `old` (built from an earlier version of the project) at its position: the tick it
    /// already rendered plays out, ringing voices keep playing, notes before the position are not retriggered, and
    /// effect states carry over when the mixer layout is unchanged. Edits are heard from the next tick: ringing voices
    /// take the new channel volume / pan and mixer levels (ramped). A tempo change keeps the tick position and sizes
    /// the ticks after it.
    pub fn continue_from(&mut self, old: &mut Engine) {
        self.looping = old.looping;
        self.loop_range = old.loop_range;
        self.truncated_on_transport = old.truncated_on_transport;
        // The metronome carries on, with a click that is sounding (rebuilt at a new rate).
        self.metronome = old.metronome.take().map(|m| {
            if m.rate() == self.rate {
                m
            } else {
                crate::metronome::Metronome::new(m.switch().clone(), self.rate)
            }
        });
        // So does a tap's click (a tap usually changes the tempo while its click sounds).
        if old.tap_clicks.rate() == self.rate {
            std::mem::swap(&mut self.tap_clicks, &mut old.tap_clicks);
        }
        let tick = old.tick;
        self.clock = if self.rate == old.rate && self.ppq == old.ppq {
            let mut c = old.clock;
            c.set_tempo(self.rate, self.ppq, self.tick_tempo());
            c
        } else {
            Clock::at_tick(self.rate, self.ppq, self.tick_tempo(), tick)
        };
        self.tick = tick;
        self.signal_probe = old.signal_probe.clone();
        self.frame = self.clock.next_start();
        // The device, with where its inputs have been read to.
        if old.io.is_some() {
            self.io = old.io.take();
            if let Some(io) = &mut self.io {
                let outputs = self.max_frames.saturating_mul(2).saturating_mul(io.pairs);
                let inputs = self
                    .max_frames
                    .saturating_mul(io.input.as_ref().map_or(0, |i| i.channels()));
                io.direct.reserve(outputs.saturating_sub(io.direct.len()));
                io.inputs.reserve(inputs.saturating_sub(io.inputs.len()));
            }
        }
        if self.rate == old.rate {
            if old.out.capacity() >= self.out.capacity() {
                self.out = std::mem::take(&mut old.out);
            } else {
                self.out.clear();
                self.out.extend_from_slice(&old.out);
            }
            self.out.reserve(
                self.max_frames
                    .saturating_mul(self.width())
                    .saturating_sub(self.out.len()),
            );
            self.out_pos = old.out_pos;
            self.out_tick = old.out_tick;
            self.out_frame = old.out_frame;
            self.out_held = old.out_held;
            self.out_len = old.out_len;
            // Delay compensation goes on: no new head is skipped; the delays are read again on the first tick.
            self.pdc.take_over(&mut old.pdc);
        } else {
            (self.out_tick, self.out_frame) = (tick as f64, self.frame);
            self.pdc.fresh = false;
        }
        self.next_trigger = self.triggers.partition_point(|t| t.tick < tick);
        self.sync_controls(tick);
        let n = self.channels.len();
        // Clips moved to a seek tick that has not been rendered yet still start there.
        self.late = std::mem::take(&mut old.late);
        self.late.retain(|t| t.channel < n);
        self.voices = std::mem::take(&mut old.voices);
        self.voices.retain(|v| v.channel < n);
        // The random generator and whose turn it is on each layer go on; voices keep their layer while it is one.
        self.rng = old.rng.clone();
        let is_layer = |c: usize| self.channels.get(c).is_some_and(|ch| ch.layer.is_some());
        for v in &mut self.voices {
            v.via = v.via.filter(|w| is_layer(w.layer));
        }
        let vias: Vec<Option<Via>> = old
            .channels
            .iter()
            .map(|o| o.via.filter(|w| is_layer(w.layer)))
            .collect();
        for (new, (o, via)) in self.channels.iter_mut().zip(old.channels.iter().zip(vias)) {
            if let (Some(a), Some(b)) = (new.layer.as_mut(), o.layer.as_ref()) {
                a.turn = b.turn;
            }
            new.via = via;
            let tracks = self.tracks.len();
            if new.instrument.0.is_none()
                && o.instrument.0.is_none()
                && o.insert < tracks
                && (new.insert == o.insert || o.route_pending == Some(new.insert))
            {
                new.insert = o.insert;
                new.route_fade = o.route_fade.filter(|fade| fade.from < tracks);
                new.route_pending = o
                    .route_pending
                    .filter(|&track| track < tracks && new.route_fade.is_some());
            }
        }
        // Voices and late clips playing a realtime stretch copy keep playing that copy.
        for i in 0..self.voices.len() {
            let (c, b) = (self.voices[i].channel, self.voices[i].buf);
            self.voices[i].buf = self.adopt(&old.channels, c, b);
        }
        for i in 0..self.late.len() {
            let (c, b) = (self.late[i].channel, self.late[i].buf);
            self.late[i].buf = self.adopt(&old.channels, c, b);
        }
        self.sounding = std::mem::take(&mut old.sounding);
        self.inst_live = std::mem::take(&mut old.inst_live);
        self.keyboard_voices = std::mem::take(&mut old.keyboard_voices);
        self.keyboard_events = std::mem::take(&mut old.keyboard_events);
        self.keyboard_rules = std::mem::take(&mut old.keyboard_rules);
        self.keyboard_rules
            .resize_with(self.channels.len(), notes::Voices::default);
        self.inst_midi = std::mem::take(&mut old.inst_midi);
        // A controller's pitch bend stays on its channel.
        for (new, o) in self.channels.iter_mut().zip(&old.channels) {
            if o.bend != 0.0 {
                new.bend = o.bend;
                new.retune(new.knob);
            }
        }
        // Notes held at the instruments (mono / polyphony / glide state) carry over.
        self.note_voices = std::mem::take(&mut old.note_voices);
        self.note_voices.resize_with(n, notes::Voices::default);
        self.inst_tail = old.inst_tail;
        self.awake = old.awake;
        (self.held, self.fade_out, self.fade_in, self.fade_len) =
            (old.held, old.fade_out, old.fade_in, old.fade_len);
        (self.count_in, self.count_in_len) = (old.count_in, old.count_in_len);
        self.run_on = old.run_on.take();
        self.record = old.record.take();
        (self.landed, self.punched, self.pause_at, self.marker_paused) = (
            old.landed,
            old.punched,
            old.pause_at,
            old.marker_paused.take(),
        );
        self.spans = std::mem::take(&mut old.spans);
        self.span_index = old.span_index;
        self.inst_offs = std::mem::take(&mut old.inst_offs);
        self.inst_offs.retain(|o| o.1 < n);
        self.inst_shapes = std::mem::take(&mut old.inst_shapes);
        self.inst_shapes.retain(|s| s.channel < n);
        // Keep hosted audio-clip playlist track routing so track peak meters keep updating across rebuilds.
        for (dst, &src) in self
            .instrument_playlist_tracks
            .iter_mut()
            .zip(&old.instrument_playlist_tracks)
        {
            *dst = src.filter(|&t| usize::from(t) < self.playlist_peaks.len());
        }
        // An edit while the song plays (spec: audio/transport.md "Edits while playing"): an audio clip still sounding
        // from a clip the new project no longer has where it was (deleted or moved) ends now, faded out as a live note
        // is; a hosted instrument's note or audio clip that the new project no longer has gets its note off or its
        // choke on the next tick. What is still there plays on as it was. An audio clip the old project did not have
        // there (added or moved) that is under way starts at once, inside the clip as playback started there would.
        if !self.live_only {
            let under_way = self.clips_under_way(tick);
            // Refresh playlist track routing for continuing clips/voices when a clip was moved to another track.
            let peak_tracks = self.playlist_peaks.len();
            for t in &under_way {
                let origin = t.origin();
                let track = t.playlist_track.filter(|&tr| usize::from(tr) < peak_tracks);
                if let Some(dst) = self.instrument_playlist_tracks.get_mut(t.channel) {
                    *dst = track;
                }
                for v in &mut self.voices {
                    if v.origin == Some(origin) {
                        v.playlist_track = track;
                    }
                }
            }
            for v in &mut self.voices {
                if v.cut.is_none()
                    && let Some(origin) = v.origin
                    && let Some(t) = self.triggers[..self.next_trigger]
                        .iter()
                        .rev()
                        .find(|t| t.origin() == origin)
                {
                    v.playlist_track = t.playlist_track.filter(|&tr| usize::from(tr) < peak_tracks);
                }
            }
            for o in &self.inst_offs {
                if let Some(origin) = o.4
                    && let Some(t) = self.triggers[..self.next_trigger]
                        .iter()
                        .rev()
                        .find(|t| t.origin() == origin)
                    && let Some(dst) = self.instrument_playlist_tracks.get_mut(o.1)
                {
                    *dst = t.playlist_track.filter(|&tr| usize::from(tr) < peak_tracks);
                }
            }
            let new: Vec<Trigger> = under_way
                .into_iter()
                .filter(|t| {
                    let origin = t.origin();
                    !old.origins.contains(&origin)
                        && !self.late.iter().any(|late| late.origin() == origin)
                })
                .collect();
            self.late.extend(new);
            // A seek can queue notes or clips under way for the next tick. An edit may remove
            // them before that tick runs; do not let the old queue start them afterward.
            self.late.retain(|t| self.origins.contains(&t.origin()));
            // Every remaining late trigger has an origin in the schedule.
            let gone = |o: Option<Origin>| o.is_some_and(|o| !self.origins.contains(&o));
            let fade = ((f64::from(self.rate) * RELEASE_SECONDS) as u32).max(1);
            for v in &mut self.voices {
                if v.cut.is_some() && v.release.is_none() && gone(v.origin) {
                    v.release = Some((fade, fade));
                }
            }
            for o in &mut self.inst_offs {
                if gone(o.4) {
                    o.0 = o.0.min(tick);
                }
            }
        }
        // The voices playing on keep their names: new ones get others.
        self.next_voice = old.next_voice;
        // An instance that plays on still owes what it missed; a new one starts afresh.
        let pending_releases = std::mem::take(&mut old.deferred_releases);
        let same = |c: usize| match (
            self.channels.get(c).and_then(|ch| ch.instrument.0.as_ref()),
            old.channels.get(c).and_then(|ch| ch.instrument.0.as_ref()),
        ) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        };
        for release in pending_releases {
            if same(release.channel) {
                self.deferred_releases.push(release);
            } else {
                // The old engine releases its old instance when it is dropped.
                old.deferred_releases.push(release);
            }
        }
        let owed: Vec<usize> = old
            .inst_owed
            .iter()
            .enumerate()
            .map(|(c, &o)| if same(c) { o } else { 0 })
            .collect();
        let mut missed = std::mem::take(&mut old.inst_missed);
        missed.retain(|m| same(m.0));
        self.inst_owed = owed;
        self.inst_missed = missed;
        // So does the tuning its notes were given: a changed channel pitch retunes them on the next tick.
        self.inst_tuning = old
            .inst_tuning
            .iter()
            .enumerate()
            .map(|(c, &t)| if same(c) { t } else { InstTuning::default() })
            .collect();
        self.missed = old.missed;
        self.exporting = old.exporting;
        self.multicore.keep_gate(&old.multicore);
        self.take_mixer(old);
    }

    /// Pattern playback taken over from another pattern's engine (`continue_from`) while it plays (spec:
    /// audio/transport.md "Switching patterns while playing"): the position goes on where it was when this pattern is
    /// that long; past its end, at the same place in the bar it was in (`bar_start` gives where the bar holding a tick
    /// starts, on the grid of the pattern that played), counted from this pattern's start. Sounding notes keep their
    /// remaining length, as at a loop point.
    pub fn pattern_switched(&mut self, bar_start: impl Fn(u64) -> u64) {
        if self.end_tick > 0 && self.tick >= self.end_tick {
            let to = (self.tick - bar_start(self.tick).min(self.tick)) % self.end_tick;
            self.jump_to(to, false);
        }
    }

    /// Carries on from `old` with the hosted plugins as it left them, for a stream that plays this engine's first
    /// frame right after `old`'s last (a Play while a Stop's tails ring): the mixer goes on (its glides, pads and own
    /// effects) and the instruments keep being processed while `old` would have, so what they ring goes on unbroken.
    /// Its song position starts as any playback's; delay compensation skips no head of the stream (those frames are the
    /// tails going on), so the song comes in that much later.
    pub fn carry_on(&mut self, old: &mut Engine) {
        if self.rate != old.rate {
            return;
        }
        self.pdc.follows = true;
        self.inst_tail = self.inst_tail.max(old.inst_tail);
        self.take_mixer(old);
    }

    /// Its channels come in over the pause's fade from its first tick (as at `resume`): a playback started in the
    /// middle of the song while tails ring, which come in with it unfaded (`carry_on`).
    pub fn fade_in_channels(&mut self) {
        self.fade_len = ((f64::from(self.rate) * PAUSE_FADE_SECONDS).round() as u32).max(1);
        (self.fade_in, self.fade_out) = (self.fade_len, 0);
    }

    /// The mixer of `old` goes on in this engine: the main volume's glide, and with the same tracks their gains, pads,
    /// send glides and own effects.
    fn take_mixer(&mut self, old: &mut Engine) {
        // The main volume glides from where it was.
        self.main_glide = old.main_glide;
        self.multicore.keep_gains(&old.multicore);
        if self.rate == old.rate && self.tracks.len() == old.tracks.len() {
            for (new, o) in self.tracks.iter_mut().zip(&mut old.tracks) {
                new.gains = o.gains;
                new.mute_gain = o.mute_gain;
                // The pads keep what they hold while the mixer is laid out as before.
                new.pad = std::mem::take(&mut o.pad);
                // Sends and slot mix levels glide on from where they were.
                if new.routes.len() == o.routes.len()
                    && new
                        .routes
                        .iter()
                        .zip(&o.routes)
                        .all(|(a, b)| a.dest == b.dest)
                {
                    for (a, b) in new.routes.iter_mut().zip(&mut o.routes) {
                        a.glide = b.glide;
                        a.pad = std::mem::take(&mut b.pad);
                    }
                }
                // Own effects keep their state (delay lines, envelopes) when the slot layout is unchanged; the new
                // slot LEDs and mix levels apply.
                let same = new.effects.len() == o.effects.len()
                    && new
                        .effects
                        .iter()
                        .zip(&o.effects)
                        .all(|(a, b)| a.slot == b.slot);
                if same {
                    for (a, b) in new.effects.iter_mut().zip(&mut o.effects) {
                        let compatible = match (&a.fx, &b.fx) {
                            (Fx::Own(_), Fx::Own(_)) => {
                                a.own_source.is_some() && a.own_source == b.own_source
                            }
                            (Fx::Hosted(a), Fx::Hosted(b)) => Arc::ptr_eq(a, b),
                            _ => false,
                        };
                        if !compatible {
                            continue;
                        }
                        a.dry = b.dry;
                        a.quiet = b.quiet;
                        a.dry_pad = std::mem::take(&mut b.dry_pad);
                        a.key_pad = std::mem::take(&mut b.key_pad);
                        a.main_pad = std::mem::take(&mut b.main_pad);
                        if let (Fx::Own(_), Fx::Own(_)) = (&a.fx, &b.fx) {
                            std::mem::swap(&mut a.fx, &mut b.fx);
                        }
                    }
                }
            }
        }
    }

    /// The index (+ 1) in this engine's channel `c` of the copy `buf` that `old`'s channel `c` plays, added when missing.
    fn adopt(&mut self, old: &[ChannelState], c: usize, buf: u16) -> u16 {
        // A reversed copy: kept with the buffer it reverses.
        if buf & REVERSED != 0 {
            let Some(r) = old
                .get(c)
                .and_then(|o| o.reversed.get(usize::from(buf & !REVERSED).checked_sub(1)?))
                .cloned()
            else {
                return 0;
            };
            let of = self.adopt(old, c, r.0);
            let ch = &mut self.channels[c];
            let i = ch
                .reversed
                .iter()
                .position(|x| Arc::ptr_eq(&x.1, &r.1))
                .unwrap_or_else(|| {
                    ch.reversed.push((of, r.1));
                    ch.reversed.len() - 1
                });
            return REVERSED | (i as u16 + 1);
        }
        let Some(k) = (buf > 0)
            .then(|| old.get(c).and_then(|o| o.keyed.get(usize::from(buf) - 1)))
            .flatten()
            .cloned()
        else {
            return 0;
        };
        let ch = &mut self.channels[c];
        let i = ch
            .keyed
            .iter()
            .position(|x| Arc::ptr_eq(&x.1, &k.1))
            .unwrap_or_else(|| {
                ch.keyed.push(k);
                ch.keyed.len() - 1
            });
        (i + 1) as u16
    }
}

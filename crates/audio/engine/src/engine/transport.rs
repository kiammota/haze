// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::{
    laws, marks, notes, Engine, InstrumentRelease, ReleaseAction, Voice, VoiceSlide, NUDGE,
    PAUSE_FADE_SECONDS, QUIET, RELEASE_SECONDS,
};
use crate::clock::Clock;

impl Engine {
    /// Renders ticks `from` to `to` only: playback starts at `from` (`seek_tick`) and the song ends at `to`.
    pub fn set_span(&mut self, from: u64, to: u64) {
        self.end_tick = to.max(from + 1);
        self.seek_tick(from);
    }

    /// A whole-song render follows the time markers (spec: audio/song-structure.md "Time markers"): it starts at the
    /// Start marker, with the tick clock at 0 there, and at a skip marker goes on at the next marker with the clock
    /// running on; a skip whose goal is at or past the song's end ends the song there. Call it before rendering, in
    /// place of `seek_tick` / `set_span`.
    pub fn follow_markers(&mut self) {
        if self.marks.is_empty() || self.end_tick == 0 {
            return;
        }
        let end = self.end_tick;
        let start = self.marks.start().filter(|&s| s < end).unwrap_or(0);
        let spans = self.marks.rendered(start, end);
        if start > 0 {
            self.seek_tick(start);
            self.clock.restart();
            self.frame = 0;
            self.out_frame = 0;
        }
        self.end_tick = spans.last().map_or(end, |s| s.1);
        // A song that ends at a skip starts nothing after it (its tail still rings out).
        if self.end_tick < end {
            let n = self.triggers.partition_point(|t| t.tick < self.end_tick);
            self.triggers.truncate(n);
            self.origins = self.triggers.iter().map(super::Trigger::origin).collect();
            self.has_audio_clips = self.triggers.iter().any(|t| t.cut.is_some());
            self.next_trigger = self.next_trigger.min(n);
        }
        self.spans = spans;
        self.span_index = 0;
    }

    /// The marker playback has just come to hold on (a Marker pause), once: the transport shows it as paused.
    pub fn take_marker_pause(&mut self) -> Option<u64> {
        self.marker_paused.take()
    }

    pub fn set_looping(&mut self, on: bool) {
        self.looping = on;
    }

    /// A looping song's loop points (the playlist's time selection, `None` or empty = the whole song): reaching the
    /// end, playback continues from the start. Played from outside the range, it gets there at the range's end, or
    /// at the song's end when it started past the range.
    pub fn set_loop_range(&mut self, range: Option<(u64, u64)>) {
        self.loop_range = range.filter(|&(a, b)| b > a);
    }

    /// A song jump quantized to `unit` ticks (the playlist's Quantize song jumps): playback goes on to the next tick
    /// that is a multiple of `unit` (this one if it is), then jumps to `to`, the way a marker jump lands. A later call
    /// replaces one still waiting.
    pub fn jump_on(&mut self, unit: u64, to: u64) {
        self.quantized_jump = Some((unit.max(1), to));
    }

    /// "Play truncated notes on transport" (Settings > Audio > Mixer; spec: ui/settings-choices.md "Transport: Play
    /// truncated notes and Reset plugins"): on, `seek_tick` starts the notes that are under way at the new place
    /// (`notes_under_way`); off (the default), they are skipped and their channels stay silent until their next note.
    /// Set it before seeking.
    pub fn set_truncated_on_transport(&mut self, on: bool) {
        self.truncated_on_transport = on;
    }

    /// Drop the scheduled notes: the engine only plays live notes (`note_on`).
    pub fn clear_schedule(&mut self) {
        self.triggers.clear();
        self.origins.clear();
        self.has_audio_clips = false;
        self.next_trigger = 0;
        self.late.clear();
        self.end_tick = 0;
        self.live_only = true;
        self.marks = marks::Marks::default();
    }

    /// Pause in place (spec: audio/transport.md "Pause"): the sampler channels (voices, audio clips) fade out of the
    /// mixer over about 6 ms and are then held exactly where they are, with the song position, while the mixer's
    /// effects run on with nothing coming in, so a reverb's or a delay's tail rings out. The hosted instruments get a
    /// note off for every note they hold once the fade is over and go on being processed, so their releases and their
    /// own effects ring out too, as in FL (spec: audio/transport.md "Tails after Pause and Stop").
    pub fn pause(&mut self) {
        self.cancel_live_notes();
        if self.fade_out > 0 || self.held {
            return;
        }
        self.fade_len = ((f64::from(self.rate) * PAUSE_FADE_SECONDS).round() as u32).max(1);
        // Out from where a fade in has got to: at least a frame, as a fade in that has not started yet is at silence
        // and a fade out of none would be no pause at all (fuzz campaign).
        self.fade_out = (self.fade_len - self.fade_in.min(self.fade_len)).max(1);
        self.fade_in = 0;
    }

    /// Resume after `pause`: the channels go on from where they were held, fading back in.
    pub fn resume(&mut self) {
        self.cancel_live_notes();
        if !self.held && self.fade_out == 0 {
            return;
        }
        self.fade_len = self.fade_len.max(1);
        self.fade_in = self.fade_len - self.fade_out.min(self.fade_len);
        self.fade_out = 0;
        self.held = false;
        if std::mem::take(&mut self.relaunch_clips) {
            let channels = &self.channels;
            let clips = self.clips_under_way(self.tick).into_iter().filter(|t| {
                channels
                    .get(t.channel)
                    .is_some_and(|c| c.instrument.0.is_some())
            });
            self.late.extend(clips);
        }
    }

    /// Paused: the channels are held (or fading out to be).
    pub fn paused(&self) -> bool {
        self.held || self.fade_out > 0
    }

    /// Paused, and the channels' fade is over: nothing but the hosted instruments and the mixer is processed
    /// (`render_held`).
    pub fn held(&self) -> bool {
        self.held
    }

    /// Keep a live-only engine running while nothing plays (an instrument's editor is open): its instruments are
    /// processed every tick, so notes from the editor's own keyboard sound. Off, it finishes again once silent.
    pub fn set_awake(&mut self, on: bool) {
        self.awake = on;
    }

    /// Note offs now for every note held at the hosted instruments, which this engine then forgets (they do not
    /// sound again when it plays on). For a paused playback while another stream processes the same instruments (live
    /// notes, an open editor): its held notes would ring there for as long as it is paused.
    pub fn release_instruments(&mut self) {
        self.release_instruments_with(false);
    }

    /// The pause fade ends on the audio thread. Queue releases there without taking a plugin mutex.
    pub(super) fn release_instruments_deferred(&mut self) {
        self.release_instruments_with(true);
    }

    fn release_instruments_with(&mut self, deferred: bool) {
        self.cancel_live_notes_with(deferred);
        // A note an instrument missed while busy would start after its note off: it never starts.
        self.inst_missed
            .retain(|m| !matches!(m.1, notes::Note::On { .. }));
        if deferred {
            self.queue_held_offs();
        } else {
            self.send_held_offs();
            self.deferred_releases.clear();
        }
        self.relaunch_clips |= self.inst_offs.iter().any(|o| o.3.is_some());
        self.inst_offs.clear();
        self.inst_later.clear();
        let channels = &self.channels;
        self.sounding
            .retain(|&(c, _, _)| channels.get(c).is_none_or(|ch| ch.instrument.0.is_none()));
        for v in &mut self.note_voices {
            v.clear();
        }
    }

    /// A stopped playback that rings out its effects' tails (its channels held, `pause`): the song's voices it holds
    /// will never sound again; they go, so they are not counted.
    pub fn forget_voices(&mut self) {
        // What is played live plays on.
        self.voices.retain(|v| v.live.is_some());
        self.sounding.retain(|s| s.2 == u64::MAX);
    }

    /// A note played live is held: its key has not been let go of.
    pub fn live_notes_held(&self) -> bool {
        self.sounding.iter().any(|s| s.2 == u64::MAX)
            || self
                .voices
                .iter()
                .any(|v| v.live.is_some() && v.release.is_none() && v.off.is_none())
    }

    /// End keyboard and timed preview voices without releasing scheduled project notes.
    pub fn cancel_live_notes(&mut self) {
        self.cancel_live_notes_with(false);
    }

    fn cancel_live_notes_with(&mut self, deferred: bool) {
        // A released one-shot can still be sounding inside a hosted sampler. Keep its ID until
        // it is choked, even after the physical key has been released.
        while let Some(v) = self.keyboard_voices.pop() {
            let id = v.id;
            self.sounding.retain(|&(c, k, end)| {
                !(c == v.channel && k == u16::from(v.key) && end == u64::MAX)
            });
            self.inst_missed.retain(|&(_, note)| !matches!(note,
                notes::Note::On { voice: Some(n), .. } | notes::Note::OffVoice(_, n) |
                notes::Note::Choke(_, Some(n)) | notes::Note::KillVoice(_, n) | notes::Note::TuneVoice(_, _, n) if n == id));
            let key = self
                .inst_tuning
                .get(v.channel)
                .map_or(v.key, |t| t.sent(v.key));
            self.release_or_queue(
                InstrumentRelease {
                    channel: v.channel,
                    key,
                    action: ReleaseAction::VoiceKill(id),
                },
                deferred,
            );
        }
        self.keyboard_events.clear();
        for v in &mut self.keyboard_rules {
            v.clear();
        }
        self.keyboard_notes.clear();
        // Hosted previews share instruments with the song. Release only their keys, and avoid
        // sending a MIDI note-off when the song is already holding that same key.
        for c in 0..self.channels.len() {
            if self.channels[c].instrument.0.is_none() {
                continue;
            }
            let mut keys = [false; 128];
            for &(_, ch, key, _, origin, _) in &self.inst_offs {
                if ch == c && origin.is_none() {
                    keys[usize::from(key)] = true;
                }
            }
            for &(ch, key, end) in &self.sounding {
                if ch == c && end == u64::MAX {
                    keys[usize::from(key.min(127))] = true;
                }
            }
            for &(ch, key, _, _) in &self.inst_live {
                if ch == c {
                    keys[usize::from(key)] = true;
                }
            }
            for key in (0..128u8).filter(|&k| keys[usize::from(k)]) {
                if self
                    .sounding
                    .iter()
                    .any(|&(ch, k, end)| ch == c && k == u16::from(key) && end != u64::MAX)
                {
                    continue;
                }
                // A busy instrument may still have this preview's start queued for retry.
                self.inst_missed.retain(|&(ch, note)| {
                    let pending_key = match note {
                        notes::Note::On { key, .. }
                        | notes::Note::Off(key)
                        | notes::Note::OffVoice(key, _)
                        | notes::Note::KillVoice(key, _)
                        | notes::Note::Choke(key, _)
                        | notes::Note::Tune(key, _)
                        | notes::Note::TuneVoice(key, _, _) => key,
                    };
                    ch != c || pending_key != key
                });
                if let Some(voices) = self.note_voices.get_mut(c) {
                    voices.forget_key(key);
                }
                let key = self.inst_tuning.get(c).map_or(key, |t| t.sent(key));
                // A one-shot sampler can ignore note-off. Choke the preview so it cannot continue on resume.
                self.release_or_queue(
                    InstrumentRelease {
                        channel: c,
                        key,
                        action: ReleaseAction::Choke,
                    },
                    deferred,
                );
            }
        }
        self.voices.retain(|v| v.live.is_none());
        self.sounding.retain(|s| s.2 != u64::MAX);
        self.inst_live.clear();
        self.inst_later.clear();
        self.inst_offs.retain(|o| o.4.is_some());
    }

    /// Start a live note on channel `channel` (rack position) at the next tick; it rings until
    /// `note_off` (or the sample ends). Velocity 0..=128, 100 = unity.
    pub fn note_on(&mut self, channel: usize, key: u16, velocity: u8) {
        self.note_on_midi(channel, key, velocity, 0);
    }

    /// `note_on` on MIDI channel `midi` (0..15): an instrument channel's plugin gets the note, and its end, on it (MIDI
    /// channel through, spec: ui/channel-rack.md §18); other channels ignore it.
    pub fn note_on_midi(&mut self, channel: usize, key: u16, velocity: u8, midi: u8) {
        self.note_off(channel, key);
        self.start_live_note(channel, key, velocity, midi, None);
    }

    /// Start a live note identified by its input source. Repeating the same token retriggers only that input's
    /// note; other inputs and untagged notes on the same channel and key remain independent.
    pub fn note_on_tagged(&mut self, channel: usize, key: u16, velocity: u8, midi: u8, token: u64) {
        self.note_off_tagged(channel, key, token);
        self.start_live_note(channel, key, velocity, midi, Some(token));
    }

    fn start_live_note(
        &mut self,
        channel: usize,
        key: u16,
        velocity: u8,
        midi: u8,
        token: Option<u64>,
    ) {
        if channel >= self.channels.len() {
            return;
        }
        let Some(ch) = self.channels.get(channel) else {
            return;
        };
        self.tail_done = false;
        if ch.instrument.0.is_some() {
            let key = key.min(127) as u8;
            let id = self.next_voice;
            self.next_voice = self.next_voice.wrapping_add(1);
            self.keyboard_voices.push(super::KeyboardVoice {
                channel,
                key,
                id,
                age: 0,
                held: true,
                token,
            });
            self.keyboard_events.push(notes::Event {
                levels: crate::NoteLevels {
                    channel: midi & 15,
                    ..Default::default()
                },
                voice: Some(id),
                ..notes::Event::on(channel, 0, key, f32::from(velocity) / 128.0)
            });
            self.sounding.push((channel, u16::from(key), u64::MAX));
            return;
        }
        if ch.sample.is_none() {
            return;
        }
        let (vel, pan) = (laws::velocity_gain(velocity), 0.0);
        let gain = ch.start_gain(vel, pan);
        let serial = ch.serial;
        // A realtime stretch copy made for this key plays as it is.
        let (buf, step) = match ch.keyed.iter().position(|k| k.0 == key) {
            Some(i) => ((i + 1) as u16, 1.0),
            None => (0, laws::playback_rate(key, 0)),
        };
        self.voices.push(Voice {
            playlist_track: None,
            activity_peak: 0.0,
            channel,
            pos: 0.0,
            step,
            cut: None,
            cut_phase: 0,
            delay_frames: 0,
            cut_after: None,
            release_at: None,
            vel,
            pan,
            gain,
            dest: gain,
            delta: (0.0, 0.0),
            ramp_left: 0,
            serial,
            live: Some(key),
            live_token: token,
            release: None,
            age: 0,
            off: None,
            shape: None,
            buf,
            key,
            slide: VoiceSlide::new(step, velocity, pan),
            colour: 0,
            via: None,
            origin: None,
        });
        self.sounding.push((channel, key, u64::MAX));
    }

    /// Release a live note with a short fade.
    pub fn note_off(&mut self, channel: usize, key: u16) {
        self.release_live_note(channel, key, None);
        if self.has_instrument(channel)
            && self
                .inst_offs
                .iter()
                .any(|o| o.1 == channel && u16::from(o.2) == key && o.4.is_none())
        {
            self.inst_live.push((channel, key.min(127) as u8, -1.0, 0));
        }
    }

    /// Release only the live note belonging to this input token.
    pub fn note_off_tagged(&mut self, channel: usize, key: u16, token: u64) {
        self.release_live_note(channel, key, Some(token));
    }

    fn release_live_note(&mut self, channel: usize, key: u16, token: Option<u64>) {
        let mut released = 0;
        for v in self.keyboard_voices.iter_mut().filter(|v| {
            v.channel == channel && u16::from(v.key) == key && v.held && v.token == token
        }) {
            v.held = false;
            released += 1;
            self.keyboard_events.push(notes::Event {
                voice: Some(v.id),
                ..notes::Event::off(channel, 0, v.key)
            });
        }
        let fade = (f64::from(self.rate) * RELEASE_SECONDS) as u32;
        let vol_env = self
            .channels
            .get(channel)
            .is_some_and(|c| c.vol_env.is_some());
        for v in &mut self.voices {
            if v.channel == channel
                && v.live == Some(key)
                && v.live_token == token
                && v.release.is_none()
                && v.off.is_none()
            {
                released += 1;
                if vol_env {
                    // The volume envelope's release ends the note.
                    v.off = Some(v.age);
                } else {
                    v.release = Some((fade.max(1), fade.max(1)));
                }
            }
        }
        // The sounding list has one entry per live note. Preserve entries belonging to other inputs.
        self.sounding.retain(|&(c, k, end)| {
            if released > 0 && c == channel && k == key && end == u64::MAX {
                released -= 1;
                false
            } else {
                true
            }
        });
    }

    pub fn sample_rate(&self) -> u32 {
        self.rate
    }

    /// Frames handed out so far in the current pass (the sample being heard; a looping engine starts again at 0).
    /// Paused, it stays where the channels are held.
    pub fn position(&self) -> u64 {
        if self.out_held {
            return self.out_frame;
        }
        self.out_frame + (self.out_pos / self.width()) as u64
    }

    /// The position being heard in ticks, with the fraction of the tick handed out so far.
    pub fn tick_position(&self) -> f64 {
        if self.out.is_empty() {
            return self.tick as f64;
        }
        if self.out_held {
            return self.out_tick;
        }
        self.out_tick + (self.out_pos / self.width()) as f64 / self.out_len as f64
    }

    /// The song's end in frames at the project tempo (voices may ring past it).
    pub fn length(&self) -> u64 {
        Clock::frame_of_tick(self.rate, self.ppq, self.tick_tempo(), self.end_tick)
    }

    /// Frames from where playback starts (`seek_tick`, `set_span`, `follow_markers`) to the song's end (voices may ring
    /// past it); a render that follows the markers counts the ticks it plays.
    pub fn frames_left(&self) -> u64 {
        let spans = self.spans.get(self.span_index..).unwrap_or(&[]);
        if spans.is_empty() {
            return self.length().saturating_sub(self.frame);
        }
        let ticks: u64 = spans
            .iter()
            .enumerate()
            .map(|(i, &(a, b))| {
                if i == 0 {
                    b.saturating_sub(self.tick.max(a))
                } else {
                    b - a
                }
            })
            .sum();
        let mut c = self.clock;
        let from = c.next_start();
        for _ in 0..ticks {
            c.advance();
        }
        c.next_start() - from
    }

    /// The tempo the ticks run at, in quarter notes a minute (`Project::tick_tempo`).
    pub(super) fn tick_tempo(&self) -> f64 {
        self.tempo * f64::from(self.steps) / 4.0
    }

    /// The tempo the clock runs the ticks at: `tick_tempo` with the nudge and Half speed.
    pub(super) fn clock_tempo(&self) -> f64 {
        let half = if self.halved { 0.5 } else { 1.0 };
        self.tick_tempo() * (1.0 + NUDGE * f64::from(self.nudged)) * half
    }

    /// The song's end in ticks.
    pub fn end_tick(&self) -> u64 {
        self.end_tick
    }

    /// True once all scheduled material has been started (voices may still ring): the loop point of a pattern.
    pub fn past_end(&self) -> bool {
        self.tick >= self.end_tick && self.next_trigger >= self.triggers.len()
    }

    /// True once playback is over and everything handed out (never while looping). A song ends by the tail rule: on
    /// the first quiet tick at or after its end. An engine that only plays live notes is over while it is silent and
    /// starts again with the next note; one kept awake (`set_awake`) is never over.
    pub fn finished(&self) -> bool {
        let drained = self.out_pos >= self.out.len();
        if self.live_only {
            if self.awake {
                return false;
            }
            // Quiet, not exact zeros: an effect's tail may never reach zero.
            let rest_silent = self.out[self.out_pos.min(self.out.len())..]
                .iter()
                .all(|&s| s.abs() < QUIET);
            return rest_silent
                && self.voices.is_empty()
                && self.inst_tail == 0
                && self.inst_live.is_empty()
                && self.keyboard_events.is_empty()
                && self.keyboard_voices.is_empty()
                && self.inst_later.is_empty()
                && self.inst_midi.is_empty()
                && !self.tap_clicks.sounding()
                && self.pdc.drain == 0;
        }
        // With delay compensation as many frames as the head skipped follow the song's end (the file keeps its length).
        let flushed = self.pdc.flush.is_none_or(|f| f == 0);
        !self.looping
            && !self.paused()
            && drained
            && self.tail_done
            && flushed
            && self.inst_live.is_empty()
            && self.keyboard_events.is_empty()
            && !self.tap_clicks.sounding()
    }

    /// Start playback in the tick that contains `frame` (at the project tempo; notes before that tick as `seek_tick`
    /// has them).
    pub fn seek(&mut self, frame: u64) {
        let (tick, _) = Clock::tick_of_frame(self.rate, self.ppq, self.tick_tempo(), frame);
        self.seek_tick(tick);
    }

    /// Start playback at tick `tick`: control points before it are applied, audio clips that are under way start on it
    /// from where their sample has got to. Notes before it are not triggered, except, with "Play truncated notes on
    /// transport" on (`set_truncated_on_transport`), those still going at it: they start afresh on it.
    pub fn seek_tick(&mut self, tick: u64) {
        self.seek_tick_inner(tick, false);
    }

    /// Restart the same song while retaining mixer and plugin tails already in the stream.
    pub fn restart_with_tails(&mut self, tick: u64, truncated: bool) {
        self.release_instruments();
        self.forget_voices();
        self.resume();
        self.set_truncated_on_transport(truncated);
        self.seek_tick_inner(tick, true);
        if tick > 0 {
            self.fade_in_channels();
        }
    }

    fn seek_tick_inner(&mut self, tick: u64, keep_tails: bool) {
        self.clock = Clock::at_tick(self.rate, self.ppq, self.tick_tempo(), tick);
        self.tick = tick;
        self.landed = true;
        self.pause_at = None;
        self.frame = self.clock.next_start();
        self.next_trigger = self.triggers.partition_point(|t| t.tick < tick);
        for t in &mut self.tracks {
            t.restore(true);
        }
        self.sync_controls(tick);
        let mut late = std::mem::take(&mut self.late);
        late.clear();
        self.fill_clips_under_way(&mut late, tick);
        if self.truncated_on_transport {
            self.fill_notes_under_way(&mut late, tick);
        }
        self.late = late;
        self.params.forget();
        self.out.clear();
        self.out_pos = 0;
        self.out_tick = tick as f64;
        self.out_frame = self.frame;
        self.out_held = false;
        self.tail_done = false;
        // Delay compensation starts afresh: empty pads, the head of the stream skipped again (spec:
        // audio/delay-compensation.md "Haze").
        if !keep_tails {
            self.pdc.restart();
            for t in &mut self.tracks {
                t.pad.clear();
                t.direct_pad.clear();
                for r in &mut t.routes {
                    r.pad.clear();
                }
                for fx in &mut t.effects {
                    fx.dry_pad.clear();
                    fx.key_pad.clear();
                    fx.main_pad.clear();
                }
            }
        }
    }
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Note/audio-clip triggers, voice state, clip shaping, and slide/release execution.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Trigger {
    pub(super) playlist_track: Option<u16>,
    /// Tick at which the note starts.
    pub(super) tick: u64,
    /// Fraction of the starting tick for an audio clip.
    pub(super) start_phase: u16,
    /// Tick the note or clip itself starts at (`tick` moves where it starts late, `Engine::clips_under_way`).
    pub(super) at: u64,
    pub(super) channel: usize,
    /// Key rate; the voice plays at the channel's current base rate times this.
    pub(super) rate: f64,
    /// Tick at which the voice is cut (end of an audio clip), if any.
    pub(super) cut: Option<u64>,
    /// Fraction of the cut tick for an audio clip.
    pub(super) cut_phase: u16,
    /// Velocity gain and note pan (âˆ’1..=1); the channel's volume and pan apply while it plays.
    pub(super) vel: f64,
    pub(super) pan: f64,
    /// Note key.
    pub(super) key: u16,
    /// The note's fine pitch in semitones (instrument channels get it as the note's tuning).
    pub(super) fine: f32,
    /// Tick at which the note is released; `None` = a step (length 0), which has no end of its own and is released
    /// with the song (spec: audio/song-structure.md, "A note").
    pub(super) end: Option<u64>,
    /// Note velocity byte (instrument channels get it as 0..=1).
    pub(super) velocity: u8,
    /// The note's own pan and mod X / Y as instruments get them.
    pub(super) levels: crate::NoteLevels,
    /// Sample position (source frames) the voice starts at.
    pub(super) from: f64,
    /// The same as a fraction of the sample (instrument channels: the sampler plugin starts there).
    pub(super) start: f32,
    /// An audio clip's trimmed end as a fraction of the sample (0 = none; instrument channels: the sampler plugin
    /// ends the voice there).
    pub(super) stop: f32,
    /// Which buffer of the channel it plays: 0 = the channel's sample, `k` = `keyed[k - 1]` (realtime stretch); with
    /// [`REVERSED`] set, `reversed[k - 1]`.
    pub(super) buf: u16,
    /// A reversed audio clip: `from`, `start` and `stop` count from the end of the sample (they are places in the
    /// reversed sample), which it plays backwards.
    pub(super) reverse: bool,
    /// An audio clip's fades, gain and late-start declick (`None` = plays as it is).
    pub(super) shape: Option<ClipShape>,
    /// A slide note: no sound of its own, it glides the channel's voices of its colour.
    pub(super) slide: bool,
    /// The note's colour group (0..=15).
    pub(super) colour: u8,
    /// The note's own portamento switch (spec: audio/note-rules.md, "A note's own portamento switch").
    pub(super) porta: bool,
    /// A note a layer handed on: the layer and the child's crossfade gain.
    pub(super) via: Option<Via>,
    /// The group it cuts and the group its voice belongs to as the note carries them from a layer (`None`: the
    /// channel's own).
    pub(super) cuts: Option<(u32, u32)>,
    /// A note the main swing can move (`None`: one it never moves).
    pub(super) swing: Option<Swung>,
}

/// What a scheduled note or audio clip is known by when an edited project's engine takes over during playback
/// (`Engine::continue_from`): its channel (a layer's child: the layer), its key, and the tick it starts at before swing.
pub(super) type Origin = (usize, u16, u64, u16);
pub(super) type ClipFades = (Option<(f32, f32)>, Option<(f32, f32)>);
pub(super) type InstrumentOff = (u64, usize, u8, Option<u32>, Option<Origin>, u16);

/// The nearest output frame within a tick. The clock determines the length of that tick at the current tempo.
pub(super) fn phase_frame(phase: u16, tick_frames: usize) -> usize {
    ((u64::from(phase) * tick_frames as u64 + 32768) / 65536) as usize
}

/// An instrument release that must run before its next audio block. Keys are already tuned for the instrument.
#[derive(Debug, Clone, Copy)]
pub(super) struct InstrumentRelease {
    pub(super) channel: usize,
    pub(super) key: u8,
    pub(super) action: ReleaseAction,
}

#[derive(Debug, Clone, Copy)]
pub(super) enum ReleaseAction {
    Off,
    Choke,
    VoiceChoke(u32),
    VoiceKill(u32),
    Reset,
}

impl Trigger {
    pub(super) fn origin(&self) -> Origin {
        (
            self.via.map_or(self.channel, |w| w.layer),
            self.key,
            self.swing.map_or(self.at, |s| s.base),
            self.start_phase,
        )
    }
}

/// What a note the main swing can move needs to be placed again when the swing changes while the song plays
/// (`Engine::set_swing`): where it starts without swing, its position in its pattern and its channel's share (spec:
/// audio/swing.md), the delay it has now, and how its end follows (`Swung::end`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Swung {
    pub(super) base: u64,
    pub(super) position: u32,
    pub(super) share: u16,
    pub(super) delay: u32,
    /// Its length without swing (0 = a step), whether "Truncate swing notes" keeps its end, and the tick its clip
    /// releases it at the latest.
    pub(super) len: u64,
    pub(super) keep_end: bool,
    pub(super) cap: Option<u64>,
}

impl Swung {
    /// The note's end when it starts at `tick`, as `push_note` gives it: with "Truncate swing notes" where it ends
    /// without swing, else its length after `tick`; never past the clip's cap, at least one tick long.
    pub(super) fn end(&self, tick: u64) -> Option<u64> {
        if self.len == 0 {
            return None;
        }
        let end = if self.keep_end {
            self.base + self.len
        } else {
            tick + self.len
        };
        Some(self.cap.map_or(end, |c| end.min(c)).max(tick + 1))
    }
}

/// The layer a voice's note came through, and the child's crossfade gain (1 without the crossfade) (spec:
/// audio/note-rules.md "Layer channels").
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Via {
    pub(super) layer: usize,
    pub(super) gain: f64,
}

/// What a layer adds to the levels of the voices its notes started (spec: audio/note-rules.md "Layer channels": the
/// final volume is multiplied by the layer's volume, its pan, pitch and mods add): its volume with the multiplier (0
/// when it is off), its pan with the offset, its pitch knob in cents, its mod X / mod Y.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct LayerAdds {
    pub(super) volume: f64,
    pub(super) pan: f64,
    pub(super) cents: f64,
    pub(super) mods: (f32, f32),
}

/// An audio clip's fades, gain and start declick on its voice's clock (spec: audio/audio-clips.md "Fades and clip
/// gain", "Starting inside a clip").
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ClipShape {
    /// Frames of the clip already past when the voice starts (playback started inside the clip).
    pub(super) since: u64,
    /// The clip's length in frames.
    pub(super) total: u64,
    pub(super) fade_in: u64,
    pub(super) fade_out: u64,
    pub(super) tension_in: f64,
    pub(super) tension_out: f64,
    pub(super) gain: f32,
    /// Index in the active arrangement, absent for a generic late-start shape.
    pub(super) clip: Option<usize>,
    pub(super) gain_from: f32,
    pub(super) gain_start: u64,
    pub(super) gain_frames: u64,
    /// Frames of the short fade a late start begins with (0 = none).
    pub(super) declick: u64,
}

impl ClipShape {
    pub(super) fn plain(total: u64) -> Self {
        Self {
            since: 0,
            total,
            fade_in: 0,
            fade_out: 0,
            tension_in: 0.0,
            tension_out: 0.0,
            gain: 1.0,
            clip: None,
            gain_from: 1.0,
            gain_start: 0,
            gain_frames: 0,
            declick: 0,
        }
    }

    pub(super) fn gain_at(&self, age: u64) -> f32 {
        if self.gain_frames == 0 {
            return self.gain;
        }
        let t =
            (age.saturating_sub(self.gain_start) as f64 / self.gain_frames as f64).min(1.0) as f32;
        self.gain_from + (self.gain - self.gain_from) * t
    }

    pub(super) fn ramp_gain(&mut self, age: u64, gain: f32, frames: u64) {
        self.gain_from = self.gain_at(age);
        self.gain = gain;
        self.gain_start = age;
        self.gain_frames = frames;
    }

    /// The gain `age` frames after the voice started.
    pub(super) fn at(&self, age: u64) -> f32 {
        let t = self.since + age;
        let mut g = f64::from(self.gain_at(age));
        if self.fade_in > 0 && t < self.fade_in {
            g *= model::fade_curve(t as f64 / self.fade_in as f64, self.tension_in);
        }
        if self.fade_out > 0 {
            let left = self.total.saturating_sub(t);
            if left < self.fade_out {
                g *= model::fade_curve(left as f64 / self.fade_out as f64, self.tension_out);
            }
        }
        if self.declick > 0 && age < self.declick {
            g *= model::fade_curve(age as f64 / self.declick as f64, 0.0);
        }
        g as f32
    }
}

/// Frames of the fade-in a late start inside an audio clip begins with (a Haze choice, spec:
/// audio/audio-clips.md "Starting inside a clip").
pub(super) const LATE_START_SECONDS: f64 = 0.005;

/// What an instrument channel's notes were last tuned with: the channel's shift (semitones), and per key the fine pitch
/// of the note last started there, its glide and the key the instrument was given for it; `keys` marks the keys
/// started on it. A change of the shift (the main pitch, the pitch knob, automation) retunes those keys, so sounding
/// notes follow it (spec: audio/voice-levels.md "The main pitch"). `moves`: the instrument ignores a note's tuning
/// (`Instrument::takes_tuning`), so a plugin channel's notes start on keys moved by their pitch's whole semitones and
/// are tuned only by what is left; their note offs go to the moved keys. `root_move`: an instrument that plays its
/// tuning as pitch bend (`Instrument::tunes_by_bend`) gets keys moved by the root note alone, as FL sends a VST
/// plugin its notes, and the bend carries the rest.
#[derive(Debug, Clone, Copy)]
pub(super) struct InstTuning {
    pub(super) shift: f32,
    pub(super) moves: bool,
    pub(super) root_move: Option<i32>,
    pub(super) fine: [f32; 128],
    pub(super) glide: [f32; 128],
    pub(super) sent: [u8; 128],
    pub(super) keys: u128,
}

impl Default for InstTuning {
    fn default() -> Self {
        InstTuning {
            shift: 0.0,
            moves: false,
            root_move: None,
            fine: [0.0; 128],
            glide: [0.0; 128],
            sent: std::array::from_fn(|k| k as u8),
            keys: 0,
        }
    }
}

impl InstTuning {
    /// The key the instrument was given for `key`'s latest note.
    pub(super) fn sent(&self, key: u8) -> u8 {
        self.sent[usize::from(key & 127)]
    }

    /// The tuning (semitones) of `key`'s latest note: the shift, its fine pitch and glide, less what its key moved.
    pub(super) fn tuning(&self, key: u8) -> f32 {
        let k = usize::from(key & 127);
        self.shift + self.fine[k] + self.glide[k] - (f32::from(self.sent[k]) - f32::from(key))
    }
}

/// An audio clip with a shape playing on an instrument channel: its voice, frames since the voice started, and the
/// gain the voice was last given (an instrument that takes voice gains; `None` before the first).
#[derive(Debug, Clone, Copy)]
pub(super) struct InstClip {
    pub(super) channel: usize,
    pub(super) voice: u32,
    pub(super) shape: ClipShape,
    pub(super) age: u64,
    pub(super) sent: Option<f32>,
}

/// An audio clip's fades (milliseconds, tension) and gain: the fades it plays (with automatic crossfades on, an edge
/// without its bit plays as the overlaps make it, `model::crossfade::playing`) and the gain the record stores.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ClipFx {
    pub(super) index: usize,
    pub(super) fade_in: (f32, f32),
    pub(super) fade_out: (f32, f32),
    pub(super) gain: f32,
}

impl ClipFx {
    pub(super) fn of(index: usize, c: &model::Clip, (fade_in, fade_out): ClipFades) -> ClipFx {
        ClipFx {
            index,
            fade_in: fade_in.unwrap_or((0.0, 0.0)),
            fade_out: fade_out.unwrap_or((0.0, 0.0)),
            gain: c.gain(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Voice {
    pub(super) playlist_track: Option<u16>,
    pub(super) activity_peak: f32,
    pub(super) channel: usize,
    pub(super) pos: f64,
    /// Key rate; times the channel's base rate (so pitch edits reach ringing voices).
    pub(super) step: f64,
    /// Tick at which the voice is cut (the end of an audio clip), if any.
    pub(super) cut: Option<u64>,
    pub(super) cut_phase: u16,
    /// Frames before the first sample and before a fractional cut in this tick.
    pub(super) delay_frames: usize,
    pub(super) cut_after: Option<usize>,
    /// Tick at which the note is released (the envelopes' release starts); `None` = released with the song.
    pub(super) release_at: Option<u64>,
    pub(super) vel: f64,
    pub(super) pan: f64,
    /// Gain applied at the end of the last span; ramps to the channel's current gain, so
    /// volume / pan edits reach ringing voices without clicks.
    pub(super) gain: (f32, f32),
    /// Gain the ramp is heading for, its per-frame step and the frames left.
    pub(super) dest: (f32, f32),
    pub(super) delta: (f32, f32),
    pub(super) ramp_left: u32,
    /// The channel's glide count when the voice started.
    pub(super) serial: u32,
    /// Key of a live note (`note_on`), which `note_off` releases.
    pub(super) live: Option<u16>,
    /// Input identity for independently held live notes, when supplied by the caller.
    pub(super) live_token: Option<u64>,
    /// Release fade after a live note off: (frames left, fade length).
    pub(super) release: Option<(u32, u32)>,
    /// Frames played so far, and the age at which the note ended (the channel envelopes' clock).
    pub(super) age: u64,
    pub(super) off: Option<u64>,
    /// An audio clip's fades and gain.
    pub(super) shape: Option<ClipShape>,
    /// The channel buffer it plays (`Trigger::buf`).
    pub(super) buf: u16,
    /// Its note's key, and where slide notes have moved it.
    pub(super) key: u16,
    pub(super) slide: VoiceSlide,
    /// Its note's colour group: slide notes of that colour move it.
    pub(super) colour: u8,
    /// The layer its note came through.
    pub(super) via: Option<Via>,
    /// The note or audio clip that started it (`None`: a live note).
    pub(super) origin: Option<Origin>,
}

/// A keyboard voice on a hosted instrument, including one-shot voices whose key was released.
#[derive(Clone, Copy)]
pub(super) struct KeyboardVoice {
    pub(super) channel: usize,
    pub(super) key: u8,
    pub(super) id: u32,
    pub(super) age: u64,
    pub(super) held: bool,
    pub(super) token: Option<u64>,
}

/// A voice's levels as slide notes move them (spec: audio/song-structure.md "Slide notes", audio/note-rules.md
/// "Glides"): the pitch moved in cents, the velocity byte and the note pan, singles that each tick of a glide adds its
/// step to; the key rate the voice started with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct VoiceSlide {
    pub(super) cents: f32,
    pub(super) velocity: f32,
    pub(super) pan: f32,
    pub(super) rate: f64,
    /// Steps per tick of a glide under way, and the steps left.
    pub(super) step: (f32, f32, f32),
    pub(super) left: u32,
}

impl VoiceSlide {
    pub(super) fn new(rate: f64, velocity: u8, pan: f64) -> Self {
        VoiceSlide {
            cents: 0.0,
            velocity: f32::from(velocity),
            pan: pan as f32,
            rate,
            step: (0.0, 0.0, 0.0),
            left: 0,
        }
    }
}

/// Release fade of a live note (a Haze choice, spec: ui/typing-keyboard.md open questions).
pub(super) const RELEASE_SECONDS: f64 = 0.015;
/// Maximum duration of a released keyboard preview, in seconds.
pub(super) const KEYBOARD_PREVIEW_LIMIT_SECONDS: u64 = 10;

impl Engine {
    /// Audio clips that started before `tick` and are not over at it, moved to `tick` with their sample position
    /// advanced by the time since their start; a clip whose sample has run out by then stays silent (spec:
    /// audio/audio-clips.md, "Starting inside a clip"). Notes of pattern clips are not started late.
    pub(super) fn fill_clips_under_way(&self, out: &mut Vec<Trigger>, tick: u64) {
        if !self.has_audio_clips {
            return;
        }
        let frame = |t: u64| Clock::frame_of_tick(self.rate, self.ppq, self.tick_tempo(), t);
        let phased = |t: u64, p| {
            frame(t) + phase_frame(p, frame(t + 1).saturating_sub(frame(t)) as usize) as u64
        };
        let at = frame(tick);
        for t in self.triggers[..self.next_trigger].iter().filter(|t| {
            t.cut
                .is_some_and(|c| c > tick || (c == tick && t.cut_phase > 0))
        }) {
            let Some(ch) = self.channels.get(t.channel) else {
                continue;
            };
            let Some(frames) = ch.frames(t.buf) else {
                continue;
            };
            let frames = frames as f64;
            let since = at.saturating_sub(phased(t.tick, t.start_phase));
            let seek_rate = if ch.seek_pitch {
                t.rate * ch.base_rate
            } else {
                ch.src_ratio
            };
            let from = t.from + since as f64 * seek_rate;
            let total = t.cut.map_or(u64::MAX, |c| {
                phased(c, t.cut_phase).saturating_sub(phased(t.tick, t.start_phase))
            });
            let declick = (LATE_START_SECONDS * f64::from(self.rate)).round() as u64;
            let shape = Some(ClipShape {
                since,
                declick,
                ..t.shape.unwrap_or_else(|| ClipShape::plain(total))
            });
            if from < frames {
                out.push(Trigger {
                    tick,
                    from,
                    start: (from / frames) as f32,
                    shape,
                    ..*t
                });
            }
        }
    }

    pub(super) fn fill_notes_under_way(&self, out: &mut Vec<Trigger>, tick: u64) {
        let base = out.len();
        for t in &self.triggers[..self.next_trigger] {
            if t.cut.is_some() || t.slide || t.end.is_none_or(|e| e <= tick) {
                continue;
            }
            // Deduplicate only within the notes appended after `base` (leaving audio clips intact).
            let mut i = base;
            while i < out.len() {
                if out[i].channel == t.channel && out[i].key == t.key && out[i].end == t.end {
                    out.remove(i);
                } else {
                    i += 1;
                }
            }
            out.push(Trigger { tick, ..*t });
        }
    }

    pub(super) fn clips_under_way(&self, tick: u64) -> Vec<Trigger> {
        let mut out = Vec::new();
        self.fill_clips_under_way(&mut out, tick);
        out
    }

    /// What the engine itself played into each track this tick (sampler voices, the metronome's clicks) waits in the
    /// track's pad for the latest path into it (spec: audio/delay-compensation.md "Pads").
    pub(super) fn pad_voices(&mut self, len: usize) {
        for (b, t) in self.bus.iter_mut().zip(&mut self.tracks) {
            t.pad.run(&mut b[..len * 2]);
        }
    }

    /// Releases what ends on `tick`: notes whose length is over and audio clips whose end has come; with `song_end`
    /// (one tick before the song's end) every note still sounding. Audio clips are not released early: they end at
    /// their own end, which is never after the song's (spec: audio/timing.md, audio/audio-clips.md "The end of the song").
    pub(super) fn release_notes(&mut self, tick: u64, song_end: bool) {
        // Audio clips end at their cut.
        let tick_frames = self.clock.next_start().saturating_sub(self.clock.start()) as usize;
        self.voices.retain_mut(|v| match v.cut {
            Some(c) if c < tick => false,
            Some(c) if c == tick && v.cut_phase == 0 => false,
            Some(c) if c == tick => {
                v.cut_after = Some(phase_frame(v.cut_phase, tick_frames));
                true
            }
            _ => true,
        });
        for v in &mut self.voices {
            if v.live.is_some() || v.off.is_some() {
                continue;
            }
            let due = (song_end && v.cut.is_none()) || v.release_at.is_some_and(|r| r <= tick);
            // A note's end only matters with the volume envelope on: otherwise the sampler plays on (measured).
            if due && self.channels[v.channel].vol_env.is_some() {
                v.off = Some(v.age);
            }
        }
        // Instrument notes: their note offs and chokes, all of them at the song's end.
        let mut i = 0;
        while i < self.inst_offs.len() {
            let (end, ch, key, voice, _, phase) = self.inst_offs[i];
            if end <= tick || (song_end && voice.is_none()) {
                let off = if end == tick {
                    phase_frame(phase, tick_frames) as u32
                } else {
                    0
                };
                self.inst_events.push(match voice {
                    Some(v) => notes::Event {
                        voice: Some(v),
                        ..notes::Event::choke(ch, off, key)
                    },
                    None => notes::Event::off(ch, off, key),
                });
                self.inst_offs.swap_remove(i);
            } else {
                i += 1;
            }
        }
        // Steps (length 0) have no end of their own: with the notes whose offs are pending, every note an instrument
        // still holds is released with the song (spec: audio/song-structure.md "A note").
        if song_end {
            for (c, v) in self.note_voices.iter().enumerate() {
                self.inst_events
                    .extend(v.ending_keys().map(|key| notes::Event::off(c, 0, key)));
            }
        }
        self.sounding
            .retain(|&(_, _, end)| end == u64::MAX || (end > tick && !song_end));
    }

    /// A looping playback's pass is over: the steps (notes of length 0, which have no end of their own) that hosted
    /// instruments still hold get their note offs, before the next pass starts its notes. A looping pattern never
    /// reaches the song's end, so without this every step would sound on, and pile up voices, for as long as it
    /// plays (issue #507; spec: audio/song-structure.md "A note": a step is released when the song is).
    pub(super) fn release_steps(&mut self) {
        for (c, v) in self.note_voices.iter().enumerate() {
            let mono = self.channels.get(c).is_some_and(|ch| ch.rules.mono);
            self.inst_events
                .extend(v.step_keys(mono).map(|key| notes::Event::off(c, 0, key)));
        }
    }

    /// Triggers the notes that start on `tick`.
    pub(super) fn start_notes(&mut self, tick: u64) {
        // A plain step lights its key for one step; it sounds on until the song's end (`release_notes`).
        let step = u64::from(self.ppq / 4).max(1);
        let mut late = std::mem::take(&mut self.late);
        for t in late.drain(..) {
            if t.tick != tick {
                continue;
            }
            // A layer's note under way where playback starts goes through the layer, as at its own start.
            if self.channels[t.channel].layer.is_some() {
                self.hand_on(t, step);
            } else {
                self.start_trigger(t, step);
            }
        }
        self.late = late;
        let mut slides = std::mem::take(&mut self.slide_scratch);
        while let Some(t) = self.triggers.get(self.next_trigger).copied() {
            if t.tick > tick {
                break;
            }
            self.next_trigger += 1;
            if t.tick < tick {
                continue;
            }
            if t.slide {
                slides.push(t);
            } else if self.channels[t.channel].layer.is_some() {
                self.hand_on(t, step);
            } else {
                self.start_trigger(t, step);
            }
        }
        // Slide notes take effect after the tick's note starts (spec: audio/timing.md "What a tick does").
        for t in slides.drain(..) {
            self.start_slide(t);
        }
        self.slide_scratch = slides;
        self.step_slides();
    }

    /// A slide note (spec: audio/song-structure.md "Slide notes"): it makes no sound. Every voice of its channel that
    /// is not fading out, released voices and voices started on this tick included, glides by `slide key - the pitch of
    /// the highest held voice` and to the slide note's velocity and pan, in `n + 1` steps over its length `n` in ticks,
    /// the first at once; a glide under way is replaced from where it is. A voice whose note has not ended counts as
    /// held (a voice without the volume envelope never ends its note). Without a held voice nothing moves. On a hosted
    /// instrument the note rules glide the pitch.
    ///
    /// A slide note on a layer moves the voices the layer's notes started, on all its children; a slide note on a
    /// child does not move those (spec: audio/note-rules.md "Layer channels").
    pub(super) fn start_slide(&mut self, t: Trigger) {
        let n = t
            .end
            .map_or(0, |e| e.saturating_sub(t.tick))
            .min(u64::from(u32::MAX - 1)) as u32;
        let key = t.key.min(127) as u8;
        let is_layer = self.channels[t.channel].layer.is_some();
        if let Some(layer) = &self.channels[t.channel].layer {
            for (i, &c) in layer.children.iter().enumerate() {
                let hosted = self
                    .channels
                    .get(c)
                    .is_some_and(|ch| ch.plugin && ch.instrument.0.is_some());
                if hosted && !layer.children[..i].contains(&c) {
                    let slide = notes::Event::slide(c, 0, key, n);
                    self.inst_events.push(notes::Event {
                        layer: Some(t.channel),
                        colour: t.colour,
                        ..slide
                    });
                }
            }
        } else if self.channels[t.channel].plugin {
            if self.channels[t.channel].instrument.0.is_some() {
                self.inst_events.push(notes::Event {
                    colour: t.colour,
                    ..notes::Event::slide(t.channel, 0, key, n)
                });
            }
            return;
        }
        let own = |v: &Voice| {
            if is_layer {
                v.via.is_some_and(|w| w.layer == t.channel)
            } else {
                v.channel == t.channel && v.via.is_none()
            }
        };
        let moves =
            |v: &Voice| own(v) && v.colour == t.colour && v.cut.is_none() && v.release.is_none();
        let top = self
            .voices
            .iter()
            .filter(|v| moves(v) && v.off.is_none())
            .map(|v| f32::from(v.key) * 100.0 + v.slide.cents)
            .reduce(f32::max);
        let Some(top) = top else { return };
        let by = f32::from(t.key) * 100.0 - top;
        let steps = (n + 1) as f32;
        let (velocity, pan) = (f32::from(t.velocity), t.pan as f32);
        for v in self.voices.iter_mut().filter(|v| moves(v)) {
            let s = &mut v.slide;
            let d = |to: f32, own: f32| if to == own { 0.0 } else { (to - own) / steps };
            s.step = (
                if by == 0.0 { 0.0 } else { by / steps },
                d(velocity, s.velocity),
                d(pan, s.pan),
            );
            s.left = n + 1;
        }
    }

    /// One step of every voice's slide glide (spec: audio/note-rules.md "Glides": each level adds its step, the target
    /// is reached by the additions, not set). The pitch moves the voice's key rate, the velocity byte its velocity
    /// level (linearly, then the velocity law), the pan its note pan.
    pub(super) fn step_slides(&mut self) {
        for v in &mut self.voices {
            let s = &mut v.slide;
            if s.left == 0 {
                continue;
            }
            s.left -= 1;
            let (dc, dv, dp) = s.step;
            if dc != 0.0 {
                s.cents += dc;
                v.step = s.rate * laws::cents_rate(f64::from(s.cents));
            }
            if dv != 0.0 {
                s.velocity += dv;
                v.vel = laws::volume_curve(f64::from(s.velocity.max(0.0)) / 100.0);
            }
            if dp != 0.0 {
                s.pan += dp;
                v.pan = f64::from(s.pan);
            }
        }
    }

    /// Starts one note or audio clip: a voice of the engine's sampler, or a note at the channel's instrument.
    pub(super) fn start_trigger(&mut self, t: Trigger, step: u64) {
        // A channel that is off starts no notes (`switch_channel`); an audio clip starts, silenced by its level.
        if !self.channels[t.channel].enabled && t.cut.is_none() {
            return;
        }
        self.sounding
            .push((t.channel, t.key, t.end.unwrap_or(t.tick + step)));
        if self.channels[t.channel].plugin {
            if self.channels[t.channel].instrument.0.is_some() {
                self.instrument_playlist_tracks[t.channel] = t.playlist_track;
                self.channels[t.channel].via = t.via;
                let k = t.key.min(127) as u8;
                // An audio clip's voice gets a name: its gains and its end reach it alone, while another clip of the
                // channel plays on the same key (spec: audio/audio-clips.md "Automatic crossfades").
                let voice = (t.cut.is_some() || t.shape.is_some()).then(|| {
                    let v = self.next_voice;
                    self.next_voice = v.wrapping_add(1);
                    v
                });
                let offset = if t.tick == t.at {
                    phase_frame(
                        t.start_phase,
                        self.clock.next_start().saturating_sub(self.clock.start()) as usize,
                    ) as u32
                } else {
                    0
                };
                self.inst_events.push(notes::Event {
                    ch: t.channel,
                    off: offset,
                    key: k,
                    vel: f32::from(t.velocity) / 128.0,
                    start: t.start,
                    end: t.stop,
                    fine: t.fine,
                    long: t.end.is_some(),
                    glide: 0,
                    // A hosted plugin gets the note on the MIDI channel of its colour group, as FL sends it (measured on
                    // FL 12.5.1: notes of colours 1, 2, 13 and 14 reached a VST 2 plugin on those channels).
                    levels: crate::NoteLevels {
                        channel: t.colour & 15,
                        ..t.levels
                    },
                    cuts: t.cuts,
                    layer: t.via.map(|w| w.layer),
                    porta: t.porta,
                    voice,
                    colour: t.colour,
                });
                if let (Some(shape), Some(voice)) = (t.shape, voice) {
                    self.inst_shapes.push(InstClip {
                        channel: t.channel,
                        voice,
                        shape,
                        age: 0,
                        sent: None,
                    });
                }
                // An audio clip ends at its cut (spec: plugins/lemon-sampler.md Â§7), or by itself at its end frame
                // on an instrument that ends it there (spec: audio/audio-clips.md "What a clip plays"): that one is
                // choked on the song's last tick if it still sounds then ("The end of the song"), and when it is looped
                // or the song ends otherwise, as every clip is. Notes end with a note off.
                let inst = self.channels[t.channel].instrument.0.as_ref();
                let ends = t.stop > 0.0
                    && inst
                        .and_then(|i| {
                            lock_busy(i, &mut self.busy_until, self.busy_wait, self.exporting)
                        })
                        .is_some_and(|i| i.voice_ends());
                match t.cut {
                    Some(_) if ends => {
                        let song = !self.looping && !self.live_only && self.end_tick > t.tick;
                        self.inst_offs.push((
                            if song { self.end_tick } else { u64::MAX },
                            t.channel,
                            k,
                            voice,
                            Some(t.origin()),
                            0,
                        ));
                    }
                    Some(c) => {
                        self.inst_offs
                            .push((c, t.channel, k, voice, Some(t.origin()), t.cut_phase))
                    }
                    // A step has no end of its own: released with the song (`release_notes`).
                    None => {
                        if let Some(end) = t.end {
                            self.inst_offs.push((
                                end,
                                t.channel,
                                k,
                                None,
                                Some(t.origin()),
                                t.cut_phase,
                            ));
                        }
                    }
                }
            }
            return;
        }
        let layer = t
            .via
            .and_then(|w| self.channels.get(w.layer).map(|l| (l.layer_adds(), w.gain)));
        let gain = self.channels[t.channel].start_gain_via(t.vel, t.pan, layer);
        let serial = self.channels[t.channel].serial;
        self.voices.push(Voice {
            playlist_track: t.playlist_track,
            activity_peak: 0.0,
            channel: t.channel,
            pos: t.from,
            step: t.rate,
            cut: t.cut,
            cut_phase: t.cut_phase,
            delay_frames: if t.tick == t.at {
                phase_frame(
                    t.start_phase,
                    self.clock.next_start().saturating_sub(self.clock.start()) as usize,
                )
            } else {
                0
            },
            cut_after: None,
            release_at: t.end,
            vel: t.vel,
            pan: t.pan,
            gain,
            dest: gain,
            delta: (0.0, 0.0),
            ramp_left: 0,
            serial,
            live: None,
            live_token: None,
            release: None,
            age: 0,
            off: None,
            shape: t.shape,
            buf: t.buf,
            key: t.key,
            slide: VoiceSlide::new(t.rate, t.velocity, t.pan),
            colour: t.colour,
            via: t.via,
            origin: Some(t.origin()),
        });
    }

    /// A note on a layer channel (spec: audio/note-rules.md "Layer channels"). It makes no voice of its own: its cut
    /// group acts with the layer's own numbers (by the rule for channels whose voices are not one-shot voices), then
    /// the note goes to the children the layer's mode picks, in the order of the list. A child whose voices are
    /// one-shot voices and that has a group set writes its own numbers into the note, for itself and the children
    /// after it, and with each child the note's cut acts again. Each child plays the note as its own (its mono,
    /// portamento and voice limit apply), with the layer's levels added to its voice's and the crossfade gain on the
    /// volume. A child that is switched off is passed over; so is a child that is itself a layer (a Haze
    /// choice: layers among a layer's children are not covered).
    pub(super) fn hand_on(&mut self, t: Trigger, step: u64) {
        let rng = &mut self.rng;
        let Some(layer) = self.channels[t.channel].layer.as_mut() else {
            return;
        };
        let picked: Vec<(usize, f64)> = layer
            .places(rng)
            .map(|i| (layer.children[i], layer.gain(i)))
            .collect();
        let r = self.channels[t.channel].rules;
        let mut cuts = (
            r.cut,
            notes::voice_group(&r, r.cut, r.cut_by, t.end.is_some()),
        );
        if cuts.0 > 0 {
            self.inst_events
                .push(notes::Event::cut(t.channel, 0, cuts.0));
        }
        self.sounding
            .push((t.channel, t.key, t.end.unwrap_or(t.tick + step)));
        let adds = self.channels[t.channel].layer_adds();
        for (child, gain) in picked {
            let Some(ch) = self
                .channels
                .get(child)
                .filter(|ch| ch.enabled && ch.layer.is_none())
            else {
                continue;
            };
            let r = ch.rules;
            if r.one_shot && (r.cut > 0 || r.cut_by > 0) {
                cuts = (r.cut, r.cut_by);
            }
            if ch.played().is_none() && !ch.plugin {
                continue;
            }
            // A hosted instrument hears the layer's pitch as part of the note's tuning (the engine's voices follow
            // the layer's pitch while they sound).
            let mut c = Trigger {
                channel: child,
                via: Some(Via {
                    layer: t.channel,
                    gain,
                }),
                cuts: Some(cuts),
                fine: t.fine + (adds.cents / 100.0) as f32,
                ..t
            };
            if ch.realtime.is_some()
                && let Some(i) = ch.keyed.iter().position(|k| k.0 == t.key)
            {
                (c.buf, c.rate) = ((i + 1) as u16, 1.0);
            }
            self.start_trigger(c, step);
        }
    }
}

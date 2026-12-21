// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Tick-based playback engine: schedules notes from patterns / playlist clips on the sequencer's tick clock, plays
//! sampler and audio-clip channels, and sums them through the mixer routing graph. Everything that is scheduled
//! happens at a tick's start; the engine renders whole ticks and hands them out in the block sizes the caller asks
//! for. Live playback interpolates the sampler kernel; exports evaluate it exactly.
//!
// spec: audio/timing.md (tick clock, what a tick does, the song's end, the tail), audio/swing.md,
//       audio/song-structure.md, audio/implementing.md ("Playing live"), audio/sampler-playback.md,
//       audio/gain-laws.md, flp/events/playlist.md (clips), flp/events/patterns.md (notes),
//       flp/events/mixer.md (routing), audio/pattern-controls.md (repeat, control points),
//       audio/channel-envelopes.md (volume and pitch envelopes), audio/time-stretch.md

mod routing;
mod device;
mod buffers;
mod instruments;
mod lifecycle;
mod mixer;
mod builder;
mod slots;
mod voices;
mod transport;
pub use device::{input_channels, DeviceInput};
use device::DeviceIo;
use buffers::TrackCapture;
use instruments::{lock_busy, InstCx};
use voices::{render_voice, Resampling};
use routing::{input, input_at, processing_order, Route};

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use model::target::Target;
use model::{ChannelKind, ClipSource, ControlPoint, Project};

use crate::clock::Clock;
use dsp::glide::Glide;
use crate::effects::Effect;
use crate::envelope;
use crate::instrument::{MixerMidi, RenderMode, SharedInstrument, Slot, TransportInfo};
use crossbeam_queue::ArrayQueue;
use crate::laws;
use crate::sample::{Sample, SampleLibrary};

pub mod auto_bypass;
mod controllers;
mod layers;
mod marks;
mod notes;
mod param_auto;
mod multicore;
mod wave_history;
pub use multicore::LoadGate;
mod pdc;
mod rec;
pub use layers::Mt19937;
pub use param_auto::PARAM_STEP;
pub use rec::{Point as RecordPoint, RecordTap};

/// What to play.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayMode {
    /// The active arrangement's explicit clips. An empty playlist plays no notes or control points.
    Song,
    /// One pattern (1-based), from its start.
    Pattern(u16),
}

/// How much a nudge of the Tempo tapper speeds playback up or slows it down (spec: ui/tempo-tapper.md §6: about 2 %).
const NUDGE: f64 = 0.02;

/// The metronome's regions for `mode` (`Engine::click_bars`): the arrangement's markers in song mode, and the
/// pattern's own markers in pattern mode. A region's
/// beat is its bar over its numerator: `PPQ * 4 / denominator` ticks, one step-per-beat for the project's bar.
fn click_bars(project: &Project, mode: PlayMode) -> Vec<(u64, u32, u16)> {
    let markers = match mode {
        PlayMode::Song => project.arrangement().map_or(&[][..], |a| &a.markers),
        PlayMode::Pattern(n) => project.pattern(n).map_or(&[][..], |p| &p.markers),
    };
    let beats = |sig: (u16, u16)| sig.0.max(1);
    project
        .marker_bars(markers)
        .into_iter()
        .map(|(start, bar, sig)| (u64::from(start), (bar / u32::from(beats(sig))).max(1), beats(sig)))
        .collect()
}

/// The spans of ticks a whole-song render of a song ending at `end` plays, in order (`Engine::follow_markers`; spec:
/// audio/song-structure.md "Time markers"): from the Start marker (or 0), broken at skip markers.
pub fn rendered_spans(markers: &[model::TimeMarker], end: u64) -> Vec<(u64, u64)> {
    let m = marks::Marks::new(markers);
    let start = m.start().filter(|&s| s < end).unwrap_or(0);
    m.rendered(start, end)
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Trigger {
    playlist_track: Option<u16>,
    /// Tick at which the note starts.
    tick: u64,
    /// Fraction of the starting tick for an audio clip.
    start_phase: u16,
    /// Tick the note or clip itself starts at (`tick` moves where it starts late, `Engine::clips_under_way`).
    at: u64,
    channel: usize,
    /// Key rate; the voice plays at the channel's current base rate times this.
    rate: f64,
    /// Tick at which the voice is cut (end of an audio clip), if any.
    cut: Option<u64>,
    /// Fraction of the cut tick for an audio clip.
    cut_phase: u16,
    /// Velocity gain and note pan (âˆ’1..=1); the channel's volume and pan apply while it plays.
    vel: f64,
    pan: f64,
    /// Note key.
    key: u16,
    /// The note's fine pitch in semitones (instrument channels get it as the note's tuning).
    fine: f32,
    /// Tick at which the note is released; `None` = a step (length 0), which has no end of its own and is released
    /// with the song (spec: audio/song-structure.md, "A note").
    end: Option<u64>,
    /// Note velocity byte (instrument channels get it as 0..=1).
    velocity: u8,
    /// The note's own pan and mod X / Y as instruments get them.
    levels: crate::NoteLevels,
    /// Sample position (source frames) the voice starts at.
    from: f64,
    /// The same as a fraction of the sample (instrument channels: the sampler plugin starts there).
    start: f32,
    /// An audio clip's trimmed end as a fraction of the sample (0 = none; instrument channels: the sampler plugin
    /// ends the voice there).
    stop: f32,
    /// Which buffer of the channel it plays: 0 = the channel's sample, `k` = `keyed[k - 1]` (realtime stretch); with
    /// [`REVERSED`] set, `reversed[k - 1]`.
    buf: u16,
    /// A reversed audio clip: `from`, `start` and `stop` count from the end of the sample (they are places in the
    /// reversed sample), which it plays backwards.
    reverse: bool,
    /// An audio clip's fades, gain and late-start declick (`None` = plays as it is).
    shape: Option<ClipShape>,
    /// A slide note: no sound of its own, it glides the channel's voices of its colour.
    slide: bool,
    /// The note's colour group (0..=15).
    colour: u8,
    /// The note's own portamento switch (spec: audio/note-rules.md, "A note's own portamento switch").
    porta: bool,
    /// A note a layer handed on: the layer and the child's crossfade gain.
    via: Option<Via>,
    /// The group it cuts and the group its voice belongs to as the note carries them from a layer (`None`: the
    /// channel's own).
    cuts: Option<(u32, u32)>,
    /// A note the main swing can move (`None`: one it never moves).
    swing: Option<Swung>,
}

/// What a scheduled note or audio clip is known by when an edited project's engine takes over during playback
/// (`Engine::continue_from`): its channel (a layer's child: the layer), its key, and the tick it starts at before swing.
type Origin = (usize, u16, u64, u16);
type ClipFades = (Option<(f32, f32)>, Option<(f32, f32)>);
type InstrumentOff = (u64, usize, u8, Option<u32>, Option<Origin>, u16);

/// The nearest output frame within a tick. The clock determines the length of that tick at the current tempo.
fn phase_frame(phase: u16, tick_frames: usize) -> usize {
    ((u64::from(phase) * tick_frames as u64 + 32768) / 65536) as usize
}

/// An instrument release that must run before its next audio block. Keys are already tuned for the instrument.
#[derive(Debug, Clone, Copy)]
struct InstrumentRelease {
    channel: usize,
    key: u8,
    action: ReleaseAction,
}

#[derive(Debug, Clone, Copy)]
enum ReleaseAction {
    Off,
    Choke,
    VoiceChoke(u32),
    VoiceKill(u32),
    Reset,
}

impl Trigger {
    fn origin(&self) -> Origin {
        (self.via.map_or(self.channel, |w| w.layer), self.key, self.swing.map_or(self.at, |s| s.base), self.start_phase)
    }
}

/// What a note the main swing can move needs to be placed again when the swing changes while the song plays
/// (`Engine::set_swing`): where it starts without swing, its position in its pattern and its channel's share (spec:
/// audio/swing.md), the delay it has now, and how its end follows (`Swung::end`).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Swung {
    base: u64,
    position: u32,
    share: u16,
    delay: u32,
    /// Its length without swing (0 = a step), whether "Truncate swing notes" keeps its end, and the tick its clip
    /// releases it at the latest.
    len: u64,
    keep_end: bool,
    cap: Option<u64>,
}

impl Swung {
    /// The note's end when it starts at `tick`, as `push_note` gives it: with "Truncate swing notes" where it ends
    /// without swing, else its length after `tick`; never past the clip's cap, at least one tick long.
    fn end(&self, tick: u64) -> Option<u64> {
        if self.len == 0 {
            return None;
        }
        let end = if self.keep_end { self.base + self.len } else { tick + self.len };
        Some(self.cap.map_or(end, |c| end.min(c)).max(tick + 1))
    }
}

/// The layer a voice's note came through, and the child's crossfade gain (1 without the crossfade) (spec:
/// audio/note-rules.md "Layer channels").
#[derive(Debug, Clone, Copy, PartialEq)]
struct Via {
    layer: usize,
    gain: f64,
}

/// What a layer adds to the levels of the voices its notes started (spec: audio/note-rules.md "Layer channels": the
/// final volume is multiplied by the layer's volume, its pan, pitch and mods add): its volume with the multiplier (0
/// when it is off), its pan with the offset, its pitch knob in cents, its mod X / mod Y.
#[derive(Debug, Clone, Copy, PartialEq)]
struct LayerAdds {
    volume: f64,
    pan: f64,
    cents: f64,
    mods: (f32, f32),
}

/// An audio clip's fades, gain and start declick on its voice's clock (spec: audio/audio-clips.md "Fades and clip
/// gain", "Starting inside a clip").
#[derive(Debug, Clone, Copy, PartialEq)]
struct ClipShape {
    /// Frames of the clip already past when the voice starts (playback started inside the clip).
    since: u64,
    /// The clip's length in frames.
    total: u64,
    fade_in: u64,
    fade_out: u64,
    tension_in: f64,
    tension_out: f64,
    gain: f32,
    /// Index in the active arrangement, absent for a generic late-start shape.
    clip: Option<usize>,
    gain_from: f32,
    gain_start: u64,
    gain_frames: u64,
    /// Frames of the short fade a late start begins with (0 = none).
    declick: u64,
}

impl ClipShape {
    fn plain(total: u64) -> Self {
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

    fn gain_at(&self, age: u64) -> f32 {
        if self.gain_frames == 0 {
            return self.gain;
        }
        let t = (age.saturating_sub(self.gain_start) as f64 / self.gain_frames as f64).min(1.0) as f32;
        self.gain_from + (self.gain - self.gain_from) * t
    }

    fn ramp_gain(&mut self, age: u64, gain: f32, frames: u64) {
        self.gain_from = self.gain_at(age);
        self.gain = gain;
        self.gain_start = age;
        self.gain_frames = frames;
    }

    /// The gain `age` frames after the voice started.
    fn at(&self, age: u64) -> f32 {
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
const LATE_START_SECONDS: f64 = 0.005;

/// What an instrument channel's notes were last tuned with: the channel's shift (semitones), and per key the fine pitch
/// of the note last started there, its glide and the key the instrument was given for it; `keys` marks the keys
/// started on it. A change of the shift (the main pitch, the pitch knob, automation) retunes those keys, so sounding
/// notes follow it (spec: audio/voice-levels.md "The main pitch"). `moves`: the instrument ignores a note's tuning
/// (`Instrument::takes_tuning`), so a plugin channel's notes start on keys moved by their pitch's whole semitones and
/// are tuned only by what is left; their note offs go to the moved keys. `root_move`: an instrument that plays its
/// tuning as pitch bend (`Instrument::tunes_by_bend`) gets keys moved by the root note alone, as FL sends a VST
/// plugin its notes, and the bend carries the rest.
#[derive(Debug, Clone, Copy)]
struct InstTuning {
    shift: f32,
    moves: bool,
    root_move: Option<i32>,
    fine: [f32; 128],
    glide: [f32; 128],
    sent: [u8; 128],
    keys: u128,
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
    fn sent(&self, key: u8) -> u8 {
        self.sent[usize::from(key & 127)]
    }

    /// The tuning (semitones) of `key`'s latest note: the shift, its fine pitch and glide, less what its key moved.
    fn tuning(&self, key: u8) -> f32 {
        let k = usize::from(key & 127);
        self.shift + self.fine[k] + self.glide[k] - (f32::from(self.sent[k]) - f32::from(key))
    }
}

/// An audio clip with a shape playing on an instrument channel: its voice, frames since the voice started, and the
/// gain the voice was last given (an instrument that takes voice gains; `None` before the first).
#[derive(Debug, Clone, Copy)]
struct InstClip {
    channel: usize,
    voice: u32,
    shape: ClipShape,
    age: u64,
    sent: Option<f32>,
}

/// An audio clip's fades (milliseconds, tension) and gain: the fades it plays (with automatic crossfades on, an edge
/// without its bit plays as the overlaps make it, `model::crossfade::playing`) and the gain the record stores.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ClipFx {
    index: usize,
    fade_in: (f32, f32),
    fade_out: (f32, f32),
    gain: f32,
}

impl ClipFx {
    fn of(index: usize, c: &model::Clip, (fade_in, fade_out): ClipFades) -> ClipFx {
        ClipFx {
            index,
            fade_in: fade_in.unwrap_or((0.0, 0.0)),
            fade_out: fade_out.unwrap_or((0.0, 0.0)),
            gain: c.gain(),
        }
    }
}

#[derive(Debug, Clone)]
struct ChannelState {
    /// The frames the channel's voices play (`None` for a sample that only `length` stands for).
    sample: Option<Arc<Sample>>,
    /// A channel its hosted instrument plays from the start (`Engine::with_instruments`): the length in frames and the
    /// rate of its sample in place of the decoded frames, which the engine never plays (`played`).
    length: Option<(usize, u32)>,
    /// Channel volume gain (0 when the channel is muted).
    volume: f64,
    /// Channel pan, −1..=1.
    pan: f64,
    /// The project's panning law (event 23), for the channel pan.
    pan_law: laws::PanLaw,
    insert: usize,
    /// Crossfade of internal sampler voices between mixer inputs.
    route_fade: Option<routing::RouteFade>,
    route_pending: Option<usize>,
    /// Sample-rate conversion × channel pitch.
    base_rate: f64,
    /// Channel is on (a muted channel stays silent whatever a volume point says, and starts no notes).
    enabled: bool,
    /// The switch and the mixer track the channel stores, which automation changes while the song plays
    /// (`Engine::switch_channel`, `Engine::route_channel`) and a new position or a loop puts back first.
    stored: (bool, usize),
    /// Sample-rate conversion alone (`base_rate` without the channel pitch).
    src_ratio: f64,
    /// Pitch moves the clip's source position when seeking; fitted time-stretch modes keep source progress independent.
    seek_pitch: bool,
    /// The pitch knob in cents as control points and automation leave it, and what the channel adds to it: fine tune,
    /// root note and (when the channel follows it) the main pitch (spec: audio/voice-levels.md "The channel's levels").
    /// `pitched` is false when the channel's pitch does not move its sample: a stretch time fits it, or a realtime
    /// stretch method, whose pitch is in `keyed` (spec: audio/time-stretch.md).
    knob: f64,
    init_knob: f64,
    /// A controller's pitch bend in cents on top of the knob, while its wheel is off centre (never saved; spec:
    /// ui/midi-settings.md §4).
    bend: f64,
    fine: i32,
    root: u8,
    main: Option<i32>,
    init_main: Option<i32>,
    pitched: bool,
    /// Values at the start of playback, restored when control points are replayed from the top.
    init: (f64, f64, f64),
    /// Volume parameter 0..=1 (before the volume law) at the start of the current span.
    vol_v: f64,
    init_v: f64,
    /// Count of glides started (`Ramp::id`, `Voice::serial`).
    serial: u32,
    /// A volume / pan control point in progress (the parameters glide, then the laws apply).
    ramp: Option<Ramp>,
    /// The channel's volume and pitch envelopes, when switched on (sampler channels).
    vol_env: Option<envelope::Params>,
    pitch_env: Option<envelope::Params>,
    /// Seconds per output frame.
    frame_s: f64,
    /// A generator plugin channel; it sounds only once an instrument is attached (`Engine::set_instrument`).
    plugin: bool,
    /// The channel plugin's Auto-bypass when silent (`model::PluginCpu::smart_disable`; `instrument_job`).
    smart: bool,
    /// A sampler channel: the instrument playing it (Lemon Sampler) applies the root note and fine tune itself, so its
    /// notes' tuning leaves them out (spec: plugins/lemon-sampler.md §7), and takes the rest as tuning (its keys are
    /// never moved, `InstTuning::moves`).
    own_tuning: bool,
    instrument: Slot,
    /// Where each extra output of the instrument goes: the port of output k + 1, the number of mixer tracks after the
    /// channel's own it plays into, 0 for none (`Engine::set_channel_outputs`; spec: audio/multi-output.md).
    outputs: Vec<usize>,
    /// Polyphony, mono, portamento and cut group rules for the instrument's notes (spec: audio/channel-voices.md).
    rules: notes::Rules,
    /// Trim positions (source frames) times this are positions in what the channel plays: the stretch factor when
    /// that is a stretched copy.
    from_scale: f64,
    /// Realtime stretch methods: the stretch factor and cents, and the sample stretched for each key the channel's
    /// notes play.
    realtime: Option<(f64, f64)>,
    keyed: Vec<(u16, Arc<Sample>)>,
    /// Reversed audio clips: the buffer each copy reverses (`buffer`'s numbering) and the copy, played by a voice whose
    /// buffer has [`REVERSED`] set (spec: ui/audio-clip-pitch-reverse.md "How it plays").
    reversed: Vec<(u16, Arc<Sample>)>,
    /// An audio clip channel's own voice level, on what its hosted instrument plays (1 on other channels; spec:
    /// audio/audio-clips.md "Level").
    clip_level: f32,
    /// The level adjustments and filter knobs as automation leaves them, and as the channel stores them.
    adjust: Adjust,
    init_adjust: Adjust,
    /// A layer channel: its children and how it hands its notes on.
    layer: Option<layers::Layer>,
    /// The envelopes, LFOs and filter its hosted instrument gets (one that runs them on its voices).
    voicing: crate::instrument::ChannelVoicing,
    /// A hosted instrument's channel: the layer whose note it was given last. A hosted instrument hears that layer's
    /// levels on its channel's (a Haze choice: the host does not reach a plugin's voices one by one, so a
    /// child that also plays notes of its own, or of two layers, hears them all with the levels of the last one).
    via: Option<Via>,
}

/// A channel's level adjustments (event 229) and filter knob positions (spec: audio/voice-levels.md "The channel's
/// levels", "Values from automation").
#[derive(Debug, Clone, Copy, PartialEq)]
struct Adjust {
    /// Pan offset, -6400..6400.
    pan: i32,
    /// The volume multiplier as a gain: `curve(stored / 12800)`, 1 at the default 12800.
    mult: f32,
    /// Mod X and mod Y offsets, -256..256.
    mods: [i32; 2],
    /// Cutoff and resonance knobs (0..256) now and as stored: moving them changes the voices' mod X / mod Y by the
    /// difference.
    filter: [i32; 2],
    stored_filter: [i32; 2],
}

impl Adjust {
    /// The adjustments a channel stores (the model keeps them as knob positions: pan offset / 6400, (multiplier -
    /// 12800) / 12800, mod offsets / 256).
    fn of(ch: &model::Channel) -> Adjust {
        let l = ch.misc.levels;
        let at = |v: f32, scale: f32| (f64::from(v) * f64::from(scale)).round() as i32;
        let filter = [ch.sound.cutoff, ch.sound.resonance];
        Adjust {
            pan: at(l[0], 6400.0).clamp(-6400, 6400),
            mult: Adjust::multiplier((at(l[1], 12800.0) + 12800).clamp(0, 25600)),
            mods: [at(l[2], 256.0).clamp(-256, 256), at(l[3], 256.0).clamp(-256, 256)],
            filter,
            stored_filter: filter,
        }
    }

    /// The gain of a stored multiplier (0..25600): `curve(single(m) * single(1 / 12800))`.
    fn multiplier(m: i32) -> f32 {
        dsp::level::curve(dsp::level::knob(m, dsp::level::R12800))
    }

    /// The channel's mod X and mod Y: the offsets plus the filter knobs' moves, over 256.
    fn mods(&self) -> (f32, f32) {
        let m = |k: usize| (self.mods[k] + self.filter[k] - self.stored_filter[k]) as f32 / 256.0;
        (m(0), m(1))
    }
}

/// Glide of the channel's volume and pan parameters towards a control point's values.
#[derive(Debug, Clone, Copy)]
struct Ramp {
    v0: f64,
    v1: f64,
    p0: f64,
    p1: f64,
    /// Frames each parameter takes (0 = already there).
    len_v: u32,
    len_p: u32,
    /// Frames done at the start of the current span.
    pos: u32,
    /// Voices born before this glide started follow it; later notes start at the final values.
    id: u32,
}

impl Ramp {
    /// How far the volume / pan parameter is after `frames` (0..=1).
    fn volume_at(&self, frames: f64) -> f64 {
        if self.len_v == 0 { 1.0 } else { (frames / f64::from(self.len_v)).min(1.0) }
    }
    fn pan_at(&self, frames: f64) -> f64 {
        if self.len_p == 0 { 1.0 } else { (frames / f64::from(self.len_p)).min(1.0) }
    }
}

/// Glide of a volume / pan control point on voices already sounding: the parameter moves linearly and the
/// law is applied to it. FL's volume glide lasts about 9.3 ms (shorter for tiny changes) and its pan glide
/// about 4.7 ms (measured; spec: audio/pattern-controls.md).
const VOLUME_GLIDE_SECONDS: f64 = 0.0093;
const PAN_GLIDE_SECONDS: f64 = 0.0047;

/// A pattern control point placed on its tick.
#[derive(Debug, Clone, Copy)]
struct CtlEvent {
    tick: u64,
    to: CtlTo,
    /// In the setting's own unit (spec: audio/automation.md "Pattern control points").
    value: i32,
}

/// What a control point sets.
#[derive(Debug, Clone, Copy, PartialEq)]
enum CtlTo {
    /// A channel's own setting: rack position, parameter (`ChannelState::apply`).
    Channel(usize, u16),
    /// A mixer value, a slot, the tempo.
    Target(model::target::Target),
    /// A plugin's parameter, with the level the value stands for once the plugin is known (`Engine::set_effect`,
    /// `Engine::set_instrument`; spec: plugins/plugin-parameters.md §1).
    Param(model::target::Target, Option<f64>),
}

/// Frames of a sample of `frames` frames stretched to `factor` times its length.
fn stretched_frames(frames: usize, factor: f64) -> usize {
    (frames as f64 * factor).round().max(1.0) as usize
}

impl ChannelState {
    /// The mixer track extra output `k` plays into, of `tracks`: `outputs[k]` tracks after the channel's own; `None` for
    /// none or one past the last track (spec: audio/multi-output.md).
    fn output_track(&self, k: usize, tracks: usize) -> Option<usize> {
        let port = *self.outputs.get(k)?;
        (port > 0).then_some(self.insert + port).filter(|&t| t < tracks)
    }

    /// The buffer a voice plays (`Trigger::buf`).
    fn buffer(&self, buf: u16) -> Option<&Arc<Sample>> {
        match buf {
            b if b & REVERSED != 0 => self.reversed.get(usize::from(b & !REVERSED).checked_sub(1)?).map(|r| &r.1),
            0 => self.sample.as_ref(),
            b => self.keyed.get(usize::from(b) - 1).map(|k| &k.1),
        }
    }

    /// The length in frames and the rate of what the channel plays: its sample, or the length that stands for it.
    fn played(&self) -> Option<(usize, u32)> {
        self.sample.as_ref().map(|s| (s.frames(), s.rate)).or(self.length)
    }

    /// Frames of the buffer `buf` (`buffer`; the sample's length for a channel that only has that).
    fn frames(&self, buf: u16) -> Option<usize> {
        match buf {
            0 => self.played().map(|p| p.0),
            b => self.buffer(b).map(|s| s.frames()),
        }
    }

    fn reset(&mut self) {
        (self.volume, self.pan, self.base_rate) = self.init;
        (self.enabled, self.insert) = self.stored;
        self.route_fade = None;
        self.route_pending = None;
        (self.knob, self.main) = (self.init_knob, self.init_main);
        self.vol_v = self.init_v;
        self.ramp = None;
        self.adjust = self.init_adjust;
    }

    /// The pan with the channel's pan offset: `single(pan * 6400 + offset) * single(1 / 6400)`, the stored integers
    /// added before they are scaled (spec: audio/voice-levels.md "The channel's levels"); the pan as it is without an
    /// offset.
    fn pan_of(&self, pan: f64) -> f64 {
        if self.adjust.pan == 0 {
            return pan;
        }
        f64::from((pan * 6400.0 + f64::from(self.adjust.pan)) as f32 * dsp::level::R6400)
    }

    /// What this channel adds as a layer to its children's voices. The pitch is the pitch knob alone (a Haze
    /// choice: the spec compares a layer's pitch knob only, with its fine tune, root note and the main pitch at their
    /// defaults).
    fn layer_adds(&self) -> LayerAdds {
        LayerAdds { volume: self.volume, pan: self.pan_of(self.pan), cents: self.knob, mods: self.adjust.mods() }
    }

    /// The gain of a note that starts now (`start_gain`) of a voice whose note came through a layer.
    fn start_gain_via(&self, vel: f64, note_pan: f64, layer: Option<(LayerAdds, f64)>) -> (f32, f32) {
        match layer {
            None => self.start_gain(vel, note_pan),
            Some((a, gain)) => self.start_gain(vel * a.volume * gain, note_pan + a.pan),
        }
    }

    /// The channel's levels for a hosted instrument.
    ///
    /// A control point or automation value is handed on whole from its tick: the instrument takes it into its voices'
    /// gain ramp, one limited ramp per tick (spec: audio/sampler.md "Gains"); the engine's glide is its own voices'
    /// and its output gain's.
    fn levels(&self) -> crate::instrument::ChannelLevels {
        let (mod_x, mod_y) = self.adjust.mods();
        let (v, p) = self.ramp.map_or((self.vol_v, self.pan), |r| (r.v1, r.p1));
        crate::instrument::ChannelLevels { volume: self.vol_gain(v) as f32, pan: self.pan_of(p) as f32, mod_x, mod_y }
    }

    /// A value for one of the channel's filter knobs or level adjustments from an automation clip (`v` 0..1, spec:
    /// audio/voice-levels.md "Values from automation"); sounding voices follow.
    fn automate_level(&mut self, id: u16, v: f64) {
        use model::target;
        let round = |x: f64| x.round_ties_even() as i32;
        let a = &mut self.adjust;
        match id {
            target::CHANNEL_CUTOFF => a.filter[0] = round(256.0 * v),
            target::CHANNEL_RESONANCE => a.filter[1] = round(256.0 * v),
            target::CHANNEL_PAN_OFFSET => a.pan = round(12800.0 * v) - 6400,
            target::CHANNEL_VOLUME_MULT => {
                a.mult = Adjust::multiplier(round(25600.0 * v));
                self.volume = self.vol_gain(self.vol_v);
            }
            target::CHANNEL_MOD_X => a.mods[0] = round(512.0 * v) - 256,
            target::CHANNEL_MOD_Y => a.mods[1] = round(512.0 * v) - 256,
            _ => {}
        }
    }

    /// Gain of a note that starts now: a glide in progress is already at its final values for it.
    fn start_gain(&self, vel: f64, note_pan: f64) -> (f32, f32) {
        match self.ramp {
            None => self.gain(vel, note_pan),
            Some(r) => {
                let g = self.vol_gain(r.v1) * vel;
                let (pl, pr) = laws::channel_pan_law(self.pan_of(r.p1) + note_pan, self.pan_law);
                ((g * pl) as f32, (g * pr) as f32)
            }
        }
    }

    /// The channel's volume gain for volume parameter `v`: its level curve times the volume multiplier (spec:
    /// audio/voice-levels.md "Final levels": the channel's two first), 0 when the channel is off.
    /// The level a new start of playback gives (`init.0`), from the stored switch and volume.
    fn start_volume(&self) -> f64 {
        if self.stored.0 { laws::channel_gain(self.init_v) * f64::from(self.init_adjust.mult) } else { 0.0 }
    }

    fn vol_gain(&self, v: f64) -> f64 {
        if self.enabled { laws::channel_gain(v) * f64::from(self.adjust.mult) } else { 0.0 }
    }

    /// Moves the span-start values on by `frames` of a running glide.
    fn advance(&mut self, frames: u32) {
        self.advance_route(frames);
        let Some(r) = self.ramp.as_mut() else { return };
        r.pos = r.pos.saturating_add(frames);
        let pos = f64::from(r.pos);
        self.vol_v = r.v0 + (r.v1 - r.v0) * r.volume_at(pos);
        self.pan = r.p0 + (r.p1 - r.p0) * r.pan_at(pos);
        if r.pos >= r.len_v && r.pos >= r.len_p {
            (self.vol_v, self.pan) = (r.v1, r.p1);
            self.ramp = None;
        }
        self.volume = self.vol_gain(self.vol_v);
    }

    /// Starts gliding the volume and / or pan parameter to a new value over `len` frames (0 = at once).
    fn glide(&mut self, v1: Option<f64>, p1: Option<f64>, len: u32) {
        // A parameter that is not being set carries on towards its old target in the time it had left.
        let (tv, tp, rest_v, rest_p) = self.ramp.map_or((self.vol_v, self.pan, 0, 0), |r| {
            (r.v1, r.p1, r.len_v.saturating_sub(r.pos), r.len_p.saturating_sub(r.pos))
        });
        let (nv, np) = (v1.unwrap_or(tv), p1.unwrap_or(tp));
        let len_v = if v1.is_some() { len } else { rest_v };
        let len_p = if p1.is_some() { len } else { rest_p };
        if (nv, np) == (self.vol_v, self.pan) && self.ramp.is_none() {
            return;
        }
        if len_v == 0 && len_p == 0 {
            self.ramp = None;
            (self.vol_v, self.pan) = (nv, np);
            self.volume = self.vol_gain(nv);
        } else {
            self.serial += 1;
            self.ramp =
                Some(Ramp { v0: self.vol_v, v1: nv, p0: self.pan, p1: np, len_v, len_p, pos: 0, id: self.serial });
        }
    }

    /// Sets the pitch knob (cents) and with it the channel's rate: the knob, fine tune, root note and main pitch
    /// (spec: audio/voice-levels.md), counted here from key 60 as the voices' key rates are.
    fn retune(&mut self, knob: f64) {
        self.knob = knob;
        self.base_rate = self.src_ratio * if self.pitched { laws::cents_rate(self.pitch_from_60()) } else { 1.0 };
    }

    /// The channel's pitch in cents from key 60.
    fn pitch_from_60(&self) -> f64 {
        f64::from(laws::channel_pitch(self.knob, self.fine, self.root, self.main)) + self.bend + 6000.0
    }

    /// The tuning (semitones) a hosted instrument hears with each note: the channel's pitch, without the root note and
    /// fine tune when the instrument applies those itself.
    fn hosted_shift(&self) -> f32 {
        let shift = if self.own_tuning {
            if self.pitched {
                (f64::from(laws::channel_pitch(self.knob, 0, 60, self.main)) + 6000.0) / 100.0
            } else {
                0.0
            }
        } else {
            12.0 * (self.base_rate / self.src_ratio).log2()
        };
        let shift = shift as f32;
        if shift.is_finite() && shift.abs() > 1e-3 { shift } else { 0.0 }
    }

    /// A control point replaces the channel's own setting (spec: audio/pattern-controls.md).
    fn apply(&mut self, param: u16, value: i32, rate: u32) {
        match param {
            ControlPoint::VOLUME => self.glide(
                Some((f64::from(value) / 12800.0).clamp(0.0, 1.0)),
                None,
                (f64::from(rate) * VOLUME_GLIDE_SECONDS).round() as u32,
            ),
            ControlPoint::PAN => self.glide(
                None,
                Some((f64::from(value) / 6400.0 - 1.0).clamp(-1.0, 1.0)),
                (f64::from(rate) * PAN_GLIDE_SECONDS).round() as u32,
            ),
            ControlPoint::PITCH => self.retune(f64::from(value)),
            // The filter knobs' positions 0..256 (spec: audio/voice-levels.md "Values from automation").
            model::target::CHANNEL_CUTOFF => self.adjust.filter[0] = value.clamp(0, 256),
            model::target::CHANNEL_RESONANCE => self.adjust.filter[1] = value.clamp(0, 256),
            _ => {}
        }
    }

    /// `gain` for a voice whose note came through a layer.
    fn gain_via(&self, vel: f64, note_pan: f64, layer: Option<(LayerAdds, f64)>) -> (f32, f32) {
        match layer {
            None => self.gain(vel, note_pan),
            Some((a, gain)) => self.gain(vel * a.volume * gain, note_pan + a.pan),
        }
    }

    /// `gain_via` of no note pan where the channel will be `frames` from now, a running glide that far along.
    fn gain_after(&self, frames: u32, vel: f64, layer: Option<(LayerAdds, f64)>) -> (f32, f32) {
        let Some(r) = self.ramp else { return self.gain_via(vel, 0.0, layer) };
        let (lv, lp) = layer.map_or((1.0, 0.0), |(a, g)| (a.volume * g, a.pan));
        let at = f64::from(r.pos.saturating_add(frames));
        let g = self.vol_gain(r.v0 + (r.v1 - r.v0) * r.volume_at(at)) * vel * lv;
        let (pl, pr) = laws::channel_pan_law(self.pan_of(r.p0 + (r.p1 - r.p0) * r.pan_at(at)) + lp, self.pan_law);
        ((g * pl) as f32, (g * pr) as f32)
    }

    /// Gain of a note on this channel: channel volume × velocity × pan.
    // spec: audio/sampler-playback.md (velocity multiplies volume; pans add, clamped)
    fn gain(&self, vel: f64, note_pan: f64) -> (f32, f32) {
        let g = self.volume * vel;
        let (pl, pr) = laws::channel_pan_law(self.pan_of(self.pan) + note_pan, self.pan_law);
        ((g * pl) as f32, (g * pr) as f32)
    }
}

#[derive(Debug, Clone, Copy)]
struct Voice {
    playlist_track: Option<u16>,
    activity_peak: f32,
    channel: usize,
    pos: f64,
    /// Key rate; times the channel's base rate (so pitch edits reach ringing voices).
    step: f64,
    /// Tick at which the voice is cut (the end of an audio clip), if any.
    cut: Option<u64>,
    cut_phase: u16,
    /// Frames before the first sample and before a fractional cut in this tick.
    delay_frames: usize,
    cut_after: Option<usize>,
    /// Tick at which the note is released (the envelopes' release starts); `None` = released with the song.
    release_at: Option<u64>,
    vel: f64,
    pan: f64,
    /// Gain applied at the end of the last span; ramps to the channel's current gain, so
    /// volume / pan edits reach ringing voices without clicks.
    gain: (f32, f32),
    /// Gain the ramp is heading for, its per-frame step and the frames left.
    dest: (f32, f32),
    delta: (f32, f32),
    ramp_left: u32,
    /// The channel's glide count when the voice started.
    serial: u32,
    /// Key of a live note (`note_on`), which `note_off` releases.
    live: Option<u16>,
    /// Input identity for independently held live notes, when supplied by the caller.
    live_token: Option<u64>,
    /// Release fade after a live note off: (frames left, fade length).
    release: Option<(u32, u32)>,
    /// Frames played so far, and the age at which the note ended (the channel envelopes' clock).
    age: u64,
    off: Option<u64>,
    /// An audio clip's fades and gain.
    shape: Option<ClipShape>,
    /// The channel buffer it plays (`Trigger::buf`).
    buf: u16,
    /// Its note's key, and where slide notes have moved it.
    key: u16,
    slide: VoiceSlide,
    /// Its note's colour group: slide notes of that colour move it.
    colour: u8,
    /// The layer its note came through.
    via: Option<Via>,
    /// The note or audio clip that started it (`None`: a live note).
    origin: Option<Origin>,
}

/// A keyboard voice on a hosted instrument, including one-shot voices whose key was released.
#[derive(Clone, Copy)]
struct KeyboardVoice {
    channel: usize,
    key: u8,
    id: u32,
    age: u64,
    held: bool,
    token: Option<u64>,
}

/// A voice's levels as slide notes move them (spec: audio/song-structure.md "Slide notes", audio/note-rules.md
/// "Glides"): the pitch moved in cents, the velocity byte and the note pan, singles that each tick of a glide adds its
/// step to; the key rate the voice started with.
#[derive(Debug, Clone, Copy, PartialEq)]
struct VoiceSlide {
    cents: f32,
    velocity: f32,
    pan: f32,
    rate: f64,
    /// Steps per tick of a glide under way, and the steps left.
    step: (f32, f32, f32),
    left: u32,
}

impl VoiceSlide {
    fn new(rate: f64, velocity: u8, pan: f64) -> Self {
        VoiceSlide { cents: 0.0, velocity: f32::from(velocity), pan: pan as f32, rate, step: (0.0, 0.0, 0.0), left: 0 }
    }
}

/// Release fade of a live note (a Haze choice, spec: ui/typing-keyboard.md open questions).
const RELEASE_SECONDS: f64 = 0.015;
/// Maximum duration of a released keyboard preview, in seconds.
const KEYBOARD_PREVIEW_LIMIT_SECONDS: u64 = 10;

/// An automation clip placed on the tick line (spec: ui/playlist.md Â§8, flp/events/automation.md).
#[derive(Debug, Clone)]
struct AutoClip {
    /// Ticks at which the clip starts and ends.
    start: u64,
    end: u64,
    /// Beats into the automation at the clip start (its window).
    from_beat: f64,
    /// Index into `Engine::curves`.
    curve: usize,
    /// Every target the clip drives (one link each, spec: audio/automation.md "The link"), unknown ones left out.
    targets: Vec<model::target::Target>,
    /// The walk along the curve and the tick steps it has taken (spec: audio/automation.md "Walking the curve").
    walk: Option<(model::curve::Walk, u64)>,
    /// The clip's range (its channel's two level knobs) and its LFO (spec: audio/automation.md "Range", "The LFO").
    out: model::clip_lfo::ClipOut,
    /// The walk along the LFO's own envelope.
    env: model::clip_lfo::EnvWalk,
}

struct MixTrack {
    wave: Box<wave_history::History>,
    /// Fader (0..16000, 12800 = unity), pan (-6400..6400) and stereo separation (-64..64, positive merges) as stored;
    /// automation rewrites them, then the matrix (spec: audio/mixer.md).
    vol: i32,
    pan: i32,
    sep: i32,
    on: bool,
    /// The project's panning law (event 23), for the pan in the matrix.
    law: laws::PanLaw,
    /// Swap left / right and reverse polarity, on the fader matrix (spec: audio/mixer.md "Fader matrix").
    swap: bool,
    polarity: bool,
    /// The track's "effect slots enabled" switch: when off no slot runs (spec: audio/mixer.md).
    slots_enabled: bool,
    /// Allow threaded processing: off, the track renders on the rendering thread even on several cores (spec:
    /// audio/multicore.md §5).
    threaded: bool,
    /// The three-band equaliser, after the slots and before the fader.
    eq: dsp::mixer::TrackEq,
    /// Insert effects in slot order (applied before the fader).
    effects: Vec<FxSlot>,
    /// Slot switches and stored mix levels (0..12800) by slot, for hosted effects attached later.
    slot_on: [bool; 10],
    slot_mix: [i32; 10],
    /// Auto-bypass when silent, by slot (`auto_bypass`), for hosted effects attached later.
    slot_smart: [bool; 10],
    /// Largest |sample| per side after the fader since the meters last read them.
    peak: [f32; 2],
    /// The fader matrix's target gains `[[L←L, L←R], [R←L, R←R]]`, and the gains as they glide towards them.
    matrix: [[f32; 2]; 2],
    gains: [[Glide; 2]; 2],
    mute_gain: Glide,
    /// The track's sends. Routes at level 0 (sidechain only) pass no audio but stay: automation may raise them.
    routes: Vec<Route>,
    /// The settings as stored, put back when playback starts at another position.
    stored: Stored,
    /// The output and input latency settings in milliseconds (event 236; spec: audio/delay-compensation.md "Settings").
    latency: (f32, f32),
    /// What the engine itself plays into the track (sampler voices, the metronome) waits here for the latest path
    /// into it (delay compensation).
    pad: pdc::Pad,
    /// The device input the track hears (-1: none, or not monitored) and the output pair it plays on directly (-1:
    /// none), numbered as stored (spec: audio/track-io.md §2.1, §2.2).
    input: i32,
    output: i32,
    /// Delay audio output (the track latency menu): the direct output waits to be as late as the master's, so both
    /// play in step; off, it is heard at once (spec: flp/layouts.md flag 0x4000; audio/track-io.md §2.6).
    delay_output: bool,
    direct_pad: pdc::Pad,
    /// Armed for disk recording: where the take is tapped and the input it records (spec: audio/track-io.md §2.5).
    rec: Option<rec::Arm>,
    /// The delays of the slots on the recording path, in frames, told to the recorder (`RecordTap::late`).
    rec_late: u32,
}

/// A mixer track's settings as the project stores them.
#[derive(Debug, Clone)]
struct Stored {
    vol: i32,
    pan: i32,
    sep: i32,
    eq: [[i32; 3]; 3],
    slot_on: [bool; 10],
    slot_mix: [i32; 10],
    /// Send gains, one per route.
    sends: Vec<f32>,
}

/// One filled mixer slot: Haze's own effect or a hosted plugin, with the slot's switch and stored mix level
/// (0..12800) and its dry level as it glides (spec: audio/mixer.md "An effect slot").
struct FxSlot {
    slot: usize,
    on: bool,
    mix: i32,
    /// Auto-bypass when silent, and how long the slot has heard and put out silence (`auto_bypass`).
    smart: bool,
    quiet: auto_bypass::Quiet,
    /// Frames during which an effect may still produce audio after a silent block.
    tail_frames: u64,
    /// Whether automatic PDC accounts for this slot's reported latency.
    pdc_compensated: bool,
    /// The last tick passed the effect by.
    skipped: bool,
    dry: Glide,
    /// Switched on during the song: the effect is emptied before it runs again.
    fresh: bool,
    fx: Fx,
    /// The saved built-in instance, used to decide whether its DSP state can continue across an edit.
    own_source: Option<model::SlotPlugin>,
    /// The delay the effect last reported (read after it processes), and the pad its dry part waits in for it (spec:
    /// audio/delay-compensation.md "A slot's dry part").
    delay: u32,
    dry_pad: pdc::Pad,
    /// The sidechain input: the track it listens to (worked out with the pads), and the pad that delays that track's
    /// output to the lateness at the slot (spec: audio/sidechain.md "Sidechain input").
    key: Option<usize>,
    key_pad: pdc::Pad,
    /// A hosted plugin's input ports, main and first auxiliary bus (0 = none), and the track its main bus takes instead
    /// of the track's own audio, with the pad that delays it like a sidechain input (spec: audio/sidechain.md "Hosted
    /// plugins' input buses").
    ports: [usize; 2],
    main: Option<usize>,
    main_pad: pdc::Pad,
}

impl FxSlot {
    fn new(slot: usize, on: bool, mix: i32, smart: bool, fx: Fx) -> FxSlot {
        let delay = match &fx {
            Fx::Own(e) => e.latency() as u32,
            Fx::Hosted(_) => 0,
        };
        FxSlot {
            slot,
            on,
            mix,
            smart,
            quiet: auto_bypass::Quiet::default(),
            tail_frames: 0,
            pdc_compensated: true,
            skipped: false,
            dry: Glide::new(dsp::mixer::dry_level(mix)),
            fresh: false,
            fx,
            own_source: None,
            delay,
            dry_pad: pdc::Pad::default(),
            key: None,
            key_pad: pdc::Pad::default(),
            ports: [0; 2],
            main: None,
            main_pad: pdc::Pad::default(),
        }
    }

    /// Attach the saved identity and settings of a built-in effect when constructing the mixer.
    fn with_own_source(mut self, source: &model::SlotPlugin) -> Self {
        self.own_source = Some(source.clone());
        self
    }

    /// The number of the track's input the slot listens to, counted from 1 (0 = none).
    fn key_input(&self) -> usize {
        match &self.fx {
            Fx::Own(e) => e.key_input(),
            Fx::Hosted(_) => self.ports[1],
        }
    }
}

/// A stored mix level (0..12800) from the model's 0..1.
fn mix_level(v: f64) -> i32 {
    (v.clamp(0.0, 1.0) * 12800.0).round() as i32
}

enum Fx {
    Own(Box<dyn Effect>),
    Hosted(crate::instrument::SharedEffect),
}

impl MixTrack {
    fn unity() -> MixTrack {
        let unity = [[1.0, 0.0], [0.0, 1.0]];
        MixTrack {
            wave: Box::default(),
            vol: 12800,
            pan: 0,
            sep: 0,
            on: true,
            law: laws::PanLaw::Circular,
            swap: false,
            polarity: false,
            slots_enabled: true,
            threaded: true,
            eq: dsp::mixer::TrackEq::default(),
            effects: Vec::new(),
            slot_on: [true; 10],
            slot_mix: [12800; 10],
            slot_smart: [false; 10],
            peak: [0.0; 2],
            matrix: unity,
            gains: unity.map(|r| r.map(Glide::new)),
            mute_gain: Glide::new(1.0),
            routes: vec![],
            stored: Stored {
                vol: 12800,
                pan: 0,
                sep: 0,
                eq: dsp::mixer::EQ_DEFAULT,
                slot_on: [true; 10],
                slot_mix: [12800; 10],
                sends: vec![],
            },
            latency: (0.0, 0.0),
            pad: pdc::Pad::default(),
            input: -1,
            output: -1,
            delay_output: true,
            direct_pad: pdc::Pad::default(),
            rec: None,
            rec_late: 0,
        }
    }

    /// The settings as they are now, kept to be put back by [`MixTrack::restore`].
    fn store(&mut self) {
        self.stored = Stored {
            vol: self.vol,
            pan: self.pan,
            sep: self.sep,
            eq: [0, 1, 2].map(|b| self.eq.settings(b)),
            slot_on: self.slot_on,
            slot_mix: self.slot_mix,
            sends: self.routes.iter().map(|r| r.gain).collect(),
        };
    }

    /// Puts the stored settings back (playback starting at another position: nothing of an automation clip holds
    /// before the clip; spec: audio/automation.md "When a clip acts"), with every gain at its target when `settle`,
    /// else gliding there.
    fn restore(&mut self, settle: bool) {
        let (vol, pan, sep, eq, slot_on, slot_mix) = (
            self.stored.vol,
            self.stored.pan,
            self.stored.sep,
            self.stored.eq,
            self.stored.slot_on,
            self.stored.slot_mix,
        );
        (self.vol, self.pan, self.sep) = (vol, pan, sep);
        for (b, band) in eq.iter().enumerate() {
            for (f, &v) in band.iter().enumerate() {
                if self.eq.settings(b)[f] != v {
                    self.eq.set(b, f, v);
                }
            }
        }
        for k in 0..10 {
            self.set_slot_on(k, slot_on[k]);
            self.set_slot_mix(k, slot_mix[k]);
        }
        for (r, &g) in self.routes.iter_mut().zip(&self.stored.sends) {
            r.gain = g;
        }
        self.matrix = self.compute_matrix();
        if settle {
            self.settle();
        }
    }

    /// Every gain at its target at once: the matrix, the slots' dry levels, the sends.
    fn settle(&mut self) {
        self.mute_gain = Glide::new(if self.on { 1.0 } else { 0.0 });
        self.gains = self.matrix.map(|r| r.map(Glide::new));
        for fx in &mut self.effects {
            fx.dry = Glide::new(dsp::mixer::dry_level(fx.mix));
        }
        for r in &mut self.routes {
            r.glide = Glide::new(r.gain);
        }
    }

    /// Slot `slot`'s switch. A slot switched on empties its effect first; neither way fades (spec: audio/mixer.md
    /// "Changes while the song plays").
    fn set_slot_on(&mut self, slot: usize, on: bool) {
        let Some(s) = self.slot_on.get_mut(slot) else { return };
        *s = on;
        for fx in self.effects.iter_mut().filter(|f| f.slot == slot) {
            fx.fresh |= on && !fx.on;
            fx.on = on;
        }
    }

    /// Slot `slot`'s stored mix level (0..12800); its dry level glides there.
    fn set_slot_mix(&mut self, slot: usize, mix: i32) {
        let Some(m) = self.slot_mix.get_mut(slot) else { return };
        *m = mix;
        for fx in self.effects.iter_mut().filter(|f| f.slot == slot) {
            fx.mix = mix;
        }
    }

    /// The fader matrix (volume, pan under the project's panning law, stereo separation, switch; spec: audio/mixer.md
    /// "Fader matrix", audio/gain-laws.md "Panning law: Triangular") with swap and polarity on top, as
    /// `[[L←L, L←R], [R←L, R←R]]`.
    fn compute_matrix(&self) -> [[f32; 2]; 2] {
        let [ll, rl, rr, lr] = dsp::mixer::fader_matrix_law(self.vol, self.pan, self.sep, true, self.law);
        let mut m = [[ll, rl], [lr, rr]];
        // Swap exchanges the two outputs after pan and separation, not the inputs: (LL, RR, RL, LR) become
        // (LR, RL, RR, LL).
        if self.swap {
            m = [m[1], m[0]];
        }
        if self.polarity {
            m = m.map(|r| r.map(|g| -g));
        }
        m
    }
}

/// Things the engine skipped, so callers can report them.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct EngineReport {
    pub plugin_channels_silent: usize,
    pub automation_clips_ignored: usize,
    pub effects_bypassed: usize,
    pub effects_active: usize,
    pub missing_samples: Vec<String>,
}

/// A detached set of hosted plugins. Preparation may allocate and must run outside the audio callback.
pub struct PluginPreparation {
    max_frames: usize,
    instruments: Vec<SharedInstrument>,
    effects: Vec<crate::instrument::SharedEffect>,
    request: Arc<PreparationRequest>,
}

/// The render thread requests background preparation only after observing a change while it
/// already owns the plugin. An idle worker must never poll the live plugin mutexes.
#[derive(Default)]
struct PreparationRequest {
    pending: AtomicBool,
    unsupported: AtomicU32,
}

impl PreparationRequest {
    fn observe(&self, pending: bool, delay: u32) {
        if pending {
            self.pending.store(true, Ordering::Release);
        }
        if delay as usize > MAX_PREPARED_PLUGIN_DELAY {
            self.unsupported.fetch_max(delay, Ordering::Relaxed);
        }
    }
}

/// Bound for a plugin's delay storage. Each plugin reserves only its reported delay plus a small margin.
const MAX_PREPARED_PLUGIN_DELAY: usize = 1_920_000;

fn plugin_delay_capacity(delay: u32, max_frames: usize) -> usize {
    (delay as usize).saturating_add(max_frames.min(4096)).min(MAX_PREPARED_PLUGIN_DELAY)
}

/// Playback tempo can be automated down to 10 BPM, halved and nudged slower. Two extra frames cover clock rounding.
fn max_tick_frames(rate: u32, ppq: u16, steps: u16, tempo: f64) -> usize {
    let lowest = if tempo.is_finite() && tempo > 0.0 { tempo.min(10.0) } else { 10.0 };
    let bpm = lowest * f64::from(steps.max(1)) / 4.0 * (1.0 - NUDGE) * 0.5;
    Clock::new(rate, ppq, bpm).nominal().saturating_add(2)
}

impl PluginPreparation {
    /// Consume a request published by rendering, without touching any plugin mutex.
    pub fn take_request(&self) -> (bool, u32) {
        (self.request.pending.swap(false, Ordering::AcqRel), self.request.unsupported.swap(0, Ordering::AcqRel))
    }
    /// Whether a plugin reported a larger buffer or delay than it has prepared.
    pub fn needs_prepare(&self) -> bool {
        self.instruments.iter().any(|i| {
            i.try_lock().is_ok_and(|i| i.needs_prepare() && i.required_delay() as usize <= MAX_PREPARED_PLUGIN_DELAY)
        }) || self.effects.iter().any(|f| {
            f.try_lock()
                .is_ok_and(|f| f.needs_prepare_fx() && f.required_delay_fx() as usize <= MAX_PREPARED_PLUGIN_DELAY)
        })
    }

    /// A plugin requested more delay storage than the supported limit.
    pub fn unsupported_delay(&self) -> Option<u32> {
        self.instruments
            .iter()
            .filter_map(|i| i.try_lock().ok().map(|i| i.required_delay()))
            .chain(self.effects.iter().filter_map(|f| f.try_lock().ok().map(|f| f.required_delay_fx())))
            .filter(|&delay| delay as usize > MAX_PREPARED_PLUGIN_DELAY)
            .max()
    }

    /// Prepare available plugins. Busy ones remain pending for a later call.
    pub fn prepare(&self) {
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

pub struct Engine {
    instrument_playlist_tracks: Vec<Option<u16>>,
    wave_frame: Option<u64>,
    playlist_peaks: Vec<f32>,
    rate: u32,
    /// Maximum tick size at the project's lowest possible playback tempo, including half speed and nudge.
    max_frames: usize,
    preparation: Arc<PreparationRequest>,
    /// The main volume's gain `curve(stored / 12800)` and its ramp (spec: audio/mixer.md "Main volume"). Playback
    /// multiplies the master by it; an export does not (FL applies it after writing the tick), but the tail test sees it.
    main_gain: f32,
    main_glide: dsp::glide::Glide,
    /// Set while rendering an export (`render_ticks`), cleared by live playback (`process`).
    exporting: bool,
    /// Hosted plugins are in offline mode. Only the export/control thread may change this mode.
    plugins_offline: bool,
    /// The quality requested for hosted plugins during an export.
    export_high_quality: bool,
    channels: Vec<ChannelState>,
    tracks: Vec<MixTrack>,
    /// Mixer tracks in processing order: every track before the tracks it sends to.
    order: Vec<usize>,
    triggers: Vec<Trigger>,
    /// Built with the schedule, outside the live stream lock. Origins stay
    /// stable when swing changes a trigger's playback tick.
    origins: std::collections::HashSet<Origin>,
    has_audio_clips: bool,
    next_trigger: usize,
    /// The main swing in force (0..=128): the project's, or what automation last set (`set_swing`); and whether a
    /// scheduled note can move with it.
    swing: u8,
    swung: bool,
    /// Audio clips already under way where playback starts, moved to that tick (spec: audio/audio-clips.md,
    /// "Starting inside a clip"), and with `truncated_on_transport` the notes under way there.
    late: Vec<Trigger>,
    /// Scratch for slide notes that act after the tick's starts.
    slide_scratch: Vec<Trigger>,
    /// A paused playback let go of the audio clips its hosted instruments played (`release_instruments`): resuming
    /// starts them again where they have got to.
    relaunch_clips: bool,
    /// "Play truncated notes on transport" (`set_truncated_on_transport`): a seek starts the notes under way.
    truncated_on_transport: bool,
    /// Channel control points in tick order, and the next one to apply.
    controls: Vec<CtlEvent>,
    next_ctl: usize,
    /// Notes started and not yet released: (channel, key, release tick; `u64::MAX` = a live note).
    sounding: Vec<(usize, u16, u64)>,
    voices: Vec<Voice>,
    /// The tick clock of the current pass, the next tick to render and its first sample.
    clock: Clock,
    tick: u64,
    frame: u64,
    /// Tick at which the scheduled material ends: the song's end (voices may ring past it).
    end_tick: u64,
    /// Restart at tick 0 on reaching `end_tick` (pattern playback).
    looping: bool,
    /// While looping: the playlist's time selection (start, end ticks), played over and over in place of the song.
    loop_range: Option<(u64, u64)>,
    /// Only live notes, no schedule: finished once everything is silent; the tail rule does not apply.
    live_only: bool,
    /// A live-only engine that never finishes: its hosted instruments are processed every tick, so notes played in
    /// their own editors sound (`set_awake`).
    awake: bool,
    /// The tail rule has ended the song: a tick at or after its end stayed quiet (spec: audio/timing.md).
    tail_done: bool,
    /// Pause (`pause`): the channels fade out of the mixer and are then held where they are (`held`) while the mixer
    /// runs on; `resume` fades them back in. Frames left of the fade out / in, and the fades' length.
    held: bool,
    fade_out: u32,
    fade_in: u32,
    fade_len: u32,
    /// A recording count-in (`set_count_in`): ticks of it left, and its length. While it lasts the position holds at the
    /// start and the metronome counts in (spec: ui/recording.md §3).
    count_in: u64,
    count_in_len: u64,
    /// Recording with Loop record off (`set_run_on`): while the flag is set, a looping playback runs on past its end
    /// instead of going back to the start (spec: ui/recording.md §4).
    run_on: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// The Tempo tapper's nudge (`set_nudge`): -1, 0 or +1, and the one the clock runs at now.
    nudge: Option<std::sync::Arc<std::sync::atomic::AtomicI8>>,
    nudged: i8,
    /// The tempo menu's Half speed (`set_half_speed`), and whether the clock runs at half speed now.
    half: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    halved: bool,
    /// The arrangement's time markers in song mode (spec: audio/transport.md "Time markers in SONG mode").
    marks: marks::Marks,
    /// The next tick was arrived at by a start or a jump: markers on it do not act.
    landed: bool,
    /// A quantized song jump (`jump_on`): (unit, target) in ticks.
    quantized_jump: Option<(u64, u64)>,
    /// A Start recording marker was passed: the song runs on past its end.
    punched: bool,
    /// The Marker pause the channels are fading out toward, and the one playback holds on until it is taken
    /// (`take_marker_pause`).
    pause_at: Option<u64>,
    marker_paused: Option<u64>,
    /// A render that follows the markers (`follow_markers`): the spans of ticks it plays, in order (empty: the song
    /// from where it starts).
    spans: Vec<(u64, u64)>,
    tempo: f64,
    ppq: u16,
    /// Steps per beat (event 18): the tempo counts beats of this many sixteenths, so the ticks run at `tempo × steps /
    /// 4` quarter notes a minute (`tick_tempo`; spec: audio/timing.md "The tempo counts the bar's beats").
    steps: u16,
    /// The project's time signature, numerator and denominator (4/4 when the file has none): what hosted plugins are
    /// told (spec: plugins/vst3-hosting.md §1). A bar whose steps per beat make no signature (3) is told as its length
    /// in sixteenths over 16 (what FL tells plugins is not measured: spec: audio/song-structure.md, open questions).
    signature: (u16, u16),
    bus: Vec<Vec<f32>>,
    /// The last rendered tick (interleaved L/R), how much of it has been handed out, the song position its first
    /// sample was made at (tick, with the share of a tick of `out_len` frames, and frame), and whether it is a held
    /// one (`render_held`: the position stays at that tick and frame all through it). With delay compensation the
    /// position is that of the stream `lag` frames earlier, where what is heard was made.
    out: Vec<f32>,
    out_pos: usize,
    out_tick: f64,
    out_frame: u64,
    out_held: bool,
    out_len: u64,
    /// Playing on a device (`set_device`): `out` holds its output pairs instead of the master.
    io: Option<DeviceIo>,
    /// Instrument channels: scheduled note ends (tick, channel, key, an audio clip's voice: choked at the clip's end;
    /// `None`: a note, which ends with a note off; the note or clip that started it, `None` for a live note), live
    /// notes waiting for the next tick (channel, key, velocity; negative = note off), this tick's events.
    inst_offs: Vec<InstrumentOff>,
    /// Audio clips with fades or gain playing on instrument channels, and a read-only channel index mirror for
    /// multicore dispatch without aliasing active `&mut InstClip`s.
    inst_shapes: Vec<InstClip>,
    inst_shape_channels: Vec<usize>,
    /// The name the next audio clip voice on an instrument gets (`Instrument::voice_start`).
    next_voice: u32,
    /// Live notes for instrument channels waiting for the next tick (channel, key, velocity or -1 for an end, MIDI
    /// channel).
    inst_live: Vec<(usize, u8, f32, u8)>,
    keyboard_voices: Vec<KeyboardVoice>,
    keyboard_events: Vec<notes::Event>,
    keyboard_rules: Vec<notes::Voices>,
    keyboard_notes: Vec<(usize, u32, notes::Note)>,
    /// Live notes due later (`notes_for`): start tick, channel, key, velocity 0..=1, end tick.
    inst_later: Vec<(u64, usize, u8, f32, u64)>,
    /// Controller messages for instrument channels waiting for the next tick (channel, message; `Engine::midi`).
    inst_midi: Vec<(usize, [u8; 3])>,
    /// Generator jobs write this tick's routed messages. The mixer reads them in deterministic frame/channel order.
    mixer_midi: ArrayQueue<(usize, usize, MixerMidi)>,
    midi_order: Vec<(usize, usize, MixerMidi)>,
    midi_events: Vec<MixerMidi>,
    inst_events: Vec<notes::Event>,
    /// Per instrument channel: the tuning its notes were last given (`InstTuning`).
    inst_tuning: Vec<InstTuning>,
    /// This tick's events after the channels' note rules, sorted by channel, and each channel's notes at its
    /// instrument (spec: audio/note-rules.md).
    inst_notes: Vec<(usize, u32, notes::Note)>,
    note_voices: Vec<notes::Voices>,
    note_rules: Vec<notes::Rules>,
    /// Per instrument channel: the frames of the ticks its instrument missed (still busy after `BUSY_WAIT`) and the
    /// notes it missed (channel, note); both are made up when it is reached again, so it stays in time with the song.
    inst_owed: Vec<usize>,
    inst_missed: Vec<(usize, notes::Note)>,
    /// Releases deferred by the audio callback while pausing. A busy instrument receives them when it runs again.
    deferred_releases: Vec<InstrumentRelease>,
    /// When this tick stops waiting for hosted plugins busy elsewhere (set at its first wait, `busy_wait` from then).
    busy_until: Option<Instant>,
    busy_wait: Duration,
    /// Ticks hosted plugins missed since `take_missed` (each heard as a gap on its channel or track).
    missed: u64,
    /// Per track, this tick's output when a slot listens to it as its sidechain input.
    key_out: Vec<Option<Vec<f32>>>,
    /// Frames instruments keep being processed after their last held note (their release / tail is not known).
    inst_tail: u64,
    /// A hosted instrument reported sound still to come during the last tick.
    inst_active: bool,
    /// The channels whose instruments put out extra outputs this tick (`instruments_out`), kept for its capacity.
    extra_out: Vec<usize>,
    /// Per channel, this tick: a note of it is held or due to end (its instrument is not auto-bypassed).
    inst_held: Vec<bool>,
    /// Automation clips of the playlist and their curves (song mode).
    autos: Vec<AutoClip>,
    curves: Vec<model::Automation>,
    /// The value last handed on per automation target (a value is passed on only when it differs), and the tick from
    /// which values are set in place rather than smoothed (playback's first tick after a start, seek or loop).
    auto_last: Vec<(model::target::Target, i64)>,
    /// Reused to collect the current tick's automation values.
    auto_values: Vec<(model::target::Target, i64)>,
    auto_from: u64,
    /// Controller links from slots to targets (spec: plugins/lemon-peak-controller.md "Links").
    ctl_links: Vec<controllers::CtlLink>,
    /// The project's initial values the engine can set (song mode), as automation values: a song that loops sets them
    /// again at its start (spec: ui/settings-choices.md "Advanced: Initialize controls automatically").
    init: Vec<(model::target::Target, i64)>,
    /// Clips on plugin parameters: this tick's events.
    params: param_auto::ParamAuto,
    /// The project's random generator (random layers; spec: audio/channel-misc.md "FL's random generator").
    rng: layers::Mt19937,
    /// The metronome of a playback stream (`set_metronome`), and the beats from one accent to the next: the project
    /// signature's numerator (spec: ui/metronome.md §4).
    metronome: Option<crate::metronome::Metronome>,
    beats_per_accent: u16,
    /// Where the metronome counts from (spec: ui/metronome.md §4, audio/song-structure.md "Time signatures and a
    /// pattern's length"): `(start tick, beat ticks, beats per bar)` per time-signature region, the arrangement's
    /// markers in song mode and the pattern's in pattern mode, the project's bar from 0 until the first one.
    click_bars: Vec<(u64, u32, u16)>,
    /// The Tempo tapper's clicks (`tap_click`), on any live stream.
    tap_clicks: crate::metronome::TapClicks,
    /// The sampler channels' interpolation window, half its width in source samples (`set_interpolation`; 1 or less:
    /// linear).
    sinc_w: f64,
    /// Whether the insert tracks' slots and the master's run at all (`set_effects`: an export's Insert / Master
    /// effects switches; spec: audio/export.md §3).
    insert_fx: bool,
    master_fx: bool,
    /// Every mixer track's post-fader output, tick after tick, while capturing (`set_track_capture`; an export's Split
    /// mixer tracks).
    capture: TrackCapture,
    /// Disk recording: what the armed tracks take while the song plays goes here (`set_record_tap`).
    record: Option<std::sync::Arc<dyn RecordTap>>,
    /// Plugin delay compensation: the pads not kept with the tracks, the head of the stream skipped, the values
    /// waiting for late audio (spec: audio/delay-compensation.md).
    pdc: pdc::Pdc,
    /// The stored main volume is exactly 12800: with a delay the tail test looks at less of a tick (spec:
    /// audio/timing.md "Where the file ends").
    main_unity: bool,
    /// Rendering on several cores: the pool and the mixer's graph (spec: audio/multicore.md).
    multicore: multicore::Multicore,
    pub report: EngineReport,
}

/// Length of the fade that takes the channels out of the mixer at Pause, and back in at Resume (as the stream's own
/// stop fade).
const PAUSE_FADE_SECONDS: f64 = 0.006;
/// Seconds an instrument keeps running after its last note (a Haze choice).
const INSTRUMENT_TAIL_SECONDS: u64 = 5;

/// How long one tick waits in all for hosted plugins that are busy elsewhere: the UI thread holds an instance for
/// microseconds at a time (its housekeeping), longer only to open an editor, load a state or restart it. A plugin
/// still busy after that misses the tick (spec: audio/implementing.md "Playing live").
const BUSY_WAIT: Duration = Duration::from_millis(2);

/// A tick whose every output sample stays below this magnitude (-96 dB) is quiet: the first quiet tick at or after
/// the song's end is the file's last (spec: audio/timing.md, "Where the file ends").
const QUIET: f32 = 1.584_893_1e-5;
/// Safety stop for the tail: minutes rendered past the song's end before giving up on silence (a Haze choice).
const TAIL_LIMIT_SECONDS: f64 = 600.0;

impl Engine {
    /// Change hosted plugin modes on the export/control thread, while the live stream is stopped.
    /// Some hosts reconfigure their processing here, so this must never run in the audio callback.
    fn set_plugins_offline(&mut self, offline: bool) {
        if self.plugins_offline == offline {
            return;
        }
        let mode =
            if offline { RenderMode::Offline { high_quality: self.export_high_quality } } else { RenderMode::Live };
        let mut hosted = false;
        for ch in &self.channels {
            if let Some(inst) = &ch.instrument.0 {
                hosted = true;
                if let Ok(mut inst) = inst.lock() {
                    inst.set_render_mode(mode);
                }
            }
        }
        for track in &self.tracks {
            for fx in &track.effects {
                if let Fx::Hosted(h) = &fx.fx {
                    hosted = true;
                    if let Ok(mut h) = h.lock() {
                        h.set_render_mode_fx(mode);
                    }
                }
            }
        }
        self.plugins_offline = offline && hosted;
    }

    /// Select the hosted plugins' export quality before rendering, on the control thread.
    pub fn set_export_high_quality(&mut self, high_quality: bool) {
        if self.export_high_quality == high_quality {
            return;
        }
        let was_offline = self.plugins_offline;
        if was_offline {
            self.set_plugins_offline(false);
        }
        self.export_high_quality = high_quality;
        if was_offline {
            self.set_plugins_offline(true);
        }
    }

    /// Return an interrupted export to live mode on the control thread before resuming playback.
    pub fn prepare_live(&mut self) {
        self.set_plugins_offline(false);
        self.exporting = false;
    }

    /// Capture hosted plugin handles for preparation without holding the engine's stream lock.
    pub fn plugin_preparation(&self) -> PluginPreparation {
        let instruments = self.channels.iter().filter_map(|ch| ch.instrument.0.as_ref().map(Arc::clone)).collect();
        let effects = self
            .tracks
            .iter()
            .flat_map(|track| &track.effects)
            .filter_map(|fx| match &fx.fx {
                Fx::Hosted(h) => Some(Arc::clone(h)),
                Fx::Own(_) => None,
            })
            .collect();
        PluginPreparation { max_frames: self.max_frames, instruments, effects, request: self.preparation.clone() }
    }

    /// Prepare native effects while the engine is still being built.
    fn prepare_owned_effects(&mut self) {
        for track in &mut self.tracks {
            for fx in &mut track.effects {
                if let Fx::Own(e) = &mut fx.fx {
                    let delay = plugin_delay_capacity(e.latency().min(u32::MAX as usize) as u32, self.max_frames);
                    e.prepare(self.max_frames, delay);
                }
            }
        }
    }

    /// Clicks with `switch` while playing live (spec: ui/metronome.md); an export never does.
    pub fn set_metronome(&mut self, switch: std::sync::Arc<crate::metronome::Switch>) {
        self.metronome = Some(crate::metronome::Metronome::new(switch, self.rate));
    }

    /// Count in `bars` bars of the time signature's beats before playback moves (spec: ui/recording.md §3): the
    /// position holds where it is, the metronome clicks every beat whether it is on or off, live notes and the effects
    /// sound. Needs `set_metronome` for the clicks.
    pub fn set_count_in(&mut self, bars: u32) {
        let bar = u64::from(self.beat_ticks()) * u64::from(self.beats_per_accent.max(1));
        self.count_in = bar * u64::from(bars);
        self.count_in_len = self.count_in;
        self.tail_done = false;
    }

    /// While `flag` is set, a looping playback runs on past its end (spec: ui/recording.md §4); it is read every tick.
    pub fn set_run_on(&mut self, flag: std::sync::Arc<std::sync::atomic::AtomicBool>) {
        self.run_on = Some(flag);
    }

    /// The Tempo tapper's nudge buttons (spec: ui/tempo-tapper.md §6): while `flag` is -1 (+1), playback runs 2 % slower
    /// (faster) from the next tick on; the tempo itself stays. An export never nudges.
    pub fn set_nudge(&mut self, flag: std::sync::Arc<std::sync::atomic::AtomicI8>) {
        self.nudge = Some(flag);
    }

    /// The tempo menu's Half speed (spec: ui/tempo-menu.md): while `flag` is set, playback runs at half the tempo from
    /// the next tick on; the tempo itself stays. An export never runs at half speed.
    pub fn set_half_speed(&mut self, flag: std::sync::Arc<std::sync::atomic::AtomicBool>) {
        self.half = Some(flag);
    }

    /// Ticks of the count-in left to render (0: none, or over).
    pub fn counting_in(&self) -> u64 {
        self.count_in
    }

    /// The mixer track the metronome's clicks and the Tempo tapper's enter (spec: ui/metronome.md §4): the switch's
    /// track when the project has that insert track (not the master, not the hidden last track), else the master.
    fn click_track(&self) -> usize {
        let t = self.metronome.as_ref().map_or(0, |m| usize::from(m.switch().track()));
        if t + 1 < self.bus.len() { t } else { 0 }
    }

    fn beat_ticks(&self) -> u32 {
        (u32::from(self.ppq) * u32::from(self.steps) / 4).max(1)
    }

    /// A click from the next tick, for a tap on the Tempo tapper (spec: ui/tempo-tapper.md §8): the metronome's Tick,
    /// accented or not, at the metronome's volume `db`, into the master track like the metronome's clicks; also on a
    /// stream of live notes.
    pub fn tap_click(&mut self, accent: bool, db: i8) {
        self.tap_clicks.start(accent, db);
        self.tail_done = false;
    }

    /// Plays generator-plugin channel `channel` through `inst` (a shared instance that outlives this engine).
    /// Plugin channels, and sampler channels played by a hosted sampler plugin (Haze hosts Lemon Sampler for every
    /// sampler channel): the channel's notes go to `inst` instead of the engine's own sample voices.
    pub fn set_instrument(&mut self, channel: usize, inst: SharedInstrument) {
        let max_frames = self.max_frames;
        if let Some(ch) = self.channels.get_mut(channel) {
            if ch.plugin && ch.instrument.0.is_none() {
                self.report.plugin_channels_silent = self.report.plugin_channels_silent.saturating_sub(1);
            }
            ch.plugin = true;
            // Attachment is a control-thread operation. Allocate the plugin's scratch storage before playback.
            if let Ok(mut h) = inst.lock() {
                let delay = plugin_delay_capacity(h.required_delay(), max_frames);
                h.prepare(max_frames, delay);
                let mine = |g: Target| matches!(g, Target::ChannelParam(c, _) if usize::from(c) == channel);
                param_points(&mut self.controls, mine, |k| h.param_range(k));
            }
            // A hosted instrument owns its output routing; finish any internal-voice transition first.
            if let Some(track) = ch.route_pending.take() {
                ch.insert = track;
            }
            ch.route_fade = None;
            ch.instrument = Slot(Some(inst));
            // Its delay is read after it processes; the pads are worked out again then.
            self.pdc.due = true;
            // A new instance owes nothing its predecessor missed.
            if let Some(o) = self.inst_owed.get_mut(channel) {
                *o = 0;
            }
            self.inst_missed.retain(|m| m.0 != channel);
        }
        self.prepare_pdc();
    }

    /// Runs mixer slot `slot` of track `track` through a hosted effect plugin (replacing whatever the slot had).
    pub fn set_effect(&mut self, track: usize, slot: usize, fx: crate::instrument::SharedEffect) {
        let max_frames = self.max_frames;
        let Some(t) = self.tracks.get_mut(track) else { return };
        if slot >= 10 {
            return;
        }
        t.effects.retain(|e| e.slot != slot);
        let at = t.effects.partition_point(|e| e.slot < slot);
        // Attachment is a control-thread operation.
        if let Ok(mut h) = fx.lock() {
            let delay = plugin_delay_capacity(h.required_delay_fx(), max_frames);
            h.prepare_fx(max_frames, delay);
            let mine = |g: Target| matches!(g, Target::SlotParam(a, b, _) if usize::from(a) == track && usize::from(b) == slot);
            param_points(&mut self.controls, mine, |k| h.param_range_fx(k));
        }
        t.effects.insert(at, FxSlot::new(slot, t.slot_on[slot], t.slot_mix[slot], t.slot_smart[slot], Fx::Hosted(fx)));
        self.pdc.due = true;
        self.prepare_pdc();
    }

    /// The input ports of the hosted plugin in `slot` of mixer track `track`: `main` for its main input bus, `aux` for
    /// its first auxiliary one, each the number of a track's input counted from 1, or 0 for none (spec:
    /// audio/sidechain.md "Hosted plugins' input buses").
    pub fn set_effect_ports(&mut self, track: usize, slot: usize, main: usize, aux: usize) {
        let Some(fx) = self.tracks.get_mut(track).and_then(|t| t.effects.iter_mut().find(|e| e.slot == slot)) else {
            return;
        };
        if let Fx::Hosted(_) = fx.fx
            && fx.ports != [main, aux]
        {
            fx.ports = [main, aux];
            self.pdc.due = true;
            self.prepare_pdc();
        }
    }

    /// Where generator channel `channel`'s instrument's extra outputs go (spec: audio/multi-output.md): `ports[k]` for
    /// extra output `k` (the plugin's output bus `k + 2`), the number of mixer tracks after the channel's own track it
    /// plays into, 0 for none. An output past the last track goes nowhere.
    pub fn set_channel_outputs(&mut self, channel: usize, ports: Vec<usize>) {
        let Some(ch) = self.channels.get_mut(channel) else { return };
        let ports = {
            let mut p = ports;
            while p.last() == Some(&0) {
                p.pop();
            }
            p
        };
        if ch.outputs != ports {
            ch.outputs = ports;
            self.pdc.prepare_outputs(channel, ch.outputs.len());
            self.multicore.prepare_outputs(channel, ch.outputs.len());
            self.pdc.due = true;
            self.prepare_pdc();
        }
    }

    /// Ticks hosted plugins missed since the last call (each one still busy elsewhere after the tick's wait), heard as
    /// a gap on its channel or mixer track.
    pub fn take_missed(&mut self) -> u64 {
        std::mem::take(&mut self.missed)
    }

    /// Peak level per mixer track (L, R) since the last call, after each track's fader; resets them. `out` keeps the
    /// larger of its old and the new values.
    pub fn take_track_peaks(&mut self, out: &mut Vec<[f32; 2]>) {
        out.resize(self.tracks.len(), [0.0; 2]);
        for (o, t) in out.iter_mut().zip(&mut self.tracks) {
            o[0] = o[0].max(t.peak[0]);
            o[1] = o[1].max(t.peak[1]);
            t.peak = [0.0; 2];
        }
    }

    /// Enable time-based waveform capture between playback ticks.
    pub fn set_wave_capture(&mut self, enabled: bool) {
        if enabled == self.wave_frame.is_some() {
            return;
        }
        self.wave_frame = enabled.then_some(0);
    }

    pub fn wave_frame(&self) -> Option<u64> {
        self.wave_frame
    }

    /// Approximately 10 ms, measured in audio frames regardless of device or UI block size.
    pub fn wave_bin_frames(&self) -> u64 {
        u64::from((self.rate / 100).max(1))
    }

    /// Copy one completed bin, in mixer order. The ring holds the most recent 256 bins.
    pub fn wave_bin(&self, index: u64) -> Vec<[f32; 2]> {
        let mut out = Vec::new();
        self.wave_bin_into(index, &mut out);
        out
    }

    pub fn wave_bin_into(&self, index: u64, out: &mut Vec<[f32; 2]>) {
        out.clear();
        out.extend(self.tracks.iter().map(|t| t.wave.bin(index)));
    }

    pub fn wave_bin_has_signal(&self, index: u64) -> bool {
        self.tracks.iter().any(|t| t.wave.bin(index) != [0.0; 2])
    }

    /// True when the channel is played by an attached instrument.
    /// A controller message for `channel` (spec: ui/midi-settings.md §4): an instrument channel's plugin gets it on the
    /// next tick as it came; a channel without one takes pitch bend (0xE0) as a bend of ±`bend_cents` from the centre
    /// on top of its pitch, and ignores the rest.
    pub fn midi(&mut self, channel: usize, bytes: [u8; 3], bend_cents: f64) {
        let Some(ch) = self.channels.get_mut(channel) else { return };
        if ch.instrument.0.is_some() {
            self.tail_done = false;
            self.inst_midi.push((channel, bytes));
            return;
        }
        if bytes[0] & 0xF0 == 0xE0 {
            let v = i32::from(bytes[1] & 0x7F) | i32::from(bytes[2] & 0x7F) << 7;
            ch.bend = f64::from(v - 8192) / if v >= 8192 { 8191.0 } else { 8192.0 } * bend_cents;
            ch.retune(ch.knob);
        }
    }

    pub fn has_instrument(&self, channel: usize) -> bool {
        self.channels.get(channel).is_some_and(|c| c.instrument.0.is_some())
    }

    /// A live note on an instrument channel that ends by itself after about `frames` (note previews): it starts on the
    /// next tick and ends on the tick that frame count reaches.
    pub fn note_for(&mut self, channel: usize, key: u16, velocity: u8, frames: u64) {
        if !self.has_instrument(channel) {
            return;
        }
        let k = key.min(127) as u8;
        let ticks = (frames as f64 / self.clock.samples_per_tick()).ceil().max(1.0) as u64;
        self.inst_live.push((channel, k, f32::from(velocity) / 128.0, 0));
        self.inst_offs.push((self.tick + ticks, channel, k, None, None, 0));
        self.tail_done = false;
    }

    /// Live notes on instrument channels that start and end by themselves (a clip's preview), replacing those still to
    /// come: (start frame from now, length in frames, channel, key, velocity).
    pub fn notes_for(&mut self, notes: &[(u64, u64, usize, u16, u8)]) {
        let per_tick = self.clock.samples_per_tick();
        let at = |frames: u64| (frames as f64 / per_tick).ceil() as u64;
        let now = self.tick;
        self.inst_later.clear();
        self.inst_later.extend(
            notes.iter().filter(|n| self.channels.get(n.2).is_some_and(|c| c.instrument.0.is_some())).map(
                |&(start, len, ch, key, vel)| {
                    let from = now + at(start);
                    (from, ch, key.min(127) as u8, f32::from(vel) / 128.0, from + at(len).max(1))
                },
            ),
        );
        self.tail_done = false;
    }

    /// Loop the scheduled material: on reaching its end, playback continues from tick 0 (ringing voices carry on).
    /// Used for pattern playback.
    /// The sampler channels' interpolation: a windowed sinc `points` source samples wide (27: playback's), 2 or less:
    /// linear (spec: audio/export.md §3 "Resampling").
    pub fn set_interpolation(&mut self, points: u32) {
        self.sinc_w = f64::from(points) / 2.0;
    }

    /// Renders on `pool`'s cores whatever the program's switches say (`None`: on the rendering thread alone). An engine
    /// starts with the program's pool (`parallel::global`), used while its switches are on (spec: audio/multicore.md).
    pub fn set_threads(&mut self, pool: Option<std::sync::Arc<crate::parallel::Pool>>) {
        self.multicore.set_pool(pool, false);
    }

    /// Whether the last tick passed the effect in slot `slot` of mixer track `track` by, silent with Auto-bypass when
    /// silent on (spec: audio/auto-bypass.md).
    pub fn slot_bypassed(&self, track: usize, slot: usize) -> bool {
        self.tracks.get(track).is_some_and(|t| t.effects.iter().any(|e| e.slot == slot && e.skipped))
    }

    /// Runs the insert tracks' effect slots (`insert`) and the master's (`master`), or skips them.
    pub fn set_effects(&mut self, insert: bool, master: bool) {
        if (self.insert_fx, self.master_fx) != (insert, master) {
            self.pdc.switched = true;
        }
        (self.insert_fx, self.master_fx) = (insert, master);
    }

    /// How long a built-in effect can hold sound between echoes after Stop. `None` means no built-in slots run.
    pub fn builtin_tail_hold(&self) -> Option<Duration> {
        let mut gap = None::<u64>;
        for (t, track) in self.tracks.iter().enumerate() {
            if !track.slots_enabled || if t == 0 { !self.master_fx } else { !self.insert_fx } {
                continue;
            }
            for fx in track.effects.iter().filter(|fx| fx.on) {
                if let Fx::Own(e) = &fx.fx {
                    let frames = if fx.mix == 0 { 0 } else { e.tail_gap().0 };
                    gap = Some(gap.unwrap_or(0).saturating_add(frames).saturating_add(u64::from(fx.delay)));
                }
            }
        }
        gap.map(|n| Duration::from_secs_f64(n as f64 / f64::from(self.rate.max(1))))
    }

    /// Hands the armed tracks' takes to `tap` from now on, tick after tick while the song plays (not in a count-in or
    /// while paused), each taken where its record source says (spec: audio/track-io.md §2.5). `None` stops it.
    pub fn set_record_tap(&mut self, tap: Option<std::sync::Arc<dyn RecordTap>>) {
        self.record = tap;
    }

    /// Audio clips that started before `tick` and are not over at it, moved to `tick` with their sample position
    /// advanced by the time since their start; a clip whose sample has run out by then stays silent (spec:
    /// audio/audio-clips.md, "Starting inside a clip"). Notes of pattern clips are not started late.
    fn clips_under_way(&self, tick: u64) -> Vec<Trigger> {
        if !self.has_audio_clips {
            return Vec::new();
        }
        let frame = |t: u64| Clock::frame_of_tick(self.rate, self.ppq, self.tick_tempo(), t);
        let phased = |t: u64, p| frame(t) + phase_frame(p, frame(t + 1).saturating_sub(frame(t)) as usize) as u64;
        let at = frame(tick);
        self.triggers[..self.next_trigger]
            .iter()
            .filter(|t| t.cut.is_some_and(|c| c > tick || (c == tick && t.cut_phase > 0)))
            .filter_map(|t| {
                let ch = self.channels.get(t.channel)?;
                let frames = ch.frames(t.buf)? as f64;
                let since = at.saturating_sub(phased(t.tick, t.start_phase));
                let seek_rate = if ch.seek_pitch { t.rate * ch.base_rate } else { ch.src_ratio };
                let from = t.from + since as f64 * seek_rate;
                let total =
                    t.cut.map_or(u64::MAX, |c| phased(c, t.cut_phase).saturating_sub(phased(t.tick, t.start_phase)));
                let declick = (LATE_START_SECONDS * f64::from(self.rate)).round() as u64;
                let shape = Some(ClipShape { since, declick, ..t.shape.unwrap_or_else(|| ClipShape::plain(total)) });
                (from < frames).then(|| Trigger { tick, from, start: (from / frames) as f32, shape, ..*t })
            })
            .collect()
    }

    /// Notes that started before `tick` and are still going at it (start < `tick` < end), moved to `tick` for what is
    /// left of their length: each sounds there as if it started there, afresh (a sampler voice from the sample's
    /// start, its envelopes from the top; an instrument gets a new note on), and ends at its own end (spec:
    /// ui/settings-choices.md "Transport: Play truncated notes and Reset plugins", on). Haze's rules: a step
    /// (no length of its own) never counts as going on, a slide note is not started again, a layer's note goes
    /// through the layer (`start_notes`), and in song mode the notes are those the clip-edge rule (event 30, "Play
    /// truncated notes in clips") has placed. The retriggers of a note repeat share the note's end: only the latest of
    /// them starts again (a Haze choice).
    fn notes_under_way(&self, tick: u64) -> Vec<Trigger> {
        let mut out: Vec<Trigger> = Vec::new();
        for t in &self.triggers[..self.next_trigger] {
            if t.cut.is_some() || t.slide || t.end.is_none_or(|e| e <= tick) {
                continue;
            }
            out.retain(|o| !(o.channel == t.channel && o.key == t.key && o.end == t.end));
            out.push(Trigger { tick, ..*t });
        }
        out
    }

    /// Applies the control points due on the tick starting now, smoothing volume and pan; a mixer track's values ramp
    /// over the tick's `len` frames as a clip's do (spec: audio/automation.md "Pattern control points").
    fn run_controls(&mut self, len: usize) {
        let len = if self.tick == self.auto_from { 0 } else { len.max(1) as u32 };
        while let Some(&e) = self.controls.get(self.next_ctl) {
            if e.tick > self.tick {
                break;
            }
            self.next_ctl += 1;
            self.apply_point(e, len, self.rate);
        }
    }

    /// One control point: a channel's setting, any other target's value as an automation level (the waits for late
    /// audio included), a plugin's parameter for this tick's parameter events. `rate` 0 sets a channel in place.
    fn apply_point(&mut self, e: CtlEvent, len: u32, rate: u32) {
        match e.to {
            CtlTo::Channel(c, param) => {
                if let Some(ch) = self.channels.get_mut(c) {
                    ch.apply(param, e.value, rate);
                }
            }
            // The tempo for the ticks after this one: the point's own tick keeps its length.
            CtlTo::Target(Target::Tempo) => {
                let bpm = f64::from(e.value) / 1000.0;
                self.change_tempo(bpm);
            }
            CtlTo::Target(t) => {
                if let Some(v) = point_level(t, e.value) {
                    self.set_auto_values(std::iter::once((t, (v * 1_073_741_824.0).round() as i64)), len);
                }
            }
            CtlTo::Param(t, Some(v)) => self.params.point(t, v),
            CtlTo::Param(_, None) => {}
        }
    }

    /// What the automation clips over before tick `tick` have left on their targets (spec: audio/automation.md "A new
    /// position"): the one that ends last decides, the latest of those that end together. A clip going on at `tick` hands
    /// on its own value on that tick.
    fn chase_automation(&mut self, tick: u64) {
        let mut last: Vec<(model::target::Target, usize)> = Vec::new();
        for (i, a) in self.autos.iter().enumerate().filter(|(_, a)| a.end <= tick && a.end > a.start) {
            for &t in &a.targets {
                match last.iter_mut().find(|l| l.0 == t) {
                    Some(l) if self.autos[l.1].end <= a.end => l.1 = i,
                    Some(_) => {}
                    None => last.push((t, i)),
                }
            }
        }
        let beat = model::curve::tick_step(self.ppq);
        for (t, i) in last {
            let a = &self.autos[i];
            let steps = a.end - a.start;
            let Some(level) = model::curve::value_at(&self.curves[a.curve].points, a.from_beat + steps as f64 * beat)
            else {
                continue;
            };
            let env = a.out.envelope(&mut None, steps, self.ppq);
            let n = model::clip_lfo::handed_on(a.out.out(level as f32, steps, env));
            if param_auto::is_param(t) {
                self.params.point(t, n as f64 / 1_073_741_824.0);
            } else {
                self.auto_value(t, n, 0);
            }
        }
    }

    /// Channels as they are at tick `tick`: their own settings with every control point before it applied.
    fn sync_controls(&mut self, tick: u64) {
        // A hosted instrument's channel that automation had moved goes back to its own track first.
        let moved = self.channels.iter().any(|ch| ch.instrument.0.is_some() && ch.insert != ch.stored.1);
        for ch in &mut self.channels {
            ch.reset();
        }
        if moved {
            self.replan();
        }
        // Automation values are handed on again from here, in place.
        self.auto_last.clear();
        self.auto_from = tick;
        self.next_ctl = 0;
        self.params.points.clear();
        self.chase_automation(tick);
        while let Some(&e) = self.controls.get(self.next_ctl) {
            if e.tick >= tick {
                break;
            }
            self.next_ctl += 1;
            self.apply_point(e, 0, 0);
        }
        // The notes from here on take the swing in force.
        self.reswing();
    }

    /// Whether this engine uses the workers, as far as the load goes (`Multicore`): playback that restarts takes it on
    /// with `set_load_gate`, or each jump would start on one thread until the load shows again.
    pub fn load_gate(&self) -> LoadGate {
        self.multicore.gate()
    }

    pub fn set_load_gate(&mut self, gate: LoadGate) {
        self.multicore.set_gate(gate);
    }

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
            if m.rate() == self.rate { m } else { crate::metronome::Metronome::new(m.switch().clone(), self.rate) }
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
        self.frame = self.clock.next_start();
        // The device, with where its inputs have been read to.
        if old.io.is_some() {
            self.io = old.io.take();
            if let Some(io) = &mut self.io {
                let outputs = self.max_frames.saturating_mul(2).saturating_mul(io.pairs);
                let inputs = self.max_frames.saturating_mul(io.input.as_ref().map_or(0, |i| i.channels()));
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
            self.out.reserve(self.max_frames.saturating_mul(self.width()).saturating_sub(self.out.len()));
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
        let vias: Vec<Option<Via>> = old.channels.iter().map(|o| o.via.filter(|w| is_layer(w.layer))).collect();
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
                new.route_pending = o.route_pending.filter(|&track| track < tracks && new.route_fade.is_some());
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
        self.keyboard_rules.resize_with(self.channels.len(), notes::Voices::default);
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
        (self.held, self.fade_out, self.fade_in, self.fade_len) = (old.held, old.fade_out, old.fade_in, old.fade_len);
        (self.count_in, self.count_in_len) = (old.count_in, old.count_in_len);
        self.run_on = old.run_on.take();
        self.record = old.record.take();
        (self.landed, self.punched, self.pause_at, self.marker_paused) =
            (old.landed, old.punched, old.pause_at, old.marker_paused.take());
        self.spans = std::mem::take(&mut old.spans);
        self.inst_offs = std::mem::take(&mut old.inst_offs);
        self.inst_offs.retain(|o| o.1 < n);
        self.inst_shapes = std::mem::take(&mut old.inst_shapes);
        self.inst_shapes.retain(|s| s.channel < n);
        // An edit while the song plays (spec: audio/transport.md "Edits while playing"): an audio clip still sounding
        // from a clip the new project no longer has where it was (deleted or moved) ends now, faded out as a live note
        // is; a hosted instrument's note or audio clip that the new project no longer has gets its note off or its
        // choke on the next tick. What is still there plays on as it was. An audio clip the old project did not have
        // there (added or moved) that is under way starts at once, inside the clip as playback started there would.
        if !self.live_only {
            let new: Vec<Trigger> = self
                .clips_under_way(tick)
                .into_iter()
                .filter(|t| {
                    let origin = t.origin();
                    !old.origins.contains(&origin) && !self.late.iter().any(|late| late.origin() == origin)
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
        let owed: Vec<usize> = old.inst_owed.iter().enumerate().map(|(c, &o)| if same(c) { o } else { 0 }).collect();
        let mut missed = std::mem::take(&mut old.inst_missed);
        missed.retain(|m| same(m.0));
        self.inst_owed = owed;
        self.inst_missed = missed;
        // So does the tuning its notes were given: a changed channel pitch retunes them on the next tick.
        self.inst_tuning =
            old.inst_tuning.iter().enumerate().map(|(c, &t)| if same(c) { t } else { InstTuning::default() }).collect();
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
                if new.routes.len() == o.routes.len() && new.routes.iter().zip(&o.routes).all(|(a, b)| a.dest == b.dest)
                {
                    for (a, b) in new.routes.iter_mut().zip(&mut o.routes) {
                        a.glide = b.glide;
                        a.pad = std::mem::take(&mut b.pad);
                    }
                }
                // Own effects keep their state (delay lines, envelopes) when the slot layout is unchanged; the new
                // slot LEDs and mix levels apply.
                let same = new.effects.len() == o.effects.len()
                    && new.effects.iter().zip(&o.effects).all(|(a, b)| a.slot == b.slot);
                if same {
                    for (a, b) in new.effects.iter_mut().zip(&mut o.effects) {
                        let compatible = match (&a.fx, &b.fx) {
                            (Fx::Own(_), Fx::Own(_)) => a.own_source.is_some() && a.own_source == b.own_source,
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
            let Some(r) =
                old.get(c).and_then(|o| o.reversed.get(usize::from(buf & !REVERSED).checked_sub(1)?)).cloned()
            else {
                return 0;
            };
            let of = self.adopt(old, c, r.0);
            let ch = &mut self.channels[c];
            let i = ch.reversed.iter().position(|x| Arc::ptr_eq(&x.1, &r.1)).unwrap_or_else(|| {
                ch.reversed.push((of, r.1));
                ch.reversed.len() - 1
            });
            return REVERSED | (i as u16 + 1);
        }
        let Some(k) = (buf > 0).then(|| old.get(c).and_then(|o| o.keyed.get(usize::from(buf) - 1))).flatten().cloned()
        else {
            return 0;
        };
        let ch = &mut self.channels[c];
        let i = ch.keyed.iter().position(|x| Arc::ptr_eq(&x.1, &k.1)).unwrap_or_else(|| {
            ch.keyed.push(k);
            ch.keyed.len() - 1
        });
        (i + 1) as u16
    }

    /// The tempo in force (BPM): the project's, or what tempo automation last set (spec: audio/timing.md "Tempo that
    /// changes").
    pub fn tempo(&self) -> f64 {
        self.tempo
    }

    /// Change the project tempo for subsequent ticks and for tempo-synced native effects.
    fn change_tempo(&mut self, bpm: f64) {
        if bpm.is_finite() && bpm > 0.0 && bpm != self.tempo {
            self.tempo = bpm;
            self.clock.set_tempo(self.rate, self.ppq, self.clock_tempo());
            for track in &mut self.tracks {
                for slot in &mut track.effects {
                    if let Fx::Own(effect) = &mut slot.fx {
                        effect.set_tempo(bpm);
                    }
                }
            }
        }
    }

    /// The engine's own voices sounding (sampler voices, previews; hosted instruments count theirs: spec
    /// audio/voices.md §1).
    pub fn voice_count(&self) -> usize {
        self.voices.len()
    }

    /// Notes playing at the current position, as (channel index, key).
    pub fn sounding(&self) -> impl Iterator<Item = (usize, u16)> + '_ {
        self.sounding.iter().map(|&(c, k, _)| (c, k))
    }

    /// Applies every automation clip that covers the tick starting now to its target: the curve's value one tick ahead,
    /// passed on only when it differs from the one last passed on (spec: audio/automation.md "When a clip acts").
    /// Volumes and pans glide over the tick (set in place on playback's first tick), the mixer ramps its matrix.
    /// Outside its clips a target keeps its last value.
    fn run_automation(&mut self, len: usize) {
        self.params.ticks.clear();
        self.params.point_ticks();
        let now = self.tick;
        // Values held back for late audio whose tick has come, before this tick's own (spec:
        // audio/delay-compensation.md "Automation waits for late audio").
        let mut i = 0;
        while i < self.pdc.waiting.len() {
            if self.pdc.waiting[i].0 <= now {
                let (_, target, n) = self.pdc.waiting.remove(i);
                self.auto_value(target, n, len.max(1) as u32);
            } else {
                i += 1;
            }
        }
        if self.autos.is_empty() {
            return;
        }
        let b = model::curve::tick_step(self.ppq);
        let mut values = std::mem::take(&mut self.auto_values);
        values.clear();
        for a in self.autos.iter_mut().rev() {
            // Where clips on one target overlap, the latest decides that target.
            if now < a.start || now >= a.end || a.targets.iter().all(|t| values.iter().any(|v| v.0 == *t)) {
                continue;
            }
            let pts = &self.curves[a.curve].points;
            // The value for tick `now` is the walk's after `now + 1 - start` tick steps (and the window's step first).
            let steps = now + 1 - a.start;
            let (mut walk, mut taken) = match a.walk {
                Some(w) if w.1 <= steps => w,
                _ => {
                    let Some(mut w) = model::curve::Walk::new(pts) else { continue };
                    if a.from_beat > 0.0 {
                        w.step(pts, a.from_beat);
                    }
                    (w, 0)
                }
            };
            while taken < steps {
                walk.step(pts, b);
                taken += 1;
            }
            a.walk = Some((walk, taken));
            // The level put into the clip's range and moved by its LFO, whose phase starts with the clip and whose
            // envelope is walked from the clip's start (spec: audio/automation.md "What a clip hands on", "The LFO's
            // value").
            let env = a.out.envelope(&mut a.env, steps, self.ppq);
            let n = model::clip_lfo::handed_on(a.out.out(walk.value(pts), steps, env));
            for &t in &a.targets {
                if !values.iter().any(|v| v.0 == t) {
                    values.push((t, n));
                }
            }
        }
        let len = if now == self.auto_from { 0 } else { len.max(1) as u32 };
        self.set_auto_values(values.drain(..), len);
        self.auto_values = values;
    }

    /// Passes automation values (2^30 = 1) on to their targets, each only when it differs from the one last passed on;
    /// `len`: the ticks volumes and pans glide over (0 = set in place). A value for a mixer track or slot whose audio
    /// is late waits the whole ticks that fit into the lateness; nothing waits on playback's first tick (spec:
    /// audio/delay-compensation.md "Automation waits for late audio").
    fn set_auto_values(&mut self, values: impl IntoIterator<Item = (model::target::Target, i64)>, len: u32) {
        for (target, n) in values {
            let wait = if len == 0 { 0 } else { self.wait_ticks(target) };
            if wait > 0 {
                self.pdc.queue_value(self.tick.saturating_add(wait), target, n);
            } else {
                self.auto_value(target, n, len);
            }
        }
    }

    /// Passes automation value `n` on to `target` when it differs from the one last passed on (`set_auto_values`).
    fn auto_value(&mut self, target: model::target::Target, n: i64, len: u32) {
        use model::target::Target;
        // Plugin parameters: per-tick plugins get this value, the others the curve sampled through the tick
        // (`run_param_automation`).
        if param_auto::is_param(target) {
            self.params.tick_value(target, n);
            return;
        }
        match self.auto_last.iter_mut().find(|l| l.0 == target) {
            Some(l) if l.1 == n => return,
            Some(l) => l.1 = n,
            None => self.auto_last.push((target, n)),
        }
        let v = n as f64 / 1_073_741_824.0;
        let r12800 = (12800.0 * v).round_ties_even() as i32;
        match target {
            // spec: audio/voice-levels.md "Values from automation"
            Target::ChannelVolume(c) => {
                if let Some(ch) = self.channels.get_mut(usize::from(c)) {
                    ch.glide(Some(f64::from(dsp::level::knob(r12800, dsp::level::R12800))), None, len);
                }
            }
            Target::ChannelPan(c) => {
                if let Some(ch) = self.channels.get_mut(usize::from(c)) {
                    ch.glide(None, Some(f64::from(dsp::level::knob(r12800 - 6400, dsp::level::R6400))), len);
                }
            }
            Target::ChannelPitch(c) => {
                if let Some(ch) = self.channels.get_mut(usize::from(c)) {
                    ch.retune(f64::from(laws::auto_pitch_cents(v)));
                }
            }
            Target::ChannelLevel(c, id) => {
                if let Some(ch) = self.channels.get_mut(usize::from(c)) {
                    ch.automate_level(id, v);
                }
            }
            // Volume Round(16000 v), pan Round((2 v - 1) * 6400), separation Round((2 v - 1) * 64) (spec:
            // audio/mixer.md "Changes while the song plays"). At the start of playback the gains are at their
            // targets at once.
            Target::MixerVolume(t) | Target::MixerPan(t) | Target::MixerSeparation(t) => {
                if let Some(m) = self.tracks.get_mut(usize::from(t)) {
                    match target {
                        Target::MixerVolume(_) => m.vol = (16000.0 * v).round_ties_even() as i32,
                        Target::MixerPan(_) => m.pan = ((2.0 * v - 1.0) * 6400.0).round_ties_even() as i32,
                        _ => m.sep = ((2.0 * v - 1.0) * 64.0).round_ties_even() as i32,
                    }
                    m.matrix = m.compute_matrix();
                    if len == 0 {
                        m.gains = m.matrix.map(|r| r.map(Glide::new));
                    }
                }
            }
            // Gain Round((2 v - 1) * 1800), frequency and width Round(65536 v), taken at the tick start.
            Target::MixerEq(t, band, field) => {
                if let Some(m) = self.tracks.get_mut(usize::from(t)) {
                    let value = if field == 0 {
                        ((2.0 * v - 1.0) * 1800.0).round_ties_even()
                    } else {
                        (65536.0 * v).round_ties_even()
                    };
                    m.eq.set(usize::from(band), usize::from(field), value as i32);
                }
            }
            // A send's gain curve(single(v * 1.25)), gliding like the fader's gains. Only routes the project has
            // carry sound, so a value for a send without a route does nothing.
            Target::MixerSend(t, d) => {
                if let Some(route) = self
                    .tracks
                    .get_mut(usize::from(t))
                    .and_then(|m| m.routes.iter_mut().find(|r| r.dest == usize::from(d)))
                {
                    route.gain = dsp::mixer::send_gain_auto(v);
                    if len == 0 {
                        route.glide = Glide::new(route.gain);
                    }
                }
            }
            // A slot's switch: on when Round(v) = 1 (half to even). An insert whose slots all go off, or one comes on
            // again, has its delay compensation worked out again with the next tick.
            Target::SlotOn(t, s) => {
                if let Some(m) = self.tracks.get_mut(usize::from(t)) {
                    m.set_slot_on(usize::from(s), v.round_ties_even() == 1.0);
                    self.pdc.switched = true;
                }
            }
            // A slot's mix level Round(12800 v); its dry level glides there.
            Target::SlotMix(t, s) => {
                if let Some(m) = self.tracks.get_mut(usize::from(t)) {
                    m.set_slot_mix(usize::from(s), r12800);
                    if len == 0 {
                        for fx in m.effects.iter_mut().filter(|f| f.slot == usize::from(s)) {
                            fx.dry = Glide::new(dsp::mixer::dry_level(fx.mix));
                        }
                    }
                }
            }
            // Plugin parameters: sampled through the tick by `run_param_automation`.
            // The tempo for the ticks after this one: BPM = (10000 + Round(single(v) * 512000)) / 1000 (spec:
            // audio/timing.md "Tempo that changes"; this tick's length was settled before).
            Target::Tempo => {
                let bpm = (10000.0 + (f64::from(v as f32) * 512000.0).round_ties_even()) / 1000.0;
                self.change_tempo(bpm);
            }
            // The channel rack's swing knob, mixer box and LED (spec: flp/events/automation.md "Targets"): the main
            // swing `v × 128` to the nearest step, the mixer track `v × 500` to the nearest track up to the last insert,
            // the switch on from 0.5.
            Target::MainSwing => self.set_swing(model::target::swing_of(v)),
            Target::MainPitch => self.set_main_pitch(model::target::main_pitch_of(v)),
            Target::ChannelMixerTrack(c) => {
                let last = self.tracks.len().saturating_sub(2).max(1).min(self.tracks.len() - 1);
                self.route_channel(usize::from(c), usize::from(model::target::mixer_track_of(v, last as u16)));
            }
            Target::ChannelOn(c) => self.switch_channel(usize::from(c), model::target::channel_on(v)),
            Target::ChannelParam(..) | Target::SlotParam(..) | Target::Other(_) => {}
        }
    }

    /// The project's main pitch (cents) from this tick on (spec: audio/voice-levels.md "The main pitch"): every channel
    /// that follows it has its pitch worked out again and its sounding voices follow, as for a change of the channel's
    /// own pitch; a channel that does not follow it is not touched.
    fn set_main_pitch(&mut self, cents: i32) {
        for ch in self.channels.iter_mut().filter(|c| c.main.is_some_and(|m| m != cents)) {
            ch.main = Some(cents);
            ch.retune(ch.knob);
        }
    }

    /// The main swing in force from this tick on (spec: audio/swing.md, flp/events/automation.md "Targets"). How the
    /// original's notes follow a change in the middle of a pattern was not studied (audio/automation.md "Not covered");
    /// Haze's design: the notes not started yet are placed again with the new swing, each by its own position
    /// in its pattern as the song's layout places it, and one the change moves to before now starts now. Notes already
    /// started keep their place and length.
    fn set_swing(&mut self, swing: u8) {
        if swing != self.swing {
            self.swing = swing;
            self.reswing();
        }
    }

    /// Places the notes not started yet that the swing can move ([`Swung`]) with the swing in force, keeping the list
    /// in tick order: after a change of the swing, and where playback goes on at a new place (a loop, a jump, a seek).
    fn reswing(&mut self) {
        if !self.swung {
            return;
        }
        let (now, ppq, swing) = (self.tick, self.ppq, self.swing);
        let from = self.next_trigger.min(self.triggers.len());
        let mut moved = false;
        for t in &mut self.triggers[from..] {
            let Some(s) = t.swing.as_mut() else { continue };
            let delay = swing_delay(s.position, ppq, swing, s.share);
            let tick = (s.base + u64::from(delay)).max(now);
            if (delay, tick) != (s.delay, t.tick) {
                s.delay = delay;
                (t.tick, t.end) = (tick, s.end(tick));
                moved = true;
            }
        }
        if moved {
            // Stable: notes that start together keep their order.
            self.triggers[from..].sort_by_key(|t| t.tick);
        }
    }

    /// Fills `out` with the next `out.len() / 2` stereo frames (interleaved L/R), rendering whole ticks as needed. Once
    /// playback is over the rest is silence.
    pub fn process(&mut self, out: &mut [f32]) {
        // An interrupted export must be returned to live mode on the control thread first.
        if self.plugins_offline {
            out.fill(0.0);
            return;
        }
        self.exporting = false;
        let mut at = 0;
        while at < out.len() {
            if self.out_pos >= self.out.len() {
                if self.finished() {
                    out[at..].fill(0.0);
                    return;
                }
                self.render_tick();
            }
            let n = (self.out.len() - self.out_pos).min(out.len() - at);
            out[at..at + n].copy_from_slice(&self.out[self.out_pos..self.out_pos + n]);
            self.out_pos += n;
            at += n;
        }
    }

    /// Renders the next whole tick for a stream that queues ticks ahead of its device (spec: audio/implementing.md
    /// "Playing live") and hands out its samples (interleaved L/R) with the tick and the frame it starts on, and
    /// whether it is held (paused: the position stays at that tick and frame all through it), and the frames a tick
    /// lasts there; `None` once playback is over (a live engine renders again after its next note). With delay
    /// compensation the samples are those heard now and the position where the song was when they were made (a tick's
    /// worth of samples can then span two ticks of the song).
    pub fn next_tick(&mut self) -> Option<(&[f32], f64, u64, bool, u64)> {
        if self.plugins_offline {
            return None;
        }
        self.exporting = false;
        // A tick wholly inside the head of the stream that delay compensation skips hands out nothing: on to the next.
        while self.out_pos >= self.out.len() {
            if self.finished() {
                return None;
            }
            self.render_tick();
        }
        let (from, w) = (self.out_pos, self.width());
        self.out_pos = self.out.len();
        let (tick, frame) = match self.out_held {
            true => (self.out_tick, self.out_frame),
            false => (self.out_tick + (from / w) as f64 / self.out_len as f64, self.out_frame + (from / w) as u64),
        };
        Some((&self.out[from..], tick, frame, self.out_held, self.out_len))
    }

    /// Takes a project edit in place (see [`LiveEdit`]), as a new engine for the edited project would have it.
    pub fn apply_edit(&mut self, edit: LiveEdit) {
        match edit {
            // What a new start of playback puts back (`ChannelState::reset`, `MixTrack::restore`) changes with each.
            LiveEdit::ClipGain(index, gain) => {
                // Future starts use the new level immediately. Sounding voices ramp independently.
                for t in self.triggers.iter_mut().chain(&mut self.late) {
                    if let Some(s) = t.shape.as_mut().filter(|s| s.clip == Some(index)) {
                        s.ramp_gain(0, gain, 0);
                    }
                }
                let frames = (f64::from(self.rate) * 0.005).round().max(1.0) as u64;
                for v in &mut self.voices {
                    if let Some(s) = v.shape.as_mut().filter(|s| s.clip == Some(index)) {
                        s.ramp_gain(v.age, gain, frames);
                    }
                }
                for v in &mut self.inst_shapes {
                    if v.shape.clip == Some(index) {
                        v.shape.ramp_gain(v.age, gain, frames);
                        v.sent = None;
                    }
                }
            }
            LiveEdit::ChannelVolume(c, v) => {
                if let Some(ch) = self.channels.get_mut(c) {
                    ch.glide(Some(v), None, 0);
                    ch.init_v = v;
                    ch.init.0 = ch.start_volume();
                }
            }
            LiveEdit::ChannelPan(c, p) => {
                if let Some(ch) = self.channels.get_mut(c) {
                    ch.glide(None, Some(p), 0);
                    ch.init.1 = p;
                }
            }
            LiveEdit::ChannelPitch(c, cents) => {
                if let Some(ch) = self.channels.get_mut(c) {
                    ch.init_knob = f64::from(cents);
                    ch.retune(f64::from(cents));
                    ch.init.2 = ch.base_rate;
                }
            }
            LiveEdit::ChannelEnabled(c, on) => {
                self.switch_channel(c, on);
                if let Some(ch) = self.channels.get_mut(c) {
                    ch.stored.0 = on;
                    ch.init.0 = ch.start_volume();
                }
            }
            LiveEdit::ChannelTrack(c, track) => {
                self.route_channel(c, usize::from(track));
                if let Some(ch) = self.channels.get_mut(c) {
                    ch.stored.1 = usize::from(track).min(self.tracks.len() - 1);
                }
            }
            LiveEdit::MixerVolume(t, v) | LiveEdit::MixerPan(t, v) | LiveEdit::MixerSeparation(t, v) => {
                if let Some(m) = self.tracks.get_mut(t) {
                    match edit {
                        LiveEdit::MixerVolume(..) => {
                            (m.vol, m.stored.vol) = ((v * 16000.0).round() as i32, (v * 16000.0).round() as i32)
                        }
                        LiveEdit::MixerPan(..) => {
                            (m.pan, m.stored.pan) = ((v * 6400.0).round() as i32, (v * 6400.0).round() as i32)
                        }
                        _ => (m.sep, m.stored.sep) = ((v * 64.0).round() as i32, (v * 64.0).round() as i32),
                    }
                    m.matrix = m.compute_matrix();
                }
            }
            LiveEdit::MixerEnabled(t, on) => {
                if let Some(m) = self.tracks.get_mut(t) {
                    m.on = on;
                    m.matrix = m.compute_matrix();
                }
            }
            LiveEdit::MixerSlots(t, on) => {
                if let Some(m) = self.tracks.get_mut(t) {
                    m.slots_enabled = on;
                    self.pdc.switched = true;
                }
            }
            LiveEdit::SlotOn(t, k, on) => {
                if let Some(m) = self.tracks.get_mut(t).filter(|_| k < 10) {
                    m.set_slot_on(k, on);
                    m.stored.slot_on[k] = on;
                    self.pdc.switched = true;
                }
            }
            LiveEdit::SlotMix(t, k, v) => {
                if let Some(m) = self.tracks.get_mut(t).filter(|_| k < 10) {
                    m.set_slot_mix(k, mix_level(v));
                    m.stored.slot_mix[k] = mix_level(v);
                }
            }
            LiveEdit::Send(t, d, v) => {
                if let Some(m) = self.tracks.get_mut(t) {
                    let gain = dsp::mixer::send_gain((v * 16000.0).round() as i32);
                    if let Some(i) = m.routes.iter().position(|r| r.dest == usize::from(d)) {
                        m.routes[i].gain = gain;
                        if let Some(s) = m.stored.sends.get_mut(i) {
                            *s = gain;
                        }
                    }
                }
            }
        }
    }

    /// Renders the next tick into `self.out`, in the order of spec audio/timing.md ("What a tick does"): the clock
    /// moves; control points, then automation clips; notes that end are released, then notes that start are
    /// triggered; then the tick's samples are produced.
    fn render_tick(&mut self) {
        let t0 = std::time::Instant::now();
        self.render_tick_now();
        let length = self.out_len as f32 / self.rate.max(1) as f32;
        self.multicore.note_tick(t0.elapsed().as_secs_f32(), length, self.exporting);
    }

    fn render_tick_now(&mut self) {
        // Plugins that ask are told they are on the audio thread (CLAP's thread-check), here as on the workers.
        let _audio = crate::parallel::AudioScope::enter();
        if self.held {
            return self.render_held();
        }
        if self.count_in > 0 {
            return self.render_count_in();
        }
        // A render that follows the markers goes on at the next span's start, the tick clock running on.
        if self.spans.len() > 1 && self.tick == self.spans[0].1 {
            self.spans.remove(0);
            self.jump_to(self.spans[0].0, true);
        }
        // A quantized song jump waits for a tick on its unit; markers on the tick it lands on do not act.
        if let Some((unit, to)) = self.quantized_jump
            && self.tick.is_multiple_of(unit)
            && !self.landed
        {
            self.quantized_jump = None;
            self.jump_to(to, false);
            self.landed = true;
        }
        // Time markers in live song playback (spec: audio/transport.md "Time markers in SONG mode"): they act on the
        // tick playback reaches by playing, not while the time selection loops.
        let landed = std::mem::replace(&mut self.landed, false);
        let marks_on = self.looping && !self.live_only && !self.marks.is_empty() && self.loop_range.is_none();
        if marks_on && !landed {
            match self.marks.live(self.tick, self.end_tick) {
                Some(marks::Act::Jump(to)) => self.jump_to(to, false),
                Some(marks::Act::PunchIn) => self.punched = true,
                // The hold is here already (the fade started early, below).
                Some(marks::Act::Pause) | None => {}
            }
        }
        // A Marker pause coming: the channels' fade starts so that it ends on the marker, where playback then holds.
        if marks_on
            && self.pause_at.is_none()
            && self.fade_out == 0
            && self.fade_in == 0
            && let Some(p) = self.marks.pause_ahead(self.tick).filter(|&p| p < self.end_tick)
        {
            let fade = f64::from(self.rate) * PAUSE_FADE_SECONDS;
            if ((p - self.tick - 1) as f64) * self.clock.samples_per_tick() < fade {
                let mut c = self.clock;
                let frames: usize = (self.tick..p).map(|_| c.advance().1).sum();
                self.fade_len = (frames as u32).max(1);
                self.fade_out = self.fade_len;
                self.pause_at = Some(p);
            }
        }
        // A looping engine starts again at tick 0 when the pattern is over (a song: at its Loop or Start marker), or
        // at its loop points' start on reaching their end; voices and effects carry on. Recording with Loop record
        // off, or past a Start recording marker, it runs on.
        let run_on = self.run_on.as_ref().is_some_and(|f| f.load(std::sync::atomic::Ordering::Relaxed)) || self.punched;
        // A pass of the loop that is over ends its steps, as the song's end does (`release_steps`).
        let mut pass_over = false;
        if self.looping && !run_on {
            let to = match self.loop_range.filter(|_| !self.live_only) {
                Some((a, b)) if self.tick == b => Some(a),
                Some((a, b)) if self.end_tick > 0 && self.tick >= self.end_tick && self.tick > b => Some(a),
                None if self.end_tick > 0 && self.tick >= self.end_tick => Some(self.marks.end_target(self.end_tick)),
                _ => None,
            };
            if let Some(to) = to {
                self.jump_to(to, false);
                pass_over = true;
            }
        }
        let tick = self.tick;
        // The song already ended by the tail rule: only what delay compensation skipped at the head still follows.
        let was_done = self.tail_done;
        let (start, len) = self.clock.advance();
        let song = self.transport_at(start);
        self.busy_until = None;
        // A delay that changed, or an insert whose slots all went off, works the pads out again before this tick's
        // values arrive; on the first tick they are worked out after its slot values.
        self.check_delays();
        self.run_controls(len);
        self.run_automation(len);
        self.run_param_automation(len);
        self.run_controllers(len);
        for b in &mut self.bus {
            b.clear();
            b.resize(len * 2, 0.0);
        }
        if self.pdc.first {
            self.first_plan();
        }
        // One tick before the song's end every note still sounding is released (spec: audio/timing.md).
        let song_end = !self.looping && !self.live_only && self.end_tick > 0 && tick + 1 == self.end_tick;
        self.release_notes(tick, song_end);
        if pass_over {
            self.release_steps();
        }
        self.start_notes(tick);
        // The sampler voices play into their tracks and the instruments render (on several cores while the generator
        // switch is on; spec: audio/multicore.md); the instruments' outputs join the tracks after the clicks.
        self.render_generators(len, &song, true);
        // The metronome's click enters its mixer track (spec: ui/metronome.md §4): live playback only, and no new
        // click once a song is over.
        // Counted from the start of the time-signature region the tick is in, so the accent is on its bar lines.
        let (from, beat, beats) = self.click_bars.iter().rev().find(|r| r.0 <= tick).copied().unwrap_or((
            0,
            self.beat_ticks(),
            self.beats_per_accent,
        ));
        let click = self.click_track();
        if let Some(m) = self.metronome.as_mut().filter(|_| !self.exporting && !self.live_only) {
            let start = self.looping || tick < self.end_tick;
            m.tick(tick - from, beat, beats, start, &mut self.bus[click][..len * 2]);
        }
        if !self.exporting {
            self.tap_clicks.mix(&mut self.bus[click][..len * 2]);
        }
        self.pad_voices(len);
        // Pause / resume: the sampler channels fade out of (into) the mixer's inputs; the effects behind them run on.
        // The hosted instruments are left out: at the hold they are let go of their notes and ring on.
        if self.fade_out > 0 || self.fade_in > 0 {
            let total = self.fade_len as f32;
            let (left, out) =
                if self.fade_out > 0 { (self.fade_out as f32, true) } else { (self.fade_in as f32, false) };
            for b in &mut self.bus {
                for (f, fr) in b[..len * 2].as_chunks_mut::<2>().0.iter_mut().enumerate() {
                    let down = ((left - f as f32) / total).clamp(0.0, 1.0);
                    let g = if out { down } else { 1.0 - down };
                    fr[0] *= g;
                    fr[1] *= g;
                }
            }
            if out {
                self.fade_out = self.fade_out.saturating_sub(len as u32);
                self.held = self.fade_out == 0;
                if self.held {
                    self.marker_paused = self.pause_at.take().or(self.marker_paused);
                }
            } else {
                self.fade_in = self.fade_in.saturating_sub(len as u32);
            }
        }
        self.instruments_out(len);
        // Held from here: the hosted instruments are let go of what they hold and ring on. After `instruments_out`, which
        // files the notes of this tick an instrument busy elsewhere missed: a note on among them is dropped with the
        // others it missed, or it would reach the instrument after its note off and sound on through the pause.
        if self.held {
            self.release_instruments_deferred();
        }
        for ch in &mut self.channels {
            ch.advance(len as u32);
        }
        self.tick = tick + 1;
        // A nudge pressed or let go changes the ticks after this one, as a tempo change does.
        let nudge = self
            .nudge
            .as_ref()
            .filter(|_| !self.exporting)
            .map_or(0, |n| n.load(std::sync::atomic::Ordering::Relaxed).signum());
        let halved = self
            .half
            .as_ref()
            .filter(|_| !self.exporting)
            .is_some_and(|h| h.load(std::sync::atomic::Ordering::Relaxed));
        if nudge != self.nudged || halved != self.halved {
            self.nudged = nudge;
            self.halved = halved;
            self.clock.set_tempo(self.rate, self.ppq, self.clock_tempo());
        }
        self.frame = start + len as u64;
        self.mix(len, &song);
        self.out.clear();
        self.out.extend_from_slice(&self.bus[0][..len * 2]);
        // The main volume (spec: audio/mixer.md "Main volume"): playback hears it as a ramped gain on the master; an
        // export writes the samples without it and only its tail test sees it.
        let gain = if self.exporting {
            self.main_gain
        } else {
            let mut ramp = self.main_glide.block(self.main_gain, len, dsp::glide::engine_limit(self.rate));
            if !(ramp.is_flat() && ramp.first() == 1.0) {
                for f in self.out.as_chunks_mut::<2>().0.iter_mut() {
                    let g = ramp.next();
                    f[0] *= g;
                    f[1] *= g;
                }
            }
            1.0
        };
        // The tail rule: the first quiet tick at or after the song's end is the last one. With delay compensation, and
        // the stored main volume exactly 12800, only the part of the tick the file has by then is tested: with a delay
        // of a tick or more none, and the tick counts as quiet (spec: audio/timing.md "Where the file ends").
        if !self.looping && !self.live_only && tick >= self.end_tick {
            let d = self.pdc.lag as usize;
            let pending_tail = self.exporting
                && self
                    .tracks
                    .iter()
                    .any(|t| t.slots_enabled && t.effects.iter().any(|fx| fx.on && fx.tail_frames > 0));
            let quiet = !pending_tail
                && if d > 0 && self.main_unity {
                    d >= len || (!self.inst_active && self.out[2 * d..].iter().all(|s| (s * gain).abs() < QUIET))
                } else {
                    !self.inst_active && self.out.iter().all(|s| (s * gain).abs() < QUIET)
                };
            let limit = (TAIL_LIMIT_SECONDS * f64::from(self.rate) / self.clock.samples_per_tick()) as u64;
            if quiet || tick >= self.end_tick + limit {
                self.tail_done = true;
            }
        }
        self.route_out();
        self.hand_out(tick, start, false, was_done);
        // The file keeps its length: as many frames as the head skipped follow the tick that ended the song.
        if self.tail_done && !was_done && self.pdc.lag > 0 {
            self.pdc.flush = Some(self.pdc.lag - self.pdc.head);
        }
    }

    /// What the engine itself played into each track this tick (sampler voices, the metronome's clicks) waits in the
    /// track's pad for the latest path into it (spec: audio/delay-compensation.md "Pads").
    fn pad_voices(&mut self, len: usize) {
        for (b, t) in self.bus.iter_mut().zip(&mut self.tracks) {
            t.pad.run(&mut b[..len * 2]);
        }
    }

    /// A tick of the recording count-in (`set_count_in`): handed out at the held position like a paused tick, but live
    /// notes and voices still ringing sound, and the metronome counts in.
    fn render_count_in(&mut self) {
        // Whole ticks of the count-in's own clock, so its beats fall on time.
        let done = self.count_in_len - self.count_in;
        let at = |t: u64| Clock::frame_of_tick(self.rate, self.ppq, self.tick_tempo(), t);
        let len = (at(done + 1) - at(done)).max(1) as usize;
        let mut song = self.transport_at(self.frame);
        song.playing = false;
        for b in &mut self.bus {
            b.clear();
            b.resize(len * 2, 0.0);
        }
        let (channels, w) = (&self.channels, Resampling::new(self.sinc_w, self.exporting));
        let bus = &mut self.bus;
        self.voices.retain_mut(|v| render_voice(v, channels, bus, 0, 0, len, w));
        let beat = self.beat_ticks();
        let click = self.click_track();
        if let Some(m) = self.metronome.as_mut() {
            m.count_in(done, beat, self.beats_per_accent, &mut self.bus[click][..len * 2]);
        }
        self.pad_voices(len);
        self.render_instruments(len, &song);
        for ch in &mut self.channels {
            ch.advance(len as u32);
        }
        self.count_in -= 1;
        self.finish_stationary_tick(len, &song);
    }

    /// A tick's worth of the hosted instruments and the mixer while paused (`pause`): the position, the sampler
    /// channels and the automation stay where they are; the instruments, let go of their notes, and the effects run on,
    /// so their tails ring out, and what is played live sounds. It is handed out at the held position: the tick and the
    /// frame the next tick starts on.
    fn render_held(&mut self) {
        let len = (self.clock.samples_per_tick().round() as usize).max(1);
        let mut song = self.transport_at(self.frame);
        song.playing = false;
        // Each held tick waits for its busy plugins anew, as a playing one does: a wait used up on an earlier tick
        // would leave every later moment the UI holds an effect a missed tick (heard as dropouts while tails ring).
        self.busy_until = None;
        for b in &mut self.bus {
            b.clear();
            b.resize(len * 2, 0.0);
        }
        // Held, the engine still plays what is played live (typed notes, a controller's, a tap's click), so it stays the
        // stream's engine through Pause and Stop: the song's own voices stay where they are.
        let (channels, w) = (&self.channels, Resampling::new(self.sinc_w, self.exporting));
        let bus = &mut self.bus;
        self.voices.retain_mut(|v| v.live.is_none() || render_voice(v, channels, bus, 0, 0, len, w));
        if !self.exporting {
            let click = self.click_track();
            self.tap_clicks.mix(&mut self.bus[click][..len * 2]);
        }
        self.render_instruments(len, &song);
        for ch in &mut self.channels {
            ch.advance_route(len as u32);
        }
        self.finish_stationary_tick(len, &song);
    }

    fn finish_stationary_tick(&mut self, len: usize, song: &TransportInfo) {
        self.mix(len, song);
        self.out.clear();
        self.out.extend_from_slice(&self.bus[0][..len * 2]);
        let mut ramp = self.main_glide.block(self.main_gain, len, dsp::glide::engine_limit(self.rate));
        if !(ramp.is_flat() && ramp.first() == 1.0) {
            for f in self.out.as_chunks_mut::<2>().0.iter_mut() {
                let g = ramp.next();
                f[0] *= g;
                f[1] *= g;
            }
        }
        self.route_out();
        self.hand_out(self.tick, self.frame, true, false);
    }

    /// Releases what ends on `tick`: notes whose length is over and audio clips whose end has come; with `song_end`
    /// (one tick before the song's end) every note still sounding. Audio clips are not released early: they end at
    /// their own end, which is never after the song's (spec: audio/timing.md, audio/audio-clips.md "The end of the song").
    fn release_notes(&mut self, tick: u64, song_end: bool) {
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
                let off = if end == tick { phase_frame(phase, tick_frames) as u32 } else { 0 };
                self.inst_events.push(match voice {
                    Some(v) => notes::Event { voice: Some(v), ..notes::Event::choke(ch, off, key) },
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
                self.inst_events.extend(v.ending_keys().map(|key| notes::Event::off(c, 0, key)));
            }
        }
        self.sounding.retain(|&(_, _, end)| end == u64::MAX || (end > tick && !song_end));
    }

    /// A looping playback's pass is over: the steps (notes of length 0, which have no end of their own) that hosted
    /// instruments still hold get their note offs, before the next pass starts its notes. A looping pattern never
    /// reaches the song's end, so without this every step would sound on, and pile up voices, for as long as it
    /// plays (issue #507; spec: audio/song-structure.md "A note": a step is released when the song is).
    fn release_steps(&mut self) {
        for (c, v) in self.note_voices.iter().enumerate() {
            let mono = self.channels.get(c).is_some_and(|ch| ch.rules.mono);
            self.inst_events.extend(v.step_keys(mono).map(|key| notes::Event::off(c, 0, key)));
        }
    }

    /// Triggers the notes that start on `tick`.
    fn start_notes(&mut self, tick: u64) {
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
    fn start_slide(&mut self, t: Trigger) {
        let n = t.end.map_or(0, |e| e.saturating_sub(t.tick)).min(u64::from(u32::MAX - 1)) as u32;
        let key = t.key.min(127) as u8;
        let is_layer = self.channels[t.channel].layer.is_some();
        if let Some(layer) = &self.channels[t.channel].layer {
            for (i, &c) in layer.children.iter().enumerate() {
                let hosted = self.channels.get(c).is_some_and(|ch| ch.plugin && ch.instrument.0.is_some());
                if hosted && !layer.children[..i].contains(&c) {
                    let slide = notes::Event::slide(c, 0, key, n);
                    self.inst_events.push(notes::Event { layer: Some(t.channel), colour: t.colour, ..slide });
                }
            }
        } else if self.channels[t.channel].plugin {
            if self.channels[t.channel].instrument.0.is_some() {
                self.inst_events.push(notes::Event { colour: t.colour, ..notes::Event::slide(t.channel, 0, key, n) });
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
        let moves = |v: &Voice| own(v) && v.colour == t.colour && v.cut.is_none() && v.release.is_none();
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
            s.step = (if by == 0.0 { 0.0 } else { by / steps }, d(velocity, s.velocity), d(pan, s.pan));
            s.left = n + 1;
        }
    }

    /// One step of every voice's slide glide (spec: audio/note-rules.md "Glides": each level adds its step, the target
    /// is reached by the additions, not set). The pitch moves the voice's key rate, the velocity byte its velocity
    /// level (linearly, then the velocity law), the pan its note pan.
    fn step_slides(&mut self) {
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
    fn start_trigger(&mut self, t: Trigger, step: u64) {
        // A channel that is off starts no notes (`switch_channel`); an audio clip starts, silenced by its level.
        if !self.channels[t.channel].enabled && t.cut.is_none() {
            return;
        }
        self.sounding.push((t.channel, t.key, t.end.unwrap_or(t.tick + step)));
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
                    phase_frame(t.start_phase, self.clock.next_start().saturating_sub(self.clock.start()) as usize)
                        as u32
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
                    levels: crate::NoteLevels { channel: t.colour & 15, ..t.levels },
                    cuts: t.cuts,
                    layer: t.via.map(|w| w.layer),
                    porta: t.porta,
                    voice,
                    colour: t.colour,
                });
                if let (Some(shape), Some(voice)) = (t.shape, voice) {
                    self.inst_shapes.push(InstClip { channel: t.channel, voice, shape, age: 0, sent: None });
                }
                // An audio clip ends at its cut (spec: plugins/lemon-sampler.md Â§7), or by itself at its end frame
                // on an instrument that ends it there (spec: audio/audio-clips.md "What a clip plays"): that one is
                // choked on the song's last tick if it still sounds then ("The end of the song"), and when it is looped
                // or the song ends otherwise, as every clip is. Notes end with a note off.
                let inst = self.channels[t.channel].instrument.0.as_ref();
                let ends = t.stop > 0.0
                    && inst
                        .and_then(|i| lock_busy(i, &mut self.busy_until, self.busy_wait, self.exporting))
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
                    Some(c) => self.inst_offs.push((c, t.channel, k, voice, Some(t.origin()), t.cut_phase)),
                    // A step has no end of its own: released with the song (`release_notes`).
                    None => {
                        if let Some(end) = t.end {
                            self.inst_offs.push((end, t.channel, k, None, Some(t.origin()), 0));
                        }
                    }
                }
            }
            return;
        }
        let layer = t.via.and_then(|w| self.channels.get(w.layer).map(|l| (l.layer_adds(), w.gain)));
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
                phase_frame(t.start_phase, self.clock.next_start().saturating_sub(self.clock.start()) as usize)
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
    fn hand_on(&mut self, t: Trigger, step: u64) {
        let rng = &mut self.rng;
        let Some(layer) = self.channels[t.channel].layer.as_mut() else { return };
        let picked: Vec<(usize, f64)> = layer.places(rng).map(|i| (layer.children[i], layer.gain(i))).collect();
        let r = self.channels[t.channel].rules;
        let mut cuts = (r.cut, notes::voice_group(&r, r.cut, r.cut_by, t.end.is_some()));
        if cuts.0 > 0 {
            self.inst_events.push(notes::Event::cut(t.channel, 0, cuts.0));
        }
        self.sounding.push((t.channel, t.key, t.end.unwrap_or(t.tick + step)));
        let adds = self.channels[t.channel].layer_adds();
        for (child, gain) in picked {
            let Some(ch) = self.channels.get(child).filter(|ch| ch.enabled && ch.layer.is_none()) else { continue };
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
                via: Some(Via { layer: t.channel, gain }),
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

    /// Sends this tick's note events to each instrument and mixes its output into the channel's insert with the
    /// channel's volume and pan. An instrument busy elsewhere is waited for (`lock_busy`); one still busy misses the
    /// tick and makes it up when it is reached again.
    fn render_instruments(&mut self, n: usize, song: &TransportInfo) {
        self.render_generators(n, song, false);
        self.instruments_out(n);
    }

    /// The generators of a tick (spec: audio/multicore.md): the instruments' notes worked out, then each instrument
    /// renders its channel (`instrument_job`) and, with `voices`, the sampler voices render into their tracks' inputs,
    /// on the pool while the generator switch is on. What the instruments put out waits for `instruments_out`.
    fn render_generators(&mut self, n: usize, song: &TransportInfo, voices: bool) {
        let (tick, live, offs) = (self.tick, &mut self.inst_live, &mut self.inst_offs);
        self.inst_later.retain(|&(from, ch, key, vel, end)| {
            let due = from <= tick;
            if due {
                live.push((ch, key, vel, 0));
                offs.push((end, ch, key, None, None, 0));
            }
            !due
        });
        for (ch, key, vel, midi) in self.inst_live.drain(..) {
            self.inst_events.push(if vel < 0.0 {
                notes::Event::off(ch, 0, key)
            } else {
                let on = notes::Event::on(ch, 0, key, vel);
                notes::Event { levels: crate::NoteLevels { channel: midi, ..on.levels }, ..on }
            });
        }
        notes::stable_sort_by_key(&mut self.inst_events, |e| e.off);
        self.note_rules.clear();
        self.note_rules.extend(self.channels.iter().map(|c| c.rules));
        self.note_voices.resize_with(self.channels.len(), notes::Voices::default);
        notes::apply(&self.inst_events, &self.note_rules, &mut self.note_voices, n as u32, &mut self.inst_notes);
        // Keyboard notes use their own rule state so mono and portamento work without
        // changing the song's voices on the same channel.
        let mut keyboard_changed = false;
        if !self.keyboard_events.is_empty() || !self.keyboard_voices.is_empty() {
            self.keyboard_rules.resize_with(self.channels.len(), notes::Voices::default);
            notes::apply(
                &self.keyboard_events,
                &self.note_rules,
                &mut self.keyboard_rules,
                n as u32,
                &mut self.keyboard_notes,
            );
            self.keyboard_events.clear();
            self.keyboard_notes.retain_mut(|(c, _, note)| {
                if let notes::Note::Tune(key, pitch) = *note {
                    if let Some(id) = self.keyboard_rules[*c].named_voice(key) {
                        *note = notes::Note::TuneVoice(key, pitch, id);
                    } else {
                        return false;
                    }
                }
                true
            });
            keyboard_changed = !self.keyboard_notes.is_empty();
            self.inst_notes.append(&mut self.keyboard_notes);
        }
        let limit = u64::from(self.rate) * KEYBOARD_PREVIEW_LIMIT_SECONDS;
        let rules = &mut self.keyboard_rules;
        let sounding = &self.sounding;
        let channels = &self.channels;
        self.keyboard_voices.retain_mut(|v| {
            v.age = v.age.saturating_add(n as u64);
            let sustained = channels.get(v.channel).is_some_and(|c| c.rules.mono)
                && sounding.iter().any(|&(c, _, end)| c == v.channel && end == u64::MAX);
            if !v.held && !sustained && v.age >= limit {
                self.inst_notes.push((v.channel, 0, notes::Note::KillVoice(v.key, v.id)));
                keyboard_changed = true;
                if let Some(r) = rules.get_mut(v.channel) {
                    r.forget_key(v.key);
                }
                false
            } else {
                true
            }
        });
        if keyboard_changed {
            notes::stable_sort_by_key(&mut self.inst_notes, |&(c, off, _)| (c, off));
        }
        let held = !self.inst_offs.is_empty()
            || !self.keyboard_voices.is_empty()
            || self.sounding.iter().any(|&(c, _, end)| {
                end == u64::MAX && self.channels.get(c).is_some_and(|ch| ch.instrument.0.is_some())
            });
        if held || !self.inst_events.is_empty() {
            self.inst_tail = u64::from(self.rate) * INSTRUMENT_TAIL_SECONDS;
        } else {
            self.inst_tail = self.inst_tail.saturating_sub(n as u64);
        }
        let c = self.channels.len();
        self.inst_held.clear();
        self.inst_held.resize(c, false);
        for ch in self
            .sounding
            .iter()
            .map(|s| s.0)
            .chain(self.inst_offs.iter().map(|o| o.1))
            .chain(self.keyboard_voices.iter().map(|v| v.channel))
        {
            if let Some(h) = self.inst_held.get_mut(ch) {
                *h = true;
            }
        }
        if self.inst_owed.len() < c {
            self.inst_owed.resize(c, 0);
        }
        if self.inst_tuning.len() < c {
            self.inst_tuning.resize(c, InstTuning::default());
        }
        self.inst_shape_channels.clear();
        self.inst_shape_channels.extend(self.inst_shapes.iter().map(|s| s.channel));
        let cx = InstCx {
            n,
            rate: self.rate,
            song,
            export: self.exporting,
            wait: self.busy_wait,
            channels: &self.channels,
            notes: &self.inst_notes,
            missed: &self.inst_missed,
            releases: &self.deferred_releases,
            midi: &self.inst_midi,
            mixer_midi: &self.mixer_midi,
            params: &self.params,
            shapes: multicore::Shapes::of(&mut self.inst_shapes, &self.inst_shape_channels),
            held: &self.inst_held,
            auto_bypass: auto_bypass::enabled(),
            preparation: &self.preparation,
        };
        let parts = multicore::GenParts {
            tuning: &mut self.inst_tuning,
            owed: &mut self.inst_owed,
            pads: &mut self.pdc.chan_pad,
            until: &mut self.busy_until,
            voices: voices.then_some((&mut self.voices, self.sinc_w)),
            bus: &mut self.bus,
        };
        self.multicore.generators(&cx, parts);
        if voices {
            self.playlist_peaks.fill(0.0);
            for v in &self.voices {
                if let Some(peak) = v.playlist_track.and_then(|t| self.playlist_peaks.get_mut(usize::from(t))) {
                    *peak = peak.max(v.activity_peak);
                }
            }
        }
    }

    /// Peaks of rendered Playlist audio-clip voices, before mixer effects, for the last tick.
    pub fn playlist_peaks(&self) -> &[f32] {
        &self.playlist_peaks
    }

    /// The instruments' outputs of the tick join their channels' inserts, in channel order; an instrument that missed
    /// the tick owes its notes and frames, a delay that changed works the pads out again with the next tick.
    fn instruments_out(&mut self, n: usize) {
        let mut active = false;
        let mut extra_out = std::mem::take(&mut self.extra_out);
        extra_out.clear();
        for (c, o) in self.multicore.instruments() {
            if !o.ran {
                // Still busy: it misses the tick. Its notes wait and its frames are owed, so it stays in time.
                self.params.resend_channel(c);
                let first = self.inst_notes.partition_point(|e| e.0 < c);
                self.inst_missed
                    .extend(self.inst_notes[first..].iter().take_while(|e| e.0 == c).map(|&(c, _, note)| (c, note)));
                self.missed += 1;
                continue;
            }
            // Its delay, read while it was held: a change works the pads out again with the next tick.
            if let Some(d) = self.pdc.chan_delay.get_mut(c).filter(|d| **d != o.delay) {
                *d = o.delay;
                self.pdc.due = true;
            }
            // A sample that is still playing must not be cut off by the idle tail.
            active |= o.active;
            if let Some(peak) = self
                .instrument_playlist_tracks
                .get(c)
                .copied()
                .flatten()
                .and_then(|track| self.playlist_peaks.get_mut(usize::from(track)))
            {
                for &sample in &o.buf {
                    *peak = peak.max(sample.abs());
                }
            }
            for (x, s) in self.bus[self.channels[c].insert].iter_mut().zip(&o.buf) {
                *x += *s;
            }
            if !self.channels[c].outputs.is_empty() {
                extra_out.push(c);
            }
        }
        // Extra outputs join the tracks after the channel's own, each padded to be as late as that track's latest
        // path (spec: audio/multi-output.md).
        for &c in &extra_out {
            let tracks = self.bus.len();
            let pads = &mut self.pdc.out_pads;
            if pads.len() <= c {
                pads.resize_with(c + 1, Vec::new);
            }
            let Some(o) = self.multicore.instrument_out_mut(c) else { continue };
            for (k, buf) in o.extra.iter_mut().enumerate() {
                let Some(t) = self.channels[c].output_track(k, tracks) else { continue };
                if let Some(p) = pads[c].get_mut(k) {
                    p.run(buf);
                }
                for (x, s) in self.bus[t].iter_mut().zip(buf.iter()) {
                    *x += *s;
                }
            }
        }
        self.extra_out = extra_out;
        self.midi_order.clear();
        while let Some(event) = self.mixer_midi.pop() {
            self.midi_order.push(event);
        }
        self.midi_order.sort_unstable_by_key(|(channel, order, event)| (event.offset, *channel, *order));
        self.midi_events.clear();
        self.midi_events.extend(self.midi_order.iter().map(|(_, _, event)| *event));
        // The missed notes and controller messages of the instruments that ran have been sent.
        let ran = |c: usize| self.multicore.instrument_ran(c);
        self.inst_missed.retain(|m| !ran(m.0));
        self.deferred_releases.retain(|r| !ran(r.channel));
        self.inst_midi.retain(|m| !ran(m.0));
        self.inst_events.clear();
        // A clip's shape is kept half a second past its end (the choke's own fade).
        let tail = u64::from(self.rate / 2);
        for s in &mut self.inst_shapes {
            s.age += n as u64;
        }
        self.inst_shapes.retain(|s| s.shape.since + s.age < s.shape.total.saturating_add(tail));
        self.inst_active = active;
        if active {
            self.inst_tail = u64::from(self.rate) * INSTRUMENT_TAIL_SECONDS;
        }
    }

    /// On a device (`set_device`): the tick's master, in `out`, goes to the master's output pair and joins the tracks'
    /// direct outputs; `out` then holds every pair (spec: audio/track-io.md §2.2).
    fn route_out(&mut self) {
        let Some(io) = self.io.as_mut() else { return };
        let w = 2 * io.pairs;
        io.direct.resize(self.out.len() / 2 * w, 0.0);
        if let Some(p) = usize::try_from(self.tracks[0].output).ok().filter(|&p| p < io.pairs) {
            for (d, s) in io.direct.chunks_exact_mut(w).zip(self.out.as_chunks::<2>().0.iter()) {
                d[2 * p] += s[0];
                d[2 * p + 1] += s[1];
            }
        }
        std::mem::swap(&mut self.out, &mut io.direct);
    }

    /// The mixer over this tick: each track's effects, then its gain / pan (ramped over the tick after an edit), then
    /// its output added into its destinations; the master's output is the song. The tracks run in processing order, or
    /// on several cores with the same result (`multicore`; spec: audio/multicore.md).
    fn mix(&mut self, frames: usize, song: &TransportInfo) {
        let limit = dsp::glide::engine_limit(self.rate);
        // The device's inputs over this tick, read whether a track hears them or not (a track that starts to monitor
        // hears what arrives from then on), and the pairs the tracks' direct outputs are added into.
        if let Some(io) = self.io.as_mut() {
            io.direct.clear();
            io.direct.resize(frames * 2 * io.pairs, 0.0);
            if let Some(i) = io.input.as_mut() {
                io.inputs.resize(frames * i.channels(), 0.0);
                i.read(&mut io.inputs);
            }
        }
        // On the first tick the slot values arrived before delay compensation was worked out.
        if !self.pdc.delivered {
            for &t in &self.order {
                self.params.deliver_slots(t, &self.tracks[t].effects);
            }
        }
        let wave_frame = self.wave_frame.map(|f| (f, u64::from((self.rate / 100).max(1))));
        let (io, direct) = match self.io.as_mut() {
            Some(DeviceIo { input, pairs, inputs, direct }) => {
                (Some((&inputs[..], input.as_ref().map_or(0, |i| i.channels()), *pairs)), Some(direct))
            }
            None => (None, None),
        };
        let cx = multicore::MixCx {
            preparation: &self.preparation,
            wave_frame,
            rate: self.rate,
            limit,
            song,
            frames,
            midi: &self.midi_events,
            master_fx: self.master_fx,
            insert_fx: self.insert_fx,
            auto_bypass: auto_bypass::enabled(),
            io,
            keys: multicore::Keys::of(&mut self.key_out),
            export: self.exporting,
            wait: self.busy_wait,
            // The tick being mixed is the one before `tick`.
            record: self.record.as_deref().filter(|_| song.playing).map(|r| (r, self.tick.saturating_sub(1))),
            tick: (self.tick.saturating_sub(1), self.ppq),
        };
        let parts = multicore::MixParts {
            order: &self.order,
            tracks: &mut self.tracks,
            bus: &mut self.bus,
            capture: self.capture.as_deref_mut(),
            cap_skip: &mut self.pdc.cap_skip,
            direct,
            until: &mut self.busy_until,
            missed: &mut self.missed,
        };
        let moved = self.multicore.mix(parts, &cx);
        if let Some(frame) = self.wave_frame.as_mut() {
            *frame += frames as u64;
        }
        self.pdc.delivered = false;
        // A slot that reported another delay: the pads are worked out again with the next tick.
        if moved {
            self.pdc.due = true;
        }
    }

    /// The transport hosted plugins see at `frame` (spec: plugins/vst3-hosting.md Â§1): the project tempo,
    /// in the project's time signature, with the pattern loop while looping. The tempo is the one the ticks run at, in
    /// quarter notes (`tick_tempo`): what FL tells plugins in a bar of other than 4 steps per beat is not measured.
    fn transport_at(&self, frame: u64) -> TransportInfo {
        let mut start = TransportInfo {
            // Live audition continues processing plugins while the song transport is stopped.
            playing: !self.live_only,
            tempo: self.tick_tempo(),
            frame: 0,
            beats: 0.0,
            bar_start: 0.0,
            bar: 0,
            numerator: self.signature.0,
            denominator: self.signature.1,
            looping: None,
        };
        if self.looping && !self.live_only {
            let ppq = f64::from(self.ppq);
            match self.loop_range {
                Some((a, b)) => start.looping = Some((a as f64 / ppq, b as f64 / ppq)),
                None if self.end_tick > 0 => start.looping = Some((0.0, self.end_tick as f64 / ppq)),
                None => {}
            }
        }
        start.advanced(frame, self.rate)
    }

    /// Loop point or marker jump: on to tick `to`, back or forward (sounding notes keep their remaining length). Away
    /// from tick 0 it lands as a seek does: control points before it applied, audio clips under way started from where
    /// they have got to. With `keep_clock` (a render's skip, spec: audio/song-structure.md "Time markers") the tick
    /// clock and the sample count run on; else the clock is the one of tick `to`.
    fn jump_to(&mut self, to: u64, keep_clock: bool) {
        // Scheduled ends move with the position: `back` ticks earlier (negative: later).
        let back = self.tick as i64 - to as i64;
        let shift = |t: u64| (t as i64 - back).max(0) as u64;
        // Audio clips end at the loop point: the replay starts them again (from the top, or where they are under way
        // at `to`), so one running on past the loop's end would sound twice, and once more every loop.
        self.voices.retain(|v| v.cut.is_none());
        // So do audio clips a hosted instrument plays (their end is a choke of that voice).
        let events = &mut self.inst_events;
        self.inst_offs.retain(|&(_, ch, key, voice, _, _)| {
            let Some(v) = voice else { return true };
            events.push(notes::Event { voice: Some(v), ..notes::Event::choke(ch, 0, key) });
            false
        });
        for o in &mut self.inst_offs {
            o.0 = shift(o.0);
        }
        for v in &mut self.voices {
            v.cut = v.cut.map(shift);
            v.release_at = v.release_at.map(shift);
        }
        if !keep_clock {
            if to == 0 {
                self.clock.restart();
            } else {
                self.clock = Clock::at_tick(self.rate, self.ppq, self.tick_tempo(), to);
            }
        }
        self.tick = to;
        self.frame = self.clock.next_start();
        self.next_trigger = self.triggers.partition_point(|t| t.tick < to);
        // Control points replay from the top: until the first one the channel has its own settings, and mixer tracks
        // glide back to theirs until automation hands its values on again (a Haze choice; FL's behaviour at
        // the loop point is not measured).
        for t in &mut self.tracks {
            t.restore(false);
        }
        self.sync_controls(to);
        if to > 0 {
            self.late = self.clips_under_way(to);
            if self.truncated_on_transport {
                let notes = self.notes_under_way(to);
                self.late.extend(notes);
            }
        }
        for s in &mut self.sounding {
            if s.2 != u64::MAX {
                s.2 = shift(s.2);
            }
        }
        self.sounding.retain(|&(_, _, end)| end > 0);
        // Delay compensation keeps its pads; values still waiting for late audio are dropped, and the slot switches put
        // back may have switched an insert's slots all off or one on again.
        self.pdc.waiting.clear();
        self.pdc.switched = true;
        // A song back at its start: the initial values first, then automation clips act there as usual.
        if to == 0 && !self.init.is_empty() {
            let init = std::mem::take(&mut self.init);
            self.set_auto_values(init.iter().copied(), 0);
            self.init = init;
        }
    }

    /// Renders the whole song: every tick up to the first quiet one at or after the song's end (spec: audio/timing.md,
    /// tail "leave remainder"). The length is a whole number of ticks. `_block` is kept for callers of the
    /// block-based engine.
    pub fn render_all(&mut self, _block: usize) -> Vec<f32> {
        let mut out = Vec::new();
        self.render_ticks(usize::MAX, &mut out);
        out
    }

    /// `render_all` in steps (an export with a progress bar): appends up to `ticks` more ticks to `out`; true once the
    /// song is over. Call on the export thread with live processing stopped. An interrupted export must call
    /// [`Self::prepare_live`] on the control thread before resuming live processing.
    pub fn render_ticks(&mut self, ticks: usize, out: &mut Vec<f32>) -> bool {
        self.set_plugins_offline(true);
        self.exporting = true;
        out.extend_from_slice(&self.out[self.out_pos..]);
        self.out_pos = self.out.len();
        for _ in 0..ticks {
            if self.finished() {
                self.set_plugins_offline(false);
                return true;
            }
            self.render_tick();
            out.extend_from_slice(&self.out);
            self.out_pos = self.out.len();
        }
        let finished = self.finished();
        if finished {
            self.set_plugins_offline(false);
        }
        finished
    }
}

/// Resampling window half-width in source samples.
const SINC_W: f64 = 13.5;

/// Adds one voice into its channel's insert bus for block frames `offset..end`.
/// Returns false when the voice has finished.
///
/// The gain ramps from the voice's last gain to the channel's current one over the span (no
/// change = constant). Rate 1 copies samples exactly. Other rates use a Blackman-windowed sinc with a fixed
/// 13.5-sample window; above rate 1 the cutoff drops to the output Nyquist (`1/rate`).
// spec: audio/sampler-playback.md (resampling)
/// The place in `ch.keyed` of the copy of its sample stretched for `key`, made when missing (realtime stretch methods
/// only): the channel's pitch with its fine tune, root and main pitch, and the stretch's own included.
/// The bit of a voice's buffer number that plays the buffer reversed (`ChannelState::reversed`).
const REVERSED: u16 = 0x8000;

/// The reversed copy of channel buffer `buf` (made the first time a reversed clip asks for it, kept in `library` for
/// the engines built after it): its buffer number.
fn reversed_copy(ch: &mut ChannelState, library: &mut SampleLibrary, buf: u16) -> Option<u16> {
    if let Some(i) = ch.reversed.iter().position(|r| r.0 == buf) {
        return Some(REVERSED | (i as u16 + 1));
    }
    let rev = library.reversed(ch.buffer(buf)?);
    ch.reversed.push((buf, rev));
    Some(REVERSED | ch.reversed.len() as u16)
}

fn keyed_copy(ch: &mut ChannelState, library: &mut SampleLibrary, key: u16) -> Option<usize> {
    let (Some((factor, cents)), Some(s)) = (ch.realtime, ch.sample.clone()) else { return None };
    Some(match ch.keyed.iter().position(|k| k.0 == key) {
        Some(i) => i,
        None => {
            let transpose =
                laws::playback_rate(key, 0) * laws::cents_rate(ch.pitch_from_60()) * 2f64.powf(cents / 1200.0);
            ch.keyed.push((key, library.stretched(&s, stretched_frames(s.frames(), factor), transpose)));
            ch.keyed.len() - 1
        }
    })
}

/// A project edit a playing engine can take in place ([`Engine::apply_edit`]), so that moving a knob or a switch does
/// not build a new engine: the channels' volume, pan and pitch knobs and switch, and the mixer tracks' volume, pan,
/// separation, switch, effects switch, slot switches and mix levels and send levels, by index, as `Channel` and
/// `MixerTrack` hold them. Each holds when playback starts again elsewhere, as the project's own value would.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LiveEdit {
    ClipGain(usize, f32),
    ChannelVolume(usize, f64),
    ChannelPan(usize, f64),
    ChannelPitch(usize, i32),
    ChannelEnabled(usize, bool),
    /// Mixer destination of a channel, including its voices already playing.
    ChannelTrack(usize, u16),
    MixerVolume(usize, f64),
    MixerPan(usize, f64),
    MixerSeparation(usize, f64),
    MixerEnabled(usize, bool),
    /// The track's "effect slots enabled" switch.
    MixerSlots(usize, bool),
    /// Track, slot, switch.
    SlotOn(usize, usize, bool),
    /// Track, slot, mix level 0..1.
    SlotMix(usize, usize, f64),
    /// Track, the track number it sends to (a route both projects have), level 0..1.
    Send(usize, u16, f64),
}

impl LiveEdit {
    /// `project` as this edit leaves it.
    pub fn apply_to(self, project: &mut Project) {
        let channel = |p: &mut Project, c: usize, f: &mut dyn FnMut(&mut model::Channel)| {
            if let Some(ch) = p.channels.get_mut(c) {
                f(ch);
            }
        };
        match self {
            LiveEdit::ClipGain(i, v) => {
                if let Some(c) = project.arrangement_mut().and_then(|a| a.clips.get_mut(i)) {
                    c.set_gain(v);
                }
            }
            LiveEdit::ChannelVolume(c, v) => channel(project, c, &mut |ch| ch.volume = v),
            LiveEdit::ChannelPan(c, p) => channel(project, c, &mut |ch| ch.pan = p),
            LiveEdit::ChannelPitch(c, cents) => channel(project, c, &mut |ch| ch.pitch_cents = cents),
            LiveEdit::ChannelEnabled(c, on) => channel(project, c, &mut |ch| ch.enabled = on),
            LiveEdit::ChannelTrack(c, t) => channel(project, c, &mut |ch| ch.mixer_track = t),
            LiveEdit::MixerEnabled(t, on) => {
                if let Some(m) = project.mixer.get_mut(t) {
                    m.enabled = on;
                }
            }
            LiveEdit::MixerSlots(t, on) => {
                if let Some(m) = project.mixer.get_mut(t) {
                    m.slots_enabled = on;
                }
            }
            LiveEdit::SlotOn(t, k, on) => {
                if let Some(s) = project.mixer.get_mut(t).and_then(|m| m.slot_on.get_mut(k)) {
                    *s = on;
                }
            }
            LiveEdit::SlotMix(t, k, v) => {
                if let Some(s) = project.mixer.get_mut(t).and_then(|m| m.slot_mix.get_mut(k)) {
                    *s = v;
                }
            }
            LiveEdit::Send(t, d, v) => {
                if let Some(m) = project.mixer.get_mut(t) {
                    match m.send_levels.iter_mut().find(|(x, _)| *x == d) {
                        Some(l) => l.1 = v,
                        None => m.send_levels.push((d, v)),
                    }
                }
            }
            LiveEdit::MixerVolume(t, v) => {
                if let Some(m) = project.mixer.get_mut(t) {
                    m.volume = Some(v);
                }
            }
            LiveEdit::MixerPan(t, v) => {
                if let Some(m) = project.mixer.get_mut(t) {
                    m.pan = Some(v);
                }
            }
            LiveEdit::MixerSeparation(t, v) => {
                if let Some(m) = project.mixer.get_mut(t) {
                    m.stereo_separation = Some(v);
                }
            }
        }
    }
}

/// The edits that turn `sent` into `new`, when those are all that differ and there is one at least; `sent` is left with
/// them applied. `None`: something else differs, or nothing does, and a new engine is built as ever (it also reads the
/// program's settings). A track's level that goes unset is not such an edit.
pub fn live_edits(sent: &mut Project, new: &Project) -> Option<Vec<LiveEdit>> {
    if sent.channels.len() != new.channels.len() || sent.mixer.len() != new.mixer.len() {
        return None;
    }
    let mut edits = Vec::new();
    if sent.arrangement_index() != new.arrangement_index() {
        return None;
    }
    match (sent.arrangement(), new.arrangement()) {
        (Some(a), Some(b)) if a.clips.len() == b.clips.len() => {
            for (i, (a, b)) in a.clips.iter().zip(&b.clips).enumerate() {
                if a.gain() != b.gain() {
                    edits.push(LiveEdit::ClipGain(i, b.gain()));
                }
            }
        }
        (None, None) => {}
        _ => return None,
    }
    for (c, (a, b)) in sent.channels.iter().zip(&new.channels).enumerate() {
        if a.volume != b.volume {
            edits.push(LiveEdit::ChannelVolume(c, b.volume));
        }
        if a.pan != b.pan {
            edits.push(LiveEdit::ChannelPan(c, b.pan));
        }
        if a.pitch_cents != b.pitch_cents {
            edits.push(LiveEdit::ChannelPitch(c, b.pitch_cents));
        }
        if a.enabled != b.enabled {
            edits.push(LiveEdit::ChannelEnabled(c, b.enabled));
        }
        if a.mixer_track != b.mixer_track {
            edits.push(LiveEdit::ChannelTrack(c, b.mixer_track));
        }
    }
    for (t, (a, b)) in sent.mixer.iter().zip(&new.mixer).enumerate() {
        if let (true, Some(v)) = (a.volume != b.volume, b.volume) {
            edits.push(LiveEdit::MixerVolume(t, v));
        }
        if let (true, Some(v)) = (a.pan != b.pan, b.pan) {
            edits.push(LiveEdit::MixerPan(t, v));
        }
        if let (true, Some(v)) = (a.stereo_separation != b.stereo_separation, b.stereo_separation) {
            edits.push(LiveEdit::MixerSeparation(t, v));
        }
        if a.enabled != b.enabled {
            edits.push(LiveEdit::MixerEnabled(t, b.enabled));
        }
        if a.slots_enabled != b.slots_enabled {
            edits.push(LiveEdit::MixerSlots(t, b.slots_enabled));
        }
        for k in 0..a.slot_on.len().min(b.slot_on.len()) {
            if a.slot_on[k] != b.slot_on[k] {
                edits.push(LiveEdit::SlotOn(t, k, b.slot_on[k]));
            }
        }
        for k in 0..a.slot_mix.len().min(b.slot_mix.len()) {
            if a.slot_mix[k] != b.slot_mix[k] {
                edits.push(LiveEdit::SlotMix(t, k, b.slot_mix[k]));
            }
        }
        // Levels of the routes both have; a route added or taken away is a new engine.
        if a.routes == b.routes {
            for &(d, v) in &b.send_levels {
                if a.send_levels.iter().find(|(x, _)| *x == d).map(|l| l.1) != Some(v) && b.routes.contains(&d) {
                    edits.push(LiveEdit::Send(t, d, v));
                }
            }
        }
    }
    if edits.is_empty() {
        return None;
    }
    for e in &edits {
        e.apply_to(sent);
    }
    (*sent == *new).then_some(edits)
}

/// A scheduled note on the song's tick line.
#[derive(Debug, Clone, Copy)]
struct Sched {
    playlist_track: Option<u16>,
    tick: u64,
    start_phase: u16,
    channel: usize,
    key: u16,
    /// Note fine pitch byte, 120 = none.
    fine: u8,
    velocity: u8,
    /// Note pan byte, 64 = center.
    pan: u8,
    /// Note mod X / mod Y bytes, 128 = none.
    mod_x: u8,
    mod_y: u8,
    /// Tick at which the voice is cut (audio clip end).
    cut: Option<u64>,
    cut_phase: u16,
    /// Note length in ticks (0 = a step: it has no end of its own).
    len: u64,
    /// Seconds into the sample where the voice starts (audio clip window start).
    from_s: f64,
    /// Seconds into the sample where an audio clip's window ends (`None`: the sample's end).
    to_s: Option<f64>,
    /// An audio clip's own pitch beyond its key, in cents, and its reverse switch (spec: ui/audio-clip-pitch-reverse.md).
    cents: i32,
    reverse: bool,
    /// An audio clip's fades and gain.
    clip: Option<ClipFx>,
    /// A slide note.
    slide: bool,
    /// The note's colour group.
    colour: u8,
    /// The note's own portamento switch.
    porta: bool,
    /// A note the main swing can move.
    swing: Option<Swung>,
}

impl Sched {
    fn note(tick: u64, n: &model::Note) -> Self {
        Sched {
            playlist_track: None,
            tick,
            start_phase: 0,
            channel: usize::from(n.channel),
            key: n.key,
            fine: n.fine_pitch,
            velocity: n.velocity,
            pan: n.pan,
            mod_x: n.mod_x,
            mod_y: n.mod_y,
            cut: None,
            cut_phase: 0,
            len: u64::from(n.length),
            from_s: 0.0,
            to_s: None,
            cents: 0,
            reverse: false,
            clip: None,
            slide: n.slide(),
            colour: n.colour(),
            porta: n.porta(),
            swing: None,
        }
    }
}

/// Swing delay of a note in whole ticks (spec: audio/swing.md). With a sixteenth `step = PPQ / 4` and `half = step / 2`,
/// only notes in the first half of an odd-numbered step (counted from 0 at the pattern start) move, by
/// `Trunc(swing * share / (128 * 128) * (half - offset))` ticks: a note on the step moves half a step at full swing,
/// and at full swing every note of that half lands on the step's middle. `share` is the channel's share (0..=128).
pub fn swing_delay(position: u32, ppq: u16, swing: u8, share: u16) -> u32 {
    let step = u32::from(ppq) / 4;
    if swing == 0 || step == 0 {
        return 0;
    }
    let half = f64::from(step) / 2.0;
    let (index, offset) = (position / step, position % step);
    if index % 2 == 0 || f64::from(offset) >= half {
        return 0;
    }
    ((f64::from(swing) * f64::from(share)) / (128.0 * 128.0) * (half - f64::from(offset))).trunc() as u32
}

/// The channel's share of the swing as stored (0..=128) from the Misc tab value.
fn swing_share(project: &Project, channel: u16) -> u16 {
    project.channels.get(usize::from(channel)).map_or(128, |c| (c.misc.swing.clamp(0.0, 1.0) * 128.0).round() as u16)
}

/// Schedules a note whose pattern starts at tick `start` (may be negative: a clip that begins inside its pattern).
/// With `swing` the note's start moves by its position inside the pattern; `cap` is the tick at which a note with a
/// length is released at the latest (a clip's end with "play truncated notes"; steps keep their own release). A
/// repeating note is retriggered at every multiple of its interval inside its length (spec:
/// audio/pattern-controls.md, note repeat); a plain step counts as one step long for that. A note the swing can move
/// keeps what `Engine::set_swing` needs to move it again ([`Swung`]); its repeats keep their number.
fn push_note(out: &mut Vec<Sched>, start: i64, n: &model::Note, project: &Project, swing: bool, cap: Option<u64>) {
    let ppq = project.ppq.max(1);
    let share = swing_share(project, n.channel);
    let delay = if swing { swing_delay(n.position, ppq, project.swing.unwrap_or(0), share) } else { 0 };
    let first = start + i64::from(n.position) + i64::from(delay);
    if first < 0 {
        return;
    }
    let mut first = Sched::note(first as u64, n);
    // Truncate swing notes: a swung note with a length keeps its end (spec: audio/swing.md, Haze's rule).
    let keep_end = n.length > 0 && project.channels.get(usize::from(n.channel)).is_some_and(|c| c.misc.truncate_swing);
    if delay > 0 && keep_end {
        first.len = first.len.saturating_sub(u64::from(delay)).max(1);
    }
    // Swing can move it: in the first half of an odd step, on a channel with a share.
    let movable = swing && swing_delay(n.position, ppq, 128, share) > 0;
    let swung = |off: u64| {
        movable.then(|| Swung {
            base: first.tick - u64::from(delay) + off,
            position: n.position,
            share,
            delay,
            len: u64::from(n.length).saturating_sub(off),
            keep_end,
            cap,
        })
    };
    let span = if n.length > 0 { first.len } else { u64::from(ppq / 4).max(1) };
    let capped = |s: Sched| match cap {
        Some(c) if s.len > 0 => Sched { len: s.len.min(c.saturating_sub(s.tick)), ..s },
        _ => s,
    };
    match n.repeat_ticks(ppq) {
        Some(interval) => {
            let mut off = 0;
            while off < span {
                let len = if n.length > 0 { first.len - off } else { 0 };
                let s = capped(Sched { tick: first.tick + off, len, swing: swung(off), ..first });
                if n.length == 0 || s.len > 0 {
                    out.push(s);
                }
                off += u64::from(interval.max(1));
            }
        }
        None => {
            let s = capped(Sched { swing: swung(0), ..first });
            if n.length == 0 || s.len > 0 {
                out.push(s);
            }
        }
    }
}

/// Where a pattern clip plays (spec: audio/song-structure.md, "Song mode"): its pattern time `[from, from + len)`, the
/// tick its pattern time starts at, its own end on the song, and the tick from which it starts no more notes (the
/// next clip of the same pattern taking the pattern over, or its end).
#[derive(Debug, Clone, Copy)]
struct PatternPlay {
    pattern: u16,
    track: u16,
    from: u64,
    len: u64,
    origin: i64,
    end: u64,
    starts_until: u64,
}

/// The pattern clips that play, with their windows. A clip whose start offset is negative (uncut) plays the whole
/// pattern, whatever length its record stores. A pattern has one play position: a later clip of the same pattern
/// takes it over from its start, and of two clips that start on the same tick only the later one in the file plays.
/// Muted clips and clips on a switched-off track play nothing and take nothing over.
fn pattern_plays(project: &Project, clips: &[model::Clip]) -> Vec<PatternPlay> {
    let mut list: Vec<(usize, &model::Clip, u16)> = clips
        .iter()
        .enumerate()
        .filter(|(_, c)| clip_audible(project, c))
        .filter_map(|(i, c)| match c.source {
            ClipSource::Pattern(n) => Some((i, c, n)),
            _ => None,
        })
        .collect();
    list.sort_by_key(|&(i, c, n)| (n, c.position, i));
    let mut out = Vec::new();
    for (k, &(_, c, n)) in list.iter().enumerate() {
        let later = &list[k + 1..];
        if later.first().is_some_and(|&(_, d, m)| m == n && d.position == c.position) {
            continue;
        }
        let (from, len) = match c.window {
            Some(w) => (w.0.max(0.0).round() as u64, u64::from(c.length)),
            None => (0, pattern_length(project, n)),
        };
        let start = u64::from(c.position);
        let end = start + len;
        let takeover =
            later.iter().take_while(|&&(_, _, m)| m == n).map(|&(_, d, _)| u64::from(d.position)).find(|&p| p > start);
        out.push(PatternPlay {
            pattern: n,
            track: c.track,
            from,
            len,
            origin: i64::from(c.position) - from as i64,
            end,
            starts_until: end.min(takeover.unwrap_or(u64::MAX)),
        });
    }
    out
}

/// Control points as (tick, target word, value): a pattern's own, or those of every pattern clip of the playlist
/// (spec: audio/pattern-controls.md, audio/song-structure.md "Control points").
fn schedule_controls(project: &Project, mode: PlayMode) -> Vec<(u64, u32, i32)> {
    let points = |n: u16| project.patterns.iter().find(|p| p.number == n).map(|p| p.controls.as_slice()).unwrap_or(&[]);
    let place = |out: &mut Vec<_>, n: u16| {
        for c in points(n) {
            out.push((u64::from(c.position), c.kind, c.value));
        }
    };
    let mut out = Vec::new();
    match mode {
        PlayMode::Pattern(n) => place(&mut out, n),
        PlayMode::Song => {
            let clips = project.arrangement().map(|a| a.clips.as_slice()).unwrap_or(&[]);
            // Points inside a clip's window act, placed with the clip like notes.
            for play in pattern_plays(project, clips) {
                for p in points(play.pattern)
                    .iter()
                    .filter(|p| u64::from(p.position) >= play.from && u64::from(p.position) < play.from + play.len)
                {
                    let tick = play.origin + i64::from(p.position);
                    if tick >= 0 && (tick as u64) < play.starts_until {
                        out.push((tick as u64, p.kind, p.value));
                    }
                }
            }
        }
    }
    out
}

/// What a control point's target word sets: a channel's own setting below the project's place, else the target an
/// automation link with that word names (spec: audio/automation.md "Pattern control points"). A channel's switch and
/// mixer track are set as a clip sets them (`point_level`).
fn ctl_to(kind: u32) -> CtlTo {
    use model::target::{self, CHANNEL_MIXER_TRACK, CHANNEL_ON, PLUGIN_PARAM};
    let (place, id) = ((kind >> 16) as u16, kind as u16);
    if place < 0x4000 && id < PLUGIN_PARAM && id != CHANNEL_ON && id != CHANNEL_MIXER_TRACK {
        return CtlTo::Channel(usize::from(place), id);
    }
    match target::decode(kind) {
        t @ (Target::ChannelParam(..) | Target::SlotParam(..)) => CtlTo::Param(t, None),
        t => CtlTo::Target(t),
    }
}

/// The automation level (0..1) a point's value in its setting's own unit stands for: the inverse of what a clip's
/// level becomes (`Engine::auto_value`; spec: audio/automation.md "Pattern control points"). `None` for the targets a
/// point does not move (a send's unit is not measured).
fn point_level(t: Target, value: i32) -> Option<f64> {
    let v = f64::from(value);
    Some(match t {
        Target::MixerVolume(_) => v / 16000.0,
        Target::MixerPan(_) => (v / 6400.0 + 1.0) / 2.0,
        Target::MixerSeparation(_) => (v / 64.0 + 1.0) / 2.0,
        Target::MixerEq(_, _, 0) => (v / 1800.0 + 1.0) / 2.0,
        Target::MixerEq(..) => v / 65536.0,
        Target::SlotOn(..) => v,
        Target::SlotMix(..) => v / 12800.0,
        // The channel rack's controls in their own units: the switch 0 / 1, the track number, the main swing 0..128.
        Target::ChannelOn(_) => v.clamp(0.0, 1.0),
        Target::ChannelMixerTrack(_) => model::target::mixer_track_level(value.clamp(0, 500) as u16),
        Target::MainSwing => v.clamp(0.0, 128.0) / 128.0,
        // The main pitch in cents (spec: audio/voice-levels.md "The main pitch").
        Target::MainPitch => (v.clamp(-1200.0, 1200.0) + 1200.0) / 2400.0,
        _ => return None,
    })
}

/// Gives the plugin-parameter points `mine` picks their level, from the parameter's range as the plugin states it
/// (`model::target::plugin_point_level`).
fn param_points(controls: &mut [CtlEvent], mine: impl Fn(Target) -> bool, range: impl Fn(usize) -> Option<(f64, f64)>) {
    for e in controls {
        if let CtlTo::Param(t, level) = &mut e.to {
            let (Target::ChannelParam(_, k) | Target::SlotParam(_, _, k)) = *t else { continue };
            if mine(*t) {
                *level = range(usize::from(k)).map(|(min, max)| model::target::plugin_point_level(min, max, e.value));
            }
        }
    }
}

/// A clip plays unless it is muted or its playlist track is (spec: ui/playlist.md §2, §6).
fn clip_audible(project: &Project, c: &model::Clip) -> bool {
    let track_on = project.arrangement().and_then(|a| a.tracks.get(usize::from(c.track))).is_none_or(|t| t.enabled);
    !c.muted && track_on
}

/// A plucked tone at key 60 (261.6 Hz), about 1.5 s: decaying harmonics of a saw.
fn fallback_tone(rate: u32) -> Arc<Sample> {
    use std::f64::consts::TAU;
    let n = (f64::from(rate) * 1.5) as usize;
    let f0 = 261.625_565;
    let mut left = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f64 / f64::from(rate);
        let attack = (t / 0.004).min(1.0);
        let mut v = 0.0;
        for h in 1..=10 {
            let hf = f64::from(h);
            if f0 * hf > f64::from(rate) / 2.0 {
                break;
            }
            v += (TAU * f0 * hf * t).sin() / hf * (-t * (2.5 + 2.0 * hf)).exp();
        }
        left.push((0.45 * attack * v) as f32);
    }
    Arc::new(Sample { rate, right: left.clone(), left })
}

/// A pattern's length in ticks, by the rule the app shares ([`Project::pattern_length`]): an explicit length wins;
/// otherwise its last note's end rounded up to a bar line of the pattern's own time signature, at least one bar (spec:
/// audio/song-structure.md, "Time signatures and a pattern's length"; audio/timing.md, "Where the song ends").
fn pattern_length(project: &Project, number: u16) -> u64 {
    u64::from(project.pattern_length(number))
}

/// Note triggers plus the song's end tick: in pattern mode the pattern's length, in song mode the largest end of a
/// clip that is not muted (clips on a switched-off playlist track count; spec: audio/timing.md, audio/song-structure.md).
/// The notes `project` plays in `mode`, as (start tick, length in ticks, channel, key, velocity): a step counts a
/// sixteenth; a note keeps its length past its clip's end, as in the song.
pub fn scheduled_notes(project: &Project, mode: PlayMode) -> Vec<(u64, u64, usize, u16, u8)> {
    let step = u64::from(project.ppq.max(4)) / 4;
    let (notes, _) = schedule(project, mode, &mut EngineReport::default());
    notes
        .iter()
        .map(|t| {
            let len = if t.len == 0 { step } else { t.len };
            let len = t.cut.map_or(len, |c| len.min(c.saturating_sub(t.tick)));
            (t.tick, len, t.channel, t.key, t.velocity)
        })
        .collect()
}

fn schedule(project: &Project, mode: PlayMode, report: &mut EngineReport) -> (Vec<Sched>, u64) {
    let pattern_notes =
        |n: u16| project.patterns.iter().find(|p| p.number == n).map(|p| p.notes.as_slice()).unwrap_or(&[]);
    let one_pattern = |n: u16| {
        // Muted notes are silent (spec: ui/piano-roll.md Â§9); notes past an explicit length are not played.
        let end = pattern_length(project, n);
        let mut t = Vec::new();
        for x in pattern_notes(n).iter().filter(|x| !x.muted() && u64::from(x.position) < end) {
            push_note(&mut t, 0, x, project, true, None);
        }
        (t, end)
    };
    match mode {
        PlayMode::Pattern(n) => one_pattern(n),
        PlayMode::Song => {
            let clips = project.arrangement().map(|a| a.clips.as_slice()).unwrap_or(&[]);
            let mut out = Vec::new();
            let mut end: u64 = 0;
            let truncated = project.play_truncated;
            for play in pattern_plays(project, clips) {
                for note in pattern_notes(play.pattern).iter().filter(|x| !x.muted()) {
                    let p = u64::from(note.position);
                    let cap = truncated.then_some(play.end);
                    if p >= play.from && p < play.from + play.len {
                        // Starts inside the window: from its place in the clip, unless the pattern was taken over.
                        if play.origin + (p as i64) < play.starts_until as i64 {
                            let first = out.len();
                            push_note(&mut out, play.origin, note, project, true, cap);
                            for n in &mut out[first..] {
                                n.playlist_track = Some(play.track);
                            }
                        }
                    } else if truncated && p < play.from && note.length > 0 && p + u64::from(note.length) > play.from {
                        // Began before the window and reaches into it: starts at the clip's position, for the part
                        // inside the window.
                        let inside = (p + u64::from(note.length)).min(play.from + play.len) - play.from;
                        let cut = model::Note { position: play.from as u32, length: inside as u32, ..*note };
                        if play.origin + (play.from as i64) < play.starts_until as i64 {
                            let first = out.len();
                            push_note(&mut out, play.origin, &cut, project, false, cap);
                            for n in &mut out[first..] {
                                n.playlist_track = Some(play.track);
                            }
                        }
                    }
                }
            }
            // spec: audio/audio-clips.md "Automatic crossfades"
            let fades = model::crossfade::playing(project, clips, project.tempo.unwrap_or(140.0));
            for (index, (c, &fx)) in clips.iter().zip(&fades).enumerate() {
                let start = u64::from(c.position);
                let len = u64::from(c.length);
                if !c.muted {
                    end = end.max(start + len + u64::from(c.subticks[1] != 0));
                }
                // Muted clips and clips on muted tracks are silent (spec: ui/playlist.md Â§2, Â§6).
                if !clip_audible(project, c) {
                    continue;
                }
                match c.source {
                    // Pattern clips were placed above.
                    ClipSource::Pattern(_) => {}
                    ClipSource::Channel(ch) => match project.channels.get(usize::from(ch)).map(|c| c.kind) {
                        // An audio clip plays its channel's sample from the window start (milliseconds) to the
                        // window end, either one negative meaning the whole sample (spec: audio/audio-clips.md
                        // "Settings"), cut at the clip end where the instrument does not end it there.
                        Some(ChannelKind::AudioClip | ChannelKind::Sampler) => {
                            let from_s = c.window.map_or(0.0, |w| w.0.max(0.0) / 1000.0);
                            let to_s = c.window.filter(|w| w.0 >= 0.0 && w.1 >= 0.0).map(|w| w.1 / 1000.0);
                            // The clip's own pitch moves its key by the whole semitones, the rest goes as cents; its
                            // pan is the voice's own pan (spec: ui/audio-clip-pitch-reverse.md "How it plays").
                            let pitch = c.pitch_cents();
                            let semis = (f64::from(pitch) / 100.0).round() as i32;
                            let key = (60 + semis).clamp(0, 127) as u16;
                            let cents = pitch - (i32::from(key) - 60) * 100;
                            let pan = (64.0 + f64::from(c.clip_pan()) * 64.0).round().clamp(0.0, 128.0) as u8;
                            out.push(Sched {
                                playlist_track: Some(c.track),
                                tick: start,
                                start_phase: c.subticks[0],
                                channel: usize::from(ch),
                                key,
                                fine: 120,
                                velocity: 100,
                                pan,
                                mod_x: 128,
                                mod_y: 128,
                                cut: Some(start + len),
                                cut_phase: c.subticks[1],
                                len,
                                from_s,
                                to_s,
                                cents,
                                reverse: c.reversed(),
                                clip: Some(ClipFx::of(index, c, fx)),
                                slide: false,
                                colour: 0,
                                porta: false,
                                swing: None,
                            });
                        }
                        Some(ChannelKind::Automation) => {}
                        _ => report.automation_clips_ignored += 1,
                    },
                }
            }
            (out, end)
        }
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod continuation_tests;
#[cfg(test)]
mod fractional_clip_tests;

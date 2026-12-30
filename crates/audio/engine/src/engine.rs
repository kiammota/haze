// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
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
mod channel;
mod track;
mod continuation;
mod edits;
mod schedule;
mod automation;
mod preparation;
mod triggers;
pub use device::{input_channels, DeviceInput};
use device::DeviceIo;
use buffers::TrackCapture;
use instruments::{lock_busy, InstCx};
use voices::{render_voice, Resampling};
use routing::{input, input_at, processing_order, Route};
use channel::{stretched_frames, Adjust, ChannelState, CtlEvent, CtlTo};
use track::{mix_level, Fx, FxSlot, MixTrack};
pub use edits::{live_edits, LiveEdit};
pub use schedule::{rendered_spans, scheduled_notes, swing_delay};
use schedule::{
    click_bars, clip_audible, ctl_to, fallback_tone, param_points, point_level, schedule,
    schedule_controls, Sched,
};
use automation::AutoClip;
pub use preparation::PluginPreparation;
use preparation::{max_tick_frames, plugin_delay_capacity, PreparationRequest};
use triggers::{
    phase_frame, ClipFx, ClipShape, InstClip, InstTuning, InstrumentOff, InstrumentRelease,
    KeyboardVoice, LayerAdds, Origin, ReleaseAction, Swung, Trigger, Via, Voice, VoiceSlide,
    KEYBOARD_PREVIEW_LIMIT_SECONDS, RELEASE_SECONDS,
};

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

/// Things the engine skipped, so callers can report them.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct EngineReport {
    pub plugin_channels_silent: usize,
    pub automation_clips_ignored: usize,
    pub effects_bypassed: usize,
    pub effects_active: usize,
    pub missing_samples: Vec<String>,
}

pub struct Engine {
    instrument_playlist_tracks: Vec<Option<u16>>,
    wave_frame: Option<u64>,
    playlist_peaks: Vec<f32>,
    /// Per-channel output peaks for the current render tick, before mixer effects.
    channel_peaks: Vec<f32>,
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
    /// The feeder renders ahead of the device and can wait briefly for isolated plugins.
    buffered_render: bool,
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
    span_index: usize,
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
    /// Pre-allocated scratch for `chase_automation` so live jumps never allocate on the audio thread.
    chase_last: crate::rt::FixedCopyVec<(Target, usize)>,
    /// Lock-free real-time diagnostics updated on every live tick.
    diagnostics: crate::diagnostics::AudioDiagnostics,
    /// Lock-free queue for deferring heavy resource drops off the audio thread.
    deferred_drops: crate::rt::DeferredDropQueue,
    /// Optional stage-by-stage signal flow instrumentation probe for parity diagnostics.
    signal_probe: Option<Arc<crate::signal_probe::SignalProbe>>,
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
    /// Enable only on a render-ahead thread, never in a device callback.
    pub fn set_buffered_render(&mut self, buffered: bool) {
        self.buffered_render = buffered;
    }
    /// Number of completed time slices retained for mixer waveform capture.
    pub const WAVE_BINS: usize = wave_history::BINS;
    /// Change hosted plugin modes on the export/control thread, while the live stream is stopped.
    /// Some hosts reconfigure their processing here, so this must never run in the audio callback.
    fn set_plugins_offline(&mut self, offline: bool) {
        crate::rt::assert_control_thread("Engine::set_plugins_offline");
        if self.plugins_offline == offline {
            return;
        }
        let mode = if offline {
            RenderMode::Offline {
                high_quality: self.export_high_quality,
            }
        } else {
            RenderMode::Live
        };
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

    /// Attaches or detaches an optional stage-by-stage signal diagnostic probe.
    pub fn set_signal_probe(&mut self, probe: Option<Arc<crate::signal_probe::SignalProbe>>) {
        self.signal_probe = probe;
    }

    /// Return an interrupted export to live mode on the control thread before resuming playback.
    pub fn prepare_live(&mut self) {
        crate::rt::assert_control_thread("Engine::prepare_live");
        self.set_plugins_offline(false);
        self.exporting = false;
    }

    /// Capture hosted plugin handles for preparation without holding the engine's stream lock.
    pub fn plugin_preparation(&self) -> PluginPreparation {
        let instruments = self
            .channels
            .iter()
            .filter_map(|ch| ch.instrument.0.as_ref().map(Arc::clone))
            .collect();
        let effects = self
            .tracks
            .iter()
            .flat_map(|track| &track.effects)
            .filter_map(|fx| match &fx.fx {
                Fx::Hosted(h) => Some(Arc::clone(h)),
                Fx::Own(_) => None,
            })
            .collect();
        PluginPreparation {
            max_frames: self.max_frames,
            instruments,
            effects,
            request: self.preparation.clone(),
        }
    }

    /// Prepare native effects while the engine is still being built.
    fn prepare_owned_effects(&mut self) {
        for track in &mut self.tracks {
            for fx in &mut track.effects {
                if let Fx::Own(e) = &mut fx.fx {
                    let delay = plugin_delay_capacity(
                        e.latency().min(u32::MAX as usize) as u32,
                        self.max_frames,
                    );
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
        let t = self
            .metronome
            .as_ref()
            .map_or(0, |m| usize::from(m.switch().track()));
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
        crate::rt::assert_control_thread("Engine::set_instrument");
        let max_frames = self.max_frames;
        if let Some(ch) = self.channels.get_mut(channel) {
            if ch.plugin && ch.instrument.0.is_none() {
                self.report.plugin_channels_silent =
                    self.report.plugin_channels_silent.saturating_sub(1);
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
        crate::rt::assert_control_thread("Engine::set_effect");
        let max_frames = self.max_frames;
        let Some(t) = self.tracks.get_mut(track) else {
            return;
        };
        if slot >= model::MAX_MIXER_SLOTS {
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
        t.effects.insert(
            at,
            FxSlot::new(
                slot,
                t.slot_on[slot],
                t.slot_mix[slot],
                t.slot_smart[slot],
                Fx::Hosted(fx),
            ),
        );
        self.pdc.due = true;
        self.prepare_pdc();
    }

    /// The input ports of the hosted plugin in `slot` of mixer track `track`: `main` for its main input bus, `aux` for
    /// its first auxiliary one, each the number of a track's input counted from 1, or 0 for none (spec:
    /// audio/sidechain.md "Hosted plugins' input buses").
    pub fn set_effect_ports(&mut self, track: usize, slot: usize, main: usize, aux: usize) {
        let Some(fx) = self
            .tracks
            .get_mut(track)
            .and_then(|t| t.effects.iter_mut().find(|e| e.slot == slot))
        else {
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
        let Some(ch) = self.channels.get_mut(channel) else {
            return;
        };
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

    /// Snapshot of lock-free real-time audio diagnostics (callback time, budget %, jitter, xruns, queue depth).
    pub fn diagnostics(&self) -> crate::diagnostics::DiagnosticsSnapshot {
        self.diagnostics.snapshot()
    }

    /// Resets accumulated real-time diagnostics counters and peaks.
    pub fn reset_diagnostics(&self) {
        self.diagnostics.reset();
    }

    /// Drains and drops any resources retired off the audio thread. Must be called from a control thread.
    pub fn drain_deferred_drops(&self) -> usize {
        self.deferred_drops.drain()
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

    /// Current channel and mixer volume automation values in knob units (0..1).
    pub fn volume_automation(&self, out: &mut Vec<(model::target::Target, f32)>) {
        use model::target::Target;
        out.clear();
        for &(target, value) in &self.auto_last {
            if matches!(target, Target::MixerVolume(_) | Target::ChannelVolume(_)) {
                out.push((
                    target,
                    (value as f64 / 1_073_741_824.0).clamp(0.0, 1.0) as f32,
                ));
            }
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

    /// Approximately 1 ms, measured in audio frames regardless of device or UI block size.
    pub fn wave_bin_frames(&self) -> u64 {
        u64::from((self.rate / 1000).max(1))
    }

    /// Copy one completed signed min/max bin, in mixer order.
    pub fn wave_bin(&self, index: u64) -> Vec<[f32; 2]> {
        let mut out = Vec::new();
        self.wave_bin_into(index, &mut out);
        out
    }

    pub fn wave_bin_into(&self, index: u64, out: &mut Vec<[f32; 2]>) {
        out.clear();
        out.extend(self.tracks.iter().map(|t| t.wave.bin(index)));
    }

    /// True when the channel is played by an attached instrument.
    /// A controller message for `channel` (spec: ui/midi-settings.md §4): an instrument channel's plugin gets it on the
    /// next tick as it came; a channel without one takes pitch bend (0xE0) as a bend of ±`bend_cents` from the centre
    /// on top of its pitch, and ignores the rest.
    pub fn midi(&mut self, channel: usize, bytes: [u8; 3], bend_cents: f64) {
        let Some(ch) = self.channels.get_mut(channel) else {
            return;
        };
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
        self.channels
            .get(channel)
            .is_some_and(|c| c.instrument.0.is_some())
    }

    /// A live note on an instrument channel that ends by itself after about `frames` (note previews): it starts on the
    /// next tick and ends on the tick that frame count reaches.
    pub fn note_for(&mut self, channel: usize, key: u16, velocity: u8, frames: u64) {
        if !self.has_instrument(channel) {
            return;
        }
        let k = key.min(127) as u8;
        let ticks = (frames as f64 / self.clock.samples_per_tick())
            .ceil()
            .max(1.0) as u64;
        self.inst_live
            .push((channel, k, f32::from(velocity) / 128.0, 0));
        self.inst_offs
            .push((self.tick + ticks, channel, k, None, None, 0));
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
            notes
                .iter()
                .filter(|n| {
                    self.channels
                        .get(n.2)
                        .is_some_and(|c| c.instrument.0.is_some())
                })
                .map(|&(start, len, ch, key, vel)| {
                    let from = now + at(start);
                    (
                        from,
                        ch,
                        key.min(127) as u8,
                        f32::from(vel) / 128.0,
                        from + at(len).max(1),
                    )
                }),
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
        self.tracks
            .get(track)
            .is_some_and(|t| t.effects.iter().any(|e| e.slot == slot && e.skipped))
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
            if !track.slots_enabled
                || if t == 0 {
                    !self.master_fx
                } else {
                    !self.insert_fx
                }
            {
                continue;
            }
            for fx in track.effects.iter().filter(|fx| fx.on) {
                if let Fx::Own(e) = &fx.fx {
                    let frames = if fx.mix == 0 { 0 } else { e.tail_gap().0 };
                    gap = Some(
                        gap.unwrap_or(0)
                            .saturating_add(frames)
                            .saturating_add(u64::from(fx.delay)),
                    );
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
            if let Some(probe) = &self.signal_probe {
                let w = self.width();
                probe.record_engine_delivered(&out[at..at + n], w);
            }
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
            let _preroll = (self.pdc.head > 0)
                .then(|| crate::play_trace::Span::new(crate::play_trace::Work::Preroll));
            self.render_tick();
        }
        let (from, w) = (self.out_pos, self.width());
        self.out_pos = self.out.len();
        if let Some(probe) = &self.signal_probe {
            probe.record_engine_delivered(&self.out[from..], w);
        }
        let (tick, frame) = match self.out_held {
            true => (self.out_tick, self.out_frame),
            false => (
                self.out_tick + (from / w) as f64 / self.out_len as f64,
                self.out_frame + (from / w) as u64,
            ),
        };
        Some((&self.out[from..], tick, frame, self.out_held, self.out_len))
    }

    /// Renders the next tick into `self.out`, in the order of spec audio/timing.md ("What a tick does"): the clock
    /// moves; control points, then automation clips; notes that end are released, then notes that start are
    /// triggered; then the tick's samples are produced.
    fn render_tick(&mut self) {
        let t0 = std::time::Instant::now();
        let missed_before = self.missed;
        self.render_tick_now();
        let elapsed = t0.elapsed();
        let rate = self.rate.max(1);
        let length = self.out_len as f32 / rate as f32;
        self.multicore
            .note_tick(elapsed.as_secs_f32(), length, self.exporting);
        if !self.exporting {
            let elapsed_us = elapsed.as_micros().min(u128::from(u64::MAX)) as u64;
            let budget_us = (self.out_len.saturating_mul(1_000_000)) / u64::from(rate);
            let missed_delta = self.missed.saturating_sub(missed_before);
            self.diagnostics.record_tick(
                elapsed_us,
                budget_us,
                missed_delta,
                self.mixer_midi.len(),
                self.voices.len(),
            );
        }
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
        if self.span_index + 1 < self.spans.len() && self.tick == self.spans[self.span_index].1 {
            self.span_index += 1;
            self.jump_to(self.spans[self.span_index].0, true);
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
        let marks_on =
            self.looping && !self.live_only && !self.marks.is_empty() && self.loop_range.is_none();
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
            && let Some(p) = self
                .marks
                .pause_ahead(self.tick)
                .filter(|&p| p < self.end_tick)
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
        let run_on = self
            .run_on
            .as_ref()
            .is_some_and(|f| f.load(std::sync::atomic::Ordering::Relaxed))
            || self.punched;
        // A pass of the loop that is over ends its steps, as the song's end does (`release_steps`).
        let mut pass_over = false;
        if self.looping && !run_on {
            let to = match self.loop_range.filter(|_| !self.live_only) {
                Some((a, b)) if self.tick == b => Some(a),
                Some((a, b))
                    if self.end_tick > 0 && self.tick >= self.end_tick && self.tick > b =>
                {
                    Some(a)
                }
                None if self.end_tick > 0 && self.tick >= self.end_tick => {
                    Some(self.marks.end_target(self.end_tick))
                }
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
        let song_end =
            !self.looping && !self.live_only && self.end_tick > 0 && tick + 1 == self.end_tick;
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
        let (from, beat, beats) = self
            .click_bars
            .iter()
            .rev()
            .find(|r| r.0 <= tick)
            .copied()
            .unwrap_or((0, self.beat_ticks(), self.beats_per_accent));
        let click = self.click_track();
        if let Some(m) = self
            .metronome
            .as_mut()
            .filter(|_| !self.exporting && !self.live_only)
        {
            let start = self.looping || tick < self.end_tick;
            m.tick(
                tick - from,
                beat,
                beats,
                start,
                &mut self.bus[click][..len * 2],
            );
        }
        if !self.exporting {
            self.tap_clicks.mix(&mut self.bus[click][..len * 2]);
        }
        // Pause / resume: fade the sampler channels smoothly (C1 smoothstep S-curve, zero slope at both ends so
        // downstream VST reverbs/effects are not excited by a linear corner) BEFORE `pad_voices` so PDC delay lines
        // absorb the fade-out and stay phase-aligned with delayed VST tracks as `render_held` drains them to silence.
        // The hosted instruments are left out: at the hold they are let go of their notes and ring on.
        if self.fade_out > 0 || self.fade_in > 0 {
            let inv_total = 1.0 / (self.fade_len.max(1) as f32);
            let (left, out) = if self.fade_out > 0 {
                (self.fade_out as f32, true)
            } else {
                (self.fade_in as f32, false)
            };
            for b in &mut self.bus {
                let slice = &mut b[..len * 2];
                if slice.iter().all(|&s| s == 0.0) {
                    continue;
                }
                for (f, fr) in slice.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                    let down = ((left - f as f32) * inv_total).clamp(0.0, 1.0);
                    let u = if out { down } else { 1.0 - down };
                    let g = u * u * (3.0 - 2.0 * u);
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
        self.pad_voices(len);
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
            self.clock
                .set_tempo(self.rate, self.ppq, self.clock_tempo());
        }
        self.frame = start + len as u64;
        let wave_frame = self
            .wave_frame
            .map(|f| (f, u64::from((self.rate / 1000).max(1))));
        if let Some(probe) = &self.signal_probe {
            probe.record_generators_total(&self.bus, len);
        }
        self.mix(len, &song);
        if let Some(probe) = &self.signal_probe {
            probe.record_master_pre_gain(&self.bus[0][..len * 2]);
        }
        self.finalize_master_output(len, wave_frame);
        // The tail rule: the first quiet tick at or after the song's end is the last one. With delay compensation, and
        // the stored main volume exactly 12800, only the part of the tick the file has by then is tested: with a delay
        // of a tick or more none, and the tick counts as quiet (spec: audio/timing.md "Where the file ends").
        if !self.looping && !self.live_only && tick >= self.end_tick {
            let d = self.pdc.lag as usize;
            let pending_tail = self.exporting
                && self.tracks.iter().any(|t| {
                    t.slots_enabled && t.effects.iter().any(|fx| fx.on && fx.tail_frames > 0)
                });
            let quiet = !pending_tail
                && if d > 0 && self.main_unity {
                    d >= len
                        || (!self.inst_active && self.out[2 * d..].iter().all(|s| s.abs() < QUIET))
                } else {
                    !self.inst_active && self.out.iter().all(|s| s.abs() < QUIET)
                };
            let limit =
                (TAIL_LIMIT_SECONDS * f64::from(self.rate) / self.clock.samples_per_tick()) as u64;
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
        self.voices
            .retain_mut(|v| render_voice(v, channels, bus, 0, 0, len, w));
        let beat = self.beat_ticks();
        let click = self.click_track();
        if let Some(m) = self.metronome.as_mut() {
            m.count_in(
                done,
                beat,
                self.beats_per_accent,
                &mut self.bus[click][..len * 2],
            );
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
        self.voices
            .retain_mut(|v| v.live.is_none() || render_voice(v, channels, bus, 0, 0, len, w));
        if !self.exporting {
            let click = self.click_track();
            self.tap_clicks.mix(&mut self.bus[click][..len * 2]);
        }
        // Keep PDC voice pads pumping while held so pre-pause audio drains smoothly to silence in phase with
        // isolated VST tracks (never leaving stale samples frozen in `t.pad`) and live notes stay PDC-aligned.
        self.pad_voices(len);
        self.render_instruments(len, &song);
        for ch in &mut self.channels {
            ch.advance_route(len as u32);
        }
        self.finish_stationary_tick(len, &song);
    }

    fn finish_stationary_tick(&mut self, len: usize, song: &TransportInfo) {
        let wave_frame = self
            .wave_frame
            .map(|f| (f, u64::from((self.rate / 1000).max(1))));
        self.mix(len, song);
        self.finalize_master_output(len, wave_frame);
        self.route_out();
        self.hand_out(self.tick, self.frame, true, false);
    }

    /// Copies the Master bus output (`bus[0]`), applies the main volume gain identically for playback and offline
    /// export, and meters/captures the Master track from that final signal delivered to the output.
    fn finalize_master_output(&mut self, len: usize, wave_frame: Option<(u64, u64)>) {
        self.out.clear();
        self.out.extend_from_slice(&self.bus[0][..len * 2]);
        let mut ramp =
            self.main_glide
                .block(self.main_gain, len, dsp::glide::engine_limit(self.rate));
        if !(ramp.is_flat() && ramp.first() == 1.0) {
            for f in self.out.as_chunks_mut::<2>().0.iter_mut() {
                let g = ramp.next();
                f[0] *= g;
                f[1] *= g;
            }
        }
        let pk = &mut self.tracks[0].peak;
        for f in self.out.as_chunks::<2>().0.iter() {
            pk[0] = pk[0].max(f[0].abs());
            pk[1] = pk[1].max(f[1].abs());
        }
        if let Some(probe) = &self.signal_probe {
            probe.record_master_post_gain(&self.out);
        }
        if let Some((frame, bin_frames)) = wave_frame {
            self.tracks[0].wave.capture(frame, bin_frames, &self.out);
        }
        if let Some(c) = self.capture.as_deref_mut().and_then(|c| c.get_mut(0)) {
            let skip = self.pdc.cap_skip.get_mut(0).map_or(0, |s| {
                let k = (*s).min(len as u64);
                *s -= k;
                k as usize
            });
            c.extend_from_slice(&self.out[skip * 2..len * 2]);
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
        self.channel_peaks.fill(0.0);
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
                notes::Event {
                    levels: crate::NoteLevels {
                        channel: midi,
                        ..on.levels
                    },
                    ..on
                }
            });
        }
        notes::stable_sort_by_key(&mut self.inst_events, |e| e.off);
        self.note_rules.clear();
        self.note_rules
            .extend(self.channels.iter().map(|c| c.rules));
        self.note_voices
            .resize_with(self.channels.len(), notes::Voices::default);
        notes::apply(
            &self.inst_events,
            &self.note_rules,
            &mut self.note_voices,
            n as u32,
            &mut self.inst_notes,
        );
        // Keyboard notes use their own rule state so mono and portamento work without
        // changing the song's voices on the same channel.
        let mut keyboard_changed = false;
        if !self.keyboard_events.is_empty() || !self.keyboard_voices.is_empty() {
            self.keyboard_rules
                .resize_with(self.channels.len(), notes::Voices::default);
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
                && sounding
                    .iter()
                    .any(|&(c, _, end)| c == v.channel && end == u64::MAX);
            if !v.held && !sustained && v.age >= limit {
                self.inst_notes
                    .push((v.channel, 0, notes::Note::KillVoice(v.key, v.id)));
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
                end == u64::MAX
                    && self
                        .channels
                        .get(c)
                        .is_some_and(|ch| ch.instrument.0.is_some())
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
        self.inst_shape_channels
            .extend(self.inst_shapes.iter().map(|s| s.channel));
        let cx = InstCx {
            n,
            rate: self.rate,
            song,
            export: self.exporting,
            buffered: self.buffered_render && !self.exporting,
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
        if voices {
            self.playlist_peaks.fill(0.0);
        }
        let parts = multicore::GenParts {
            tuning: &mut self.inst_tuning,
            owed: &mut self.inst_owed,
            pads: &mut self.pdc.chan_pad,
            until: &mut self.busy_until,
            voices: voices.then_some((&mut self.voices, self.sinc_w)),
            bus: &mut self.bus,
            channel_peaks: &mut self.channel_peaks,
            playlist_peaks: &mut self.playlist_peaks,
        };
        self.multicore.generators(&cx, parts);
    }

    /// Peaks of rendered Playlist audio-clip voices, before mixer effects, for the last tick.
    pub fn playlist_peaks(&self) -> &[f32] {
        &self.playlist_peaks
    }

    /// Peaks before mixer effects, indexed by channel position. Sample channels report the largest voice peak.
    pub fn channel_peaks(&self) -> &[f32] {
        &self.channel_peaks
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
                self.inst_missed.extend(
                    self.inst_notes[first..]
                        .iter()
                        .take_while(|e| e.0 == c)
                        .map(|&(c, _, note)| (c, note)),
                );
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
            let output_peak = o
                .buf
                .iter()
                .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
            if let Some(peak) = self.channel_peaks.get_mut(c) {
                *peak = peak.max(output_peak);
            }
            if let Some(peak) = self
                .instrument_playlist_tracks
                .get(c)
                .copied()
                .flatten()
                .and_then(|track| self.playlist_peaks.get_mut(usize::from(track)))
            {
                *peak = peak.max(output_peak);
            }
            for (x, s) in self.bus[self.channels[c].insert].iter_mut().zip(&o.buf) {
                *x += *s;
            }
            if let Some(probe) = &self.signal_probe {
                probe.record_instrument(c, &o.buf);
            }
            if !self.channels[c].outputs.is_empty() {
                extra_out.push(c);
            }
        }
        // Extra outputs join the tracks after the channel's own, each padded to be as late as that track's latest
        // path (spec: audio/multi-output.md).
        for &c in &extra_out {
            let tracks = self.bus.len();
            let Some(ch_pads) = self.pdc.out_pads.get_mut(c) else {
                continue;
            };
            let Some(o) = self.multicore.instrument_out_mut(c) else {
                continue;
            };
            for (k, buf) in o.extra.iter_mut().enumerate() {
                let Some(t) = self.channels[c].output_track(k, tracks) else {
                    continue;
                };
                if let Some(p) = ch_pads.get_mut(k) {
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
        self.midi_order
            .sort_unstable_by_key(|(channel, order, event)| (event.offset, *channel, *order));
        self.midi_events.clear();
        self.midi_events
            .extend(self.midi_order.iter().map(|(_, _, event)| *event));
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
        self.inst_shapes
            .retain(|s| s.shape.since + s.age < s.shape.total.saturating_add(tail));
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
        if let Some(p) = usize::try_from(self.tracks[0].output)
            .ok()
            .filter(|&p| p < io.pairs)
        {
            for (d, s) in io
                .direct
                .chunks_exact_mut(w)
                .zip(self.out.as_chunks::<2>().0.iter())
            {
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
        let wave_frame = self
            .wave_frame
            .map(|f| (f, u64::from((self.rate / 1000).max(1))));
        let (io, direct) = match self.io.as_mut() {
            Some(DeviceIo {
                input,
                pairs,
                inputs,
                direct,
            }) => (
                Some((
                    &inputs[..],
                    input.as_ref().map_or(0, |i| i.channels()),
                    *pairs,
                )),
                Some(direct),
            ),
            None => (None, None),
        };
        let is_bus = if self.signal_probe.is_some() {
            let mut flags = vec![false; self.tracks.len()];
            for track in &self.tracks {
                for r in &track.routes {
                    if let Some(slot) = flags.get_mut(r.dest) {
                        *slot = true;
                    }
                }
            }
            flags
        } else {
            Vec::new()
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
            buffered: self.buffered_render && !self.exporting,
            wait: self.busy_wait,
            // The tick being mixed is the one before `tick`.
            record: self
                .record
                .as_deref()
                .filter(|_| song.playing)
                .map(|r| (r, self.tick.saturating_sub(1))),
            tick: (self.tick.saturating_sub(1), self.ppq),
            signal_probe: self.signal_probe.as_deref(),
            is_bus: &is_bus,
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
                None if self.end_tick > 0 => {
                    start.looping = Some((0.0, self.end_tick as f64 / ppq))
                }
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
            events.push(notes::Event {
                voice: Some(v),
                ..notes::Event::choke(ch, 0, key)
            });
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
            let mut late = std::mem::take(&mut self.late);
            late.clear();
            self.fill_clips_under_way(&mut late, to);
            if self.truncated_on_transport {
                self.fill_notes_under_way(&mut late, to);
            }
            self.late = late;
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
        if let Some(probe) = &self.signal_probe
            && self.out_pos < self.out.len()
        {
            probe.record_engine_delivered(&self.out[self.out_pos..], 2);
        }
        out.extend_from_slice(&self.out[self.out_pos..]);
        self.out_pos = self.out.len();
        for _ in 0..ticks {
            if self.finished() {
                self.set_plugins_offline(false);
                return true;
            }
            self.render_tick();
            if let Some(probe) = &self.signal_probe {
                probe.record_engine_delivered(&self.out, 2);
            }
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
    let (Some((factor, cents)), Some(s)) = (ch.realtime, ch.sample.clone()) else {
        return None;
    };
    Some(match ch.keyed.iter().position(|k| k.0 == key) {
        Some(i) => i,
        None => {
            let transpose = laws::playback_rate(key, 0)
                * laws::cents_rate(ch.pitch_from_60())
                * 2f64.powf(cents / 1200.0);
            ch.keyed.push((
                key,
                library.stretched(&s, stretched_frames(s.frames(), factor), transpose),
            ));
            ch.keyed.len() - 1
        }
    })
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod continuation_tests;
#[cfg(test)]
mod fractional_clip_tests;

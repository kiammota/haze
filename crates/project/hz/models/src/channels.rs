// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::*;

mod stretch_wire;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ChannelKind {
    Sampler,
    Plugin,
    Layer,
    AudioClip,
    Automation,
    /// A type value not (yet) known.
    Other(u8),
}

impl ChannelKind {
    /// Sampler and audio-clip channels: both are sampler channels with a sample (an audio clip channel is a sampler
    /// with audio-clip defaults; spec: plugins/lemon-sampler.md §7).
    pub fn is_sampler(self) -> bool {
        matches!(self, ChannelKind::Sampler | ChannelKind::AudioClip)
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Channel {
    /// The channel's stable identity ([`Id`]).
    pub id: Id,
    /// Position in the Channel rack, 0-based.
    pub index: u16,
    pub kind: ChannelKind,
    pub name: Option<String>,
    /// Generator plugin name for [`ChannelKind::Plugin`].
    pub plugin: Option<String>,
    /// The plugin's saved state as the project file stores it (event 213), for plugin channels. `None` = not known
    /// (the file's state is kept as it is). spec: flp/events/plugins.md
    pub plugin_state: Option<Vec<u8>>,
    /// `None` = default color.
    pub color: Option<Rgb>,
    pub enabled: bool,
    /// 0.0..=1.0 (0.78125 is the default).
    pub volume: f64,
    /// -1.0 (left) ..= 1.0 (right).
    pub pan: f64,
    pub pitch_cents: i32,
    /// Target mixer track.
    pub mixer_track: u16,
    pub sample_path: Option<String>,
    /// Child channel references of a [`ChannelKind::Layer`].
    pub layer_children: Vec<u16>,
    /// The five envelope records (event 218), indexed by [`Envelope::VOLUME`] and friends.
    pub envelopes: [Envelope; 5],
    /// Channel rack state saved with the channel.
    pub rack: ChannelRack,
    /// The plugin window's Misc tab settings (polyphony, cut groups, arpeggiator, echo, root note...).
    pub misc: ChannelMisc,
    /// Sound settings the engine reads that have no other place in the model (filter, sampler flags, declick,
    /// stretch).
    pub sound: ChannelSound,
    /// Haze's icon for the channel (by name), kept in `.lemon`; FL's own is [`ChannelRack::icon`].
    pub lemon_icon: Option<String>,
}

impl Channel {
    /// Takes the channel's sample out, as the Sampler window's file box X does in FL: no sample path (event 196), no
    /// loop points (event 251), and Resample off among the sampler flags; the other flags stay (spec:
    /// flp/events/channels.md "Loop points (event 251)", "Sampler flags (event 143)").
    pub fn clear_sample(&mut self) {
        self.sample_path = None;
        self.sound.loop_points = None;
        self.sound.sampler_flags = self
            .sound
            .sampler_flags
            .map(|f| f & !ChannelSound::RESAMPLE);
    }
}

/// A channel's filter, sampler and declick settings as stored (spec: flp/engine-events.md "A channel",
/// audio/channel-filter.md, audio/sampler.md, audio/declick.md, audio/audio-clips.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ChannelSound {
    /// Filter cutoff (mod X) and resonance (mod Y), 0..=256; filter type 0..=7 (event 219, ints 3..5).
    pub cutoff: i32,
    pub resonance: i32,
    pub filter_type: i32,
    /// Sampler flags (event 143): `RESAMPLE`, `LOAD_REGIONS`, `LOAD_SLICES`, `USE_LOOP`, `KEEP_ON_DISK`. `None` = not
    /// in the file.
    pub sampler_flags: Option<u32>,
    /// Declick mode 0..=6 (event 215, byte 83; spec: audio/declick.md); 7 and up are invalid in FL.
    pub declick: u8,
    /// Stretch settings as stored (event 215, ints 24..27): time, pitch, multiplier, mode. The time is a single in
    /// 1/192 beat (FL 24.2 on), kept as its bits.
    #[serde(with = "stretch_wire")]
    pub stretch: [u32; 4],
    /// The sample's start and length, loop options and precomputed effects (saving writes them for sampler
    /// channels).
    pub fx: SampleFx,
    /// Loop start and end in sample frames (event 251); -1 / `i64::MAX` = the sample's own ends. `None` = not in the
    /// file (the whole sample).
    pub loop_points: Option<[i64; 2]>,
    /// Sample start offset, a share of the sample (event 215, double at byte 144), kept as its bits.
    pub start_offset_bits: u64,
}

impl ChannelSound {
    /// Sampler flags (event 143) values.
    pub const RESAMPLE: u32 = 1;
    pub const LOAD_REGIONS: u32 = 2;
    pub const LOAD_SLICES: u32 = 4;
    pub const USE_LOOP: u32 = 8;
    pub const KEEP_ON_DISK: u32 = 0x100;
    /// Flags of a channel without event 143 (FL's new sampler channel).
    pub const DEFAULT_FLAGS: u32 = Self::LOAD_REGIONS | Self::USE_LOOP;
    /// Flags of FL's audio clip channels (258, spec: audio/audio-clips.md): no Use loop points, so a clip plays a
    /// file's `smpl` loop through once.
    pub const AUDIO_CLIP_FLAGS: u32 = Self::LOAD_REGIONS | Self::KEEP_ON_DISK;

    /// The sample start offset (share of the sample).
    pub fn start_offset(&self) -> f64 {
        f64::from_bits(self.start_offset_bits)
    }
}

/// A sample channel's start, length, loop options and precomputed effects as stored, in the file's units (spec:
/// audio/precomputed-effects.md "Settings"). Saving writes it back for sampler channels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SampleFx {
    /// Event 70: `FADE_STEREO`, `REVERSE`, `CLIP`, `SWAP`.
    pub flags: u16,
    /// Event 74, 0..256.
    pub boost: u16,
    /// Events 75 and 76, 0..1024.
    pub fade_out: u16,
    pub fade_in: u16,
    /// Event 85, 0..4096, centre 2048 (above: the left side is late).
    pub stereo_delay: u16,
    /// Event 86, 0..512, centre 256.
    pub pogo: u16,
    /// Event 69: the one-pole feedback, 0..256, centre 128.
    pub feedback: u16,
    /// Events 71 and 83: the low-pass, cutoff 1024 = open, resonance 0..640 (a larger stored value plays as 640).
    pub cutoff: u16,
    pub resonance: u16,
    /// Event 131: ring modulation mix (0..256) and frequency word.
    pub ring_mix: u16,
    pub ring_freq: u16,
    /// Event 139: reverb amount (0..256, 0 = off) and type (0 or 1).
    pub reverb: u16,
    pub reverb_type: u16,
    /// Event 20: a ping-pong loop.
    pub ping_pong: bool,
    /// Event 215 bytes 9, 80, 81.
    pub remove_dc: bool,
    pub normalize: bool,
    pub polarity: bool,
    /// Event 215 bytes 84..87: the crossfade in 1/2048 of the loop's length.
    pub crossfade: u32,
    /// Event 215 bytes 88..91: the trim threshold in 1/32768 of full scale, 0 = off.
    pub trim: u32,
    /// Event 215 bytes 128..135 and 136..143 (doubles, kept as their bits): the start as a fraction of the sample, the
    /// length as a fraction of what follows the start.
    pub start_bits: u64,
    pub length_bits: u64,
    /// Event 215 byte 156: the loop points follow a reversal.
    pub loop_follows_reverse: bool,
}

impl SampleFx {
    pub const FADE_STEREO: u16 = 1;
    pub const REVERSE: u16 = 2;
    pub const CLIP: u16 = 4;
    pub const SWAP: u16 = 256;

    /// The start, a fraction of the sample.
    pub fn start(&self) -> f64 {
        f64::from_bits(self.start_bits)
    }

    /// The length, a fraction of what follows the start.
    pub fn length(&self) -> f64 {
        f64::from_bits(self.length_bits)
    }
}

impl Default for SampleFx {
    /// What a new channel stores (spec: audio/precomputed-effects.md "Settings", the defaults).
    fn default() -> Self {
        SampleFx {
            flags: 0,
            boost: 0,
            fade_out: 0,
            fade_in: 0,
            stereo_delay: 2048,
            pogo: 256,
            feedback: 128,
            cutoff: 1024,
            resonance: 0,
            ring_mix: 0,
            ring_freq: 128,
            reverb: 0,
            reverb_type: 1,
            ping_pong: false,
            remove_dc: false,
            normalize: false,
            polarity: false,
            crossfade: 0,
            trim: 0,
            start_bits: 0f64.to_bits(),
            length_bits: 1f64.to_bits(),
            loop_follows_reverse: false,
        }
    }
}

/// Stretch methods as event 215 int 27 stores them (spec: audio/time-stretch.md "Fields").
pub mod stretch_mode {
    /// Plays faster or slower, pitch and length together.
    pub const RESAMPLE: i32 = 0;
    /// The realtime stretchers: the note and the channel pitch move the pitch, not the length.
    pub const STRETCH: i32 = -1;
    pub const STRETCH_PRO: i32 = -2;
    /// The stretchers that stretch the sample once before it plays.
    pub const E3_GENERIC: i32 = 1;
    pub const E3_MONO: i32 = 2;
    pub const SLICE_STRETCH: i32 = 3;
    pub const SLICE_MAP: i32 = 4;
    /// Plain playback when there is nothing to do, else e3 generic.
    pub const AUTO: i32 = 5;
    pub const E2_GENERIC: i32 = 6;
    pub const E2_TRANSIENT: i32 = 7;
    pub const E2_MONO: i32 = 8;
    pub const E2_SPEECH: i32 = 9;

    /// A realtime method (the voice stretches while it plays).
    pub fn realtime(mode: i32) -> bool {
        matches!(mode, STRETCH | STRETCH_PRO)
    }
}

/// How a sample channel's stretch settings play (spec: audio/time-stretch.md "How each method plays").
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Stretching {
    /// The sample plays as it is.
    None,
    /// Resample: the sample plays `speed` times as fast, pitch and length together.
    Resample { speed: f64 },
    /// Stretched once before it plays to `factor` times its length, its pitch moved by `cents`; notes then play the
    /// result like any sample (the key and the channel pitch resample it).
    Whole { factor: f64, cents: f64 },
    /// Stretched while it plays to `factor` times its length; the stretch's `cents`, the key and the channel pitch move
    /// the pitch, never the length.
    Realtime { factor: f64, cents: f64 },
}

impl ChannelSound {
    /// The stretch multiplier `2^(stored / 10000)` (event 215 int 26), 1.0 when none; at single precision, as FL
    /// keeps it.
    pub fn stretch_multiplier(&self) -> f64 {
        f64::from(2f64.powf(f64::from(self.stretch[2] as i32) / 10000.0) as f32)
    }

    /// The stretch time in beats the sample is fitted to (event 215 int 24, a single in 1/192 beat), `None` when
    /// not set.
    pub fn stretch_time(&self) -> Option<f64> {
        let t = f32::from_bits(self.stretch[0]);
        (t.is_finite() && t >= 1.0).then(|| f64::from(t) / 192.0)
    }

    /// The stretch's own pitch shift in cents (event 215 int 25).
    pub fn stretch_cents(&self) -> f64 {
        f64::from(self.stretch[1] as i32)
    }

    /// The stretch method (event 215 int 27, `stretch_mode`).
    pub fn stretch_mode(&self) -> i32 {
        self.stretch[3] as i32
    }

    /// Stretches by resampling with multiplier `m` and no fitted time (the clip plays `m` times as long).
    pub fn set_stretch_multiplier(&mut self, m: f64) {
        self.stretch[0] = 0;
        self.stretch[2] = (m.log2() * 10000.0).round() as i32 as u32;
        self.stretch[3] = 0;
    }

    /// Fits the sample to `beats` with the multiplier back at 1, the method and pitch kept: what resizing an audio
    /// clip in the playlist's stretch mode does (spec: ui/playlist.md §9b).
    pub fn set_stretch_time(&mut self, beats: f64) {
        self.stretch[0] = ((beats * 192.0) as f32).max(1.0).to_bits();
        self.stretch[2] = 0;
    }

    /// How many times its own length a sample of `duration` seconds lasts once stretched at `bpm` (the tempo the ticks
    /// run at, [`Project::tick_tempo`]: the stretch time counts quarter notes), in any method: the stretch time (or the
    /// sample's length when none) times the multiplier.
    pub fn stretch_factor(&self, duration: f64, bpm: f64) -> f64 {
        let m = self.stretch_multiplier();
        match self.stretch_time() {
            Some(beats) if duration > 0.0 => beats * 60.0 / bpm.max(1.0) * m / duration,
            _ => m,
        }
    }

    /// Whether the channel's pitch moves the sample: when there is no fitted time, in Resample (where pitch changes
    /// playback speed), or in realtime methods (where pitch changes without changing length).
    pub fn channel_pitch_applies(&self) -> bool {
        self.stretch_time().is_none()
            || self.stretch_mode() == stretch_mode::RESAMPLE
            || stretch_mode::realtime(self.stretch_mode())
    }

    /// How a sample of `duration` seconds plays at `bpm` with these stretch settings.
    pub fn stretching(&self, duration: f64, bpm: f64) -> Stretching {
        if self.stretch == [0; 4] {
            return Stretching::None;
        }
        let factor = self.stretch_factor(duration, bpm);
        let cents = self.stretch_cents();
        let idle = (factor - 1.0).abs() < 1e-4 && cents == 0.0;
        match self.stretch_mode() {
            stretch_mode::RESAMPLE if (factor - 1.0).abs() < 1e-9 => Stretching::None,
            stretch_mode::RESAMPLE => Stretching::Resample {
                speed: 1.0 / factor,
            },
            m if stretch_mode::realtime(m) => Stretching::Realtime { factor, cents },
            // Auto, the methods that stretch the sample first, and any value not known: nothing to do is plain playback.
            _ if idle => Stretching::None,
            _ => Stretching::Whole { factor, cents },
        }
    }
}

impl Default for ChannelSound {
    /// A new channel: filter open, no flags read, declick mode 0, not stretched.
    fn default() -> Self {
        ChannelSound {
            cutoff: 256,
            resonance: 0,
            filter_type: 0,
            sampler_flags: None,
            declick: 0,
            stretch: [0; 4],
            fx: SampleFx::default(),
            loop_points: None,
            start_offset_bits: 0,
        }
    }
}

/// A channel's Misc tab settings (spec: ui/plugin-window.md "Misc tab"; storage: flp/events/channels.md "Misc
/// settings"). Knobs are 0.0..=1.0; bipolar knobs (levels, tracking, echo pan / mod / pitch) are -1.0..=1.0 with 0
/// = centre.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ChannelMisc {
    /// Levels adjustment: panning, volume, Mod X, Mod Y (bipolar).
    pub levels: [f32; 4],
    /// Maximum polyphony; 0 = unlimited.
    pub max_poly: u32,
    /// Slide time knob: the stored slide time / 1024 (spec: audio/note-rules.md).
    pub slide: f32,
    /// Portamento: every new note slides from the previous one.
    pub porta: bool,
    /// Mono: one voice at a time.
    pub mono: bool,
    /// Note gate, time shift and swing knobs (gate 1.0 = off).
    pub gate: f32,
    pub shift: f32,
    pub swing: f32,
    /// Truncate swing notes: a swung note keeps its end, so it gets shorter (channel event 48; the rule is Haze's
    /// design, spec: audio/swing.md "Truncate swing notes").
    pub truncate_swing: bool,
    /// Full portamento. Not saved: its location in the project format is not yet known.
    pub full_porta: bool,
    /// Tracking by volume (0) and by key (1) (spec: audio/channel-misc.md "Tracking").
    pub tracking: [Tracking; 2],
    /// Cut group this channel cuts, and the group that cuts it; 0 = none.
    pub cut: u32,
    pub cut_by: u32,
    pub arp: Arpeggio,
    pub echo: Echo,
    /// Root note (MIDI key, 60 = C5).
    pub root: u8,
    /// Follows the main (project) pitch.
    pub main_pitch: bool,
    /// Adds the root note to played keys.
    pub add_key: bool,
    /// Fine tuning, cents (-100..=100).
    pub fine: i32,
    /// Key zone: lowest and highest key that play (event 215 ints at bytes 68 and 72); 0 and 256 = no zone.
    pub key_range: [i32; 2],
    /// How a layer channel hands its notes to its children (stored with every channel; only a layer uses it).
    pub layer: LayerSettings,
    /// The pitch knob's range, semitones either way (1..=48; the plugin window's RANGE box). Not saved: where the file
    /// keeps it is not mapped yet (flp/events/channels.md).
    pub pitch_range: u8,
    /// The channel plugin's CPU switches (its window menu's CPU entries).
    pub cpu: PluginCpu,
}

/// A hosted plugin's CPU switches, its window menu's Allow threaded processing (on for a new plugin) and Smart disable
/// (off), as event 212 stores them (flags 0x40 and 0x20; spec: flp/events/plugins.md §3, ui/plugin-window.md "CPU").
/// Saved with the plugin. The engine passes a silent mixer slot by when its Smart disable is on (spec:
/// audio/auto-bypass.md); what is heard is the same either way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PluginCpu {
    pub threaded: bool,
    pub smart_disable: bool,
}

impl Default for PluginCpu {
    fn default() -> Self {
        PluginCpu {
            threaded: true,
            smart_disable: false,
        }
    }
}

/// A layer channel's settings besides its children (spec: audio/note-rules.md "Settings", "Layer channels").
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LayerSettings {
    /// Event 144: [`LayerSettings::RANDOM`], [`LayerSettings::CROSSFADE`], [`LayerSettings::IN_TURN`].
    pub flags: u32,
    /// Crossfade position, 0..=256 (event 215, int at byte 76).
    pub crossfade: i32,
}

impl LayerSettings {
    /// One child per note, drawn at random.
    pub const RANDOM: u32 = 1;
    /// The children's volumes follow the crossfade position.
    pub const CROSSFADE: u32 = 2;
    /// One child per note, in turn.
    pub const IN_TURN: u32 = 4;
}

impl Default for ChannelMisc {
    /// A new channel's settings.
    fn default() -> Self {
        ChannelMisc {
            levels: [0.0; 4],
            max_poly: 0,
            slide: 500.0 / 1024.0,
            porta: false,
            mono: false,
            gate: 1.0,
            shift: 0.0,
            swing: 1.0,
            truncate_swing: false,
            full_porta: true,
            tracking: [
                Tracking {
                    mid: 100,
                    ..Tracking::default()
                },
                Tracking::default(),
            ],
            cut: 0,
            cut_by: 0,
            arp: Arpeggio::default(),
            echo: Echo::default(),
            root: 60,
            main_pitch: true,
            add_key: false,
            fine: 0,
            key_range: [0, 256],
            layer: LayerSettings::default(),
            pitch_range: 2,
            cpu: PluginCpu::default(),
        }
    }
}

/// One tracking page of the Misc tab (by volume or by key; spec: audio/channel-misc.md "Settings").
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Tracking {
    /// Middle point: the mid volume (100 for a new channel) or the mid key (60).
    pub mid: u8,
    /// To panning, Mod X, Mod Y (bipolar; 1.0 = a stored amount of 256).
    pub pan: f32,
    pub mod_x: f32,
    pub mod_y: f32,
}

impl Default for Tracking {
    fn default() -> Self {
        Tracking {
            mid: 60,
            pan: 0.0,
            mod_x: 0.0,
            mod_y: 0.0,
        }
    }
}

/// The Misc tab's arpeggiator (spec: audio/channel-misc.md "Settings", "Arpeggiator").
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Arpeggio {
    /// 0 off, 1 up, 2 down, 3 up-down (bounce), 4 up-down (sticky), 5 random.
    pub direction: u8,
    /// Time knob: the stored time 450..=1447 as 0..=1; 1.0 (1447) = hold.
    pub time: f32,
    /// Gate knob: the stored gate 0..=48 as 0..=1; 1.0 = the whole step.
    pub gate: f32,
    /// Range in octaves, 0..=6; 0 puts every chord note an octave above the one before.
    pub range: u32,
    /// How often the whole chord plays inside each octave, 1..=6.
    pub repeat: u32,
    pub slide: bool,
    /// -1 = the held notes, 0 = the note alone, k >= 1 = entry k of the chords file.
    pub chord: i32,
}

impl Arpeggio {
    /// The time knob of a new channel (stored 1024, one step).
    pub const TIME_DEFAULT: f32 = (1024.0 - 450.0) / 997.0;
}

impl Default for Arpeggio {
    fn default() -> Self {
        Arpeggio {
            direction: 0,
            time: Arpeggio::TIME_DEFAULT,
            gate: 1.0,
            range: 1,
            repeat: 1,
            slide: false,
            chord: -1,
        }
    }
}

/// The Misc tab's echo delay (spec: audio/channel-misc.md "Settings", "Echo delay").
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Echo {
    /// Feed knob: the stored feed 0..=25600 as 0..=1 (0.5 = 100 %, 0 = no echo).
    pub feed: f32,
    /// Time knob: the stored time 0..=384 as 0..=1 (48 = one step).
    pub time: f32,
    /// Pan step (bipolar; 1.0 = a stored 19200), Mod X and Mod Y moves (bipolar; 0 = the value stays) and pitch step
    /// (bipolar; 1.0 = 1200 cents) of each echo.
    pub pan: f32,
    pub mod_x: f32,
    pub mod_y: f32,
    pub pitch: f32,
    /// Number of echoes.
    pub echoes: u32,
    pub ping_pong: bool,
    pub fat: bool,
}

impl Echo {
    /// The time knob of a new channel (stored 144, three steps).
    pub const TIME_DEFAULT: f32 = 144.0 / 384.0;
}

impl Default for Echo {
    fn default() -> Self {
        Echo {
            feed: 0.0,
            time: Echo::TIME_DEFAULT,
            pan: 0.0,
            mod_x: 0.0,
            mod_y: 0.0,
            pitch: 0.0,
            echoes: 4,
            ping_pong: false,
            fat: false,
        }
    }
}

/// Channel rack settings of one channel (spec: flp/events/channels.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct ChannelRack {
    /// Index of the file block this channel was loaded from (`None` = created in Haze). A clone keeps its
    /// source's origin, so the writer copies the source block (spec: channels.md "Deleting, cloning and moving").
    pub origin: Option<u16>,
    /// Lock active/mute state (event 32).
    pub locked: bool,
    /// Zipped row (event 15).
    pub zipped: bool,
    /// Filter group: an index into [`Project::groups`] (event 145); `None` in no group, which the file writes as the
    /// "Unsorted" entry's index ([`Project::unsorted_group`]).
    pub group: Option<u32>,
    /// The colour event 128 holds, whether or not it is a custom colour: the playlist draws audio and automation
    /// clips with it (spec: ui/playlist.md §2, "Channel-colour rule"). Display only; saving writes `Channel::color`.
    pub stored_color: Option<Rgb>,
    /// The icon number event 155 holds, 0 = none (spec: flp/events/channels.md, flp/events/mixer.md "Icon numbers").
    /// Read only: saving keeps the file's own event.
    pub icon: u32,
}

/// One channel envelope record, values as stored (spec: audio/channel-envelopes.md). Times are knob
/// values (100 = none), `sustain` is 0..=128, tensions are -128..=128.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Envelope {
    pub enabled: bool,
    pub delay: i32,
    pub attack: i32,
    pub hold: i32,
    pub decay: i32,
    pub sustain: i32,
    pub release: i32,
    /// Pitch record: cents. Cutoff record: -128..=128.
    pub amount: i32,
    pub attack_tension: i32,
    pub decay_tension: i32,
    pub release_tension: i32,
    /// Flags (int 0): 1 = envelope times follow the tempo, 2 = LFO times follow the tempo, 4 = the envelope's
    /// value is 1 while it is off (spec: audio/envelopes-and-lfos.md).
    pub flags: i32,
    /// The record's LFO (ints 9..13): delay, attack and speed are time knobs, amount -128..=128, shape 0 sine /
    /// 1 triangle / 2 square.
    pub lfo_delay: i32,
    pub lfo_attack: i32,
    pub lfo_amount: i32,
    pub lfo_speed: i32,
    pub lfo_shape: i32,
}

impl Envelope {
    /// Record indices.
    pub const PAN: usize = 0;
    pub const VOLUME: usize = 1;
    pub const CUTOFF: usize = 2;
    pub const RESONANCE: usize = 3;
    pub const PITCH: usize = 4;

    /// The record's 17 ints in stored order (spec: audio/channel-envelopes.md): flags, on (−1) / off (0), delay,
    /// attack, hold, decay, sustain, release, amount, the LFO's delay, attack, amount, speed and shape, then the
    /// attack, decay and release tensions.
    pub fn fields(&self) -> [i32; 17] {
        [
            self.flags,
            // FL writes -1 for an envelope that is on (spec: audio/envelopes-and-lfos.md).
            -i32::from(self.enabled),
            self.delay,
            self.attack,
            self.hold,
            self.decay,
            self.sustain,
            self.release,
            self.amount,
            self.lfo_delay,
            self.lfo_attack,
            self.lfo_amount,
            self.lfo_speed,
            self.lfo_shape,
            self.attack_tension,
            self.decay_tension,
            self.release_tension,
        ]
    }
}

impl Default for Envelope {
    /// A fresh channel's record: off, with the default knob positions.
    fn default() -> Self {
        Envelope {
            enabled: false,
            delay: 100,
            attack: 20000,
            hold: 20000,
            decay: 30000,
            sustain: 50,
            release: 20000,
            amount: 0,
            attack_tension: 0,
            decay_tension: 0,
            release_tension: 0,
            flags: 0,
            lfo_delay: 100,
            lfo_attack: 20000,
            lfo_amount: 0,
            lfo_speed: 32950,
            lfo_shape: 0,
        }
    }
}

// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::*;

/// The data of an automation clip channel (spec: flp/events/automation.md): its points (event 234) and the
/// targets it moves (one event 227 each).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Automation {
    /// Channel index of the automation clip channel.
    pub channel: u16,
    /// Target ids in file order (empty = not linked). A clip drives every one of them (spec: audio/automation.md
    /// "The link"); names and value texts follow the first.
    #[serde(with = "target::wire_list")]
    pub targets: Vec<u32>,
    /// Points with absolute positions in beats from the clip start, sorted.
    pub points: Vec<AutoPoint>,
    /// The clip's LFO (spec: audio/automation.md "The LFO"). Its range is its channel's pan and volume
    /// (`clip_lfo::range`).
    pub lfo: clip_lfo::ClipLfo,
}

/// One automation point. `mode` shapes the segment that ends at this point.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AutoPoint {
    pub beat: f64,
    /// Normalized 0..=1.
    pub value: f64,
    /// -1..=1.
    pub tension: f32,
    pub mode: AutoMode,
    /// Byte 23 of the record, kept as read.
    pub flag: u8,
    /// Who it is: given by the session (`session::control::ids`), not saved; `==` ignores it.
    pub id: Id,
}

impl AutoPoint {
    pub fn new(beat: f64, value: f64) -> Self {
        AutoPoint {
            beat,
            value,
            tension: 0.0,
            mode: AutoMode::Single,
            flag: 2,
            id: Id::NONE,
        }
    }
}

/// Segment shapes, by stored value (spec: flp/events/automation.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum AutoMode {
    Single,
    Double,
    Hold,
    Stairs,
    SmoothStairs,
    Pulse,
    Wave,
    Single2,
    Double2,
    HalfSine,
    Smooth,
    Single3,
    Double3,
    Other(u8),
}

impl AutoMode {
    pub fn from_byte(b: u8) -> Self {
        use AutoMode::*;
        match b {
            0 => Single,
            1 => Double,
            2 => Hold,
            3 => Stairs,
            4 => SmoothStairs,
            5 => Pulse,
            6 => Wave,
            7 => Single2,
            8 => Double2,
            9 => HalfSine,
            10 => Smooth,
            11 => Single3,
            12 => Double3,
            v => Other(v),
        }
    }

    pub fn byte(self) -> u8 {
        use AutoMode::*;
        match self {
            Single => 0,
            Double => 1,
            Hold => 2,
            Stairs => 3,
            SmoothStairs => 4,
            Pulse => 5,
            Wave => 6,
            Single2 => 7,
            Double2 => 8,
            HalfSine => 9,
            Smooth => 10,
            Single3 => 11,
            Double3 => 12,
            Other(v) => v,
        }
    }

    /// Modes whose curve the tension bends (byte 23 = 2 for these).
    pub fn has_tension(self) -> bool {
        use AutoMode::*;
        matches!(
            self,
            Single
                | Double
                | Single2
                | Double2
                | Single3
                | Double3
                | HalfSine
                | Stairs
                | SmoothStairs
                | Pulse
                | Wave
        )
    }

    /// Menu order (spec: ui/playlist.md §8).
    pub const MENU: [AutoMode; 13] = [
        AutoMode::Smooth,
        AutoMode::Hold,
        AutoMode::Single,
        AutoMode::Single2,
        AutoMode::Single3,
        AutoMode::Double,
        AutoMode::Double2,
        AutoMode::Double3,
        AutoMode::HalfSine,
        AutoMode::Stairs,
        AutoMode::SmoothStairs,
        AutoMode::Pulse,
        AutoMode::Wave,
    ];

    pub fn name(self) -> &'static str {
        use AutoMode::*;
        match self {
            Single => "Single curve",
            Double => "Double curve",
            Hold => "Hold",
            Stairs => "Stairs",
            SmoothStairs => "Smooth stairs",
            Pulse => "Pulse",
            Wave => "Wave",
            Single2 => "Single curve 2",
            Double2 => "Double curve 2",
            HalfSine => "Half sine",
            Smooth => "Smooth",
            Single3 => "Single curve 3",
            Double3 => "Double curve 3",
            Other(_) => "Other",
        }
    }
}

/// Automation targets (spec: flp/events/automation.md "Targets").
pub mod target {
    pub const CHANNEL_VOLUME: u16 = 0;
    pub const CHANNEL_PAN: u16 = 1;
    pub const CHANNEL_PITCH: u16 = 4;
    /// The channel's filter knobs and its level adjustments (event 229: pan offset, volume multiplier, mod X and mod
    /// Y offsets; spec: audio/voice-levels.md "Values from automation").
    pub const CHANNEL_CUTOFF: u16 = 2;
    pub const CHANNEL_RESONANCE: u16 = 3;
    pub const CHANNEL_PAN_OFFSET: u16 = 0x10;
    pub const CHANNEL_VOLUME_MULT: u16 = 0x11;
    pub const CHANNEL_MOD_X: u16 = 0x13;
    pub const CHANNEL_MOD_Y: u16 = 0x14;
    /// The channel's switch (the rack's LED) and the mixer track it plays into (the rack's mixer box) (spec:
    /// flp/events/automation.md "Targets", audio/voice-levels.md "The other ids of a channel").
    pub const CHANNEL_ON: u16 = 7;
    pub const CHANNEL_MIXER_TRACK: u16 = 8;
    pub const TEMPO: u32 = 0x4000_0005;
    /// The project's main swing, the channel rack's swing knob (event 11's unit 0..128).
    pub const MAIN_SWING: u32 = 0x4000_0001;
    /// The project's main pitch, the toolbar's master pitch knob (event 80's cents, -1200..1200).
    pub const MAIN_PITCH: u32 = 0x4000_0002;
    pub const MIXER_VOLUME: u8 = 0xC0;
    pub const MIXER_PAN: u8 = 0xC1;
    pub const MIXER_SEPARATION: u8 = 0xC2;
    /// Equaliser band `b` (0..3): gain `EQ_GAIN + b`, frequency `EQ_FREQ + b`, width `EQ_WIDTH + b`.
    pub const EQ_GAIN: u8 = 0xD0;
    pub const EQ_FREQ: u8 = 0xD8;
    pub const EQ_WIDTH: u8 = 0xE0;
    /// A slot's switch and mix level, at the slot's place.
    pub const SLOT_ON: u8 = 0;
    pub const SLOT_MIX: u8 = 1;
    /// Send levels from FL 24.2 on: `0x2000 + destination` at the sending track's place.
    pub const SEND: u16 = 0x2000;

    pub fn channel(ch: u16, param: u16) -> u32 {
        u32::from(ch) << 16 | u32::from(param)
    }

    pub fn mixer(track: u16, id: u8) -> u32 {
        u32::from(0x7000 + track * 64) << 16 | 0x1F00 | u32::from(id)
    }

    /// Encodes a mixer `(track, slot)` into the 16-bit target place word (`0x7000..0x9000` for slots `0..64`,
    /// `0x9000..0xF000` for Haze's extended slots `64..=255`).
    pub fn slot_place(track: u16, slot: u8) -> u16 {
        if slot < 64 {
            0x7000 + track * 64 + u16::from(slot)
        } else {
            0x9000 + track * 192 + u16::from(slot - 64)
        }
    }

    /// Decodes a 16-bit target place word back to `(track, slot)` for mixer slots `0..=255`.
    pub fn decode_slot_place(hi: u16) -> Option<(u16, u8)> {
        if (0x7000..0x7000 + 128 * 64).contains(&hi) {
            let loc = hi - 0x7000;
            Some((loc / 64, (loc % 64) as u8))
        } else if (0x9000..0x9000 + 128 * 192).contains(&hi) {
            let loc = hi - 0x9000;
            Some((loc / 192, (64 + loc % 192) as u8))
        } else {
            None
        }
    }

    /// Setting `id` ([`SLOT_ON`], [`SLOT_MIX`]) of mixer track `track`'s slot `slot`.
    pub fn slot(track: u16, slot: u8, id: u8) -> u32 {
        u32::from(slot_place(track, slot)) << 16 | 0x1F00 | u32::from(id)
    }

    /// The level of track `track`'s send to track `dest`.
    pub fn send(track: u16, dest: u16) -> u32 {
        u32::from(0x7000 + track * 64) << 16 | u32::from(SEND + dest)
    }

    /// Plugin parameters are `0x8000 + k`, k = the parameter's index in the plugin's list
    /// (spec: plugins/plugin-parameters.md §3).
    pub const PLUGIN_PARAM: u16 = 0x8000;

    /// Parameter `k` of channel `ch`'s plugin.
    pub fn channel_param(ch: u16, k: u16) -> u32 {
        channel(ch, PLUGIN_PARAM | (k & 0x7FFF))
    }

    /// Parameter `k` of the plugin in mixer track `track`'s slot `slot`.
    pub fn slot_param(track: u16, slot: u8, k: u16) -> u32 {
        u32::from(slot_place(track, slot)) << 16 | u32::from(PLUGIN_PARAM | (k & 0x7FFF))
    }

    /// Haze's targets inside a container (spec: plugins/patcher/README.md §4.2): parameter `k` of a container
    /// slot packs the member's id (1..=[`MEMBER_IDS`]) times [`MEMBER_ITEMS`] plus an item, which is the member's
    /// parameter index (below [`MEMBER_WET`]), its wet level ([`MEMBER_WET`]) or its dry level ([`MEMBER_DRY`]).
    pub const MEMBER_ITEMS: u16 = 2048;
    pub const MEMBER_WET: u16 = 2046;
    pub const MEMBER_DRY: u16 = 2047;
    pub const MEMBER_IDS: u32 = 15;

    /// The container slot parameter of item `item` of member `id` (`None`: an id or item out of range).
    pub fn member_item(id: u32, item: u16) -> Option<u16> {
        ((1..=MEMBER_IDS).contains(&id) && item < MEMBER_ITEMS)
            .then(|| id as u16 * MEMBER_ITEMS + item)
    }

    /// The member's id and the item that container slot parameter `k` names (`None` below the first member's).
    pub fn member_of(k: u16) -> Option<(u32, u16)> {
        let id = u32::from(k / MEMBER_ITEMS);
        (1..=MEMBER_IDS)
            .contains(&id)
            .then_some((id, k % MEMBER_ITEMS))
    }

    /// A plugin parameter's control point holds the plain value as the plugin states its range when that range runs
    /// between whole numbers at least 2 apart (FL's own plugins, and Haze's recreations of them, keep whole
    /// values in their own unit), else the normalized value times 65536 (a Haze choice: the unit FL keeps for
    /// other plugins is not measured). This is the level 0..1 such a value stands for.
    pub fn plugin_point_level(min: f64, max: f64, value: i32) -> f64 {
        let v = f64::from(value);
        let level = if whole_range(min, max) {
            (v - min) / (max - min)
        } else {
            v / 65536.0
        };
        level.clamp(0.0, 1.0)
    }

    /// The control point value for normalized `level` of a parameter whose range is `min..max` (`plugin_point_level`).
    pub fn plugin_point_value(min: f64, max: f64, level: f64) -> i32 {
        let level = level.clamp(0.0, 1.0);
        if whole_range(min, max) {
            (min + level * (max - min)).round() as i32
        } else {
            (level * 65536.0).round() as i32
        }
    }

    /// The stored values a control point of `t` holds for automation levels 0 and 1, in the setting's own unit (spec:
    /// audio/automation.md "Pattern control points"); a level maps to them linearly, as a clip's value does. `None` for
    /// plugin parameters (their range is the plugin's: `plugin_point_value`) and the targets no point drives.
    pub fn point_range(t: Target) -> Option<(f64, f64)> {
        Some(match t {
            Target::ChannelVolume(_) | Target::ChannelPan(_) | Target::SlotMix(..) => {
                (0.0, 12800.0)
            }
            Target::ChannelPitch(_) => (-4800.0, 4800.0),
            Target::MixerVolume(_) => (0.0, 16000.0),
            Target::MixerPan(_) => (-6400.0, 6400.0),
            Target::MixerSeparation(_) => (-64.0, 64.0),
            Target::MixerEq(_, _, 0) => (-1800.0, 1800.0),
            Target::MixerEq(..) => (0.0, 65536.0),
            Target::SlotOn(..) | Target::ChannelOn(_) => (0.0, 1.0),
            Target::Tempo => (10000.0, 522000.0),
            Target::MainSwing => (0.0, 128.0),
            Target::MainPitch => (-1200.0, 1200.0),
            // The track number on a clip's scale (`mixer_track_of`): level 1 is track 500, past any project's last
            // insert, so events turned into a clip play the same tracks (Haze's design).
            Target::ChannelMixerTrack(_) => (0.0, 500.0),
            _ => return None,
        })
    }

    /// The main pitch (cents) an automation value `v` (0..1) gives: `-1200 + Round(2400 v)` (spec:
    /// audio/voice-levels.md "The main pitch").
    pub fn main_pitch_of(v: f64) -> i32 {
        -1200 + (v.clamp(0.0, 1.0) * 2400.0).round_ties_even() as i32
    }

    /// The main swing (0..=128, event 11's unit) an automation value `v` (0..1) gives: `v × 128` to the nearest step
    /// (spec: flp/events/automation.md "Targets": 0.25 → 32, 0.333 → 43, 0.01 → 1, 1 → 128).
    pub fn swing_of(v: f64) -> u8 {
        (v.clamp(0.0, 1.0) * 128.0).round() as u8
    }

    /// The mixer track (0 = Master) an automation value `v` (0..1) sends a channel to: `v × 500` to the nearest track,
    /// at most `last`, the project's last insert. The value is taken as a 32-bit float and the half rounds up (spec:
    /// flp/events/automation.md "Targets": 0.0029 → 1, 0.0031 → 2, 0.005 → 2, as a float just under 2.5).
    pub fn mixer_track_of(v: f64, last: u16) -> u16 {
        let track = (f64::from(v.clamp(0.0, 1.0) as f32) * 500.0 + 0.5).floor();
        (track as u16).min(last)
    }

    /// The automation value of mixer track `track` (a new clip on the rack's mixer box stores the current track: Insert
    /// 2 → 0.004).
    pub fn mixer_track_level(track: u16) -> f64 {
        (f64::from(track) / 500.0).min(1.0)
    }

    /// Whether automation value `v` switches a channel on: from 0.5 (spec: flp/events/automation.md "Targets": 0.5 and
    /// 0.5001 on, 0.4999 off).
    pub fn channel_on(v: f64) -> bool {
        v >= 0.5
    }

    fn whole_range(min: f64, max: f64) -> bool {
        min.fract() == 0.0
            && max.fract() == 0.0
            && max - min >= 2.0
            && max.abs() < 1e9
            && min.abs() < 1e9
    }

    /// What a target id names.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
    pub enum Target {
        ChannelVolume(u16),
        ChannelPan(u16),
        ChannelPitch(u16),
        /// Channel, one of its filter knobs or level adjustments ([`CHANNEL_CUTOFF`], [`CHANNEL_RESONANCE`],
        /// [`CHANNEL_PAN_OFFSET`], [`CHANNEL_VOLUME_MULT`], [`CHANNEL_MOD_X`], [`CHANNEL_MOD_Y`]).
        ChannelLevel(u16, u16),
        /// Channel: its switch (the rack's LED, [`CHANNEL_ON`]) / the mixer track it plays into (the rack's mixer box,
        /// [`CHANNEL_MIXER_TRACK`]).
        ChannelOn(u16),
        ChannelMixerTrack(u16),
        MixerVolume(u16),
        MixerPan(u16),
        MixerSeparation(u16),
        /// Mixer track, equaliser band (0..3), setting (0 gain, 1 frequency, 2 width).
        MixerEq(u16, u8, u8),
        /// Mixer track, destination track: the send level.
        MixerSend(u16, u16),
        /// Mixer track, slot: the slot's switch / its mix level.
        SlotOn(u16, u8),
        SlotMix(u16, u8),
        Tempo,
        /// The main swing ([`MAIN_SWING`]).
        MainSwing,
        /// The main pitch ([`MAIN_PITCH`]).
        MainPitch,
        /// Channel, parameter index of its plugin.
        ChannelParam(u16, u16),
        /// Mixer track, slot, parameter index of the slot's plugin.
        SlotParam(u16, u8, u16),
        Other(u32),
    }

    impl Target {
        /// Converts a semantic target back to the runtime routing address.
        fn runtime_address(self) -> Option<u32> {
            let address = match self {
                Self::ChannelVolume(ch) if ch < 0x4000 => channel(ch, CHANNEL_VOLUME),
                Self::ChannelPan(ch) if ch < 0x4000 => channel(ch, CHANNEL_PAN),
                Self::ChannelPitch(ch) if ch < 0x4000 => channel(ch, CHANNEL_PITCH),
                Self::ChannelLevel(ch, param) if ch < 0x4000 => channel(ch, param),
                Self::ChannelOn(ch) if ch < 0x4000 => channel(ch, CHANNEL_ON),
                Self::ChannelMixerTrack(ch) if ch < 0x4000 => channel(ch, CHANNEL_MIXER_TRACK),
                Self::ChannelParam(ch, param) if ch < 0x4000 && param < PLUGIN_PARAM => {
                    channel_param(ch, param)
                }
                Self::MixerVolume(track) if track < 127 => mixer(track, MIXER_VOLUME),
                Self::MixerPan(track) if track < 127 => mixer(track, MIXER_PAN),
                Self::MixerSeparation(track) if track < 127 => mixer(track, MIXER_SEPARATION),
                Self::MixerEq(track, band, kind) if track < 127 && band < 3 => {
                    let base = match kind {
                        0 => EQ_GAIN,
                        1 => EQ_FREQ,
                        2 => EQ_WIDTH,
                        _ => return None,
                    };
                    mixer(track, base + band)
                }
                Self::MixerSend(track, destination) if track < 127 && destination < 127 => {
                    send(track, destination)
                }
                Self::SlotOn(track, index) if track < 128 => slot(track, index, SLOT_ON),
                Self::SlotMix(track, index) if track < 128 => slot(track, index, SLOT_MIX),
                Self::SlotParam(track, slot, param) if track < 128 && param < PLUGIN_PARAM => {
                    slot_param(track, slot, param)
                }
                Self::Tempo => TEMPO,
                Self::MainSwing => MAIN_SWING,
                Self::MainPitch => MAIN_PITCH,
                Self::Other(raw) => return Some(raw),
                _ => return None,
            };
            (decode(address) == self).then_some(address)
        }

        fn from_runtime_address(address: u32) -> Self {
            let target = decode(address);
            if target.runtime_address() == Some(address) {
                target
            } else {
                Self::Other(address)
            }
        }
    }

    /// The native format stores recognized targets by meaning, independently of their FLP layout.
    pub mod wire {
        use super::Target;
        use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

        pub fn serialize<S: Serializer>(address: &u32, serializer: S) -> Result<S::Ok, S::Error> {
            Target::from_runtime_address(*address).serialize(serializer)
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
            Target::deserialize(deserializer)?
                .runtime_address()
                .ok_or_else(|| D::Error::custom("Invalid project automation target"))
        }
    }

    pub mod wire_list {
        use super::Target;
        use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

        pub fn serialize<S: Serializer>(
            addresses: &[u32],
            serializer: S,
        ) -> Result<S::Ok, S::Error> {
            let targets: Vec<_> = addresses
                .iter()
                .copied()
                .map(Target::from_runtime_address)
                .collect();
            targets.serialize(serializer)
        }

        pub fn deserialize<'de, D: Deserializer<'de>>(
            deserializer: D,
        ) -> Result<Vec<u32>, D::Error> {
            Vec::<Target>::deserialize(deserializer)?
                .into_iter()
                .map(|target| {
                    target
                        .runtime_address()
                        .ok_or_else(|| D::Error::custom("Invalid project automation target"))
                })
                .collect()
        }
    }

    pub fn decode(t: u32) -> Target {
        if t == TEMPO {
            return Target::Tempo;
        }
        if t == MAIN_SWING {
            return Target::MainSwing;
        }
        if t == MAIN_PITCH {
            return Target::MainPitch;
        }
        let hi = (t >> 16) as u16;
        let lo = t as u16;
        if lo >= PLUGIN_PARAM
            && let Some((track, slot)) = decode_slot_place(hi)
        {
            return Target::SlotParam(track, slot, lo - PLUGIN_PARAM);
        }
        if hi < 0x4000 && lo >= PLUGIN_PARAM {
            return Target::ChannelParam(hi, lo - PLUGIN_PARAM);
        }
        // Mixer places from FL 24.2 on (spec: flp/layouts.md "Mixer places", "Parameter ids in an automation link").
        if let Some((track, slot)) =
            decode_slot_place(hi).filter(|&(tr, _)| tr < 127 || hi >= 0x9000)
        {
            let id = lo as u8;
            return match lo >> 8 {
                0x1F if id == SLOT_ON => Target::SlotOn(track, slot),
                0x1F if id == SLOT_MIX => Target::SlotMix(track, slot),
                _ if slot != 0 || hi >= 0x9000 => Target::Other(t),
                // Send levels: 0x2000 + d, and 0x1F00 + 64 + d as in the mixer's records.
                0x20 if lo - SEND < 127 => Target::MixerSend(track, lo - SEND),
                0x1F => match id {
                    64..=190 => Target::MixerSend(track, u16::from(id - 64)),
                    MIXER_VOLUME => Target::MixerVolume(track),
                    MIXER_PAN => Target::MixerPan(track),
                    MIXER_SEPARATION => Target::MixerSeparation(track),
                    EQ_GAIN..=0xD2 => Target::MixerEq(track, id - EQ_GAIN, 0),
                    EQ_FREQ..=0xDA => Target::MixerEq(track, id - EQ_FREQ, 1),
                    EQ_WIDTH..=0xE2 => Target::MixerEq(track, id - EQ_WIDTH, 2),
                    _ => Target::Other(t),
                },
                _ => Target::Other(t),
            };
        }
        if hi < 0x4000 {
            return match lo {
                CHANNEL_VOLUME => Target::ChannelVolume(hi),
                CHANNEL_PAN => Target::ChannelPan(hi),
                CHANNEL_PITCH => Target::ChannelPitch(hi),
                CHANNEL_ON => Target::ChannelOn(hi),
                CHANNEL_MIXER_TRACK => Target::ChannelMixerTrack(hi),
                CHANNEL_CUTOFF | CHANNEL_RESONANCE | CHANNEL_PAN_OFFSET | CHANNEL_VOLUME_MULT
                | CHANNEL_MOD_X | CHANNEL_MOD_Y => Target::ChannelLevel(hi, lo),
                _ => Target::Other(t),
            };
        }
        Target::Other(t)
    }

    /// Target `t` after mixer places moved: `track` gives a track's new index (its own settings: volume, pan, stereo
    /// separation, equaliser, sends, and a send's destination), `slot` a slot's new track and slot (its switch, mix
    /// level and plugin parameters). `None` from either: the place is gone, and so is the target. Other targets stay.
    pub fn moved(
        t: u32,
        track: &dyn Fn(u16) -> Option<u16>,
        slot: &dyn Fn(u16, u8) -> Option<(u16, u8)>,
    ) -> Option<u32> {
        let place = |track: u16| u32::from(0x7000 + track * 64) << 16;
        Some(match decode(t) {
            Target::SlotParam(tr, k, p) => slot(tr, k).map(|(tr, k)| slot_param(tr, k, p))?,
            Target::SlotOn(tr, k) => slot(tr, k).map(|(tr, k)| self::slot(tr, k, SLOT_ON))?,
            Target::SlotMix(tr, k) => slot(tr, k).map(|(tr, k)| self::slot(tr, k, SLOT_MIX))?,
            Target::MixerVolume(tr)
            | Target::MixerPan(tr)
            | Target::MixerSeparation(tr)
            | Target::MixerEq(tr, ..) => place(track(tr)?) | (t & 0xFFFF),
            // Both forms of a send keep theirs: 0x2000 + d, or 0x1F00 + 64 + d.
            Target::MixerSend(tr, d) => {
                let d = track(d)?;
                place(track(tr)?)
                    | u32::from(if (t >> 8) as u8 == 0x20 {
                        SEND + d
                    } else {
                        0x1F00 | (64 + d)
                    })
            }
            _ => t,
        })
    }

    /// Target `t` after channels moved: `ch` gives a channel's new index (channel targets keep the channel in the high
    /// half, spec: flp/events/automation.md "Targets"); `None`: the channel is gone, and so is the target. The tempo and
    /// other places stay.
    pub fn moved_channel(t: u32, ch: impl Fn(u16) -> Option<u16>) -> Option<u32> {
        let hi = (t >> 16) as u16;
        if t == TEMPO || hi >= 0x4000 {
            return Some(t);
        }
        ch(hi).map(|n| channel(n, t as u16))
    }

    /// Bipolar targets centre at 0.5.
    pub fn bipolar(t: u32) -> bool {
        matches!(
            decode(t),
            Target::ChannelPan(_)
                | Target::ChannelPitch(_)
                | Target::ChannelLevel(
                    _,
                    CHANNEL_PAN_OFFSET | CHANNEL_VOLUME_MULT | CHANNEL_MOD_X | CHANNEL_MOD_Y
                )
                | Target::MixerPan(_)
                | Target::MixerSeparation(_)
                | Target::MixerEq(_, _, 0)
                | Target::MainPitch
        )
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Targets follow mixer places that move: a slot's to its new track and slot, a track's own (and a send's
        /// destination) to its new index; a place that goes takes its targets with it; other targets stay.
        #[test]
        fn targets_follow_moved_mixer_places() {
            // Track 3 and 5 swap; slot 2 of track 3 moves to slot 7 of track 4; track 6 goes.
            let track = |t: u16| match t {
                3 => Some(5),
                5 => Some(3),
                6 => None,
                t => Some(t),
            };
            let slot = |t: u16, k: u8| {
                if (t, k) == (3, 2) {
                    Some((4, 7))
                } else {
                    track(t).map(|t| (t, k))
                }
            };
            let m = |t: u32| moved(t, &track, &slot);
            assert_eq!(m(slot_param(3, 2, 40)), Some(slot_param(4, 7, 40)));
            assert_eq!(
                m(self::slot(3, 2, SLOT_MIX)),
                Some(self::slot(4, 7, SLOT_MIX))
            );
            assert_eq!(
                m(self::slot(3, 0, SLOT_ON)),
                Some(self::slot(5, 0, SLOT_ON)),
                "slot 0 is a slot, not the track"
            );
            assert_eq!(
                m(self::slot(5, 9, SLOT_ON)),
                Some(self::slot(3, 9, SLOT_ON))
            );
            assert_eq!(m(mixer(3, MIXER_VOLUME)), Some(mixer(5, MIXER_VOLUME)));
            assert_eq!(m(mixer(5, EQ_FREQ + 1)), Some(mixer(3, EQ_FREQ + 1)));
            assert_eq!(
                m(send(3, 5)),
                Some(send(5, 3)),
                "the send's destination too"
            );
            let old_send = u32::from(0x7000 + 3 * 64u16) << 16 | 0x1F00 | (64 + 1);
            assert_eq!(decode(m(old_send).unwrap()), Target::MixerSend(5, 1));
            assert_eq!(m(mixer(6, MIXER_PAN)), None);
            assert_eq!(m(send(1, 6)), None);
            assert_eq!(m(slot_param(6, 1, 0)), None);
            for t in [
                channel(3, CHANNEL_VOLUME),
                channel_param(5, 2),
                TEMPO,
                mixer(1, MIXER_VOLUME),
            ] {
                assert_eq!(m(t), Some(t));
            }
        }

        // spec: plugins/plugin-parameters.md §3
        #[test]
        fn plugin_parameter_targets() {
            assert_eq!(channel_param(2, 5), 0x0002_8005);
            assert_eq!(decode(0x0002_8005), Target::ChannelParam(2, 5));
            // Insert 1, slot 0: location 0x7040; slot 9 of the master: 0x7009.
            assert_eq!(slot_param(1, 0, 13), 0x7040_800D);
            assert_eq!(decode(0x7040_800D), Target::SlotParam(1, 0, 13));
            assert_eq!(decode(slot_param(0, 9, 0)), Target::SlotParam(0, 9, 0));
            assert_eq!(
                decode(slot_param(125, 3, 0x7FFF)),
                Target::SlotParam(125, 3, 0x7FFF)
            );
            // A container's members (Haze's): id times 2048 plus the item.
            assert_eq!(member_item(1, 0), Some(2048));
            assert_eq!(member_item(15, MEMBER_DRY), Some(0x7FFF));
            assert_eq!(member_item(16, 0), None);
            assert_eq!(member_item(0, 3), None);
            assert_eq!(member_item(2, MEMBER_ITEMS), None);
            assert_eq!(member_of(2 * 2048 + 7), Some((2, 7)));
            assert_eq!(member_of(2047), None);
            assert_eq!(
                decode(slot_param(3, 1, member_item(15, MEMBER_WET).unwrap())),
                Target::SlotParam(3, 1, 15 * 2048 + MEMBER_WET)
            );
            // The mixer track's own controls are not slot parameters.
            assert_eq!(decode(mixer(1, MIXER_VOLUME)), Target::MixerVolume(1));
            assert_eq!(decode(channel(3, CHANNEL_PAN)), Target::ChannelPan(3));
            assert!(!bipolar(slot_param(1, 0, 0)));
        }

        // spec: flp/events/automation.md "Targets"; flp/layouts.md "Parameter ids in an automation link"
        #[test]
        fn mixer_targets() {
            assert_eq!(
                decode(0x7001_1F01),
                Target::SlotMix(0, 1),
                "master slot 1 mix"
            );
            assert_eq!(slot(0, 1, SLOT_MIX), 0x7001_1F01);
            assert_eq!(decode(slot(3, 9, SLOT_ON)), Target::SlotOn(3, 9));
            assert_eq!(decode(slot(3, 0, SLOT_ON)), Target::SlotOn(3, 0));
            assert_eq!(decode(slot(3, 29, SLOT_MIX)), Target::SlotMix(3, 29));
            assert_eq!(decode(slot(3, 75, SLOT_ON)), Target::SlotOn(3, 75));
            assert_eq!(decode(slot_param(3, 75, 42)), Target::SlotParam(3, 75, 42));
            assert_eq!(
                decode(0x7280_1FC0),
                Target::MixerVolume(10),
                "Insert 10 volume"
            );
            assert_eq!(
                decode(mixer(4, MIXER_SEPARATION)),
                Target::MixerSeparation(4)
            );
            assert_eq!(decode(mixer(2, EQ_GAIN + 1)), Target::MixerEq(2, 1, 0));
            assert_eq!(decode(mixer(2, EQ_FREQ + 2)), Target::MixerEq(2, 2, 1));
            assert_eq!(decode(mixer(2, EQ_WIDTH)), Target::MixerEq(2, 0, 2));
            assert_eq!(decode(mixer(2, 0xD3)), Target::Other(mixer(2, 0xD3)));
            // Send to track 85: 0x2055 at the sending track's place; the records' 0x1F00 + 64 + d form too.
            assert_eq!(decode(send(5, 85)), Target::MixerSend(5, 85));
            assert_eq!(send(5, 85) & 0xFFFF, 0x2055);
            assert_eq!(decode(mixer(5, 64 + 126)), Target::MixerSend(5, 126));
            // Track settings at a slot's place are nothing.
            assert_eq!(
                decode(slot(1, 2, MIXER_VOLUME)),
                Target::Other(slot(1, 2, MIXER_VOLUME))
            );
            assert!(
                bipolar(mixer(1, MIXER_SEPARATION))
                    && bipolar(mixer(1, EQ_GAIN))
                    && !bipolar(mixer(1, EQ_FREQ))
            );
            // spec: audio/voice-levels.md "Values from automation"
            assert_eq!(
                decode(channel(3, CHANNEL_CUTOFF)),
                Target::ChannelLevel(3, 2)
            );
            assert_eq!(
                decode(channel(3, CHANNEL_MOD_Y)),
                Target::ChannelLevel(3, 0x14)
            );
            assert_eq!(decode(channel(3, 0x12)), Target::Other(0x0003_0012));
            assert!(
                bipolar(channel(0, CHANNEL_VOLUME_MULT)) && !bipolar(channel(0, CHANNEL_CUTOFF))
            );
        }

        /// The channel rack's swing knob, mixer box and LED as targets (spec: flp/events/automation.md "Targets", measured
        /// 2026-11-02): ids, names in both directions, and the values a clip's level gives, with the measured examples.
        #[test]
        fn rack_targets_and_their_scales() {
            assert_eq!(decode(0x4000_0001), Target::MainSwing);
            assert_eq!(MAIN_SWING, 0x4000_0001);
            assert_eq!(channel(3, CHANNEL_MIXER_TRACK), 0x0003_0008);
            assert_eq!(decode(0x0003_0008), Target::ChannelMixerTrack(3));
            assert_eq!(channel(2, CHANNEL_ON), 0x0002_0007);
            assert_eq!(decode(0x0002_0007), Target::ChannelOn(2));
            // Neighbours stay what they were.
            assert_eq!(decode(0x4000_0003), Target::Other(0x4000_0003));
            assert_eq!(decode(channel(2, 9)), Target::Other(0x0002_0009));
            for t in [
                MAIN_SWING,
                channel(0, CHANNEL_ON),
                channel(0, CHANNEL_MIXER_TRACK),
            ] {
                assert!(!bipolar(t), "{t:#010x}");
            }
            assert_eq!(point_range(Target::MainSwing), Some((0.0, 128.0)));
            assert_eq!(point_range(Target::ChannelOn(0)), Some((0.0, 1.0)));
            assert_eq!(
                point_range(Target::ChannelMixerTrack(0)),
                Some((0.0, 500.0))
            );

            // Main swing: v × 128 to the nearest step.
            for (v, swing) in [
                (0.25, 32),
                (0.333, 43),
                (0.01, 1),
                (1.0, 128),
                (0.0, 0),
                (0.5, 64),
            ] {
                assert_eq!(swing_of(v), swing, "{v}");
            }
            // The mixer track: v × 500 as a 32-bit float, half up, at most the last insert.
            for (v, track) in [
                (0.001, 1),
                (0.0029, 1),
                (0.0031, 2),
                (0.004, 2),
                (0.005, 2),
                (0.0051, 3),
                (0.01, 5),
                (0.0, 0),
            ] {
                assert_eq!(mixer_track_of(v, 125), track, "{v}");
            }
            assert_eq!(
                mixer_track_of(0.05, 16),
                16,
                "0.05 and more: the last insert of a 16-insert project"
            );
            assert_eq!(mixer_track_of(1.0, 16), 16);
            assert_eq!(mixer_track_level(2), 0.004, "a new clip at Insert 2");
            for track in 0..=125 {
                assert_eq!(mixer_track_of(mixer_track_level(track), 125), track);
            }
            // The switch: on from 0.5.
            for (v, on) in [
                (0.5, true),
                (0.5001, true),
                (0.4999, false),
                (0.0, false),
                (1.0, true),
            ] {
                assert_eq!(channel_on(v), on, "{v}");
            }
        }

        /// Initial values in stored units and back (spec: ui/settings-choices.md "Advanced: Initialize controls
        /// automatically"): the measured record is channel 0's volume at 10000, the knob's default.
        #[test]
        fn initial_values_convert_to_and_from_automation_values() {
            use crate::InitControl;
            let vol =
                InitControl::from_unit(channel(0, CHANNEL_VOLUME), 10000.0 / 12800.0).unwrap();
            assert_eq!(
                vol,
                InitControl {
                    head: 0,
                    target: 0,
                    value: 10000
                }
            );
            for (t, stored) in [
                (channel(3, CHANNEL_PAN), 3200),
                (channel(3, CHANNEL_PITCH), -1200),
                (mixer(2, MIXER_VOLUME), 12800),
                (mixer(2, MIXER_PAN), -6400),
                (mixer(2, MIXER_SEPARATION), 32),
                (mixer(2, EQ_GAIN + 1), -900),
                (mixer(2, EQ_FREQ), 33145),
                (send(2, 5), 8000),
                (slot(1, 3, SLOT_ON), 0),
                (slot(1, 3, SLOT_MIX), 6400),
                (TEMPO, 140000),
            ] {
                let c = InitControl {
                    head: 0,
                    target: t,
                    value: stored,
                };
                let v = c.unit().unwrap();
                assert_eq!(InitControl::from_unit(t, v), Some(c), "{t:#010x}");
            }
            // The channel rack's controls in their own units (spec: flp/engine-events.md "Channel rack records"): the main
            // swing 0..128 as event 11 keeps it (swing 64 → 64), the mixer box's track number (Insert 2 → 2), the LED's
            // 1 = on.
            assert_eq!(
                InitControl::from_unit(InitControl::MAIN_SWING, 0.5),
                Some(InitControl {
                    head: 0,
                    target: InitControl::MAIN_SWING,
                    value: 64
                })
            );
            assert_eq!(
                InitControl::from_unit(channel(1, CHANNEL_MIXER_TRACK), 0.004).map(|c| c.value),
                Some(2)
            );
            assert_eq!(
                InitControl::from_unit(channel(1, CHANNEL_ON), 1.0).map(|c| c.value),
                Some(1)
            );
            assert_eq!(
                InitControl::from_unit(channel(1, CHANNEL_ON), 0.4999).map(|c| c.value),
                Some(0)
            );
            for (t, stored) in [
                (MAIN_SWING, 64),
                (MAIN_SWING, 128),
                (channel(1, CHANNEL_MIXER_TRACK), 2),
                (channel(1, CHANNEL_MIXER_TRACK), 125),
                (channel(1, CHANNEL_ON), 1),
                (channel(1, CHANNEL_ON), 0),
            ] {
                let c = InitControl {
                    head: 0,
                    target: t,
                    value: stored,
                };
                assert_eq!(
                    InitControl::from_unit(t, c.unit().unwrap()),
                    Some(c),
                    "{t:#010x} {stored}"
                );
            }
            assert_eq!(
                InitControl {
                    head: 0,
                    target: channel(1, CHANNEL_MIXER_TRACK),
                    value: 2
                }
                .unit(),
                Some(0.004)
            );
            // Units not known: kept, not converted.
            for t in [
                channel_param(0, 4),
                slot_param(1, 0, 2),
                InitControl::MAIN_VOLUME,
                channel(0, CHANNEL_CUTOFF),
            ] {
                assert_eq!(InitControl::from_unit(t, 0.5), None);
                assert_eq!(
                    InitControl {
                        head: 0,
                        target: t,
                        value: 7
                    }
                    .unit(),
                    None
                );
            }
        }
    }
}

impl Automation {
    /// The first target: the one the clip is named after and whose values the playlist shows.
    pub fn target(&self) -> Option<u32> {
        self.targets.first().copied()
    }

    /// The curve's value at `beat` (clamped to the first / last point), shaped per segment mode as the walk plays it
    /// (spec: audio/automation.md "Segment shapes"). At a point's own beat it is that point's level.
    pub fn value_at(&self, beat: f64) -> Option<f64> {
        curve::value_at(&self.points, beat)
    }
}

// spec: audio/audio-clips.md "Fades and clip gain"

/// Creates a flat automation curve for a target.
pub fn new_automation(channel: u16, target: u32, value: f64, beats: f64) -> Automation {
    flat_automation(channel, vec![target], target::bipolar(target), value, beats)
}

/// Creates a flat automation curve without a target.
pub fn untargeted_automation(channel: u16, value: f64, beats: f64) -> Automation {
    flat_automation(channel, Vec::new(), true, value, beats)
}

fn flat_automation(
    channel: u16,
    targets: Vec<u32>,
    bipolar: bool,
    value: f64,
    beats: f64,
) -> Automation {
    let mut first = AutoPoint::new(0.0, value);
    first.flag = 0;
    let lfo = clip_lfo::ClipLfo {
        mode: u8::from(bipolar),
        ..clip_lfo::ClipLfo::default()
    };
    Automation {
        channel,
        targets,
        points: vec![first, AutoPoint::new(beats.max(0.0), value)],
        lfo,
    }
}

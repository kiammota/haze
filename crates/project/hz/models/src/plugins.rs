// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::*;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct MixerTrack {
    /// The track's stable identity ([`Id`]).
    pub id: Id,
    /// 0 = Master.
    pub index: u16,
    pub name: Option<String>,
    pub color: Option<Rgb>,
    pub enabled: bool,
    /// Effects by slot (`0..slots.len()`); `None` = empty slot.
    pub slots: Vec<Option<SlotPlugin>>,
    /// Destination tracks this track sends to.
    pub routes: Vec<u16>,
    /// Explicit send levels `(destination, level 0..=1)`; routes without an entry send at unity
    /// (0.8). A level of 0 is a sidechain-only route: no audio reaches the destination's mix.
    pub send_levels: Vec<(u16, f64)>,
    /// 0.0..=1.0 fader position; 0.8 = unity (the default).
    pub volume: Option<f64>,
    /// -1.0 ..= 1.0.
    pub pan: Option<f64>,
    /// -1.0 ..= 1.0 (stored / 64): above 0 merges toward mono (fully at 1), below 0 widens (spec: audio/mixer.md).
    pub stereo_separation: Option<f64>,
    /// Reverse polarity and swap left / right buttons (event 236 flags 0x01 / 0x02; spec: audio/mixer.md, ui/mixer.md §4).
    pub polarity: bool,
    pub swap: bool,
    /// The track's "effects enabled" switch (event 236 flag 0x04): when off no slot runs.
    pub slots_enabled: bool,
    /// The track menu's Separator (event 236 flag 0x0400: a gap before the strip; tracks from one separator to the
    /// next form a group), Dock to (flags 0x00C0: `DOCK_LEFT`, `DOCK_MIDDLE`, `DOCK_RIGHT`) and Allow threaded
    /// processing (flag 0x0010 clear). Separator and docking only change where the strip is drawn; a track without
    /// threading renders on the rendering thread (spec: ui/mixer.md §6.1, audio/multicore.md §5).
    pub separator: bool,
    pub dock: u8,
    pub threaded: bool,
    /// The mute lock (the LED's Shift+click, event 236 flag 0x0800): solo and unsolo leave the track on or muted as it
    /// is (spec: ui/mixer-selection.md §4).
    pub mute_lock: bool,
    /// Per slot: enabled (the slot LED) and mix level 0..=1 (spec: ui/mixer.md §7).
    pub slot_on: Vec<bool>,
    pub slot_mix: Vec<f64>,
    /// The three-band equaliser as stored, per band `[gain, frequency, width]`: gain -1800..=1800 in 0.01 dB,
    /// frequency and width 0..=65536 (spec: audio/mixer.md "Equaliser"). Band 1 low shelf, 2 peaking, 3 high shelf.
    pub eq: [[i32; 3]; 3],
    /// The track's output and input latency settings in milliseconds, either sign, 0 = none (event 236; spec:
    /// flp/layouts.md "A mixer track's record", audio/delay-compensation.md "Settings").
    pub latency_out: f32,
    pub latency_in: f32,
    /// The track latency menu's Delay audio output (event 236 flag 0x4000 clear; on by default): the track's direct
    /// output to a device pair is delayed to line up with the master (spec: flp/layouts.md "A mixer track's record",
    /// audio/track-io.md §2.6).
    pub delay_output: bool,
    /// The input latency menu's Adjust position of recorded audio (event 236 flag 0x8000 clear; on by default): a take
    /// is also moved earlier by the delay of the plugins on its recording path (spec: audio/track-io.md §2.5, §2.6).
    pub adjust_recorded: bool,
    /// The track's icon (event 95) as the file numbers it; `None` = no icon (spec: flp/events/mixer.md "Track blocks",
    /// flp/engine-events.md "The mixer"). It stays with its track; Haze does not draw it.
    pub icon: Option<u16>,
    /// The audio device input the track takes and the output pair it plays on directly, as stored (events 154 / 147):
    /// -1 = none, else the entry's place in the input menu (stereo pairs, then single inputs) or the output pair (spec:
    /// audio/track-io.md §1.6, §2.1). New tracks: none; the master: pair 0.
    pub audio_in: i32,
    pub audio_out: i32,
    /// What disk recording takes (event 165: 0 External input only .. 5 Post track, `REC_POST_EQ` new) and when the
    /// input is heard (event 166: `MONITOR_OFF`, `MONITOR_ARMED`, `MONITOR_ON`).
    pub rec_source: u8,
    pub monitor: u8,
    /// Per slot: the slot plugin's CPU switches (event 212 flags; they follow the plugin when it moves).
    pub slot_cpu: Vec<PluginCpu>,
    /// Haze's own per slot: a name typed for it, its colour and its icon (by name), kept in `.lemon` (FL's file
    /// has none); they follow the slot's track when it moves.
    pub slot_names: Vec<Option<String>>,
    pub slot_colors: Vec<Option<Rgb>>,
    pub slot_icons: Vec<Option<String>>,
    /// Haze's icon for the track (by name), kept in `.lemon`; FL's own is [`MixerTrack::icon`].
    pub lemon_icon: Option<String>,
    /// Armed for disk recording (the strip's record button). Not saved, and not part of the track: tracks that differ
    /// only here are equal (spec: audio/track-io.md §1.5).
    pub armed: bool,
    /// Position of the file's track block this track was loaded from (`None` = made in Haze). When tracks are
    /// moved, deleted or trimmed, the writer takes the track's effect-slot events from that block (spec:
    /// flp/events/mixer.md "Removing tracks"). Bookkeeping, not part of the track: tracks that differ only here are
    /// equal.
    pub origin: Option<u16>,
}

impl PartialEq for MixerTrack {
    fn eq(&self, o: &Self) -> bool {
        // Every field but `origin` (and `id`, which compares equal anyway), named so that a new field is not left out.
        let MixerTrack {
            id: _,
            index,
            name,
            color,
            enabled,
            slots,
            routes,
            send_levels,
            volume,
            pan,
            stereo_separation,
            polarity,
            swap,
            slots_enabled,
            separator,
            dock,
            threaded,
            mute_lock,
            slot_on,
            slot_mix,
            eq,
            latency_out,
            latency_in,
            delay_output,
            adjust_recorded,
            icon,
            audio_in,
            audio_out,
            rec_source,
            monitor,
            slot_cpu,
            slot_names,
            slot_colors,
            slot_icons,
            lemon_icon,
            armed: _,
            origin: _,
        } = self;
        *index == o.index
            && *name == o.name
            && *color == o.color
            && *enabled == o.enabled
            && *slots == o.slots
            && *routes == o.routes
            && *send_levels == o.send_levels
            && *volume == o.volume
            && *pan == o.pan
            && *stereo_separation == o.stereo_separation
            && *polarity == o.polarity
            && *swap == o.swap
            && *slots_enabled == o.slots_enabled
            && *separator == o.separator
            && *dock == o.dock
            && *threaded == o.threaded
            && *mute_lock == o.mute_lock
            && *slot_on == o.slot_on
            && *slot_mix == o.slot_mix
            && *eq == o.eq
            && *latency_out == o.latency_out
            && *latency_in == o.latency_in
            && *delay_output == o.delay_output
            && *adjust_recorded == o.adjust_recorded
            && *icon == o.icon
            && *audio_in == o.audio_in
            && *audio_out == o.audio_out
            && *rec_source == o.rec_source
            && *monitor == o.monitor
            && *slot_cpu == o.slot_cpu
            && *slot_names == o.slot_names
            && *slot_colors == o.slot_colors
            && *slot_icons == o.slot_icons
            && *lemon_icon == o.lemon_icon
    }
}

/// Monitor modes of a track's input (event 166; spec: audio/track-io.md §1.6).
pub const MONITOR_OFF: u8 = 0;
pub const MONITOR_ARMED: u8 = 1;
pub const MONITOR_ON: u8 = 3;
/// Record sources (event 165): External input only, and the default, Post EQ.
pub const REC_EXTERNAL: u8 = 0;
pub const REC_POST_EQ: u8 = 3;
/// Where a track's strip is docked ([`MixerTrack::dock`]): the master is on the left, new tracks in the middle.
pub const DOCK_LEFT: u8 = 0;
pub const DOCK_MIDDLE: u8 = 1;
pub const DOCK_RIGHT: u8 = 2;

/// A new track's equaliser: flat, at the default frequencies and widths.
pub const EQ_DEFAULT: [[i32; 3]; 3] = [[0, 5777, 17500], [0, 33145, 17500], [0, 55825, 17500]];

/// The range a track's latency setting takes, in ms, either sign (spec: audio/delay-compensation.md "Settings").
pub const LATENCY_MAX_MS: f64 = 1000.0;

impl MixerTrack {
    /// The output and input latency settings in their range: a file can hold any value (an infinite one, a NaN), and
    /// the delay compensation counts in samples with them.
    pub fn latency(&self) -> (f32, f32) {
        let max = LATENCY_MAX_MS as f32;
        let ok = |v: f32| {
            if v.is_finite() {
                v.clamp(-max, max)
            } else {
                0.0
            }
        };
        (ok(self.latency_out), ok(self.latency_in))
    }

    /// A default track: unnamed, enabled, unity volume, centred, `DEFAULT_MIXER_SLOTS` empty slots, routed to the
    /// master (except the master).
    pub fn new(index: u16) -> Self {
        let count = DEFAULT_MIXER_SLOTS;
        MixerTrack {
            id: Id::NONE,
            index,
            name: None,
            color: None,
            enabled: true,
            slots: vec![None; count],
            routes: if index == 0 { Vec::new() } else { vec![0] },
            send_levels: Vec::new(),
            volume: Some(0.8),
            pan: Some(0.0),
            stereo_separation: Some(0.0),
            polarity: false,
            swap: false,
            slots_enabled: true,
            separator: false,
            dock: if index == 0 { DOCK_LEFT } else { DOCK_MIDDLE },
            threaded: true,
            mute_lock: false,
            slot_on: vec![true; count],
            slot_mix: vec![1.0; count],
            eq: EQ_DEFAULT,
            latency_out: 0.0,
            latency_in: 0.0,
            delay_output: true,
            adjust_recorded: true,
            icon: None,
            audio_in: -1,
            audio_out: if index == 0 { 0 } else { -1 },
            rec_source: REC_POST_EQ,
            monitor: MONITOR_ARMED,
            slot_cpu: vec![PluginCpu::default(); count],
            slot_names: vec![None; count],
            slot_colors: vec![None; count],
            slot_icons: vec![None; count],
            lemon_icon: None,
            armed: false,
            origin: None,
        }
    }

    /// Number of effect slots on this track.
    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }

    /// Ensures all per-slot vectors have at least `len` elements (up to [`MAX_MIXER_SLOTS`]), filling added slots
    /// with default empty values.
    pub fn ensure_slots(&mut self, len: usize) {
        let target = len.min(MAX_MIXER_SLOTS);
        if self.slots.len() < target {
            self.slots.resize_with(target, || None);
        }
        if self.slot_on.len() < target {
            self.slot_on.resize(target, true);
        }
        if self.slot_mix.len() < target {
            self.slot_mix.resize(target, 1.0);
        }
        if self.slot_cpu.len() < target {
            self.slot_cpu.resize(target, PluginCpu::default());
        }
        if self.slot_names.len() < target {
            self.slot_names.resize(target, None);
        }
        if self.slot_colors.len() < target {
            self.slot_colors.resize(target, None);
        }
        if self.slot_icons.len() < target {
            self.slot_icons.resize(target, None);
        }
    }

    /// Appends one empty slot to this track and returns its index, or `None` at [`MAX_MIXER_SLOTS`].
    pub fn add_slot(&mut self) -> Option<u8> {
        let idx = self.slots.len();
        if idx >= MAX_MIXER_SLOTS {
            return None;
        }
        self.ensure_slots(idx + 1);
        Some(idx as u8)
    }

    /// Safe lookup of whether slot `slot` is switched on (`true` if unallocated).
    pub fn slot_on(&self, slot: usize) -> bool {
        self.slot_on.get(slot).copied().unwrap_or(true)
    }

    /// Safe lookup of slot `slot`'s wet/dry mix level (`1.0` if unallocated).
    pub fn slot_mix(&self, slot: usize) -> f64 {
        self.slot_mix.get(slot).copied().unwrap_or(1.0)
    }

    /// Safe lookup of slot `slot`'s CPU switches.
    pub fn slot_cpu(&self, slot: usize) -> PluginCpu {
        self.slot_cpu.get(slot).copied().unwrap_or_default()
    }

    /// The track's input is heard: one is chosen, and the monitor mode is On, or When armed with the track armed
    /// (spec: audio/track-io.md §2.2).
    pub fn monitored(&self) -> bool {
        self.audio_in >= 0
            && (self.monitor == MONITOR_ON || (self.monitor == MONITOR_ARMED && self.armed))
    }
}

/// A plugin in a mixer slot: its name and its opaque saved state.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SlotPlugin {
    /// The plugin instance's stable identity ([`Id`]).
    pub id: Id,
    pub name: String,
    pub state: Vec<u8>,
}

/// A third-party plugin (CLAP, VST3, VST2) as a project file names it: its format, identity and saved state.
/// spec: flp/events/plugins.md §4
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct PluginRef {
    /// `clap`, `vst3` or `vst2`.
    pub format: String,
    /// VST3: the class id as 32 uppercase hex digits; VST2: the unique id as 8 hex digits; CLAP: empty when the file
    /// does not store it (the plugin is then found by path and name).
    pub id: String,
    pub name: String,
    pub vendor: String,
    /// The plugin file.
    pub path: String,
    /// The plugin's own saved state.
    pub state: Vec<u8>,
}

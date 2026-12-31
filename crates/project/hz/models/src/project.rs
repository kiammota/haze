// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::*;

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Project {
    /// Version string of the program that saved the file, e.g. `26.1.7.5653`.
    pub saved_by: String,
    /// Ticks per quarter note.
    pub ppq: u16,
    /// Tempo in beats per minute.
    pub tempo: Option<f64>,
    pub info: ProjectInfo,
    /// 1-based number of the pattern selected in the UI.
    pub current_pattern: Option<u16>,
    pub channels: Vec<Channel>,
    pub patterns: Vec<Pattern>,
    pub mixer: Vec<MixerTrack>,
    pub arrangements: Vec<Arrangement>,
    /// Number (event 99 value) of the arrangement the playlist shows (spec: flp/events/playlist.md, event 100).
    pub current_arrangement: Option<u16>,
    /// Automation clip data, one per automation channel (spec: flp/events/automation.md).
    pub automations: Vec<Automation>,
    /// Main swing, 0..=128 (spec: flp/events/project-info.md, event 11); `None` = not in the file.
    pub swing: Option<u8>,
    /// Channel rack filter group names in file order (event 231); a channel's [`ChannelRack::group`] indexes it.
    /// FL files always end with "Unsorted", the group of channels in no user group.
    pub groups: Vec<String>,
    /// Current display filter (event 146): a group index, `None` = All.
    pub current_group: Option<u32>,
    /// The bar (events 17 and 18; spec: flp/engine-events.md "Project"): beats per bar and steps per beat, a step
    /// being a sixteenth. A time signature n/d is (n, 16 / d): 4/4 = (4, 4), 3/8 = (3, 2). `None` = not in the file
    /// (4, 4). See [`Project::bar`].
    pub bar: Option<(u16, u16)>,
    /// How the Project page shows the bar (event 35): `true` = "Set as time signature", `false` = "Set as time
    /// division". `None` = not in the file (a time signature).
    pub bar_as_signature: Option<bool>,
    /// "Play truncated notes in clips" (event 30; spec: audio/song-structure.md): on when the file has the event
    /// with 1, off when it has none (spec: flp/engine-events.md "Event 30").
    pub play_truncated: bool,
    /// Song or pattern mode as saved (event 9: 1 = song, 0 = pattern; spec: flp/engine-events.md "Project"). `None` =
    /// not in the file, which FL opens in song mode.
    pub song_mode: Option<bool>,
    /// Project settings Haze shows but does not play yet, as the file holds them (spec: flp/engine-events.md
    /// "Project"): panning law (event 23: 0 Circular, 2 Triangular), fast declick for cut groups (event 40),
    /// automatic crossfades (event 44). `None` = not in the file. Saving leaves their events as they are.
    pub panning_law: Option<u8>,
    pub fast_declick: Option<bool>,
    pub auto_crossfades: Option<bool>,
    /// Performance mode (event 31: 1 = on; spec: ui/performance-mode.md §5). `None` = not in the file (off).
    pub performance: Option<bool>,
    /// Playlist scroll, time zoom and track height (event 242). `None` = not in the file.
    pub playlist_view: Option<PlaylistView>,
    /// The piano roll's scale highlighting (event 243; spec: ui/piano-scale-highlighting.md §5). `None` = not in the
    /// file (Black notes).
    pub scale_highlight: Option<ScaleHighlight>,
    /// Main volume 0..=16000, 12800 = unity (mixer record id 0 at place 0x4000; spec: audio/mixer.md "Main volume").
    /// `None` = not in the file (12800).
    pub main_volume: Option<u16>,
    /// Main pitch in cents, -1200..=1200 (event 80; spec: audio/voice-levels.md). `None` = not in the file (0).
    pub main_pitch: Option<i16>,
    /// When the project was started and the time spent working on it (event 237; spec: flp/events/project-info.md).
    /// `None` = not in the file.
    pub work_time: Option<WorkTime>,
    /// "Show info on opening" (event 10; spec: flp/events/project-info.md): opening the project shows its Song info
    /// box. `None` = not in the file (off).
    pub show_info: Option<bool>,
    /// The project's data folder: the Project page's choice and the folder (events 167 and 202; spec:
    /// ui/data-folder.md §2). `None` = neither event in the file (Don't use a data folder).
    pub data_folder: Option<DataFolder>,
    /// The project's initial values, in file order (event 216; spec: ui/settings-choices.md "Advanced: Initialize
    /// controls automatically"): controls that take a value when the song starts.
    pub init_controls: Vec<InitControl>,
    /// Internal controller links, in file order (event 227 with 0x8000 and up in its first field; spec:
    /// flp/events/automation.md "Controller links"): a controller plugin's output driving a target.
    pub controller_links: Vec<ControllerLink>,
    /// Mixer options ▸ Plugin delay compensation ▸ Automatic unticked: the plugins' delays are not compensated, only
    /// the tracks' latency settings are (spec: audio/delay-compensation.md "Automatic"). Not in the FLP (where the
    /// original keeps it was not found): a `.lemon` file keeps it in its own events (app `haze_state`).
    pub pdc_off: bool,
}

/// One internal controller link (spec: flp/events/automation.md "Controller links"): output `output` of the controller
/// plugin at `source` drives `target`. The record's 20 bytes are kept as read, so the fields not understood are written
/// back as they were.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ControllerLink {
    pub bytes: [u8; ControllerLink::LEN],
    /// The link's mapping formula (event 230 right after the link, e.g. "1-Input"); `None` = the value as it is.
    pub formula: Option<String>,
}

impl ControllerLink {
    /// The record's size (event 227).
    pub const LEN: usize = 20;
    /// Bit set in the first field of every controller link (an automation clip's link has 0 there).
    pub const FLAG: u16 = 0x8000;

    /// A record read from event 227's bytes, if it is a controller link.
    pub fn from_bytes(b: &[u8]) -> Option<ControllerLink> {
        let bytes: [u8; Self::LEN] = b.get(..Self::LEN)?.try_into().ok()?;
        (u16::from_le_bytes([bytes[0], bytes[1]]) & Self::FLAG != 0).then_some(ControllerLink {
            bytes,
            formula: None,
        })
    }

    /// A new link from output `output` of the controller at place `source` to `target`, with the fields the original
    /// writes for a plain link (bytes 12..15 = 8, 16..19 = 0x1D5).
    pub fn new(source: u16, output: u16, target: u32) -> ControllerLink {
        let mut bytes = [0u8; Self::LEN];
        bytes[0..2].copy_from_slice(&(Self::FLAG | (output & 0x7FFF)).to_le_bytes());
        bytes[2..4].copy_from_slice(&source.to_le_bytes());
        bytes[8..12].copy_from_slice(&target.to_le_bytes());
        bytes[12..16].copy_from_slice(&8u32.to_le_bytes());
        bytes[16..20].copy_from_slice(&0x1D5u32.to_le_bytes());
        ControllerLink {
            bytes,
            formula: None,
        }
    }

    /// The link's Smoothing option (bit 0x02 of bytes 12..15).
    pub fn smoothing(&self) -> bool {
        self.bytes[12] & 0x02 != 0
    }

    /// The controller's output (the first field without its flag bit).
    pub fn output(&self) -> u16 {
        u16::from_le_bytes([self.bytes[0], self.bytes[1]]) & 0x7FFF
    }

    /// The controller's place: a mixer place (`0x7000 + track * 64 + slot`) or a rack channel's index.
    pub fn source(&self) -> u16 {
        u16::from_le_bytes([self.bytes[2], self.bytes[3]])
    }

    /// The controller's mixer track and slot, when it sits in a mixer slot.
    pub fn source_slot(&self) -> Option<(u16, u8)> {
        target::decode_slot_place(self.source())
    }

    /// The driven target, as an automation target id ([`target`]).
    pub fn target(&self) -> u32 {
        u32::from_le_bytes([self.bytes[8], self.bytes[9], self.bytes[10], self.bytes[11]])
    }

    pub fn set_target(&mut self, t: u32) {
        self.bytes[8..12].copy_from_slice(&t.to_le_bytes());
    }

    pub fn set_source(&mut self, place: u16) {
        self.bytes[2..4].copy_from_slice(&place.to_le_bytes());
    }
}

/// One of the project's initial values: a control and the value it takes when the song starts (spec:
/// ui/settings-choices.md "Advanced: Initialize controls automatically"). A 12-byte record of event 216, kept as read,
/// so a record whose meaning isn't known (a plugin parameter's) is written back as it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct InitControl {
    /// Bytes 0..3 of the record: 0 in every record seen.
    pub head: u32,
    /// The control (bytes 4..7), as an automation target ([`target`]): the setting's id in the low 16 bits, its place
    /// (a channel index, a mixer place or 0x4000 for the project) in the high 16.
    pub target: u32,
    /// The value (bytes 8..11), in the units the setting is stored in.
    pub value: i32,
}

impl InitControl {
    /// The record's size in event 216.
    pub const LEN: usize = 12;

    /// The project's main volume (stored 0..=16000), main swing (0..=128) and main pitch (cents) at the project's place
    /// (spec: flp/layouts.md "Parameter ids in an automation link").
    pub const MAIN_VOLUME: u32 = 0x4000_0000;
    pub const MAIN_SWING: u32 = target::MAIN_SWING;
    pub const MAIN_PITCH: u32 = target::MAIN_PITCH;

    /// A record read from event 216's bytes.
    pub fn from_bytes(b: &[u8; Self::LEN]) -> InitControl {
        let word = |o: usize| [b[o], b[o + 1], b[o + 2], b[o + 3]];
        InitControl {
            head: u32::from_le_bytes(word(0)),
            target: u32::from_le_bytes(word(4)),
            value: i32::from_le_bytes(word(8)),
        }
    }

    /// The record's 12 bytes.
    pub fn to_bytes(self) -> [u8; Self::LEN] {
        let mut b = [0; Self::LEN];
        b[0..4].copy_from_slice(&self.head.to_le_bytes());
        b[4..8].copy_from_slice(&self.target.to_le_bytes());
        b[8..12].copy_from_slice(&self.value.to_le_bytes());
        b
    }

    /// Control `t` at the automation value `v` (0..1), in the setting's stored units; `None` for a control whose stored
    /// units aren't known (plugin parameters, see [`InitControl::unit`]). The channel rack's controls keep their own
    /// units (spec: flp/engine-events.md "Event 216", "Channel rack records"): the main swing event 11's 0..128, a
    /// channel's mixer track the track number, its switch 1 = on.
    pub fn from_unit(t: u32, v: f64) -> Option<InitControl> {
        use target::Target;
        let v = v.clamp(0.0, 1.0);
        let value = match target::decode(t) {
            Target::MainSwing => f64::from(target::swing_of(v)),
            Target::MainPitch => f64::from(target::main_pitch_of(v)),
            Target::ChannelMixerTrack(_) => f64::from(target::mixer_track_of(v, u16::MAX)),
            Target::ChannelOn(_) => f64::from(u8::from(target::channel_on(v))),
            Target::ChannelVolume(_) | Target::ChannelPan(_) | Target::SlotMix(..) => 12800.0 * v,
            Target::ChannelPitch(_) => 9600.0 * v - 4800.0,
            Target::MixerVolume(_) | Target::MixerSend(..) => 16000.0 * v,
            Target::MixerPan(_) => 12800.0 * v - 6400.0,
            Target::MixerSeparation(_) => 128.0 * v - 64.0,
            Target::MixerEq(_, _, 0) => 3600.0 * v - 1800.0,
            Target::MixerEq(..) => 65536.0 * v,
            Target::SlotOn(..) => v.round_ties_even(),
            Target::Tempo => 10000.0 + 512000.0 * v,
            _ => return None,
        };
        Some(InitControl {
            head: 0,
            target: t,
            value: value.round() as i32,
        })
    }

    /// The value as an automation clip hands it on (0..1), for the settings whose stored units are known: the inverse
    /// of [`InitControl::from_unit`] (spec: audio/voice-levels.md "Values from automation", audio/mixer.md "Changes
    /// while the song plays", audio/timing.md "Tempo that changes"). Plugin parameters, a channel's other levels and
    /// the project's main volume give `None`.
    pub fn unit(&self) -> Option<f64> {
        use target::Target;
        let v = f64::from(self.value);
        let unit = match target::decode(self.target) {
            Target::MainSwing => v / 128.0,
            Target::MainPitch => (v + 1200.0) / 2400.0,
            Target::ChannelMixerTrack(_) => {
                target::mixer_track_level(self.value.clamp(0, 500) as u16)
            }
            Target::ChannelOn(_) => f64::from(u8::from(self.value != 0)),
            Target::ChannelVolume(_) | Target::ChannelPan(_) | Target::SlotMix(..) => v / 12800.0,
            Target::ChannelPitch(_) => (v + 4800.0) / 9600.0,
            Target::MixerVolume(_) | Target::MixerSend(..) => v / 16000.0,
            Target::MixerPan(_) => (v + 6400.0) / 12800.0,
            Target::MixerSeparation(_) => (v + 64.0) / 128.0,
            Target::MixerEq(_, _, 0) => (v + 1800.0) / 3600.0,
            Target::MixerEq(..) => v / 65536.0,
            Target::SlotOn(..) => f64::from(u8::from(self.value != 0)),
            Target::Tempo => (v - 10000.0) / 512000.0,
            _ => return None,
        };
        Some(unit.clamp(0.0, 1.0))
    }
}

/// Event 237: two doubles in days (spec: flp/events/project-info.md).
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct WorkTime {
    /// When the project was started: days since 1899-12-30 00:00, local time.
    pub started: f64,
    /// The time spent working on it, in days.
    pub spent: f64,
}

impl WorkTime {
    /// Days in a minute.
    pub const MINUTE: f64 = 1.0 / 1440.0;
}

impl Project {
    /// Default main volume (unity).
    pub const MAIN_VOLUME_DEFAULT: u16 = 12800;

    /// The bar of a project without events 17 and 18: four beats of four steps (4/4).
    pub const BAR_DEFAULT: (u16, u16) = (4, 4);

    /// The bar: beats per bar and steps per beat, each at least 1 ([`Project::bar`] when set).
    pub fn bar(&self) -> (u16, u16) {
        self.bar
            .map_or(Self::BAR_DEFAULT, |(b, s)| (b.max(1), s.max(1)))
    }

    /// Ticks in a bar: beats per bar × steps per beat sixteenths, `17 × 18 × PPQ / 4` (spec: audio/timing.md
    /// "Time signature"; `PPQ * 4 * numerator / denominator` for a time signature). Right in either mode, also for
    /// steps that make no signature (3 steps per beat).
    pub fn bar_ticks(&self) -> u32 {
        let (beats, steps) = self.bar();
        (u32::from(self.ppq.max(1)) * u32::from(beats) * u32::from(steps) / 4).max(1)
    }

    /// Ticks in a beat, the unit the tempo counts: steps per beat sixteenths, `18 × PPQ / 4` (a quarter in x/4, an
    /// eighth in 3/8, a half in 3/2).
    pub fn beat_ticks(&self) -> u32 {
        (u32::from(self.ppq.max(1)) * u32::from(self.bar().1) / 4).max(1)
    }

    /// The tempo the ticks run at, in quarter notes a minute, for a project at `tempo`: the tempo counts the bar's
    /// beats ([`Project::beat_ticks`]), so ticks run at `tempo × steps per beat / 4` quarters a minute (spec:
    /// audio/timing.md "The tempo counts the bar's beats"). Every conversion between ticks and time goes through it;
    /// with 4 steps per beat it is `tempo`.
    pub fn tick_tempo(&self, tempo: f64) -> f64 {
        tempo * f64::from(self.bar().1) / 4.0
    }

    /// The bar as a time signature (numerator, denominator = 16 / steps per beat), when the steps divide 16.
    pub fn signature(&self) -> Option<(u16, u16)> {
        let (beats, steps) = self.bar();
        (16 % steps == 0).then(|| (beats, 16 / steps))
    }

    /// Whether the Project page shows the bar as a time signature (event 35; unset = yes).
    pub fn bar_is_signature(&self) -> bool {
        self.bar_as_signature.unwrap_or(true)
    }

    /// Changes the timebase to `ppq` and every tick count of the project with it: note positions and lengths,
    /// pattern control points, explicit pattern lengths and pattern markers, playlist clip positions, lengths and
    /// pattern-clip offsets, time markers; the stored playlist view keeps showing the same bars. Automation clip data
    /// (beats) and audio clip offsets (milliseconds) stay (spec: ui/settings-choices.md "Project", flp/engine-events.md
    /// "The project settings, measured": FL rescales at once and asks nothing).
    pub fn set_ppq(&mut self, ppq: u16) {
        let (from, to) = (self.ppq.max(1), ppq.max(1));
        if from == to {
            self.ppq = to;
            return;
        }
        for p in &mut self.patterns {
            p.notes.iter_mut().for_each(|n| n.rescale(from, to));
            p.controls.iter_mut().for_each(|c| c.rescale(from, to));
            p.markers.iter_mut().for_each(|m| m.rescale(from, to));
            p.length = p.length.map(|l| rescale_length(l, from, to));
        }
        for a in &mut self.arrangements {
            a.clips.iter_mut().for_each(|c| c.rescale(from, to));
            a.markers.iter_mut().for_each(|m| m.rescale(from, to));
        }
        if let Some(v) = &mut self.playlist_view {
            let k = f64::from(to) / f64::from(from);
            v.set_left(v.left() * k);
            v.set_ticks_per_px(v.ticks_per_px() * k);
        }
        self.ppq = to;
    }
}

/// A tick position at timebase `from` as one at `to`. How FL rounds a ratio that is not whole (96 to 72) was not
/// measured (spec: ui/settings-choices.md "Project", Timebase): to the nearest tick, halves up.
pub fn rescale_tick(t: u32, from: u16, to: u16) -> u32 {
    let (from, to) = (u64::from(from.max(1)), u64::from(to.max(1)));
    ((u64::from(t) * to + from / 2) / from).min(u64::from(u32::MAX)) as u32
}

/// A length in ticks at timebase `from` as one at `to` ([`rescale_tick`]); a length that was not 0 stays at least 1.
pub fn rescale_length(t: u32, from: u16, to: u16) -> u32 {
    if t == 0 {
        0
    } else {
        rescale_tick(t, from, to).max(1)
    }
}

/// Name of the group of channels that are in no user filter group (spec: flp/events/project-info.md).
pub const UNSORTED_GROUP: &str = "Unsorted";

impl Project {
    /// The index the file gives channels in no group: the "Unsorted" entry of [`Project::groups`], or one past the end
    /// when the list has none.
    pub fn unsorted_group(&self) -> u32 {
        self.groups
            .iter()
            .position(|g| g == UNSORTED_GROUP)
            .unwrap_or(self.groups.len()) as u32
    }
}

impl Project {
    /// Index into `arrangements` of the current arrangement (the first when unset or not found).
    pub fn arrangement_index(&self) -> usize {
        self.current_arrangement
            .and_then(|n| self.arrangements.iter().position(|a| a.number == n))
            .unwrap_or(0)
    }

    /// The arrangement the playlist shows and Song mode plays.
    pub fn arrangement(&self) -> Option<&Arrangement> {
        self.arrangements.get(self.arrangement_index())
    }

    pub fn arrangement_mut(&mut self) -> Option<&mut Arrangement> {
        let i = self.arrangement_index();
        self.arrangements.get_mut(i)
    }

    pub fn automation(&self, channel: u16) -> Option<&Automation> {
        self.automations.iter().find(|a| a.channel == channel)
    }

    pub fn automation_mut(&mut self, channel: u16) -> Option<&mut Automation> {
        self.automations.iter_mut().find(|a| a.channel == channel)
    }

    pub fn pattern(&self, number: u16) -> Option<&Pattern> {
        self.patterns.iter().find(|p| p.number == number)
    }

    /// Ticks in a bar of `num` / `den`: `PPQ * 4 * num / den` (spec: audio/timing.md, "Settings").
    pub fn bar_of(&self, num: u16, den: u16) -> u32 {
        (u32::from(self.ppq.max(1)) * 4 * u32::from(num.max(1)) / u32::from(den.max(1))).max(1)
    }

    /// Pattern `number`'s own bar grid (spec: audio/song-structure.md, "Time signatures and a pattern's length"): one
    /// region per time-signature marker of the pattern, `(start, bar, signature)`, the project's bar ([`Project::bar`])
    /// from 0 until the first one. A region starts a bar at its marker. Markers of the arrangements play no part.
    pub fn pattern_bars(&self, number: u16) -> Vec<(u32, u32, (u16, u16))> {
        self.marker_bars(self.pattern(number).map_or(&[][..], |p| &p.markers))
    }

    /// The bar grid of a list of time markers (a pattern's or an arrangement's): one region per time-signature marker,
    /// `(start, bar, signature)`, the project's bar from 0 until the first one. A region starts a bar at its marker.
    pub fn marker_bars(&self, markers: &[TimeMarker]) -> Vec<(u32, u32, (u16, u16))> {
        // A bar that makes no signature (3 steps per beat) keeps its beats.
        let sig = self.signature().unwrap_or((self.bar().0, 4));
        let mut regions = vec![(0, self.bar_ticks(), sig)];
        let mut marks: Vec<&TimeMarker> = markers
            .iter()
            .filter(|m| m.kind == TimeMarker::SIGNATURE)
            .collect();
        marks.sort_by_key(|m| m.position);
        for m in marks {
            let sig = (u16::from(m.numerator), u16::from(m.denominator));
            let region = (m.position, self.bar_of(sig.0, sig.1), sig);
            match regions.last_mut() {
                Some(last) if last.0 == m.position => *last = region,
                _ => regions.push(region),
            }
        }
        regions
    }

    /// The first bar line of pattern `number`'s own grid at or after `tick` (past 0: at least one bar).
    pub fn pattern_bar_end(&self, number: u16, tick: u32) -> u32 {
        let regions = self.pattern_bars(number);
        let t = tick.max(1);
        for (i, &(start, bar, _)) in regions.iter().enumerate() {
            let next = regions.get(i + 1).map(|r| r.0);
            if next.is_some_and(|n| t > n) {
                continue;
            }
            let line = start.saturating_add((t - start).div_ceil(bar).max(1).saturating_mul(bar));
            return next.map_or(line, |n| line.min(n));
        }
        t
    }

    /// Pattern `number`'s length in ticks (spec: audio/song-structure.md, "Pattern mode" and "Time signatures and a
    /// pattern's length"): the channel rack's explicit length wins (ui/channel-rack.md §7); otherwise the end of its
    /// last note (a length of 0 counting as 1) rounded up to the next bar line of the pattern's own grid, at least one
    /// bar. Notes ending exactly on a bar line make it that long.
    pub fn pattern_length(&self, number: u16) -> u32 {
        let p = self.pattern(number);
        if let Some(l) = p.and_then(|p| p.length).filter(|&l| l > 0) {
            return l;
        }
        let last = p
            .and_then(|p| {
                p.notes
                    .iter()
                    .map(|n| n.position.saturating_add(n.length.max(1)))
                    .max()
            })
            .unwrap_or(0);
        self.pattern_bar_end(number, last)
    }

    /// Channel by its index (rack position).
    pub fn channel(&self, index: u16) -> Option<&Channel> {
        self.channels.iter().find(|c| c.index == index)
    }

    /// A new channel order: `order[new] = old` rack position. An old position left out deletes that channel (its
    /// notes, control points, loop lengths and clips go too); a repeated one is a clone (a copy without notes that
    /// keeps the source's [`ChannelRack::origin`]). Every channel reference is renumbered: notes, control points,
    /// loop lengths, automation clips and their channel targets (a deleted target leaves the clip unlinked),
    /// playlist clips, layer children (spec: flp/events/channels.md "Deleting, cloning and moving channels").
    pub fn reorder_channels(&mut self, order: &[usize]) {
        let n = self.channels.len();
        let mut map: Vec<Option<u16>> = vec![None; n];
        for (new, &old) in order.iter().enumerate() {
            if old < n && map[old].is_none() {
                map[old] = Some(new as u16);
            }
        }
        let m = |c: u16| map.get(usize::from(c)).copied().flatten();
        let old = std::mem::take(&mut self.channels);
        self.channels = order
            .iter()
            .filter_map(|&o| old.get(o).cloned())
            .enumerate()
            .map(|(new, mut c)| {
                c.index = new as u16;
                c.layer_children = c.layer_children.iter().filter_map(|&k| m(k)).collect();
                c
            })
            .collect();
        for p in &mut self.patterns {
            p.notes
                .retain_mut(|x| m(x.channel).map(|c| x.channel = c).is_some());
            // Only channel parameters (0 volume, 1 pan, 4 pitch, 7 switch, 8 mixer track) hold a channel; other targets
            // stay as read.
            p.controls.retain_mut(|x| {
                !matches!(x.param(), 0 | 1 | 4 | 7 | 8)
                    || m(x.channel())
                        .map(|c| *x = ControlPoint::new(x.position, c, x.param(), x.value))
                        .is_some()
            });
            p.loops.retain_mut(|l| m(l.0).map(|c| l.0 = c).is_some());
        }
        // A clone of an automation channel copies its points (they live in the channel block), not its link.
        let clones: Vec<Automation> = order
            .iter()
            .enumerate()
            .filter(|&(new, &o)| map.get(o).copied().flatten() != Some(new as u16))
            .filter_map(|(new, &o)| {
                let a = self
                    .automations
                    .iter()
                    .find(|a| usize::from(a.channel) == o)?;
                Some(Automation {
                    channel: new as u16,
                    targets: Vec::new(),
                    ..a.clone()
                })
            })
            .collect();
        self.automations.retain_mut(|a| {
            let Some(c) = m(a.channel) else { return false };
            a.channel = c;
            // Channel targets follow their channel; a deleted channel's targets go (the file loses those links).
            a.targets.retain_mut(|t| {
                if *t >> 16 >= 0x4000 {
                    return true;
                }
                m((*t >> 16) as u16)
                    .map(|c| *t = target::channel(c, *t as u16))
                    .is_some()
            });
            true
        });
        self.automations.extend(clones);
        self.automations.sort_by_key(|a| a.channel);
        for arr in &mut self.arrangements {
            arr.clips.retain_mut(|c| match c.source {
                ClipSource::Channel(ch) => m(ch)
                    .map(|n| {
                        c.source = ClipSource::Channel(n);
                        // The stored record holds the item index too (bytes 6..8, spec: flp/events/playlist.md).
                        c.raw[6..8].copy_from_slice(&n.to_le_bytes());
                    })
                    .is_some(),
                ClipSource::Pattern(_) => true,
            });
        }
    }
}

/// A project's data folder as the file keeps it (spec: ui/data-folder.md §2, flp/events/project-info.md): a folder of
/// its own for its backups and the copies of the samples it uses. An event the file lacks reads as its default.
#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct DataFolder {
    /// Event 167, the Project page's choice: [`DataFolder::NONE`], [`DataFolder::RELATIVE`] or
    /// [`DataFolder::SPECIFIED`].
    pub choice: u32,
    /// Event 202, the folder the choice resolves to, as the file holds it: with a trailing backslash, empty for none.
    /// It is not always the data folder: with [`DataFolder::RELATIVE`] that is the project file's own folder.
    pub folder: String,
}

impl DataFolder {
    /// Don't use a data folder.
    pub const NONE: u32 = 0;
    /// Store data relative to the project file.
    pub const RELATIVE: u32 = 1;
    /// Store data in the specified folder.
    pub const SPECIFIED: u32 = 2;
}

#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct ProjectInfo {
    pub title: Option<String>,
    pub author: Option<String>,
    pub genre: Option<String>,
    /// Lines separated by `\n`.
    pub comments: Option<String>,
    pub url: Option<String>,
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Mixer controls (the view registers them as `Action::Mix`). Controls that are not available yet (title-bar view
/// buttons, input pin, latency clocks, track equalizer) are greyed out with `Ui::off` instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MHit {
    /// Anywhere on a strip that is not a control.
    Strip(u16),
    Led(u16),
    Polarity(u16),
    Swap(u16),
    Effects(u16),
    /// The solo button for a track.
    Solo(u16),
    /// The ▲ "route to this track" button.
    Route(u16),
    /// Routing and sidechain options at an existing cable's destination.
    RoutingMenu(u16),
    /// The small green "^" above a send knob (removes that route).
    Unroute(u16),
    /// "+" after the last strip; title-bar "+" (after the selected track).
    Add,
    AddAfter,
    Options,
    Layout,
    /// The title bar's View waveforms and Extra volume / stereo properties buttons (Options ▸ View ▸).
    Waveforms,
    Extra,
    /// Effect slot `n` of the current track: name, ▸ arrow, LED.
    SlotName(u8),
    SlotArrow(u8),
    SlotLed(u8),
    /// Scrollable background of the side effect slots panel.
    SlotsArea,
    /// "+" button at the bottom of the side effect slots list to append a slot.
    AddSlot,
    /// The level scale column.
    Scale,
    /// The current track's equaliser graph: a press grabs the band nearest the cursor's frequency.
    EqGraph,
    /// The current track's record-source icon, input combo and output combo (spec: audio/track-io.md §1.1).
    RecSource,
    Input,
    Output,
    /// A strip's disk-record button: arms / disarms the track.
    Arm(u16),
    /// A strip's track latency clock (selects; right click: the latency menu), and the current track's input clock and
    /// track latency combo in the right panel (spec: audio/track-io.md §2.6).
    Latency(u16),
    InLatency,
    OutLatency,
}

/// Menu commands (`Cmd::Mixer`).
#[derive(Debug, Clone, PartialEq)]
pub enum MCmd {
    Polarity(u16),
    Swap(u16),
    Effects(u16),
    Rename(u16),
    Color(u16, Option<Rgb>),
    RandomColor(u16),
    /// Gradient color...: the selected tracks, in track order, from the first one's colour to the last one's.
    GradientColor,
    Reset(u16),
    ResetRouting(u16),
    UnrouteTo(u16),
    Solo(u16),
    /// Solo with the tracks routed into it too (spec: ui/mixer-track-commands.md §5).
    AltSolo(u16),
    /// The rack's selected channels to `dst`, or (`spread`) to `dst`, `dst` + 1, … (§2).
    RouteChannels {
        dst: u16,
        spread: bool,
    },
    RouteChannelsFree,
    /// Select ▸ (§3): the channels using the tracks, the tracks they send to, the tracks sending to them, all.
    SelectChannels(u16),
    /// Select ▸ Channels and playlist tracks routed to this track: as `SelectChannels`, and the playlist selects the
    /// first audio or instrument track linked to the tracks (spec: ui/mixer-track-commands.md §3).
    SelectChannelsTracks(u16),
    /// Assign to new Audio track(s) / Unassign from Audio track(s) on the track (the selection when it is in it).
    AssignAudio(u16),
    UnassignAudio(u16),
    SelectDest(u16),
    SelectSources(u16),
    SelectAll,
    /// Trim unused tracks (§4): delete the inserts no channel uses (`non_empty`: also those holding effects).
    Trim {
        non_empty: bool,
    },
    MoveLeft(u16),
    MoveRight(u16),
    Delete(u16),
    InsertOne(u16),
    /// Insert multiple...: a box for how many tracks to insert in front of this one (`insert_many`).
    InsertMultiple(u16),
    /// File ▸ Render to wave file...: the Export form for the selected track(s)' outputs (`App::open_track_render`).
    RenderWave(u16),
    /// Route the selected tracks to `dst`: only = drop their other routes, side = sidechain (level 0).
    Route {
        dst: u16,
        only: bool,
        side: bool,
    },
    /// Route this track to selected (only), Sidechain this track to selected (only): `src` to the other selected
    /// tracks (spec: ui/mixer-selection.md §1).
    RouteFrom {
        src: u16,
        only: bool,
        side: bool,
    },
    /// Create submix...: the other selected tracks routed to this one, then its name box (`selection::create_submix`).
    Submix(u16),
    /// Layout menu: pick a layout that is drawn (Wide, Wide 2, Wide 3, Wide alt; the others are greyed out).
    Layout(u8),
    /// Options ▸ Cable physics: open / close the cables' debug panel (Haze's own).
    CablePhysics,
    /// General settings ▸ Animations: the level every animation reads (`crate::anim`); the cables swing from Polished
    /// up and hang still below. Kept for the next start.
    Animations(crate::anim::Level),
    /// Open audio editor: Tesla on this track (Tesla's own, as FL's Edison).
    AudioEditor(u16),
    /// Open audio editor and record: a Tesla on this track set up as an audio logger.
    AudioEditorRecord(u16),
    /// Remove all (audio editor) instances: asks first, then `RemoveTeslasNow` removes every Tesla.
    RemoveTeslas,
    RemoveTeslasNow,
    /// Effect slots of the current track.
    AddEffect(u8, usize),
    /// An empty container in place of the slot's plugin (the browser's container entry dropped without Shift,
    /// `App::drop_container_on_slot`).
    AddContainer(u8),
    SlotDelete(u8),
    SlotMove(u8, i8),
    SlotRename(u8),
    /// The slot menu's Change color... (`None`: Default) and Random color, on the current track's slot.
    SlotColor(u8, Option<Rgb>),
    SlotRandomColor(u8),
    SlotView(u8),
    /// Sidechain input ▸ (Haze's own): the input of the current track a hosted plugin's sidechain bus hears,
    /// counted from 1, 0 for none (spec: audio/sidechain.md "Hosted plugins' input buses").
    SlotSidechain(u8, usize),
    /// A track's audio input and output as stored (-1: none), its record source and its monitor mode (spec:
    /// audio/track-io.md §1.6).
    Input(u16, i32),
    Output(u16, i32),
    RecSource(u16, u8),
    Monitor(u16, u8),
    /// Arm selected track(s) (true) / Disarm selected track(s) for disk recording (spec: audio/track-io.md §2.5).
    Arm(u16, bool),
    /// Arm recording / Disarm recording in an audio track's options: that mixer track alone (spec: ui/playlist.md §6c).
    ArmTrack(u16, bool),
    /// Disk recording ▸ Auto-create audio clips (a program setting).
    AutoClips,
    /// Disk recording ▸ one of its other checks (`crate::disk_rec_menu::CHECKS`, by index).
    RecCheck(u8),
    /// Disk recording ▸ Format: 16Bit int, 24Bit int, 32Bit float (`prefs::REC_DEPTH`).
    RecDepth(u8),
    /// Disk recording ▸ Render armed tracks to wave file(s)... (Alt+R).
    RenderArmed,
    /// A track's input (true) or output latency setting: Reset (`None`), or Set in ms / samples / beats (the value box).
    Latency(u16, bool, Option<crate::typein::LatUnit>),
    /// The latency menus' check: the input clock's (true) Adjust position of recorded audio, the track latency's Delay
    /// audio output; on or off.
    LatencyCheck(u16, bool, bool),
    /// The track menu's Group entries (spec: ui/mixer.md §6.1 "Group, Layout and CPU entries"): Separator on or off for
    /// the target tracks, Create group... (its name box, then `create_group`), Auto color group, Select ▸ Group.
    Separator(u16),
    CreateGroup(u16),
    AutoColorGroup(u16),
    SelectGroup(u16),
    /// Dock to ▸ Left / Middle / Right (`model::DOCK_*`) and Allow threaded processing on or off, for the target
    /// tracks.
    Dock(u16, u8),
    Threaded(u16),
    /// Switch auto-bypass for all plugins (Options, TOOLS and the instrument rack's options menu): every plugin's Auto-
    /// bypass when silent on when one is off, all off when all are on (`switch_auto_bypass`).
    AutoBypassAll,
    /// Options ▸ Plugin delay compensation ▸ Automatic (`Project::pdc_off`; spec: audio/delay-compensation.md
    /// "Automatic").
    PdcAuto,
    /// The slot menu's Help: the slot plugin's help page (`slot_help`).
    SlotHelp(u8),
    /// Wrap in container (false) and Wrap all in container (true) on the current track's slot (`App::wrap_slot`).
    Wrap(u8, bool),
    /// The container list's entries on a member of the container in the current track's slot (`App::edit_member`), its
    /// Add effect ▸ (`App::add_member`: the effect's index in `Plugins::effects`), a member window's Replace ▸
    /// (`App::replace_member`: the member's place, the effect's index), and the list's window. A channel's container
    /// takes them as slot `container::CHANNEL` of its row in the track's place (`Cmd::SlotWin`), and instruments too:
    /// `MemberAddInst` and `MemberReplaceInst` with the instrument's index in `Plugins::available`.
    Member(u8, usize, crate::container::Op),
    MemberAdd(u8, usize),
    MemberAddInst(u8, usize),
    MemberReplace(u8, usize, usize),
    MemberReplaceInst(u8, usize, usize),
    ContainerList(u8),
    /// A member window's Rename, color and icon..., Change color... ▸ and Random color on member `.1` (its place) of the
    /// container in the current track's slot `.0`, as `Member` addresses it: the member's own name and colour, one undo
    /// step each (`crate::container_ui::edit_own`).
    MemberRename(u8, usize),
    MemberColor(u8, usize, Option<Rgb>),
    MemberRandomColor(u8, usize),
    /// The slot menu's Scaling ▸: the hosted plugin's window at this percent, `None` = Main (`Plugins::editor_scales`).
    SlotScale(u8, Option<u16>),
    /// Options ▸ View ▸ Waveforms and Extra properties (`MixerUi::waveforms`, `MixerUi::extra`).
    ViewWaveforms,
    ViewExtra,
    /// Options ▸ View ▸ Names at top, Routing cables, Compact plugin list, Colorful mixer ▸, Lines between tracks
    /// (spec: ui/mixer.md §6.2.1; `view_opts`).
    ViewOpt(view_opts::Opt),
    /// Toggle whether solo follows both sides of the routing graph.
    SoloRouting,
    /// File ▸ Save mixer track state, File ▸ Open mixer track state ▸ and Insert from state ▸ (Haze's design,
    /// `crate::mixer_state`): save track `n`'s state under its name; put a saved one on track `n` (its name and colour
    /// stay); insert a new track in front of `n` from one (with the state's name and colour).
    SaveState(u16),
    OpenState(u16, std::path::PathBuf),
    InsertState(u16, std::path::PathBuf),
}

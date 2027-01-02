// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Playlist tools (§3) and their letters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlTool {
    #[default]
    Draw,
    Paint,
    Delete,
    Mute,
    Slip,
    Slice,
    Select,
    Zoom,
    Playback,
}

impl PlTool {
    pub const ALL: [PlTool; 9] = [
        PlTool::Draw,
        PlTool::Paint,
        PlTool::Delete,
        PlTool::Mute,
        PlTool::Slip,
        PlTool::Slice,
        PlTool::Select,
        PlTool::Zoom,
        PlTool::Playback,
    ];

    /// The same names, shortcuts and icons are used by the toolbar and its menu.
    pub fn presentation(self) -> (&'static str, &'static str, &'static str, crate::icons::Icon) {
        use crate::icons::Icon;
        match self {
            Self::Draw => ("Draw", "P", "Alt+P", Icon::Pencil),
            Self::Paint => ("Paint", "B", "Alt+B", Icon::Brush),
            Self::Delete => ("Delete", "D", "Alt+D", Icon::Delete),
            Self::Mute => ("Mute", "T", "Alt+T", Icon::Mute),
            Self::Slip => ("Slip", "S", "Alt+S", Icon::Slip),
            Self::Slice => ("Slice", "C", "Alt+C", Icon::Slice),
            Self::Select => ("Select", "E", "Alt+E", Icon::Select),
            Self::Zoom => ("Zoom", "Z", "Alt+Z", Icon::Zoom),
            Self::Playback => ("Playback", "Y", "Alt+Y", Icon::Speaker),
        }
    }

    pub fn from_letter(c: &str) -> Option<PlTool> {
        Self::ALL
            .into_iter()
            .find(|tool| tool.presentation().1.eq_ignore_ascii_case(c))
    }

    pub fn hint(self, typing: bool) -> &'static str {
        macro_rules! hint {
            ($name:literal, $key:literal, $description:literal) => {
                if typing {
                    concat!($name, " (Alt+", $key, ") - ", $description)
                } else {
                    concat!($name, " (", $key, ") - ", $description)
                }
            };
        }
        match self {
            PlTool::Draw => {
                hint!(
                    "Draw",
                    "P",
                    "click places the current clip, drag moves, edges resize, right-click deletes"
                )
            }
            PlTool::Paint => hint!("Paint", "B", "drag paints clips along the track"),
            PlTool::Delete => hint!("Delete", "D", "click or drag deletes clips"),
            PlTool::Mute => hint!("Mute", "T", "click or drag mutes / unmutes clips"),
            PlTool::Slip => hint!("Slip", "S", "drag moves a clip's content inside it"),
            PlTool::Slice => hint!("Slice", "C", "drag a line to cut clips"),
            PlTool::Select => {
                hint!(
                    "Select",
                    "E",
                    "drag a box to select (Ctrl adds, Shift toggles), right-click clears"
                )
            }
            PlTool::Zoom => hint!("Zoom", "Z", "drag a box to zoom, right-click toggles"),
            PlTool::Playback => hint!("Playback", "Y", "hold to play from the mouse"),
        }
    }
}

/// Snap settings (§4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Snap {
    None,
    #[default]
    Line,
    Cell,
    SixthStep,
    QuarterStep,
    ThirdStep,
    HalfStep,
    Step,
    SixthBeat,
    QuarterBeat,
    ThirdBeat,
    HalfBeat,
    Beat,
    Bar,
}

impl Snap {
    pub const MENU: [Snap; 14] = [
        Snap::Line,
        Snap::Cell,
        Snap::None,
        Snap::SixthStep,
        Snap::QuarterStep,
        Snap::ThirdStep,
        Snap::HalfStep,
        Snap::Step,
        Snap::SixthBeat,
        Snap::QuarterBeat,
        Snap::ThirdBeat,
        Snap::HalfBeat,
        Snap::Beat,
        Snap::Bar,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Snap::None => "(none)",
            Snap::Line => "Line",
            Snap::Cell => "Cell",
            Snap::SixthStep => "1/6 step",
            Snap::QuarterStep => "1/4 step",
            Snap::ThirdStep => "1/3 step",
            Snap::HalfStep => "1/2 step",
            Snap::Step => "Step",
            Snap::SixthBeat => "1/6 beat",
            Snap::QuarterBeat => "1/4 beat",
            Snap::ThirdBeat => "1/3 beat",
            Snap::HalfBeat => "1/2 beat",
            Snap::Beat => "Beat",
            Snap::Bar => "Bar",
        }
    }

    /// Snap unit in ticks at the zoom `bar_w` (Line / Cell = the drawn grid line).
    pub fn ticks(self, ppq: u32, bar_w: f32) -> u32 {
        let step = ppq / 4;
        match self {
            Snap::None => 1,
            Snap::Line | Snap::Cell => grid_ticks(ppq, bar_w),
            Snap::SixthStep => step / 6,
            Snap::QuarterStep => step / 4,
            Snap::ThirdStep => step / 3,
            Snap::HalfStep => step / 2,
            Snap::Step => step,
            Snap::SixthBeat => ppq / 6,
            Snap::QuarterBeat => ppq / 4,
            Snap::ThirdBeat => ppq / 3,
            Snap::HalfBeat => ppq / 2,
            Snap::Beat => ppq,
            Snap::Bar => ppq * 4,
        }
        .max(1)
    }
}

/// What a tool drag draws over the grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Overlay {
    Marquee(crate::timeline_selection::TimelineSelection),
    ZoomBox(Rect),
    /// Slice line at a tick over a span of tracks.
    Slice {
        tick: u32,
        t0: u16,
        t1: u16,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mark {
    None,
    Check(bool),
    Radio(bool),
    Icon(crate::icons::Icon),
}

/// Commands of the playlist's popup menus (§10).
#[derive(Debug, Clone, PartialEq)]
pub enum Cmd {
    Nothing,
    /// Open a settings category at a named group.
    SettingsGroup(usize, &'static str),
    /// A command in a linked plugin's currently open internal editor menu.
    InlinePlugin(usize, usize),
    /// The tempo display menu's own part (spec: ui/tempo-menu.md).
    Tempo(crate::tempo_menu::TCmd),
    /// A knob menu's Remote control part (spec: ui/remote-control.md §1).
    Remote(crate::remote::RCmd),
    /// Settings > MIDI ▸ External clock sync: the device chosen (`None` = Off).
    MidiExt(Option<String>),
    /// Plugin window menu > Detached: rack row, new state (spec: ui/plugin-window.md "Docking and the window menu").
    #[cfg_attr(not(windows), allow(dead_code))]
    PluginDetach(usize, bool),
    /// Options ▸ Detached of the Mixer or the Channel rack: the window, its new state (spec: ui/mixer.md §6.2).
    Detach(crate::app::Win, bool),
    /// Change icon... ▸: a rack row or `fx_key`, and the index into `ICONS` (`None`: no icon).
    SetIcon(usize, Option<usize>),
    /// Plugin window menu > Channel: Save channel state as..., Browse channel states, and a channel state added.
    ChannelState(crate::channel_states::CsCmd),
    /// Plugin window menu > CPU: the window's channel row or `fx_key`, and which switch (`true` = Smart disable, else
    /// Allow threaded processing) to flip (spec: ui/plugin-window.md "CPU").
    PluginCpu(usize, bool),
    NotYet(&'static str),
    Tool(PlTool),
    /// The playlist's magnet setting (§4).
    Snap(EditorSnap),
    /// The main toolbar's global snap (spec: ui/global-snap.md §2).
    GlobalSnap(Snap),
    Undo,
    Cut,
    Copy,
    Paste,
    Duplicate,
    Delete,
    ShiftTime(i32),
    ShiftTracks(i32),
    Mute(bool),
    MakeUnique,
    InsertSpace,
    DeleteSpace,
    /// Shift+G / Alt+G (§3a): group the selected clips / take their groups apart.
    GroupClips,
    UngroupClips,
    /// Shift+Tab: the next common snap setting (§4).
    CycleSnap,
    Consolidate,
    ConsolidateFromStart,
    SelectAll,
    Deselect,
    InvertSelection,
    SelectMuted,
    SelectSource,
    SelectTime,
    ZoomIn,
    ZoomOut,
    ZoomAll,
    ZoomSelection,
    /// Time markers (§7a). The ▸ menu's Time markers items: Add one... (the name box at the song position), Add auto,
    /// Add jump to next bar, Add one every ▸ (its list, then the base-name box for every n bars), Add time signature
    /// change... (the dialog), Place loop (a Loop marker on or off), Delete (in the time selection), Change to marker
    /// loop.
    AddMarker,
    AddAutoMarker,
    AddJumpMarker,
    MarkerEveryMenu,
    MarkerEvery(u32),
    /// Add two... (§7a): the base-name box, then "<base> -  start" and "<base> -  end" at the time selection's ends.
    AddTwoMarkers,
    /// Add key marker ▸ (§7a): its two-column list as a menu of its own, a root note (the list stays open) and a scale
    /// (`model::SCALES` index, −1 Default, −2 Black notes), which adds the key marker at the song position.
    KeyMarkerMenu,
    KeyRoot(u8),
    AddKeyMarker(i32),
    AddSignature,
    PlaceLoop,
    DeleteMarkers,
    ToMarkerLoop,
    /// The marker row's menus, at the clicked tick: Add marker..., Add time signature..., Place loop.
    MarkerAddAt(u32),
    MarkerSigAt(u32),
    PlaceLoopAt(u32),
    DeleteMarker(usize),
    RenameMarker(usize),
    /// Move content left (false) or right (true) of a marker's section.
    MoveContent(usize, bool),
    /// A marker's action: its kind (`TimeMarker::PLAIN` …); Time signature asks for the signature first.
    MarkerAction(usize, u8),
    ClipMute(usize),
    ClipDelete(usize),
    /// Edit ▸ Pitch selected audio clips one semitone down / up (7 / 8), Reverse selected audio clips (9) (spec:
    /// ui/playlist-clip-properties.md §1).
    PitchSelected(i32),
    ReverseSelected,
    /// Alt+7 / Alt+8: the selected audio clips one cent down / up (spec: ui/audio-clip-pitch-reverse.md).
    PitchSelectedCents(i32),
    /// The clip menu's pitch and Reverse entries: the clip, and the semitones (0 = Reverse).
    ClipPitch(usize, i32),
    ClipReverse(usize),
    /// The clip menu's Reset pitch.
    ClipResetPitch(usize),
    /// A fade, tension or gain handle's menu entry (spec: ui/playlist-fades-gain.md).
    Handle(usize, crate::clip_handles::HCmd),
    /// Edit ▸ Automatic crossfades (spec: ui/playlist-fades-gain.md §3).
    AutoCrossfades,
    /// The audio clip menu's Chop into ▸ entries, on the clip (spec: ui/playlist-chop.md §1).
    Chop(usize, crate::clip_chop::Unit),
    /// Edit ▸ Merge pattern clips (false) / Merge similar pattern clips (true); the track menu's Merge pattern clips
    /// (spec: ui/playlist-merge-tracks.md §1, §2).
    MergeClips(bool),
    MergeTrack(u16),
    /// Edit ▸ Merge automation clips (Ctrl+Alt+G; spec: ui/playlist-merge-tracks.md §2).
    MergeAutomation,
    /// Tools ▸ Clone selected playlist track(s); the track menu's Clone... (spec: ui/playlist-merge-tracks.md §3).
    CloneTracks,
    CloneTrack(u16),
    /// The ▸ menu's Collapse all grouped tracks (true) / Expand all grouped tracks (spec: ui/playlist-merge-tracks.md
    /// §4).
    CollapseAll(bool),
    ClipUnique(usize),
    /// An audio clip as heard (trims, fades, gain, the channel's settings) rendered to a new sample, which it then plays.
    ClipUniqueSample(usize),
    /// Audio clip ▸ Automate ▸ Volume (false) / Panning (true): an automation clip over it (`crate::auto_targets`).
    ClipAutomate(usize, bool),
    ClipEditSource(usize),
    ClipSelectSimilar(usize),
    ClipRename(usize),
    ClipChangeColor(usize),
    ClipRandomColor(usize),
    ClipPreview(usize),
    /// A picker item's menu (§10a) on an audio or automation clip source: the command and the source's channel index.
    Pick(PickCmd, u16),
    PointDelete(u16, usize),
    /// The point menu's Copy value / Paste value (the clipboard every control shares).
    PointCopy(u16, usize),
    PointPaste(u16, usize),
    PointMode(u16, usize, AutoMode),
    PointValue(u16, usize),
    TrackRename(u16),
    TrackMute(u16),
    TrackSolo(u16),
    /// Group the track with the one above it, or take it out of its group (§6a).
    TrackGroup(u16),
    /// Track mode ▸ (§6c): unassigned, an audio track, an instrument track.
    TrackMode(u16, crate::track_links::Mode),
    /// Arrangements (§12): show arrangement `n`, add an empty one, clone / rename / delete the current one, copy
    /// arrangement `n`'s clips into the current one.
    ArrSelect(u16),
    ArrAdd,
    ArrClone,
    ArrRename,
    ArrDelete,
    ArrMerge(u16),
    /// Tools (§10): render every track to its own file; move clip starts onto the snap grid.
    ExportTracks,
    QuantizeStarts,
    /// Slice the track under the pointer at the snapped position.
    SliceAtCursor,
    /// Return the song playhead to the start.
    GoStart,
    /// Shift+M: resizing audio clips stretches them (§9b).
    StretchMode,
    /// Collapse / expand the group the track leads or belongs to (§6a).
    GroupCollapse(u16),
    TrackUp(u16),
    TrackDown(u16),
    TrackInsert(u16),
    TrackDelete(u16),
    TrackReset(u16),
    TrackColor(u16, Option<Rgb>),
    TrackOpacity(u16, u8),
    TrackMuteClips(u16, bool),
    /// "Create automation clip" on a control: target, name, current value 0..1.
    CreateAutomation(u32, String, f64),
    /// "Edit automation" on a control: target, name, current value 0..1, a plugin parameter's range (`crate::events`).
    EditEvents(u32, String, f64, Option<(f64, f64)>),
    /// Edit automation in a window: a second event editor window (`App::edit_events_window`).
    EditEventsWindow(u32, String, f64, Option<(f64, f64)>),
    /// An entry of the event editor's menu.
    Events(crate::events::EvCmd),
    /// "Set as song start value" on a control: target, current value 0..1; "Remove start value": target
    /// (`crate::init`).
    InitControl(u32, f64),
    DeleteInit(u32),
    ResetEmptyTracks,
    /// TOOLS ▸ Lock all tracks to their clips (true) / Unlock all tracks from their clips (false) (`lock_tracks`).
    LockClips(bool),
    /// The ▸ menu's Prepare for performance mode and Performance mode (Ctrl+P) (spec: ui/performance-mode.md §1).
    PerfPrepare,
    /// A pick in Marker settings' Spacing list (true) or Marker count list.
    PerfMarkerPick(bool, u8),
    PerfToggle,
    /// Performance mode's view and scene checks (§3, §3a).
    PerfClipProgress,
    PerfTrackProgress,
    PerfPlusScene,
    PerfVelocitySubclips,
    /// A track's Performance settings ▸ entry (§4): track, which list (0 Press, 1 Motion, 2 Trigger sync, 3 Position
    /// sync, 4 Queue, 5 Tolerant), the choice.
    PerfSet(u16, u8, u8),
    /// Quantize song jumps ▸ (`PlaylistState::jump_quantize`).
    JumpQuantize(u8),
    /// Switch Playlist track header strip between FL-style Peak meter and Activity light.
    ActivityMode(crate::activity::ActivityMode),
    /// Browser options menu (spec: ui/browser.md §4).
    Browser(crate::browser::BCmd),
    /// Plugin menus (spec: ui/plugin-menu.md).
    Plugin(crate::plugin_menu::PlugCmd),
    /// Opens the plugin palette for `target` (e.g. Replace/Insert in mixer/rack/plugin menus), anchored to `anchor`.
    PluginPalette {
        target: crate::plugin_menu::Target,
        track: Option<u16>,
        anchor: Option<crate::app::Win>,
        replacing: bool,
    },
    /// The project picker (spec: ui/project-picker.md).
    Project(crate::project_picker::ProjCmd),
    /// Channel rack menus (spec: ui/channel-rack.md §17-21).
    Rack(crate::rack::RCmd),
    /// Mixer menus (spec: ui/mixer.md §6-7).
    Mixer(crate::mixer::MCmd),
    /// A slot command from the plugin window menu of mixer track `.0`'s slot (a mixer or plugin menu command): the
    /// track is the selected one for the command only.
    SlotWin(u16, Box<Cmd>),
    /// Plugin parameter menus (spec: plugins/plugin-parameters.md §5-6).
    Param(crate::params::PCmd),
    /// "Enter value..." of a knob or parameter menu (spec: ui/type-in-value.md).
    TypeIn(crate::typein::Target),
    /// "Reset" of a knob, fader or slider menu: back to its default (spec: ui/mixer.md §6.3).
    Reset(crate::knobs::Control),
    /// Plugin presets (spec: plugins/presets.md).
    #[cfg_attr(not(windows), allow(dead_code))]
    Preset(crate::presets::PCmd),
    /// A Misc tab list entry: rack row, value, new value (spec: ui/plugin-window.md "Misc tab").
    #[cfg_attr(not(windows), allow(dead_code))]
    Misc(usize, crate::misc_page::M, f32),
    /// An entry of a menu a hosted plugin asked the host to pop up (VST 3 context menu): its `hosted` key, the menu,
    /// the entry (spec: plugins/vst3-hosting.md §9).
    PluginMenu(usize, u64, usize),
    /// Piano roll Tools menu (spec: ui/piano-roll.md §11).
    Piano(crate::piano_tools::NCmd),
    /// FILE ▸ Import ▸ MIDI file... and the piano roll's Import MIDI file... (true), Export MIDI... and Export as MIDI
    /// file... (spec: ui/midi-files.md §1).
    MidiImport(bool),
    AudioImport,
    MidiExport(bool),
    /// The Arpeggiate dialog's menus (spec: ui/piano-arpeggiate.md §1).
    Arp(crate::arpeggiate::ACmd),
    /// FILE ▸ Recent projects ▸ More: open recent project `n` (spec: ui/recent-projects.md §2).
    OpenRecent(usize),
    /// HELP ▸ Tutorials ▸: open a page in the web browser (`crate::help_links`).
    Web(&'static str),
    /// The Flam dialog's Options ▸ presets (spec: ui/piano-flam.md §5).
    FlamPreset(crate::flam::Preset),
    /// The Limit dialog's Key, scale and Snap ▸ menus (spec: ui/piano-limit.md §1).
    Limit(crate::piano_dlg::LCmd),
    /// The Claw machine dialog's Period and Trash every ▸ menus (spec: ui/piano-claw.md §1).
    Claw(crate::piano_dlg::CCmd),
    /// The LFO dialog's Shape ▸ menu (spec: ui/piano-lfo.md §1).
    LfoShape(crate::lfo::Shape),
    /// The Quantize dialog's template ▸ and duration menus (spec: ui/piano-quantize.md §1, §2).
    Quant(crate::quantize::QCmd),
    /// The Chop dialog's pattern ▸ menu (spec: ui/piano-chop.md §1): a pattern file, None for the built-in Default.
    ChopPattern(Option<std::path::PathBuf>),
    /// Settings > Audio menus: device, sample rate, buffer length (spec: ui/settings.md "Audio").
    Audio(crate::audio_cfg::Set),
    /// The toolbar CPU panel's menu (spec: ui/main-window.md §13).
    Cpu(crate::cpu::CpuCmd),
    /// The metronome button's menu: the click sound (spec: ui/metronome.md §2).
    MetronomeSound(engine::metronome::Sound),
    /// The metronome button's menu: the volume in dB (spec: ui/metronome.md §2).
    MetronomeVolume(i8),
    /// The Record button's menu checks (spec: ui/recording.md §2).
    Record(crate::record::Opt),
    /// Recording precount's length in bars (spec: ui/recording.md §3).
    RecPrecountBars(u32),
    /// One-click audio recording's input, and whether the take goes into the audio editor rather than the playlist
    /// (spec: ui/one-click-recording.md §2).
    OneClick(crate::capture::Input, bool),
    /// One-click audio recording into the audio editor: asks for the input (spec: ui/one-click-recording.md §2).
    OneClickEditor,
    /// The record popups: what to record, the metronome menu's precount, the score logger (spec: ui/recording.md).
    Rec(crate::record::RecCmd),
    /// Settings > Project ▸ Numerator / Denominator: the project's bar, beats per bar and steps per beat (events 17,
    /// 18; spec: ui/settings-choices.md "Project").
    Bar(u16, u16),
    /// Settings > Project ▸ Set as: time signature (true) or time division (event 35).
    TimeMode(bool),
    /// Settings > Project ▸ Timebase (PPQ).
    Timebase(u16),
    /// Settings > Project ▸ Advanced ▸ Panning law: event 23's value (0 Circular, 2 Triangular).
    PanningLaw(u8),
    /// The auto-scrolling button's menu (spec: ui/auto-scrolling.md §2).
    ContinuousScrolling,
    /// A PATTERNS command from a pattern's right-click menu in the picker (spec: ui/pattern-menu.md §3).
    Pattern(crate::patterns::Cmd),
    /// The time display's mode, and its middle unit (Beat when true) (spec: ui/time-display.md §1).
    ClockMode(crate::clock::Mode),
    ClockBeat(bool),
    /// A Toolbars menu switch (spec: ui/toolbar-menu.md §8).
    Toolbar(crate::views::toolbar::Switch),
    /// VIEW ▸ Arrange windows ▸ (`crate::arrange`).
    Arrange(crate::arrange::Layout),
    /// VIEW ▸ Background ▸ Set image wallpaper... (`crate::wallpaper`).
    Wallpaper,
    /// VIEW > Background > Set background color... > a colour (`None`: the theme shows its picture again).
    BackColor(Option<model::Rgb>),
    /// A toolbar preset picked (spec: ui/toolbar-menu.md §8).
    ToolbarPreset(crate::toolbar::PresetId),
    /// The toolbar editor's Save preset as... and Delete preset.
    ToolbarSave,
    ToolbarDelete,
    /// A value picked in a list of the time signature dialog: denominator (true) or numerator (spec:
    /// ui/pattern-time-signature.md §1).
    TimeSig(bool, u8),
    /// A settings page combo declared in `crate::prefs`: that entry of its choices.
    Pref(&'static crate::prefs::Combo, usize),
    /// Settings > Shortcuts inline row pick: row index into `shortcuts::ROWS` and chosen value index.
    ShortcutPick(usize, usize),
    /// Settings > Info ▸ the genre menu: a genre, None for "(none)" (spec: ui/settings-choices.md "Info").
    Genre(Option<&'static str>),
    /// Settings > Theme ▸ a Themes tile's right-click menu (`crate::theme_library`).
    Theme(ThemeCmd),
    /// Settings > General ▸ Default template: "Empty" or "<category>/<template>" (`crate::templates`).
    Template(String),
    /// FILE ▸ New from template ▸: "Empty" or "<category>/<template>" (`crate::project_files`).
    NewTemplate(String),
    /// Settings > General ▸ Hints and warnings ▸ the Manage messages menu (`crate::messages`).
    Messages(crate::messages::Pick),
    /// Settings > Project ▸ Data folder's menus and the forms' lists (`crate::data_folder`).
    DataFolder(crate::data_folder::DCmd),
}

#[derive(Debug, Clone, PartialEq)]
pub struct PItem {
    /// Optional status-bar tooltip for this item.
    pub hint: &'static str,
    pub label: Cow<'static, str>,
    pub key: &'static str,
    /// An optional icon beside the menu's standard selection mark.
    pub icon: Option<crate::icons::Icon>,
    pub cmd: Cmd,
    pub mark: Mark,
    pub enabled: bool,
    /// Drawn dim though it works (Manage messages: an entry that is off).
    pub dim: bool,
    /// Section header (not clickable).
    pub head: bool,
    pub sep: bool,
    /// Column break: the following items start a new column (not drawn).
    pub col: bool,
    pub children: Vec<PItem>,
}

impl PItem {
    pub fn new(label: impl Into<Cow<'static, str>>, cmd: Cmd) -> Self {
        PItem {
            hint: "",
            label: label.into(),
            key: "",
            icon: None,
            cmd,
            mark: Mark::None,
            enabled: true,
            dim: false,
            head: false,
            sep: false,
            col: false,
            children: Vec::new(),
        }
    }
    pub fn key(mut self, k: &'static str) -> Self {
        self.key = k;
        self
    }
    pub fn hint(mut self, hint: &'static str) -> Self {
        self.hint = hint;
        self
    }
    pub fn icon(mut self, icon: crate::icons::Icon) -> Self {
        self.icon = Some(icon);
        self
    }
    pub fn mark(mut self, m: Mark) -> Self {
        self.mark = m;
        self
    }
    pub fn off(mut self) -> Self {
        self.enabled = false;
        self
    }
    pub fn dim(mut self, on: bool) -> Self {
        self.dim = on;
        self
    }
    pub fn head(label: impl Into<Cow<'static, str>>) -> Self {
        PItem {
            head: true,
            ..PItem::new(label, Cmd::Nothing)
        }
    }
    pub fn sep() -> Self {
        PItem {
            sep: true,
            ..PItem::new("", Cmd::Nothing)
        }
    }
    pub fn col() -> Self {
        PItem {
            col: true,
            ..PItem::new("", Cmd::Nothing)
        }
    }
    pub fn sub(label: impl Into<Cow<'static, str>>, children: Vec<PItem>) -> Self {
        PItem {
            children,
            ..PItem::new(label, Cmd::Nothing)
        }
    }
    pub fn not_yet(label: &'static str) -> Self {
        PItem::new(label, Cmd::NotYet(label)).off()
    }
}

/// A popup menu (the playlist ▸ menu, the snap menu, clip / point / track / knob menus).
#[derive(Debug, Clone, PartialEq)]
pub struct Popup {
    pub x: f32,
    pub y: f32,
    pub items: Vec<PItem>,
    /// Open submenu: index of its parent item.
    pub sub: Option<usize>,
    /// The first column shown of the list and of its open submenu, when they are wider than the window (spec:
    /// ui/menus.md "Menus wider than the window"; `views::playlist::popup_list`).
    pub scroll: [usize; 2],
}

impl Popup {
    /// The Playlist cursor-tool selector uses the ordinary popup menu.
    pub fn is_tool_menu(&self) -> bool {
        matches!(self.items.first().map(|item| &item.cmd), Some(Cmd::Tool(_)))
    }
}

/// A Themes tile's menu (Settings > Theme; `App::theme_cmd`): the tile's index in `SettingsUi::themes`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ThemeCmd {
    Duplicate(usize),
    Rename(usize),
    Delete(usize),
    Show(usize),
}

/// What an inline text box edits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EditTarget {
    TrackName(u16),
    MarkerName(usize),
    NewMarker(u32),
    /// Add one every n bars: the base name of "<base> #1", "<base> #2" … (§7a).
    MarkerBase(u32),
    /// Add two...: the base name of the markers at the time selection's start and end (§7a).
    MarkerTwo(u32, u32),
    PointValue(u16, usize),
    PatternName(u16),
    /// Mixer track name (spec: ui/mixer.md §2) and a mixer slot's plugin name (§7).
    MixerName(u16),
    SlotName(u16, u8),
    /// The name of member `.2` (its id) of the container at place (`.0`, `.1`): a track and slot, or a rack row and
    /// `container::CHANNEL` (Haze's design, `crate::container_ui::rename`).
    MemberName(u16, u8, u32),
    /// The mixer track menu's Insert multiple...: how many tracks to insert in front of this one.
    MixerInsert(u16),
    /// The mixer track menu's Create group...: the track's name, then the group's separators (`mixer::create_group`).
    MixerGroup(u16),
    /// The track routing menu's Create submix...: the name of its sources and, with " master", of the track
    /// (`mixer::name_submix`).
    MixerSubmix(u16),
    /// TOOLS > Chord progression tool...: the progression written into the piano roll (`chord_tool::write`).
    Chords,
    /// The current arrangement's name (§12).
    ArrangementName,
    /// The value box of "Enter value..." and whether it reads normalized values (spec: ui/type-in-value.md).
    TypeIn(crate::typein::Target, bool),
    /// A text field belonging to a hosted plugin editor.
    InlineText(usize),
    /// A clip handle's Type in value... (spec: ui/playlist-fades-gain.md §2).
    Handle(usize, Handle),
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextEdit {
    pub target: EditTarget,
    pub text: String,
    /// Where the box is drawn (screen).
    pub at: (f32, f32),
    /// The whole text is selected: typing replaces it (the value box opens so, spec: ui/type-in-value.md §1).
    pub sel: bool,
    /// Caret position and optional selection anchor (in Unicode scalar values), managed by `crate::line_edit`.
    pub cursor: usize,
    pub anchor: Option<usize>,
}

impl TextEdit {
    /// Screen bounds of the inline name field (the value editor has its own layout).
    pub fn field_rect(&self) -> ui::Rect {
        ui::Rect::new(self.at.0, self.at.1, 150.0, 20.0)
    }
}

/// The commands of a picker item's menu (§10a).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickCmd {
    Preview,
    SelectInPlaylist,
    Group,
    Rename,
    ChangeColor,
    RandomColor,
    LoadSample,
    EditSample,
    CutItself,
    Clone,
    Delete,
}

// ---------------------------------------------------------------------------------------------------------
// Mouse

/// Drags inside the playlist.
#[derive(Debug, Clone)]
pub enum PlDrag {
    /// `fresh` = the clip was just placed (its undo step stays even without a move).
    Move {
        x0: f32,
        y0: f32,
        /// Timeline position under the pointer at the start of the drag.
        anchor_tick: f64,
        orig: Vec<(usize, Clip)>,
        fresh: bool,
    },
    ResizeL {
        x0: f32,
        orig: Vec<(usize, Clip)>,
    },
    ResizeR {
        x0: f32,
        orig: Vec<(usize, Clip)>,
    },
    Slip {
        x0: f32,
        i: usize,
        orig: Clip,
    },
    Erase {
        last: (f32, f32),
    },
    Mute {
        on: bool,
    },
    Paint {
        last: (f32, f32),
    },
    /// A box anchored in the arrangement: clips it touches join `base`, or with `toggle` change from how
    /// they are in `base`.
    Marquee {
        anchor: crate::timeline_selection::TimelinePoint,
        base: Vec<usize>,
        toggle: bool,
        original: Vec<usize>,
    },
    Slice {
        y0: f32,
    },
    /// Right button held on empty grid: a horizontal drag turns into a slice (§3).
    RightPending {
        x0: f32,
        y0: f32,
    },
    ZoomBox {
        x0: f32,
        y0: f32,
    },
    Playback,
    SongPos,
    /// A slot held with the mouse in performance mode (Press Hold & stop, Hold & motion).
    Perform,
    TimeSel {
        t0: u32,
    },
    Marker {
        i: usize,
        dt: i64,
        t0: u32,
    },
    Point {
        ch: u16,
        clip: usize,
        i: usize,
        x0: f32,
        y0: f32,
        beat0: f64,
        v0: f64,
        lock: Option<bool>,
    },
    Tension {
        ch: u16,
        i: usize,
        y0: f32,
        t0: f32,
    },
    /// An audio clip's fade-in (`out` false) or fade-out handle (§9a).
    Fade {
        clip: usize,
        out: bool,
    },
    FadeTension {
        clip: usize,
        out: bool,
        y0: f32,
        t0: f32,
    },
    /// An audio clip's gain handle: dB from where the drag started.
    Gain {
        clip: usize,
        y0: f32,
        db0: f32,
    },
    /// A crossfade's handle (§9a): later clip `b`, earlier clip `a`, `b`'s gain at the middle when the drag started.
    Crossfade {
        a: usize,
        b: usize,
        y0: f32,
        m0: f64,
    },
}

impl PlDrag {
    /// Which axes `(horizontal, vertical)` auto-scroll when this drag approaches the playlist grid edges.
    pub fn auto_scroll_axes(&self) -> (bool, bool) {
        match self {
            PlDrag::Move { .. }
            | PlDrag::Marquee { .. }
            | PlDrag::Paint { .. }
            | PlDrag::Erase { .. }
            | PlDrag::Mute { .. }
            | PlDrag::Slice { .. }
            | PlDrag::Point { .. } => (true, true),
            PlDrag::ResizeL { .. }
            | PlDrag::ResizeR { .. }
            | PlDrag::Slip { .. }
            | PlDrag::TimeSel { .. }
            | PlDrag::Marker { .. }
            | PlDrag::SongPos
            | PlDrag::Fade { .. }
            | PlDrag::Crossfade { .. } => (true, false),
            _ => (false, false),
        }
    }

    /// Shifts screen-space drag anchors by `(-dx, -dy)` when the playlist viewport scrolls by `(dx, dy)`,
    /// keeping the dragged item anchored to the cursor.
    pub fn offset_scroll(&mut self, dx: f32, dy: f32) {
        match self {
            PlDrag::Move { x0, y0, .. }
            | PlDrag::Point { x0, y0, .. }
            | PlDrag::ZoomBox { x0, y0 } => {
                *x0 -= dx;
                *y0 -= dy;
            }
            PlDrag::ResizeL { x0, .. } | PlDrag::ResizeR { x0, .. } | PlDrag::Slip { x0, .. } => {
                *x0 -= dx;
            }
            PlDrag::Erase { last } | PlDrag::Paint { last } => {
                last.0 -= dx;
                last.1 -= dy;
            }
            PlDrag::Slice { y0 } => {
                *y0 -= dy;
            }
            _ => {}
        }
    }
}

/// The handles an audio clip shows while the mouse is over it (§9a).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handle {
    FadeIn,
    FadeOut,
    TensionIn,
    TensionOut,
    Gain,
    /// The handle in the middle of a crossfade (on the later clip).
    Crossfade,
}

/// A crossfade as drawn (§9a): later clip `b`'s fade-in and earlier clip `a`'s fade-out across their overlap, from `x0`
/// to `x1` on `b`'s body, and the two tensions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Xfade {
    pub a: usize,
    pub b: usize,
    pub x0: f32,
    pub x1: f32,
    pub t_in: f32,
    pub t_out: f32,
}

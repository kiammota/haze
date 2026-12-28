// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Settings window (spec: ui/settings.md).
    Settings(views::settings::SAct),
    /// A control that is drawn but not functional yet (`Ui::off`): hovering and clicking only say so.
    Placeholder(&'static str),
    /// Typing keyboard to piano switch (toolbar, OPTIONS menu, Ctrl+T).
    Typing,
    /// Metronome switch (toolbar, OPTIONS menu, Ctrl+M); right-click on the button picks the sound.
    Metronome,
    /// The Record button (spec: ui/recording.md §2); right-click for its options.
    Record,
    /// A record option's switch: Start on input, Recording precount, Blend (spec: ui/recording.md §3).
    RecOpt(crate::record::Opt),
    /// The toolbar's microphone: One-click audio recording's menu, or Stop while it records (spec:
    /// ui/one-click-recording.md §2).
    OneClick,
    /// Auto scrolling switch (toolbar, OPTIONS menu); right-click on the button for continuous scrolling.
    AutoScroll,
    /// Enable groups switch (toolbar, OPTIONS menu, Shift+Alt+G).
    EnableGroups,
    /// Multilink to controllers (toolbar button; spec: ui/remote-control.md §4).
    Multilink,
    /// Step edit switch (toolbar, OPTIONS menu, Ctrl+E; spec: ui/step-edit.md).
    StepEdit,
    /// The toolbar's song position slider (spec: ui/song-position-slider.md).
    SongPos,
    /// The time display (song position read-out): a click toggles its mode, right-click opens its menu.
    Clock,
    /// The toolbar's snap combo: the Snap menu; right-click: Stock note lengths; wheel: the next / previous setting
    /// (spec: ui/global-snap.md §1).
    GlobalSnap,
    /// The toolbar's snap magnet: snapping on / off (spec: ui/global-snap.md §1).
    GlobalSnapToggle,
    /// The toolbar's scope / spectrum panel: click switches the display.
    Monitor,
    /// The toolbar's CPU panel: double-click opens the Plugin performance monitor, right-click its menu.
    CpuPanel,
    /// The Plugin performance monitor's controls (spec: ui/plugin-performance.md).
    Perf(crate::perf::PerfAct),
    /// The Tempo tapper's pad and Apply tempo switch (spec: ui/tempo-tapper.md).
    Tapper(crate::tapper::TapAct),
    /// The Touch controller's controls (spec: ui/touch-controller.md).
    Touch(crate::touch::TouchAct),
    /// The Strum dialog's switches and buttons (spec: ui/piano-strum.md).
    Strum(crate::strum::Act),
    /// A control of the piano roll's Note properties window (spec: ui/piano-note-properties.md).
    NoteProps(crate::note_props::Act),
    /// The container window's names and buttons (`crate::container::CAct`).
    Container(crate::container::CAct),
    /// The plugin palette's controls (spec: ui/plugin-menu.md §6).
    Palette(crate::plugin_palette::PalAct),
    /// Global Command Palette overlay (`Ctrl+Shift+P`).
    CmdPalette(crate::command_palette::PalCmd),
    /// The Arpeggiate dialog's buttons, switches and menus (spec: ui/piano-arpeggiate.md).
    Arp(crate::arpeggiate::Act),
    /// The Flam, Flip and Scale levels dialogs' switches and buttons (spec: as `Win::PianoDlg`).
    PianoDlg(crate::piano_dlg::Act),
    /// The event editor's buttons and areas (spec: ui/event-editor.md).
    Events(crate::events::EvAct),
    /// Monitor debug panel: a slider (index into `monitor::PARAMS`), Reset, Save, Close.
    MonParam(usize),
    MonReset,
    MonSave,
    MonClose,
    /// Cable physics debug panel (views/cabledebug.rs).
    CableDebug(crate::cable::DebugAct),
    Minimize,
    Maximize,
    Close,
    DragWindow,
    /// The toolbar editor's panels, grips, palette tiles and buttons (spec: ui/toolbar-menu.md §8).
    Bar(crate::toolbar::BarHit),
    Play,
    Stop,
    PatSong(bool),
    Tempo,
    Menu(usize),
    MenuItem(usize, usize),
    /// A ▸ entry of a menu bar dropdown (menu, flat item index): opens its submenu (`views::menus::submenu`).
    MenuSub(usize, usize),
    /// Opens or focuses the unified Settings panel (`Ctrl+,`, toolbar gear button).
    OpenSettings,
    /// Opens or closes the Command Palette (`Ctrl+Shift+P`).
    CommandPalette,
    ToggleWin(Win),
    PatternPrev,
    PatternNext,
    PatternAdd,
    Fader(u16),
    /// A mixer control (spec: ui/mixer.md).
    Mix(crate::mixer::MHit),
    ChannelSelect(usize),
    ChannelEnable(usize),
    Step(usize, u32),
    /// Channel rack: activity / select slot, mixer track box (drag), add channel, resize edges
    /// (`views::rack::EDGE_*` bits).
    RackSelect(usize),
    RackMixer(usize),
    /// The sampler editor's mixer destination selector.
    SamplerRoute(usize),
    /// Channel pitch in the sampler's compact strip.
    SamplerPitch(usize),
    RackAdd,
    /// A rotary control (drag vertically, wheel steps).
    Knob(crate::knobs::KnobId),
    /// Toolbar plugin button: the plugin menu (spec: ui/plugin-menu.md §1).
    PickerOpen,
    /// Toolbar project button: the project picker (spec: ui/project-picker.md §2).
    ProjectPicker,
    /// A toolbar utility button (spec: ui/toolbar-buttons.md §2).
    Util(Util),
    /// Show a window maximized and in front (the playlist / piano roll buttons' right click, spec:
    /// ui/toolbar-buttons.md §2).
    ShowMax(Win),
    RackResize(u8),
    /// Step / piano-roll view toggle, and a row's mini piano roll (spec: ui/channel-rack.md §6).
    RackRollView,
    RackRoll(usize),
    /// Floating window title bar (drag to move) and close button.
    WinDrag(Win),
    CloseWin(Win),
    /// Title-bar buttons of Playlist / Mixer / Piano roll, and their resize edges (`EDGE_*` bits).
    MinWin(Win),
    MaxWin(Win),
    WinResize(Win, u8),
    /// Browser tree row (index into `views::browser::rows`); press selects / toggles / starts a drag.
    BrowserRow(usize),
    /// Browser tab 0..5 (spec: ui/browser.md §1).
    BrowserTab(usize),
    /// Browser list background (wheel scrolls).
    BrowserList,
    /// Title-bar up arrow: close every node of the tab.
    BrowserCollapse,
    /// Title-bar curved arrow: Reread structure (spec: ui/browser.md §4, "Title-bar icons").
    BrowserReread,
    /// Title-bar ▸: the browser options menu (spec: ui/browser.md §4).
    BrowserMenu,
    /// The search field (focus it, §5).
    BrowserSearch,
    /// The cross right of the search field while it has text: clears it (§5).
    BrowserClear,
    /// The splitter right of the browser: drag to resize it, double-click for the default width (§9).
    BrowserSplitter,
    /// The selected sample's waveform panel: plays the sample again from its start (spec: ui/browser.md §7b).
    BrowserWave,
    /// The waveform panel's play / stop button (§7b).
    BrowserWavePlay,
    PlaylistArea,
    MixerArea,
    RackArea,
    Swallow,
    /// Client area of a plugin editor composed into the workspace.
    InlinePlugin(usize),
    /// The value box of "Enter value..." (spec: ui/type-in-value.md).
    TypeIn(crate::typein::TiAct),
    /// The Remote control settings box (spec: ui/remote-control.md).
    Remote(crate::remote::RAct),
    /// An automation clip window's Target links list (spec: ui/automation-targets.md §3).
    Targets(crate::auto_targets::THit),
    /// Piano roll: empty grid, a note (index into the pattern's notes), keyboard, velocity panel.
    PianoGrid,
    PianoNote(usize),
    PianoKeys,
    PianoVelocity,
    /// The band between the grid and the event panel (spec: ui/event-panel-splitter.md).
    PianoSplitter,
    /// Event panel "Control" button and its menu entries (index into `Lane::ALL`).
    PianoLaneMenu,
    /// Toolbar "Piano roll options" (▸) button: File, Edit, Select, Tools, and View options.
    PianoOptionsMenu,
    /// Corner button above vertical scrollbar: zoom to fit notes.
    PianoZoomFit,
    /// Corner button above Playlist vertical scrollbar: drag to zoom track height, double-click to fit/reset.
    PlaylistZoomFit,
    /// Track header `...` grip: click to toggle height or drag vertically to resize a single track.
    PlTrackResize(u16),
    /// Toolbar "Piano roll tools" button: the Tools menu (spec: ui/piano-roll.md §11).
    PianoToolsMenu,
    /// The colour tab's Slide (`true`) or Portamento toggle: the type of new notes (spec: ui/piano-note-properties.md §5).
    PianoNewType(bool),
    /// Toolbar Snap to scale: left click toggles "Snap PR notes to scale", right click its menu (spec: ui/piano-scale-snap.md §1).
    PianoScaleSnap,
    /// Toolbar Stamp: the stamp menu (spec: ui/piano-chord-stamp.md §1).
    PianoStampMenu,
    /// Toolbar magnet: the Snap menu; right-click: Stock note lengths (spec: ui/piano-snap.md §1).
    PianoSnapMenu,
    /// The channel name in the title: the channel menu; right-click: channel settings; wheel: channels with notes
    /// (spec: ui/piano-target-channel.md).
    PianoTarget,
    PianoLanePick(usize),
    /// Arrow button of the pitch lane's scroll bar: +1 up, -1 down.
    PitchStep(i32),
    PianoUndo,
    /// Piano-roll toolbar: make a tool active (spec: ui/piano-roll.md §9).
    PianoTool(Tool),
    /// Piano-roll time ruler: left-drag moves the play-start marker, right-drag selects a time
    /// range (spec: ui/piano-roll.md §10).
    PianoRuler,
    /// A scroll bar (left-drag scrolls; right-drag scrolls horizontally and zooms vertically).
    Scrollbar(Scroll),
    /// A scroll bar's arrow button: steps the axis by an eighth of its view (-1 back, 1 forward).
    ScrollStep(Scroll, i32),
    /// Playlist (spec: ui/playlist.md): title-bar tools, snap magnet, ▸ options menu, time ruler, marker lane,
    /// track header name area and mute LED, picker tabs and items, popup menu items (top level, submenu).
    PlTool(crate::playlist::PlTool),
    PlSnap,
    PlOptions,
    PlRuler,
    PlMarkers,
    PlHeader(u16),
    PlLed(u16),
    /// A group track's collapse arrow (spec: ui/playlist.md §6a).
    PlGroupArrow(u16),
    /// The arrangement name in the playlist title: the arrangement menu (spec: ui/playlist.md §12).
    PlArrangement,
    /// Stretch mode switch in the playlist title (Shift+M, spec: ui/playlist.md §9b).
    PlStretch,
    PlPickTab(crate::playlist::PickKind),
    PlPick(model::ClipSource),
    /// Picker list background / footer "+".
    PlPickList,
    PlPickAdd,
    PlPopup(usize),
    PlPopupSub(usize),
    /// Channel rack title bar (spec: ui/channel-rack.md §7): options ▸, display filter combo, name-width dots,
    /// speaker (play / pause pattern), pattern length box, loop mode, graph editor; per-row loop boxes (§15),
    /// graph editor area and tabs (§14), Advanced fill dialog (§22).
    RackOptions,
    RackFilter,
    RackDots,
    RackSpeaker,
    RackLen,
    RackLoop,
    RackGraph,
    RackLoopBox(usize),
    RackGraphArea,
    RackGraphTab(usize),
    RackFill(crate::rack::FillHit),
    /// Pattern name box, suggestions, swatches, delete confirmation (spec: ui/pattern-menu.md).
    Pat(crate::patterns::Hit),
    /// A message box or the file dialog (spec: ui/dialogs.md).
    Dlg(crate::dialog::DHit),
    /// Interactive plugin installer modal and bottom progress bar.
    PluginInstall(crate::plugin_install_ui::PluginInstallAct),
    /// Dismiss a top-right cascading notification toast by id.
    NotifyDismiss(u64),
    NotifyToggleDetails(u64),
    /// The Song info box: a click closes it (spec: flp/events/project-info.md "The Song info box").
    SongInfo,
}

/// Which menu a row belongs to (`Hit::menu`): a menu bar dropdown, a popup menu, the popup's open submenu.
pub const MENU_DROPDOWN: u8 = 1;

pub const MENU_POPUP: u8 = 2;

pub const MENU_SUB: u8 = 3;

/// Opacity of `Ui::veil`: a greyed-out control keeps about 40 % of its contrast.
pub const OFF_VEIL: u8 = 155;

/// What a right click on toolbar button `hit` runs on its release (spec: ui/toolbar-buttons.md §2). The Undo button has
/// none until the browser has a History section.
pub(in crate::app) fn toolbar_right(hit: &Action) -> Option<Action> {
    use views::menus::{FILE_SAVE_VERSION, HELP_ABOUT, HELP_MENU};
    Some(match *hit {
        Action::Util(Util::Save) => Action::MenuItem(0, FILE_SAVE_VERSION),
        Action::Util(Util::Help) => Action::MenuItem(HELP_MENU, HELP_ABOUT),
        Action::Util(Util::AudioEditor) => Action::Util(Util::NewAudioEditor),
        Action::ToggleWin(w @ (Win::Playlist | Win::PianoRoll)) => Action::ShowMax(w),
        Action::ToggleWin(Win::Browser) | Action::ProjectPicker => Action::PickerOpen,
        _ => return None,
    })
}

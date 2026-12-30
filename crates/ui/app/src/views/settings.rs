// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Settings window (OPTIONS > MIDI / Audio / General / File / Theme settings, Project settings, Project info,
//! Debugging log; F10 / F11): eleven tabs of grouped controls. The controls that work today are listed in `LIVE` and
//! handled in `App::settings_act`, or are program settings declared in `crate::prefs`; every other control is drawn
//! greyed out and only says it is not available yet.
//! The Plugins tab is the plugin manager (search folders, scanning, the plugin table).
// spec: ui/settings.md, ui/plugin-manager.md

pub use crate::settings_window::denominator_text;
use ui::kit::{self, Dir};
use ui::{Color, Font, Rect};

use crate::app::{Action, State, Ui};
use crate::plugin_db::{self as db, Col, Prefer};
pub use crate::settings_window::{InfoEdit, InfoField, SettingsUi};

/// What a click in the settings window does (`Action::Settings`).
#[derive(Debug, Clone, PartialEq)]
pub enum SAct {
    /// The window body (swallows clicks, wheel scrolls the page).
    Body,
    /// The title bar: a drag moves the window (issue #481).
    Caption,
    /// Outer edge / corner resize handle (`EDGE_L | EDGE_R | EDGE_T | EDGE_B`).
    Resize(u8),
    Close,
    Tab(usize),
    /// A working check (radio LED) by its label (`LIVE`).
    Check(&'static str),
    /// A collapsible group header by its title.
    Group(&'static str),
    /// A working button by its label (`LIVE`).
    Button(&'static str),
    /// Themes tile `SettingsUi::themes[i]`.
    Preset(usize),
    /// Theme ▸ Adjustments knob `i` (`crate::theme_adjust::KNOBS`): a drag or the wheel turns it, a middle click restores
    /// the chosen theme's value.
    ThemeKnob(u8),
    /// Colour circle `.0` (`crate::theme_adjust::SWATCHES`), its colour `.1` (Steps: the left half is 0, the right 1):
    /// opens the colour picker under it.
    Swatch(u8, u8),
    /// A sample colour-map stop and the horizontal scale it moves along.
    WaveStop(u8, f32, f32),
    /// The colour picker (`crate::theme_adjust::Picker`): its panel (swallows clicks), close button, colour chips,
    /// saturation / brightness square, hue strip, and Revert (also a click on the old colour).
    PickBody,
    PickClose,
    PickPart(u8),
    PickSv,
    PickHue,
    PickRevert,
    /// The name panel (`crate::theme_library::NameEdit`): its body (swallows clicks), OK and Cancel.
    NameBody,
    NameOk,
    NameCancel,
    /// The plugin manager's controls (spec: ui/plugin-manager.md §2).
    Plug(Plug),
    /// A working combo (`LIVE_COMBOS`) by its label, with its box's bottom left (where its menu opens).
    Combo(&'static str, f32, f32),
    /// An Info page text box: click to edit (`App::info_act`).
    Info(InfoField),
    /// The Info page's genre button, with its bottom left (where the genre menu opens; `App::genre_menu`).
    Genres(f32, f32),
    /// A working value box (`LIVE_NUMBERS`) by its label: the mouse wheel changes it (`App::settings_number`).
    Number(&'static str),
    /// A slider declared in `crate::prefs` by its label, with its track's left and width: a press sets it and drags it
    /// (`App::pref_slider_press`), the wheel steps it (`App::pref_slider_wheel`).
    Slider(&'static str, f32, f32),
    /// General ▸ Display's PPI ruler: a press starts a drag of its end (`App::ppi_press`), the wheel steps it
    /// (`App::ppi_wheel`).
    Ppi,
    /// Settings > MIDI's own controls (`super::midi_page`, `App::midi_page_act`).
    Midi(super::midi_page::MAct),
    /// File ▸ Browser extra search folders: row i's folder button (`App::search_folder_pick`).
    FolderPick(usize),
    /// Row i's Folder or Browser name cell: a click selects it for typing (`App::search_folder_cell`).
    FolderCell(usize, crate::search_folders::Col),
    /// Unified Settings search box (`Ctrl+F` / click to type).
    Find,
    /// Clear the active Settings search query.
    ClearFind,
    /// Reset the current category's global preferences to their defaults.
    ResetCategory,
    /// Inline shortcut combo (`shortcuts::ROWS[row]`) clicked with its dropdown anchor `(x, y)`.
    ShortcutCombo(usize, f32, f32),
    /// Reset all configurable shortcuts to defaults.
    ResetShortcuts,
    RecordBinding(crate::shortcuts::bindings::Slot),
    ResetBinding(crate::shortcuts::bindings::Slot),
    ResolveBinding(bool),
    /// Live smooth/animation tuning slider `(param_index, track_x, track_w)`.
    MotionSlider(usize, f32, f32),
    /// Step a live smooth/animation tuning parameter `(param_index, dir: -1 or +1)`.
    MotionStep(usize, i8),
    /// Focus the controlled numeric/alphanumeric input box for tuning parameter `param_index`.
    MotionEdit(usize),
}

/// Plugin manager controls. Rows count in `plugin_db::search_dirs` order (folders) or in `Db::rows` (table).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Plug {
    /// Search folder i: searched or not.
    Folder(usize),
    /// Remove added search folder i.
    Remove(usize),
    Prefer(Prefer),
    /// Column title: sort by it (again: reverse).
    Sort(Col),
    /// The table body (the wheel scrolls it).
    Table,
    /// Table row i (its hint: the path, why a file failed).
    Row(usize),
    Star(usize),
    Show(usize),
    /// The Find box: typing filters the table.
    Find,
    ClearFind,
    /// Quick filter pill (All / Instruments / Effects / Favorites / Quarantined / Duplicates / Incompatible).
    Filter(db::Filter),
    /// Cancel the active background plugin scan.
    CancelScan,
    /// Open file dialog to install a plugin bundle/library.
    Install,
    /// Rescan only the currently selected plugin entry.
    RescanOne,
    /// Quarantine or restore the currently selected plugin entry.
    ToggleQuarantine,
    /// Safely uninstall a managed plugin or remove an external entry from Haze's index.
    RemoveSelected,
}

/// Whether a settings group configures application-wide (`Global`) or project-local (`Project`) behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Global,
    Project,
}

/// Primary unified Settings categories (sidebar): label, subtitle, and whether it contains project-level settings.
pub const TABS: [(&str, &str, Scope); 9] = [
    ("General", "System, undo & editors", Scope::Global),
    ("Audio", "Audio devices, mixer & recording", Scope::Global),
    ("MIDI", "MIDI controllers, ports & sync", Scope::Global),
    (
        "Plugins",
        "Plugin manager, folders & scanner",
        Scope::Global,
    ),
    (
        "Appearance",
        "Themes, colours, scaling & look",
        Scope::Global,
    ),
    ("Files", "Data folders, backups & browser", Scope::Global),
    (
        "Performance",
        "CPU, multithreading, GPU & diagnostics",
        Scope::Global,
    ),
    (
        "Shortcuts",
        "Keyboard shortcuts & input modifiers",
        Scope::Global,
    ),
    (
        "Session",
        "Project, arrangement & mixer settings",
        Scope::Project,
    ),
];
pub const GENERAL: usize = 0;
pub const AUDIO: usize = 1;
pub const MIDI: usize = 2;
pub const PLUGINS: usize = 3;
pub const APPEARANCE: usize = 4;
pub const FILES: usize = 5;
pub const PERFORMANCE: usize = 6;
pub const SHORTCUTS: usize = 7;
pub const SESSION: usize = 8;
/// Dedicated About view (sidebar footer / `Help > About...`), keeping the main categories focused.
pub const ABOUT: usize = 9;

// Compatibility aliases for direct category routing across menus, shortcuts, and tests.
pub const RECORDING: usize = AUDIO;
pub const THEME: usize = APPEARANCE;
pub const FILE: usize = FILES;
pub const PROJECT: usize = SESSION;
pub const INFO: usize = SESSION;
pub const DEBUG: usize = PERFORMANCE;

/// Opt in to the experimental FL native plugin host (spec plugins/fruity-abi.md), on the Plugins page only with
/// `HAZE_NATIVE_SETTINGS` (`SettingsUi::native`). Labels are the keys for `SAct::Check`; `App::settings_act`
/// acts on them.
pub const NATIVE_HOST_CHECK: &str = "Experimental: host installed native plugins";
/// Shown only while the native host is on: an opened project's native plugins are played by the installed plugins,
/// never by the built-in Lemon recreations (spec plugins/fruity-abi.md "Opened projects").
pub const NATIVE_FIRST_CHECK: &str =
    "Experimental: real native plugins instead of Lemon recreations";
/// Plugin manager checks (spec: ui/plugin-manager.md §2).
pub const STARTUP_CHECK: &str = "Scan for new plugins at startup";
pub const ERRORS_CHECK: &str = "Rescan plugins with errors";
pub const COMBINE_CHECK: &str = "Combine formats of the same plugin";

/// Whether `key` is one of the plugin manager's own checks (handled by `App::plugin_check`).
pub fn plugin_check(key: &str) -> bool {
    [STARTUP_CHECK, ERRORS_CHECK, COMBINE_CHECK].contains(&key)
}

/// General ▸ System: whether `.flp` files open with this program. Not a stored setting: on Windows the check shows what
/// the registry says (`SettingsUi::assoc`, `crate::file_assoc`); on macOS and Linux it is greyed. Spec:
/// ui/settings-choices.md "System: Associate project files with application (2026-10-16)".
pub const ASSOCIATE_CHECK: &str = "Associate project files with application";
/// Its hint where the system's own "Open with" settings decide (spec).
#[cfg(target_os = "macos")]
const ASSOCIATE_ELSEWHERE: &str =
    "The app bundle declares .flp files; the system's Open with settings decide";
#[cfg(all(not(windows), not(target_os = "macos")))]
const ASSOCIATE_ELSEWHERE: &str =
    "The system's Open with settings decide which program opens .flp files";

/// The checks and buttons that work (by label, handled in `App::settings_act`). Apart from these, `LIVE_COMBOS` and the
/// program settings declared in `crate::prefs`, every other check, combo, value box, slider and button is not available
/// yet: drawn greyed out, its hint and click say so.
pub const LIVE: &[&str] = &[
    NATIVE_HOST_CHECK,
    NATIVE_FIRST_CHECK,
    STARTUP_CHECK,
    ERRORS_CHECK,
    COMBINE_CHECK,
    TRUNCATED_CHECK,
    CROSSFADES_CHECK,
    SHOW_INFO_CHECK,
    NOTE_COLORS_CHECK,
    SAVE_PRESET,
    THEME_UNDO,
    THEME_REDO,
    FIX_TEXT,
    RESET_WORK_TIME,
    MANAGE_SHORTCUTS,
    "Manage plugins",
    "Manage messages",
    REFRESH_MIDI,
    "Add folder...",
    "Install plugin...",
    "Scan for new plugins",
    "Rescan all",
    "Cancel scan",
    "Load theme...",
    "Reset",
    "Import TOML...",
    "Export TOML...",
    "Import shortcuts...",
    "Export shortcuts...",
    "Reset smooth defaults",
    ASSOCIATE_CHECK,
    SHOW_ASIO_PANEL,
    CHECK_UPDATES,
    WEBSITE,
    WIKI,
    SOURCE_CODE,
    "Save diagnostics report",
    "Plugin performance monitor",
    "Reset shortcuts to defaults",
];

/// About: checks the build's channel for a newer build (`App::check_updates_now`, as HELP ▸ Check for updates).
pub const CHECK_UPDATES: &str = "Check for updates";
/// About: open the project's pages (`crate::help_links`).
pub const WEBSITE: &str = "Website";
pub const WIKI: &str = "Wiki";
pub const SOURCE_CODE: &str = "Source code";

/// About: which build this is and how it is kept up to date (`crate::update`).
fn update_lines() -> Vec<Row> {
    let how = match (crate::version::CHANNEL, crate::update::enabled()) {
        (Some("nightly"), true) => {
            "A nightly build of main. It updates itself from the nightly releases.".to_string()
        }
        (Some(_), true) => format!(
            "It updates itself from the {} releases.",
            crate::version::releases()
        ),
        _ => {
            "Built from its source code: it doesn't update itself (git pull, then build it again)."
                .to_string()
        }
    };
    vec![txt(&how), Row::Buttons(vec![(CHECK_UPDATES, 130.0)])]
}

/// MIDI: lists the devices again (`App::midi_refresh`); Update MIDI scripts stays greyed with its reason.
pub const REFRESH_MIDI: &str = "Refresh device list";
pub const UPDATE_SCRIPTS: &str = "Update MIDI scripts";
const NO_SCRIPTS: &str = "Haze has no MIDI scripts";
// MIDI: Performance mode MIDI channel stays greyed with its reason.
/// `LIVE`, and the checks declared in `crate::prefs`.
fn live(key: &str) -> bool {
    LIVE.contains(&key)
        || crate::prefs::find_check(key).is_some()
        || crate::editor_settings::is_check(key)
}

/// The combos that work (they open a menu of choices, `App::audio_menu`).
pub const LIVE_COMBOS: [&str; 6] = [
    OUTPUT_DEVICE,
    INPUT_DEVICE,
    MODE,
    SAMPLE_RATE,
    BUFFER_LENGTH,
    ANIMATIONS,
];
/// General ▸ Display: the level of every animation (`crate::anim`): Playful, Polished, Subtle or Off.
pub const ANIMATIONS: &str = "Animations";
pub const OUTPUT_DEVICE: &str = "Output device";
/// The device the mixer tracks' inputs and one-click recording take in from (not under an ASIO driver, whose inputs
/// are its own).
pub const INPUT_DEVICE: &str = "Input device";
pub const SAMPLE_RATE: &str = "Sample rate (Hz)";
pub const BUFFER_LENGTH: &str = "Buffer length";
/// Windows devices: shared mode, or exclusive mode with the device to Haze alone (spec:
/// audio/wasapi-low-latency.md 4.2); its menu's two choices; its hint under an ASIO driver, which has no such mode.
/// Linux: shared mode plays through the sound server (PulseAudio or PipeWire), exclusive mode opens an ALSA device
/// itself (`audio_cfg::host`).
pub const MODE: &str = "Mode";
pub const MODE_SHARED: &str = "Shared (other programs play too)";
#[cfg(not(target_os = "linux"))]
pub const MODE_EXCLUSIVE: &str = "Exclusive (Haze alone, smaller buffers)";
#[cfg(target_os = "linux")]
pub const MODE_EXCLUSIVE: &str = "Exclusive (ALSA directly, past the sound server)";
/// Linux: as a client of the JACK server (`audio_cfg::AudioCfg::jack`).
pub const MODE_JACK: &str = "JACK (the JACK server's rate and buffer length)";
const MODE_ASIO: &str = "Mode: for Windows devices (an ASIO driver plays on its own terms)";
/// With an ASIO driver: its own settings window, where its buffer length is set.
pub const SHOW_ASIO_PANEL: &str = "Show ASIO panel";
/// Show ASIO panel's hint while no ASIO driver is open.
const PANEL_WAITS: &str = "Show ASIO panel: the ASIO driver's own settings, while one is open";
/// The Audio page's line under Show ASIO panel on Windows while no ASIO driver is installed (the page is filled again
/// each time Settings opens, so a driver installed meanwhile is listed then).
pub const NO_ASIO_DRIVER: &str = "No ASIO driver is installed. For lower latency, install one (ASIO4ALL is free), then reopen Settings.";

/// Project ▸ Time settings (spec: ui/settings-choices.md "Project"): the timebase, the "Set as" mode (event 35; the
/// combo has no label beside it), and the bar (events 17, 18) as a time signature (Numerator / Denominator, FL's
/// choices) or as a time division (Beats per bar / Steps per beat value boxes).
pub const TIMEBASE: &str = "Timebase (PPQ)";
pub const TIMEBASES: &[u16] = &[24, 48, 72, 96, 120, 144, 168, 192, 384, 768, 960];
pub const SET_AS: &str = "Set as";
pub const SET_AS_SIGNATURE: &str = "Set as time signature";
pub const SET_AS_DIVISION: &str = "Set as time division";
pub const NUMERATOR: &str = "Numerator";
pub const DENOMINATOR: &str = "Denominator";
pub const NUMERATORS: &[u16] = &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
pub const DENOMINATORS: &[u16] = &[2, 4, 8, 16];
pub const BEATS_PER_BAR: &str = "Beats per bar";
pub const STEPS_PER_BEAT: &str = "Steps per beat";
/// Project ▸ Advanced ▸ Panning law (event 23; spec: ui/settings-choices.md "Project", audio/gain-laws.md "Panning
/// law: Triangular"): FL's choices and their values.
pub const PANNING_LAW: &str = "Panning law";
pub const PANNING_LAWS: [(&str, u8); 2] = [("Circular", 0), ("Triangular", 2)];
/// The Project page's combos that work (their menus: `App::audio_menu`).
pub const PROJECT_COMBOS: [&str; 5] = [TIMEBASE, SET_AS, NUMERATOR, DENOMINATOR, PANNING_LAW];
/// The value boxes that work, with their ranges (the mouse wheel changes them: `App::settings_number`).
pub const LIVE_NUMBERS: [(&str, u16, u16); 2] = [(BEATS_PER_BAR, 1, 32), (STEPS_PER_BEAT, 1, 16)];

/// The range of the working value box labelled `label` (`LIVE_NUMBERS`, and the value boxes declared in
/// `crate::prefs`).
pub fn number_range(label: &str) -> Option<(u16, u16)> {
    LIVE_NUMBERS
        .iter()
        .find(|n| n.0 == label)
        .map(|n| (n.1, n.2))
        .or_else(|| crate::prefs::find_number(label).map(|n| (n.min, n.max)))
}

/// Project ▸ Advanced: "play truncated notes" (event 30; spec: audio/song-structure.md "Play truncated notes").
pub const TRUNCATED_CHECK: &str = "Play truncated notes in clips";
/// Project ▸ Playlist: "Automatic crossfades" (event 44; spec: ui/settings-choices.md "Project"). Its neighbour,
/// "Enable automatic crossfades in new projects", is a program setting (`prefs::AUTO_CROSSFADES_NEW`).
pub const CROSSFADES_CHECK: &str = "Automatic crossfades";
/// Info: "Show info on opening" (event 10) and the button that zeroes the time spent (event 237; spec:
/// ui/settings-choices.md "Info", flp/events/project-info.md).
pub const SHOW_INFO_CHECK: &str = "Show info on opening";
/// Theme ▸ Options: the applied theme's `OverrideClips` (`App::toggle_theme_option`; spec: ui/settings-choices.md
/// "Light mode and clip note colours"). There is no Light mode option (removed 2026-10-18; themes draw as with it on).
pub const NOTE_COLORS_CHECK: &str = "Audio and automation clips use note colors";
/// Theme: save the applied theme under a name, undo / redo theme changes, and the readability warning's fix
/// (`crate::theme_library`).
pub const SAVE_PRESET: &str = "Save preset...";
pub const THEME_UNDO: &str = "Undo";
pub const THEME_REDO: &str = "Redo";
pub const FIX_TEXT: &str = "Fix text";
pub const RESET_WORK_TIME: &str = "Reset time spent on project";
/// General ▸ Input: opens the Manage shortcuts window (`App::open_shortcuts`).
pub const MANAGE_SHORTCUTS: &str = "Manage shortcuts";

/// General ▸ Miscellaneous: FILE ▸ New's template; its tree is found at run time (`crate::templates`).
pub const DEFAULT_TEMPLATE: &str = "Default template";

/// Whether the combo labelled `label` works (opens a menu of choices).
fn live_combo(label: &str) -> bool {
    LIVE_COMBOS.contains(&label)
        || PROJECT_COMBOS.contains(&label)
        || label == DEFAULT_TEMPLATE
        || crate::editor_settings::is_combo(label)
}

/// A buffer length as the Audio page shows it: frames and milliseconds at `rate`.
pub fn buffer_text(frames: u32, rate: u32) -> String {
    format!(
        "{frames} frames ({:.1} ms)",
        f64::from(frames) * 1000.0 / f64::from(rate.max(1))
    )
}

/// Plugin table rows shown at once (sized so Search folders, Scanning, Filter pills, Table, Find & Inspector fit cleanly).
pub const TABLE_ROWS: usize = 8;
pub const TABLE_ROW_H: f32 = 17.0;

/// Total height reserved for the Plugin Manager table + filter pills + search + inspector card.
pub fn plugin_table_h() -> f32 {
    30.0 + (4.0 + 18.0 + TABLE_ROW_H * TABLE_ROWS as f32 + 2.0) + 30.0 + 118.0
}
/// Table columns: x from the table's left edge, width.
const COLS: [(f32, f32); 8] = [
    (0.0, 20.0),
    (20.0, 38.0),
    (58.0, 152.0),
    (210.0, 50.0),
    (260.0, 68.0),
    (328.0, 112.0),
    (440.0, 66.0),
    (506.0, 80.0),
];

pub const W: f32 = 820.0;
pub const MIN_W: f32 = 520.0;
pub const MIN_H: f32 = 360.0;
pub const SIDEBAR_W: f32 = 176.0;
pub const HEADER_H: f32 = 46.0;
const LABEL: Font = Font::new(13);
const TABS_B: f32 = HEADER_H;

/// Responsive sidebar width for a Settings window `win_w` px wide.
pub(super) fn sidebar_w(win_w: f32) -> f32 {
    if win_w >= 680.0 {
        SIDEBAR_W
    } else {
        (win_w * 0.24).clamp(124.0, SIDEBAR_W).round()
    }
}

/// Content card `(x, width)` inside a Settings window `r`, leaving symmetric padding and scrollbar clearance.
pub(super) fn card_geom(r: Rect) -> (f32, f32) {
    let sw = sidebar_w(r.w);
    let pad = if r.w >= 680.0 { 18.0 } else { 12.0 };
    let gx = r.x + sw + pad;
    let gw = (r.w - sw - pad * 2.0 - 4.0).max(220.0);
    (gx, gw)
}

/// Number of theme preview tiles per row that fit inside a `gw`-wide card.
pub(super) fn tiles_per_row(gw: f32) -> usize {
    (((gw - 16.0) / TILE_PITCH_X).floor() as usize).clamp(1, 8)
}

/// The title bar's height: the band above the content pane, which drags the window.
pub const CAPTION_H: f32 = HEADER_H;
/// How much of the title bar stays on the screen when the window is dragged aside.
const KEEP_ON_SCREEN: f32 = 120.0;

/// The window rect: resizable via edges/corners (`SettingsUi::size`), centred by default, and always
/// clamped cleanly to the current main window so controls never get lost on smaller screens.
pub fn rect(s: &State) -> Rect {
    let (sw, sh) = s.screen;
    let max_w = (sw - 16.0).max(320.0);
    let max_h = (sh - 20.0).max(200.0);
    let min_w = MIN_W.min(max_w);
    let min_h = MIN_H.min(max_h);
    let (pref_w, pref_h) = s.settings.size.unwrap_or((W, 900.0));
    let w = pref_w.clamp(min_w, max_w).round();
    let h = pref_h.clamp(min_h, max_h).round();
    let default_y = 70.0_f32.min(sh - h - 10.0).max(0.0);
    let (x, y) = match s.settings.at {
        Some((x, y)) => (
            x.min(sw - KEEP_ON_SCREEN.min(w))
                .max(KEEP_ON_SCREEN.min(w) - w)
                .round(),
            y.min(sh - CAPTION_H).max(0.0).round(),
        ),
        None => (((sw - w) / 2.0).max(0.0).round(), default_y.round()),
    };
    Rect::new(x, y, w, h)
}

/// One control row. Labels double as keys (unique per page).
pub enum Row {
    /// Check: label, default.
    Check(&'static str, bool),
    /// Two checks side by side (second at x 340).
    Check2(&'static str, bool, &'static str, bool),
    /// Disabled check (drawn dim). No page has one at the moment.
    #[allow(dead_code)]
    Off(&'static str, bool),
    /// Combo box: value, box width, label to its right.
    Combo(String, f32, &'static str),
    /// Red value box: value, label to its right.
    Value(String, &'static str),
    /// Label + red value box on the right side of the panel.
    ValueR(&'static str, String),
    /// Buttons in a row: (label, width).
    Buttons(Vec<(&'static str, f32)>),
    /// Slider: label, 0..1.
    Slider(&'static str, f32),
    /// List: column (title, x), rows of cells, visible rows.
    List(Vec<(&'static str, f32)>, Vec<Vec<String>>, usize),
    /// Plain text line (dim = small grey).
    Text(String, bool),
    /// Large text (About page).
    Big(String),
    /// Settings > Theme tiles with rendered previews (`theme_preview`): which list, the names, the chosen one.
    Tiles(TileList, Vec<String>, usize),
    /// Theme adjustment knobs and colour circles.
    ThemeKnobs,
    /// Editable sample colour map.
    WaveGradient,
    /// The fixed bass, mid and treble colours used by Multiband.
    WaveBands,
    /// Theme: the applied theme's text is hard to read; a Fix text button (`crate::theme_library`).
    ThemeWarn,
    Gap(f32),
    /// Two controls on one line: left one, right one (right-hand column at x 304).
    Pair(Box<Row>, Box<Row>),
    /// A display that belongs to a feature not available yet (name for the hint): drawn greyed out.
    Dim(&'static str, Box<Row>),
    /// Plugin search folders: (path, tag, searched, added by the user).
    Folders(Vec<(String, &'static str, bool, bool)>),
    /// File ▸ Browser extra search folders (reads `State::browser_folders`, `crate::search_folders`): the rows shown.
    SearchFolders(usize),
    /// The preferred-format switch.
    Prefer(Prefer),
    /// Live background scan progress bar and current file indicator.
    ScanProgress,
    /// The plugin table with its filter pills, count, Find box, and selected-plugin inspector.
    Table,
    /// An Info text box: field, width (0 = to the panel's right edge). The Genre box has a ▸ after it.
    Edit(InfoField, f32),
    /// The Info page's footer: small grey lines at the left, the Reset working time button at the bottom right.
    InfoFooter(Vec<String>),
    /// General ▸ Display's PPI ruler (`crate::ppi`, `ppi_ruler`).
    Ppi,
    /// Project ▸ Data folder's Rename button, folder button and path (`super::data_folder`).
    DataFolder,
    /// File ▸ FL Studio factory content folder's Reset button, folder button and path (`super::factory_folder`).
    FactoryFolder,
    /// A row of Settings > MIDI drawn by `super::midi_page`.
    Midi(super::midi_page::MRow),
    /// ASIO logo notice on Windows.
    AsioLogo,
    /// Inline shortcut editor row (`shortcuts::ROWS` index).
    ShortcutItem(usize),
    /// Read-only keyboard shortcut reference row: `(action description, key chord)`.
    ShortcutRef(&'static str, &'static str),
    Binding(crate::shortcuts::bindings::Slot, String),
    BindingConflict,
    /// Responsive live-editable debug table for smooth & animation parameters (`crate::motion::TUNING_PARAMS`).
    MotionTuning,
}

/// The tile list of Settings > Theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TileList {
    /// The themes.
    Themes,
}

/// Theme tiles, five to a row: size, pitch, the preview's height (the miniature's shape) and the name strip under it.
const TILE_W: f32 = 110.0;
const TILE_PREVIEW_H: f32 =
    ((TILE_W - 4.0) * super::theme_preview::H / super::theme_preview::W) as i32 as f32;
const TILE_NAME_H: f32 = 18.0;
const TILE_H: f32 = TILE_PREVIEW_H + TILE_NAME_H + 4.0;
const TILE_PITCH_X: f32 = TILE_W + 8.0;
const TILE_PITCH_Y: f32 = TILE_H + 6.0;

pub struct Group {
    pub title: &'static str,
    pub note: &'static str,
    pub scope: Scope,
    /// Has a fold chevron; `closed` = folded by default.
    pub fold: bool,
    pub closed: bool,
    pub rows: Vec<Row>,
}

// Dimensions shared by row layout and control rendering.
const FOOTER_LINE_H: f32 = 16.0;
const ASIO_LOGO_H: f32 = 40.0;
const COMMENT_LINES: usize = 24;
const COMMENT_LINE_H: f32 = 17.0;
const SF_ROW_H: f32 = 17.0;

mod layout;
mod pages;
mod paint;
mod rows;
mod widgets;

pub use layout::{content_h, page_h, scroll_to_group};
use layout::{group_h, group_open, row_h};
pub use pages::{matching_groups, page, panning_text};
use pages::txt;
pub use paint::paint;
use paint::pie;
pub use rows::asio_logo;
use rows::paint_row;
pub use widgets::{thick_lines_live, wrap};
pub(super) use widgets::{grey, led, value_red};
use widgets::{
    check, check_greyed, folders, info_box, ppi_ruler, prefer, search_folders, slider_track, table,
};

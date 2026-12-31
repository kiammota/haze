// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

const FILE: &[Item] = &[
    it("New", "").on(),
    it("New from template", "")
        .sub()
        .cmd(MenuCmd::Sub(Sub::Templates)),
    it("Open...", "Ctrl+O").on(),
    SEP,
    it("Save", "Ctrl+S").on(),
    it("Save as...", "Shift+Ctrl+S").on(),
    it("Save as Self-contained Project", "")
        .on()
        .cmd(MenuCmd::SaveSelfContained),
    it("Save new version", "Ctrl+N").on(),
    it("Save to new project folder...", "")
        .on()
        .cmd(MenuCmd::SaveToNewFolder),
    it("Save as template...", "")
        .on()
        .cmd(MenuCmd::SaveAsTemplate),
    it(DELETE_UNUSED_LABEL, "").on().cmd(MenuCmd::DeleteUnused),
    SEP,
    it("Import", "").sub().cmd(MenuCmd::Sub(Sub::Import)),
    it("Export audio...", "Ctrl+R").on(),
    it("Export MP3...", "Shift+Ctrl+R").on(),
    it("Export MIDI...", "Shift+Ctrl+M").on(),
    it("Export all playlist track groups...", "")
        .on()
        .cmd(MenuCmd::ExportGroups),
    it(EXPORT_ZIP_LABEL, "").on().cmd(MenuCmd::ExportZip),
    SEP,
    it("Restore backup...", "").on().cmd(MenuCmd::RestoreBackup),
    SEP,
    it("Settings...", "Ctrl+,").cmd(MenuCmd::Settings(crate::views::settings::GENERAL)),
    it("Audio settings...", "").cmd(MenuCmd::Settings(crate::views::settings::AUDIO)),
    it("MIDI settings...", "F10").cmd(MenuCmd::Settings(crate::views::settings::MIDI)),
    SEP,
    it("Exit", "").on(),
];

/// History, transport/recording switches, clipboard, MIDI capture, and Command Palette.
const EDIT: &[Item] = &[
    it("Undo", "Ctrl+Z").cmd(MenuCmd::Undo),
    it("Redo", "Ctrl+Alt+Z").cmd(MenuCmd::Redo),
    SEP,
    it("Command palette...", "Ctrl+Shift+P")
        .on()
        .cmd(MenuCmd::CommandPalette),
    head("Transport & Recording"),
    it(METRONOME_LABEL, "Ctrl+M")
        .on()
        .tick()
        .cmd(MenuCmd::Metronome),
    it("Typing keyboard to piano", "Ctrl+T")
        .on()
        .tick()
        .cmd(MenuCmd::Typing),
    it(STEP_EDIT_LABEL, "Ctrl+E")
        .on()
        .tick()
        .cmd(MenuCmd::StepEdit),
    it(PRECOUNT_LABEL, "Ctrl+P")
        .on()
        .tick()
        .cmd(MenuCmd::Record(crate::record::Opt::Precount)),
    it(WAIT_LABEL, "Ctrl+I")
        .on()
        .tick()
        .cmd(MenuCmd::Record(crate::record::Opt::Wait)),
    it(BLEND_LABEL, "Ctrl+B")
        .on()
        .tick()
        .cmd(MenuCmd::Record(crate::record::Opt::Blend)),
    it(LOOP_LABEL, "")
        .on()
        .tick()
        .cmd(MenuCmd::Record(crate::record::Opt::Loop)),
    it(AUTOSCROLL_LABEL, "")
        .on()
        .tick()
        .cmd(MenuCmd::Autoscroll),
    it(GROUPS_LABEL, "Shift+Alt+G")
        .on()
        .tick()
        .cmd(MenuCmd::Groups),
    it(MULTILINK_LABEL, "Ctrl+J")
        .on()
        .tick()
        .cmd(MenuCmd::Multilink),
    head("Clipboard & Capture"),
    it(SAVE_AUDIO_CLIP_LABEL, "")
        .on()
        .cmd(MenuCmd::SaveAudioClip),
    it(SAVE_MIDI_CLIP_LABEL, "").on().cmd(MenuCmd::SaveMidiClip),
    it(ONE_CLICK_LABEL, "")
        .sub()
        .cmd(MenuCmd::Sub(Sub::OneClick)),
    it(DUMP_LOG_LABEL, "").sub().cmd(MenuCmd::Sub(Sub::DumpLog)),
    it(CLEAR_LOG_LABEL, "").on().cmd(MenuCmd::ClearLog),
    it("Cancel recording", "")
        .on()
        .cmd(MenuCmd::CancelRecording),
    it("Stop sound", "Ctrl+H").on().cmd(MenuCmd::StopSound),
];

const VIEW_WINDOWS: &[Item] = &[
    head("Windows"),
    it("Arranger", "F5")
        .on()
        .tick()
        .cmd(MenuCmd::Window(Win::Playlist)),
    it("Piano roll", "F7")
        .on()
        .tick()
        .cmd(MenuCmd::Window(Win::PianoRoll)),
    it("Channel rack", "F6")
        .on()
        .tick()
        .cmd(MenuCmd::Window(Win::ChannelRack)),
    it("Mixer", "F9")
        .on()
        .tick()
        .cmd(MenuCmd::Window(Win::Mixer)),
    it("Browser", "Alt+F8")
        .on()
        .tick()
        .cmd(MenuCmd::Window(Win::Browser)),
    it("Clip palette", "Ctrl+F8").on().cmd(MenuCmd::ClipPalette),
    it("Plugin palette", "F8").on().cmd(MenuCmd::PluginPalette),
    it("Tap tempo", "Ctrl+F5")
        .tick()
        .cmd(MenuCmd::Window(Win::Tapper)),
    it("Touch controller", "Alt+F7")
        .tick()
        .cmd(MenuCmd::Window(Win::Touch)),
    it("Plugin performance monitor", "").cmd(MenuCmd::Window(Win::Perf)),
    it("Script output", ""),
    it("Debugging log", "").cmd(MenuCmd::Settings(crate::views::settings::DEBUG)),
];

const VIEW_LAYOUT: &[Item] = &[
    head("Layout"),
    it("Toolbars", "").sub().cmd(MenuCmd::Sub(Sub::Toolbars)),
    it("Arrange windows", "")
        .sub()
        .cmd(MenuCmd::Sub(Sub::Arrange)),
    it("Background", "")
        .sub()
        .cmd(MenuCmd::Sub(Sub::Background)),
    it("Appearance & theme settings...", "").cmd(MenuCmd::Settings(crate::views::settings::THEME)),
    it(ALIGN_LABEL, "Shift+F12").on().cmd(MenuCmd::AlignEditors),
    it(INTO_WORKSPACE_LABEL, "")
        .on()
        .cmd(MenuCmd::IntoWorkspace),
    it("Close all windows", "F12")
        .on()
        .cmd(MenuCmd::CloseAll(crate::app::CloseAll::All)),
    it("Close all plugin windows", "Alt+F12")
        .on()
        .cmd(MenuCmd::CloseAll(crate::app::CloseAll::Plugins)),
    it("Close all unfocused windows", "Ctrl+F12")
        .on()
        .cmd(MenuCmd::CloseAll(crate::app::CloseAll::Unfocused)),
    head("Browser"),
    it("Browser find...", "Ctrl+F").cmd(MenuCmd::Jump(crate::browser::Jump::Find)),
    it("Undo history", "").cmd(MenuCmd::Jump(crate::browser::Jump::Section("History"))),
    it("Patterns", "").cmd(MenuCmd::Jump(crate::browser::Jump::Section("Patterns"))),
    it("Instruments in use", "").cmd(MenuCmd::Jump(crate::browser::Jump::Section("Generators"))),
    it("Effects in use", "").cmd(MenuCmd::Jump(crate::browser::Jump::Section("Effects"))),
    it("Remote control", "").cmd(MenuCmd::Jump(crate::browser::Jump::Section(
        crate::views::browser::REMOTE_CONTROL,
    ))),
    it("Plugin library", "Shift+F8").cmd(MenuCmd::Jump(crate::browser::Jump::PluginDb)),
];

/// The pattern list column is built from the project; this is its placeholder (never drawn).
const PAT_LIST: &[Item] = &[];
pub(super) const PAT_CMDS: &[Item] = &[
    it("New pattern", "").on().cmd(MenuCmd::NewPattern),
    it("New empty pattern...", "Shift+F4")
        .on()
        .cmd(MenuCmd::Pattern(crate::patterns::Cmd::FindFirst)),
    it("Next empty pattern...", "F4")
        .on()
        .cmd(MenuCmd::Pattern(crate::patterns::Cmd::FindNext)),
    it("Next empty pattern (unnamed)", "Ctrl+F4")
        .on()
        .cmd(MenuCmd::Pattern(crate::patterns::Cmd::FindNextNoName)),
    SEP,
    it("Select in arranger", "")
        .on()
        .cmd(MenuCmd::Pattern(crate::patterns::Cmd::SelectInPlaylist)),
    it("Rename and colour...", "F2")
        .on()
        .cmd(MenuCmd::Pattern(crate::patterns::Cmd::Rename)),
    it("Change color...", "")
        .on()
        .cmd(MenuCmd::Pattern(crate::patterns::Cmd::ChangeColor)),
    it("Random color", "")
        .on()
        .cmd(MenuCmd::Pattern(crate::patterns::Cmd::RandomColor)),
    it("Open in project browser", "Shift+Alt+P")
        .on()
        .cmd(MenuCmd::Pattern(crate::patterns::Cmd::OpenInBrowser)),
    it("Set time signature...", "")
        .on()
        .cmd(MenuCmd::Pattern(crate::patterns::Cmd::TimeSignature)),
    it("Transpose...", "")
        .on()
        .cmd(MenuCmd::Pattern(crate::patterns::Cmd::Transpose)),
    SEP,
    it("Insert one", "Shift+Ctrl+Ins")
        .on()
        .cmd(MenuCmd::Pattern(crate::patterns::Cmd::InsertOne)),
    it("Clone", "Shift+Ctrl+C")
        .on()
        .cmd(MenuCmd::Pattern(crate::patterns::Cmd::Clone)),
    it("Delete", "Shift+Ctrl+Del")
        .on()
        .cmd(MenuCmd::Pattern(crate::patterns::Cmd::Delete)),
    SEP,
    it("Move up", "Shift+Ctrl+Up")
        .on()
        .cmd(MenuCmd::Pattern(crate::patterns::Cmd::MoveUp)),
    it("Move down", "Shift+Ctrl+Down")
        .on()
        .cmd(MenuCmd::Pattern(crate::patterns::Cmd::MoveDown)),
    SEP,
    it("Split by instrument", "")
        .on()
        .cmd(MenuCmd::Pattern(crate::patterns::Cmd::SplitByChannel)),
    // Spec: ui/pattern-render.md.
    it("Render to audio clip", "")
        .on()
        .cmd(MenuCmd::Pattern(crate::patterns::Cmd::QuickRender)),
    it("Render as audio clip...", "")
        .on()
        .cmd(MenuCmd::Pattern(crate::patterns::Cmd::RenderAsClip)),
    it("Render and replace...", "")
        .on()
        .cmd(MenuCmd::Pattern(crate::patterns::Cmd::RenderReplace)),
];

const PROJECT_TOOLS: &[Item] = &[
    head("Project"),
    it("Project general settings", "").cmd(MenuCmd::Settings(crate::views::settings::PROJECT)),
    it("Project info", "F11").cmd(MenuCmd::Settings(crate::views::settings::INFO)),
    it("Chord progression tool...", "")
        .on()
        .cmd(MenuCmd::Chords),
    it("Control builder", ""),
    head("Clean-up & Clips"),
    it("Set up for live performance", "")
        .on()
        .cmd(MenuCmd::PrepPerformance),
    it(crate::lemon_midi_out::PREP_LABEL, "")
        .on()
        .cmd(MenuCmd::PrepMidiExport),
    it("Select unused instruments", "")
        .on()
        .cmd(MenuCmd::SelectUnused),
    it("Remove unused audio clips", "")
        .on()
        .cmd(MenuCmd::PurgeClips),
    it(crate::mixer::AUTO_BYPASS_ALL_LABEL, "")
        .on()
        .cmd(MenuCmd::AutoBypassAll),
    it(CLIPS_ALL_LABEL, "")
        .sub()
        .cmd(MenuCmd::Sub(Sub::ClipsAll)),
    it(CLIPS_SEL_LABEL, "")
        .sub()
        .cmd(MenuCmd::Sub(Sub::ClipsSel)),
    it("Lock all tracks to their clips", "")
        .on()
        .cmd(MenuCmd::LockClips(true)),
    it("Unlock all tracks from their clips", "")
        .on()
        .cmd(MenuCmd::LockClips(false)),
    it("Reset empty tracks", "")
        .on()
        .cmd(MenuCmd::ResetEmptyTracks),
    it(REMOVE_HAZE_WAVES_LABEL, "")
        .on()
        .cmd(MenuCmd::RemoveTeslas),
    it(DELETE_UNUSED_LABEL, "").on().cmd(MenuCmd::DeleteUnused),
    it(DECLICK_LABEL, "").sub().cmd(MenuCmd::Sub(Sub::Declick)),
    head(LOGGER_HEAD),
    it(LOGGER_ON_LABEL, "").on().tick().cmd(MenuCmd::AudioLog),
    it(LOGGER_SETTINGS_LABEL, "")
        .sub()
        .cmd(MenuCmd::Sub(Sub::AudioLog)),
    it(LOGGER_DUMP_LABEL, "").on().cmd(MenuCmd::DumpAudioLog),
    head("MIDI Routing"),
    it("Enable MIDI remote control", "")
        .on()
        .tick()
        .cmd(MenuCmd::Midi(crate::midi_cfg::Switch::Remote)),
    it("Enable MIDI output", "")
        .on()
        .tick()
        .cmd(MenuCmd::Midi(crate::midi_cfg::Switch::Output)),
    it("Enable MIDI master sync", "")
        .on()
        .tick()
        .cmd(MenuCmd::Midi(crate::midi_cfg::Switch::MasterSync)),
];

const PLUGINS_ADD: &[Item] = &[
    head("Add Channel"),
    it("More plugins...", "").on().cmd(MenuCmd::MorePlugins),
    it("Sampler", "").on().cmd(MenuCmd::Sampler),
    it(crate::lemon_midi_out::LEMON_MIDI_OUT, "")
        .on()
        .cmd(MenuCmd::MidiOut),
    it("Audio clip", "").on().cmd(MenuCmd::AudioClip),
    it("Automation clip", "").on().cmd(MenuCmd::AutomationClip),
    it("Layer", "").on().cmd(MenuCmd::Layer),
    head("Menu Layout"),
    // The plugin menus' display mode (spec: ui/plugin-menu.md §2-3; `mark_of` puts the dot).
    it("Categories", "")
        .radio(true)
        .on()
        .cmd(MenuCmd::View(crate::plugin_db::MenuView::Categories)),
    it("Simple", "")
        .radio(false)
        .on()
        .cmd(MenuCmd::View(crate::plugin_db::MenuView::Simple)),
    it("By vendor", "")
        .radio(false)
        .on()
        .cmd(MenuCmd::View(crate::plugin_db::MenuView::Vendor)),
];

const PLUGINS_MANAGE: &[Item] = &[
    head("Effects & Library"),
    it("Effect", "").sub().cmd(MenuCmd::Sub(Sub::Effect)),
    it("Plugin palette", "F8").on().cmd(MenuCmd::PluginPalette),
    it("Browse plugin library", "").cmd(MenuCmd::Jump(crate::browser::Jump::PluginDb)),
    it("Browse all installed plugins", "").cmd(MenuCmd::Jump(crate::browser::Jump::Installed)),
    it("Browse presets", "").cmd(MenuCmd::Jump(crate::browser::Jump::Presets)),
    head("Plugin Manager"),
    it("Manage plugins...", "").cmd(MenuCmd::Settings(crate::views::settings::PLUGINS)),
    it("Install plugin...", "").on().cmd(MenuCmd::InstallPlugin),
    it("Rescan plugins (fast)", "").on().cmd(MenuCmd::Rescan),
    it("Rescan all plugins", "").on().cmd(MenuCmd::RescanAll),
    head("Windows & Parameters"),
    it(EDITORS_LABEL, "").sub().cmd(MenuCmd::Sub(Sub::Editors)),
    it(KEY_FOCUS_LABEL, "")
        .sub()
        .cmd(MenuCmd::Sub(Sub::KeyFocus)),
    it("Automation for the most recent parameter", "")
        .cmd(MenuCmd::Params(crate::params::MenuEntry::Automation)),
    it("Most recent", "")
        .sub()
        .cmd(MenuCmd::Params(crate::params::MenuEntry::Last)),
    it("Second most recent", "")
        .sub()
        .cmd(MenuCmd::Params(crate::params::MenuEntry::NextToLast)),
];

const HELP: &[Item] = &[
    it("Command palette...", "Ctrl+Shift+P")
        .on()
        .cmd(MenuCmd::CommandPalette),
    it("Help index", "")
        .on()
        .cmd(MenuCmd::Web(crate::help_links::HELP_INDEX_URL)),
    it("Tutorials", "").sub().cmd(MenuCmd::Sub(Sub::Tutorials)),
    it("Keyboard shortcuts", "")
        .on()
        .cmd(MenuCmd::Web(crate::help_links::SHORTCUTS_URL)),
    it("Shortcut settings...", "")
        .on()
        .cmd(MenuCmd::OpenShortcuts),
    head("Support"),
    it("Troubleshooting", "")
        .on()
        .cmd(MenuCmd::Web(crate::help_links::TROUBLESHOOTING_URL)),
    it("Report a bug", "")
        .on()
        .cmd(MenuCmd::Web(crate::help_links::REPORT_BUG_URL)),
    it("Diagnostics", "").on().cmd(MenuCmd::Diagnostics),
    it("What's new", "")
        .on()
        .cmd(MenuCmd::Web(crate::help_links::WHATS_NEW_URL)),
    it("Check for updates", "").on().cmd(MenuCmd::CheckUpdates),
    SEP,
    it("Haze website", "")
        .on()
        .cmd(MenuCmd::Web(crate::help_links::WEBSITE_URL)),
    it("About...", "").cmd(MenuCmd::Settings(crate::views::settings::ABOUT)),
];

pub const MENUS: &[Menu] = &[
    Menu {
        title: "File",
        cols: &[(232.0, FILE)],
    },
    Menu {
        title: "Edit",
        cols: &[(242.0, EDIT)],
    },
    Menu {
        title: "View",
        cols: &[(220.0, VIEW_WINDOWS), (240.0, VIEW_LAYOUT)],
    },
    Menu {
        title: "Project",
        cols: &[(88.0, PAT_LIST), (248.0, PAT_CMDS), (254.0, PROJECT_TOOLS)],
    },
    Menu {
        title: "Plugins",
        cols: &[(192.0, PLUGINS_ADD), (276.0, PLUGINS_MANAGE)],
    },
    Menu {
        title: "Help",
        cols: &[(220.0, HELP)],
    },
];

/// Flat item `i` of `menu` (columns in order; the pattern list column has no items).
pub fn item_at(menu: usize, i: usize) -> Option<&'static Item> {
    MENUS
        .get(menu)?
        .cols
        .iter()
        .flat_map(|(_, items)| items.iter())
        .nth(i)
}

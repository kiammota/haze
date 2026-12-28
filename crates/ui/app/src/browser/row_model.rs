// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Browser rows, roots and options shared by the view and interactions.

use std::path::PathBuf;

use crate::app::State;
use crate::icons::Icon;

/// Category colour indices (`cat_color`); 255 = folder.
pub(crate) const FOLDER: u8 = 255;
/// Category index of files in dropped folders (text colour, spec §6).
pub(crate) const FILE: u8 = 254;
/// Height of the info panel above the footer (spec §6).
pub const INFO_H: f32 = 84.0;

/// (label, icon, category colour index). Only the roots with content: FL's other disk-folder roots (Recent files,
/// Channel presets, Packs...) are left out until Haze has content for them (owner decision); dropped folders
/// follow these. Plugin presets: the preset store, user and factory (spec: plugins/presets.md "Browser").
/// Channel presets: the channel state files (`crate::channel_states`; empty until one is saved). My projects: the user's
/// projects folder, as FL lists its own (`save_form::default_root`, where the Save as and New project forms put them
/// and the backups go; empty until a project is saved there).
pub(super) const ROOTS: &[(&str, Icon, u8)] = &[
    ("Current project", Icon::Page, 0),
    ("Plugin library", Icon::Speaker, 1),
    (PLUGIN_PRESETS, Icon::FilePreset, 1),
    (CHANNEL_PRESETS, Icon::FilePreset, 1),
    (MY_PROJECTS, Icon::Folder, FOLDER),
    (HAZE_KITS, Icon::Wave, FOLDER),
];
pub const PLUGIN_PRESETS: &str = "Plugin presets";
pub const CHANNEL_PRESETS: &str = "Channel presets";
pub const MY_PROJECTS: &str = "My projects";
pub const HAZE_KITS: &str = "Haze Kits Essentials";

/// Tree key of the All tab's Channel presets root.
pub fn channel_presets_key() -> String {
    format!("0:{CHANNEL_PRESETS}")
}

/// Tree key of the All tab's Plugin presets root; a plugin's node is `<this>/<plugin folder name>`.
pub fn presets_key() -> String {
    format!("0:{PLUGIN_PRESETS}")
}

/// The "Current project" tree's sections, in screenshot order (spec §2), without the one nothing is tracked in yet
/// (Remote control). History: the undo history (spec: ui/settings-choices.md "Undo history: the four checks
/// (2026-10-16)"). Initialized controls: the project's initial values, shown only while there are some (spec:
/// ui/settings-choices.md "Advanced: Initialize controls automatically"). Project data: the project's data folder, opened
/// like a folder, shown only while the project has one (spec: ui/data-folder.md §3).
pub(super) const PROJECT: &[(&str, Icon)] = &[
    ("History", Icon::Undo),
    ("Patterns", Icon::Note),
    ("Effects", Icon::Speaker),
    ("Generators", Icon::Plug),
    (REMOTE_CONTROL, Icon::MidiControl),
    (INITIALIZED_CONTROLS, Icon::Slide),
    (PROJECT_DATA, Icon::Folder),
    ("Samples", Icon::Wave),
];
pub const INITIALIZED_CONTROLS: &str = "Controls with a start value";
/// The controller links, one row each (`crate::remote_ui::label`); VIEW > Remote control opens it.
pub const REMOTE_CONTROL: &str = "Remote control";
pub const PROJECT_DATA: &str = "Project data";

/// The Current project, Plugin database and Favorites tabs (spec §1).
pub const PROJECT_TAB: usize = 1;
pub const PLUGIN_TAB: usize = 2;
pub const FAV_TAB: usize = 3;

/// The Plugin database's section listing every plugin by format (spec §2).
pub const INSTALLED: &str = "Installed";
/// The format folder of the plugins built into Haze, under Installed.
pub const BUILT_IN: &str = "Built-in";

/// Tree key of the Current project tab's root.
pub fn project_root() -> String {
    format!("{PROJECT_TAB}:{}", ROOTS[0].0)
}

/// The Current project tree's sections, in order.
pub fn sections() -> impl Iterator<Item = &'static str> {
    PROJECT.iter().map(|&(l, _)| l)
}

/// Tree key of section `name` of the Current project tab; `None` for a section the tree does not list.
pub fn section_key(name: &str) -> Option<String> {
    sections().any(|l| l == name).then(|| format!("{}/{name}", project_root()))
}

/// What a row stands for; everything but `None`, `File` and `History` can be dragged (spec §3).
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    None,
    /// 1-based pattern number.
    Pattern(u16),
    /// Rack row.
    Channel(usize),
    /// Sample file path.
    Sample(String),
    /// A generator (index into `Plugins::available`).
    Generator(usize),
    /// An effect (index into `Plugins::effects`).
    Effect(usize),
    /// A non-audio file in a dropped folder (not draggable, spec §6).
    File(String),
    /// A parameter of a hosted plugin: hosted key, parameter index (spec: plugins/plugin-parameters.md §6).
    Param(usize, usize),
    /// An entry of the undo history, 0 = "Last reset" (`History::entries`): a click goes back or forward to it; not
    /// draggable.
    History(usize),
    /// A plugin preset file (any `presets::IMPORT_EXTS` type) or factory preset path: dropped, it loads (spec:
    /// plugins/presets.md "Drag and drop").
    Preset(String),
    /// Haze's container (its Patcher, `crate::container`): dropped on a slot or channel with Shift, it wraps
    /// the plugin there; without, it puts an empty container there (spec: plugins/patcher/README.md §3.3 "Shift+drop").
    Container,
}

#[derive(Debug, Clone)]
pub struct Row {
    /// Open/closed state key (tab-qualified path).
    pub key: String,
    pub depth: u8,
    pub label: String,
    pub icon: Icon,
    pub cat: u8,
    /// `Some(open)` for an expandable row.
    pub open: Option<bool>,
    /// Drawn brighter (current pattern, opened roots).
    pub bright: bool,
    pub item: Item,
    /// Disk entry (dropped folders, spec §6): shown in the info panel.
    pub path: Option<PathBuf>,
}

/// Options-menu toggles (spec §4); `DEFAULT_OPTS` are on in a fresh browser.
pub const OPT_PARENTS: &str = "parents";
pub const OPT_EXPAND: &str = "expand";
pub const OPT_FOLDERS: &str = "folders";
pub const OPT_TOP: &str = "top";
pub const OPT_TYPE: &str = "type";
pub const OPT_TAGS: &str = "tags";
pub const OPT_INDEX: &str = "index";
pub const OPT_REINDEX: &str = "reindex";
pub const OPT_AUTOHIDE: &str = "autohide";
pub const OPT_HIDEDRAG: &str = "hidedrag";
pub const OPT_CONTRAST: &str = "contrast";
pub const OPT_PREVIEW: &str = "preview";
/// Sort files by Type, by Date (neither: by Name), and Group off (`crate::browser_pick`).
pub const OPT_SORT_TYPE: &str = "sort_type";
pub const OPT_SORT_DATE: &str = "sort_date";
pub const OPT_NOGROUP: &str = "nogroup";
pub const DEFAULT_OPTS: &[&str] = &[OPT_FOLDERS, OPT_TAGS, OPT_INDEX, OPT_REINDEX, OPT_HIDEDRAG];
/// Every toggle, in menu order (`browser.txt` keeps the ones that are on).
/// Show icons and text on tabs ▸ Icons / Text; neither is Auto.
pub const OPT_TABS_ICONS: &str = "tabicons";
pub const OPT_TABS_TEXT: &str = "tabtext";

/// Show icons and text on tabs ▸: 0 Auto (names when the tabs are wide enough for them, else icons), 1 Icons, 2 Text.
pub fn tabs_mode(s: &State) -> u8 {
    if opt(s, OPT_TABS_ICONS) {
        1
    } else if opt(s, OPT_TABS_TEXT) {
        2
    } else {
        0
    }
}

pub const ALL_OPTS: &[&str] = &[
    OPT_TABS_ICONS,
    OPT_TABS_TEXT,
    OPT_PARENTS,
    OPT_EXPAND,
    OPT_FOLDERS,
    OPT_TOP,
    OPT_TYPE,
    OPT_TAGS,
    OPT_INDEX,
    OPT_REINDEX,
    OPT_AUTOHIDE,
    OPT_HIDEDRAG,
    OPT_CONTRAST,
    OPT_PREVIEW,
    OPT_SORT_TYPE,
    OPT_SORT_DATE,
    OPT_NOGROUP,
];

pub fn opt(s: &State, k: &str) -> bool {
    s.browser_opts.contains(k)
}

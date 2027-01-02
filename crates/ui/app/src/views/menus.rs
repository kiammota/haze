// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Menu bar contents and the dropdown.
//!
//! Structure, sizes and colours follow the captured menus (spec: ui/menus.md). Product names and
//! cloud / shop entries are not reproduced; entries with no behaviour yet are greyed out: dim, never
//! highlighted, and they only answer "not available yet".
// spec: ui/menus.md, ui/main-window.md §3

use ui::{Font, Rect};

use crate::app::{Action, State, Ui, Win};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Item,
    /// Section header row (not clickable).
    Head,
    Sep,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mark {
    None,
    Check(bool),
    Radio(bool),
}

/// What a menu entry does. `App::menu_item` and the menus' own logic (what works, what is ticked, which ▸ entries open
/// a submenu) read it, never the label, so a label can change alone (the naming pass renamed most of them).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MenuCmd {
    /// Nothing yet (greyed out), a heading or separator, or an entry dispatched by its place (FILE's first entries,
    /// About: `FILE_NEW`, ...).
    None,
    SaveToNewFolder,
    SaveSelfContained,
    SaveAsTemplate,
    DeleteUnused,
    ExportZip,
    /// FILE ▸ Export all playlist track groups... (`crate::group_export`).
    ExportGroups,
    RestoreBackup,
    Undo,
    Redo,
    MorePlugins,
    Sampler,
    /// ADD ▸ MIDI Out: a Lemon MIDI Out channel (spec: plugins/midi-out.md §6.2).
    MidiOut,
    AudioClip,
    AutomationClip,
    Layer,
    /// ADD's display modes of the plugin menus.
    View(crate::plugin_db::MenuView),
    PluginPalette,
    ClipPalette,
    Rescan,
    RescanAll,
    InstallPlugin,
    /// ADD > Pattern: a new empty pattern.
    NewPattern,
    Pattern(crate::patterns::Cmd),
    CommandPalette,
    OpenShortcuts,
    /// VIEW's window entries: toggle the window.
    Window(Win),
    CloseAll(crate::app::CloseAll),
    IntoWorkspace,
    /// VIEW > Align all channel editors.
    AlignEditors,
    /// TOOLS > Save MIDI clipboard to browser.
    SaveMidiClip,
    /// TOOLS > Save audio clipboard to browser (`crate::audio_clipboard`).
    SaveAudioClip,
    /// HELP > Diagnostics (`crate::diagnostics`).
    Diagnostics,
    /// HELP > Check for updates (`crate::update`).
    CheckUpdates,
    /// HELP's entries that open a page in the web browser (`crate::help_links`).
    Web(&'static str),
    /// The menu bar's ways into the browser.
    Jump(crate::browser::Jump),
    /// A settings tab.
    Settings(usize),
    Midi(crate::midi_cfg::Switch),
    Typing,
    Metronome,
    Record(crate::record::Opt),
    StepEdit,
    Autoscroll,
    Groups,
    Multilink,
    ClearLog,
    /// TOOLS > Retro audio capture: Enabled, and Open capture in audio editor.
    AudioLog,
    DumpAudioLog,
    /// The last tweaked parameters' entries.
    Params(crate::params::MenuEntry),
    StopSound,
    CancelRecording,
    SelectUnused,
    PurgeClips,
    /// TOOLS ▸ Switch auto-bypass for all plugins (`crate::mixer::MCmd::AutoBypassAll`).
    AutoBypassAll,
    ResetEmptyTracks,
    /// TOOLS ▸ Set up for live performance: Prepare for performance mode (spec: ui/performance-mode.md §1).
    PrepPerformance,
    /// TOOLS ▸ Set up for MIDI export: every instrument channel becomes a MIDI Out channel (spec: plugins/midi-out.md
    /// §6.6, ui/menus.md).
    PrepMidiExport,
    /// TOOLS ▸ Chord progression tool...: the progression box (`crate::chord_tool`).
    Chords,
    /// TOOLS ▸ Lock all tracks to their clips / Unlock all tracks from their clips (`crate::playlist::Cmd::LockClips`).
    LockClips(bool),
    RemoveTeslas,
    /// A ▸ entry with a submenu built (`sub_items`).
    Sub(Sub),
}

/// The submenus the dropdown builds (`sub_items`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sub {
    Templates,
    Import,
    Effect,
    Toolbars,
    Arrange,
    Background,
    OneClick,
    DumpLog,
    AudioLog,
    ClipsAll,
    ClipsSel,
    Editors,
    KeyFocus,
    Declick,
    Tutorials,
}

#[derive(Clone, Copy)]
pub struct Item {
    pub kind: Kind,
    pub label: &'static str,
    pub cmd: MenuCmd,
    pub shortcut: &'static str,
    /// Implemented in this build.
    pub works: bool,
    pub mark: Mark,
    /// Opens a submenu (drawn with an arrow); `submenu` gives the ones built so far, the others are greyed out.
    pub sub: bool,
}

const fn it(label: &'static str, shortcut: &'static str) -> Item {
    Item {
        kind: Kind::Item,
        label,
        cmd: MenuCmd::None,
        shortcut,
        works: false,
        mark: Mark::None,
        sub: false,
    }
}
const fn head(label: &'static str) -> Item {
    Item {
        kind: Kind::Head,
        label,
        cmd: MenuCmd::None,
        shortcut: "",
        works: false,
        mark: Mark::None,
        sub: false,
    }
}
const SEP: Item = Item {
    kind: Kind::Sep,
    label: "",
    cmd: MenuCmd::None,
    shortcut: "",
    works: false,
    mark: Mark::None,
    sub: false,
};

impl Item {
    const fn cmd(self, cmd: MenuCmd) -> Item {
        Item { cmd, ..self }
    }
    const fn on(self) -> Item {
        Item {
            works: true,
            ..self
        }
    }
    const fn sub(self) -> Item {
        Item { sub: true, ..self }
    }
    const fn tick(self) -> Item {
        Item {
            mark: Mark::Check(false),
            ..self
        }
    }
    const fn radio(self, on: bool) -> Item {
        Item {
            mark: Mark::Radio(on),
            ..self
        }
    }
}

/// One dropdown: its title, column widths and the items of each column.
pub struct Menu {
    pub title: &'static str,
    pub cols: &'static [(f32, &'static [Item])],
}

// Flat item indices (columns in order) used by the app; `tests::indices` checks them.
pub const FILE_MENU: usize = 0;
pub const FILE_NEW: usize = 0;
pub const FILE_OPEN: usize = 2;
pub const FILE_SAVE: usize = 4;
pub const FILE_SAVE_AS: usize = 5;
pub const FILE_SAVE_VERSION: usize = 7;
/// FILE > Export audio (Ctrl+R; the toolbar's render button) and Export MP3 (Shift+Ctrl+R): the Export form (spec:
/// audio/export.md §2).
pub const FILE_EXPORT: usize = 13;
pub const FILE_EXPORT_MP3: usize = 14;
/// FILE > Export MIDI... (Shift+Ctrl+M; spec: ui/midi-files.md §10.1).
pub const FILE_EXPORT_MIDI: usize = 15;
/// FILE > Export zipped project...: the project and its samples in one .zip (`crate::zipped`).
pub const EXPORT_ZIP_LABEL: &str = "Export zipped project...";
pub const FILE_SETTINGS: usize = 21;
pub const FILE_EXIT: usize = 25;
/// Menu bar indices (6 top-level menus: File, Edit, View, Project, Plugins, Help).
pub const EDIT_MENU: usize = 1;
pub const VIEW: usize = 2;
pub const PROJECT_MENU: usize = 3;
pub const PLUGINS_MENU: usize = 4;
pub const HELP_MENU: usize = 5;
/// PROJECT > Project info (the toolbar's info button, F11).
pub const PROJECT_INFO: usize = 26;
/// HELP > About (the toolbar logo, the Help button's right click, the macOS application menu).
pub const HELP_ABOUT: usize = 13;
/// Set keyboard focus of all plugins to ▸ (`rack::key_focus_items`).
pub const KEY_FOCUS_LABEL: &str = "Set keyboard focus of all plugins to";
/// Metronome (spec: ui/metronome.md §1).
pub const METRONOME_LABEL: &str = "Metronome";
/// Recording options (spec: ui/recording.md §3).
pub const PRECOUNT_LABEL: &str = "Count-in";
pub const WAIT_LABEL: &str = "Start on input";
pub const BLEND_LABEL: &str = "Blend recorded notes";
pub const LOOP_LABEL: &str = "Loop record";

/// Auto scrolling (spec: ui/auto-scrolling.md §1).
pub const AUTOSCROLL_LABEL: &str = "Auto scrolling";
/// Enable groups (spec: ui/enable-groups.md §1).
pub const GROUPS_LABEL: &str = "Grouped clips move together";
/// Step edit (spec: ui/step-edit.md).
pub const STEP_EDIT_LABEL: &str = "Step edit";
/// Multi MIDI learn (spec: ui/remote-control.md §4).
pub const MULTILINK_LABEL: &str = "Multi MIDI learn";
/// VIEW > Into workspace: windows partly outside the workspace move fully back in (`App::move_into_workspace`). A plain
/// entry after "Arrange windows" (spec: ui/settings-choices.md "Advanced: Don't limit
/// windows to screen (2026-10-16)").
pub const INTO_WORKSPACE_LABEL: &str = "Into workspace";
pub const ALIGN_LABEL: &str = "Align all channel editors";
/// `MenuItem(PROJECT_MENU, PATTERN_PICK + n)` selects pattern `n` (the pattern list column).
pub const PATTERN_PICK: usize = 1000;
/// `MenuItem(FILE_MENU, RECENT_PICK + n)` opens recent project `n` (FILE's Recent projects rows, `crate::recent`);
/// `MenuSub(FILE_MENU, RECENT_MORE)` opens their More ▸.
pub const RECENT_PICK: usize = 1000;
pub const RECENT_MORE: usize = RECENT_PICK + crate::recent::KEEP;

mod data;
mod paint;

pub use data::{item_at, MENUS};
pub use paint::*;

/// Clean non-condensed menu bar font (Ableton Live-inspired clarity).
pub const BAR_FONT: Font = Font::new(13);

/// Home rectangle of the menu bar container inside `Panel::Menu`.
pub const MENU_BAR_HOME: Rect = Rect::new(4.0, 45.0, 292.0, 32.0);

/// Anchors the 6 top-level menu buttons symmetrically inside `container`, returning `(button_rect, font_size)`
/// for each menu item. Padding and vertical alignment are derived directly from `container` rather than fixed pixels.
pub fn bar_layout_in(c: &mut ui::Canvas, container: Rect) -> [(Rect, f32); 6] {
    const PAD_X: f32 = 4.0;
    const PAD_Y: f32 = 3.0;
    const ITEM_GAP: f32 = 2.0;
    let inner_x = container.x + PAD_X;
    let inner_w = (container.w - PAD_X * 2.0).max(0.0);
    let btn_y = container.y + PAD_Y;
    let btn_h = (container.h - PAD_Y * 2.0).max(16.0);

    let mut chosen_size = BAR_FONT.size;
    let mut widths = [0.0_f32; 6];
    for size in [BAR_FONT.size, 12, 11] {
        let f = Font::new(size);
        widths = std::array::from_fn(|i| c.text_width(f, MENUS[i].title));
        chosen_size = size;
        let min_need: f32 = widths.iter().sum::<f32>() + 6.0 * 8.0 + 5.0 * ITEM_GAP;
        if min_need <= inner_w + 0.5 {
            break;
        }
    }

    let text_sum: f32 = widths.iter().sum();
    let total_gaps = ITEM_GAP * 5.0;
    let extra_per_item = ((inner_w - text_sum - total_gaps) / 6.0).max(4.0);

    let mut out = [(Rect::new(0.0, 0.0, 0.0, 0.0), f32::from(chosen_size)); 6];
    let mut x = inner_x;
    for (i, w) in widths.into_iter().enumerate() {
        let cell_w = if i == 5 {
            (inner_x + inner_w - x).max(w + 4.0)
        } else {
            (w + extra_per_item).round()
        };
        out[i] = (Rect::new(x, btn_y, cell_w, btn_h), f32::from(chosen_size));
        x += cell_w + ITEM_GAP;
    }
    out
}

/// Menu bar item layout: `(text_x0, text_x1, font_size)` in home coordinates for compatibility with dropdown placement.
pub fn bar_layout(c: &mut ui::Canvas) -> [(f32, f32, f32); 6] {
    let items = bar_layout_in(c, MENU_BAR_HOME);
    std::array::from_fn(|i| {
        let (r, size) = items[i];
        (r.x, r.right(), size)
    })
}

/// Whether an entry does something in this build.
pub fn works(menu: usize, item: &Item) -> bool {
    if item.cmd == MenuCmd::Metronome && !crate::metronome::switch().available() {
        return false;
    }
    item.works
        || opens_sub(menu, item)
        || match item.cmd {
            MenuCmd::Settings(_)
            | MenuCmd::Pattern(_)
            | MenuCmd::Window(_)
            | MenuCmd::PluginPalette
            | MenuCmd::ClipPalette
            | MenuCmd::Undo
            | MenuCmd::Redo
            | MenuCmd::CommandPalette
            | MenuCmd::OpenShortcuts
            | MenuCmd::RescanAll
            | MenuCmd::InstallPlugin
            | MenuCmd::Params(_) => true,
            MenuCmd::Jump(j) => j.available(),
            _ => false,
        }
}

/// An entry's text now: FILE's first item names the Default template, "New (<name>)" (spec: ui/settings-choices.md
/// "Miscellaneous: seven more checks, Default template and Startup project").
pub fn label_of(menu: usize, item: &Item) -> std::borrow::Cow<'static, str> {
    match (menu, item.label) {
        (FILE_MENU, "New") => format!("New ({})", crate::templates::name()).into(),
        (_, l) => l.into(),
    }
}

/// The key shown beside `item`: the browser's and the pickers' follow Shortcuts settings (`crate::shortcuts::menu_key`).
pub fn shortcut_now(item: &Item) -> &'static str {
    crate::shortcuts::menu_key(item.label, item.shortcut)
}

/// The current binding shown in both the drawn and native menus.
pub fn shortcut_for(s: &State, item: &Item) -> String {
    if item.shortcut.is_empty()
        || s.settings.bindings.recording.is_some()
        || s.settings.bindings.pending.is_some()
    {
        return String::new();
    }
    s.settings.bindings.menu_key(item.label, item.shortcut)
}

/// `label_of` for the project as it is now: EDIT's Undo/Redo entries name the step they act on,
/// and PROJECT's audio logger header shows memory usage.
pub fn label_now(s: &State, menu: usize, item: &Item) -> std::borrow::Cow<'static, str> {
    match (menu, item.cmd, item.label) {
        (_, MenuCmd::Undo, _) => crate::history::edit_label(&s.session, false).into(),
        (_, MenuCmd::Redo, _) => crate::history::edit_label(&s.session, true).into(),
        (PROJECT_MENU, _, LOGGER_HEAD) => format!(
            "{LOGGER_HEAD} (memory used: {}MB)",
            crate::audio_log::memory_mb()
        )
        .into(),
        _ => label_of(menu, item),
    }
}

/// Whether an entry is in its menu now: Redo only with Alternate undo mode on and a history to act on.
pub fn in_menu(s: &State, menu: usize, item: &Item) -> bool {
    !(menu == EDIT_MENU && matches!(item.cmd, MenuCmd::Redo))
        || crate::history::redo_shown(&s.session)
}

/// Whether an entry can be chosen now.
pub fn active(s: &State, menu: usize, item: &Item) -> bool {
    works(menu, item)
        && (!matches!(item.cmd, MenuCmd::Undo | MenuCmd::Redo)
            || crate::history::edit_enabled(&s.session, matches!(item.cmd, MenuCmd::Redo)))
        && (s.session.path.is_some() || !needs_file(menu, item.label))
        && (!matches!(item.cmd, MenuCmd::SaveMidiClip) || !s.piano.clipboard.is_empty())
        && (!matches!(item.cmd, MenuCmd::SaveAudioClip) || crate::audio_clipboard::has_audio())
}

/// Next/previous clickable flat index in dropdown `menu` for keyboard navigation (`dir` = +1 or -1).
pub fn next_selectable(
    s: &State,
    menu: usize,
    current: Option<usize>,
    dir: isize,
) -> Option<usize> {
    let m = MENUS.get(menu)?;
    let indices: Vec<usize> = m
        .cols
        .iter()
        .flat_map(|(_, items)| items.iter())
        .enumerate()
        .filter(|(_, it)| it.kind == Kind::Item && in_menu(s, menu, it) && active(s, menu, it))
        .map(|(i, _)| i)
        .collect();
    if indices.is_empty() {
        return None;
    }
    let pos = current.and_then(|c| indices.iter().position(|&x| x == c));
    let next = match (pos, dir >= 0) {
        (Some(p), true) => (p + 1) % indices.len(),
        (Some(p), false) => (p + indices.len() - 1) % indices.len(),
        (None, true) => 0,
        (None, false) => indices.len() - 1,
    };
    Some(indices[next])
}

/// Whether `item` in `menu` opens a built submenu (`submenu`).
pub fn item_opens_sub(menu: usize, i: usize) -> bool {
    item_at(menu, i).is_some_and(|it| opens_sub(menu, it))
}

/// TOOLS ▸ Save MIDI clipboard to browser (`App::save_midi_clipboard`).
pub const SAVE_MIDI_CLIP_LABEL: &str = "Save MIDI clipboard to browser";
/// TOOLS ▸ Save audio clipboard to browser (`App::save_audio_clipboard`).
pub const SAVE_AUDIO_CLIP_LABEL: &str = "Save audio clipboard to browser";

/// FILE / PROJECT ▸ Delete unused files and save project.
pub const DELETE_UNUSED_LABEL: &str = "Clean up and save";

/// The rows greyed out for a project that was never saved (spec: ui/menu-submenus.md §1).
pub fn needs_file(menu: usize, label: &str) -> bool {
    match menu {
        FILE_MENU => matches!(
            label,
            "Save to new project folder..." | DELETE_UNUSED_LABEL | "Restore backup..."
        ),
        PROJECT_MENU => label == DELETE_UNUSED_LABEL,
        _ => false,
    }
}

fn item_action(menu: usize, i: usize, item: &Item) -> Action {
    if let MenuCmd::Window(w) = item.cmd {
        return Action::ToggleWin(w);
    }
    if opens_sub(menu, item) {
        return Action::MenuSub(menu, i);
    }
    Action::MenuItem(menu, i)
}

/// A ▸ entry whose submenu the dropdown opens (`submenu`). Last tweaked ▸ and Next to last tweaked ▸ open theirs at the
/// mouse from `App::menu_item` instead (`MenuCmd::Params`).
fn opens_sub(_menu: usize, item: &Item) -> bool {
    item.sub && sub_items(item.cmd).is_some()
}

/// TOOLS > Switch all plugin editors to ▸ and Change declicking for selected channels to ▸, also in the channel rack's
/// options menu (spec: ui/channel-rack.md §17).
pub const ONE_CLICK_LABEL: &str = "Quick record";
/// TOOLS > Macros: every Tesla in the mixer goes, after a question (FL: Remove all Edison instances; spec:
/// plugins/tesla/README.md "Recording into Tesla from Haze").
pub const REMOVE_HAZE_WAVES_LABEL: &str = "Remove all audio editor instances";
pub const DUMP_LOG_LABEL: &str = "Capture MIDI into pattern";
pub const CLEAR_LOG_LABEL: &str = "Clear log";
/// TOOLS > Retro audio capture (spec: ui/audio-logger.md); its header shows the memory the capture takes.
pub const LOGGER_HEAD: &str = "Retro audio capture";
pub const LOGGER_ON_LABEL: &str = "Enabled";
pub const LOGGER_SETTINGS_LABEL: &str = "Settings";
pub const LOGGER_DUMP_LABEL: &str = "Open capture in audio editor";
pub const EDITORS_LABEL: &str = "Set all plugin windows to";
pub const DECLICK_LABEL: &str = "Change click removal of selected channels to";
/// TOOLS > Switch all / selected audio clip channels to ▸, also in the channel rack's options menu (spec:
/// ui/channel-switches.md §1).
pub const CLIPS_ALL_LABEL: &str = "Set all audio clip channels to";
pub const CLIPS_SEL_LABEL: &str = "Switch selected audio clip channels to";

/// What fills the submenu of ▸ entry `label` of `menu`: the app's own popup items, as the same submenu shows them
/// elsewhere (the channel rack's options menu, the plugin menus). `None` while it is not built: the entry stays greyed
/// out. The dropdown opens it to the right of the row (`App::open_menu_sub`).
pub fn sub_items(cmd: MenuCmd) -> Option<fn(&State) -> Vec<crate::playlist::PItem>> {
    let MenuCmd::Sub(sub) = cmd else { return None };
    Some(match sub {
        // spec: ui/midi-files.md §1: FL's Import holds only MIDI file...
        Sub::Import => |_| {
            vec![
                crate::playlist::PItem::new(
                    "MIDI file...",
                    crate::playlist::Cmd::MidiImport(false),
                ),
                crate::playlist::PItem::new("Audio file...", crate::playlist::Cmd::AudioImport),
            ]
        },
        // spec: ui/project-templates.md
        Sub::Templates => crate::project_files_ui::template_items,
        // spec: ui/plugin-menu.md §1: the effects, a pick into the selected mixer track's first empty slot as from F8.
        Sub::Effect => |s| crate::plugin_menu::items(s, crate::plugin_menu::Target::Fx(None), true),
        Sub::Editors => |_| crate::rack::editor_items(),
        // spec: ui/channel-switches.md §3, §6
        Sub::KeyFocus => |_| crate::rack::key_focus_items(),
        // spec: ui/one-click-recording.md §2
        Sub::OneClick => crate::one_click_ui::items,
        // spec: ui/recording.md §6
        Sub::DumpLog => crate::score_log_ui::items,
        Sub::AudioLog => crate::audio_log_ui::items,
        Sub::Declick => crate::rack::declick_items,
        Sub::ClipsAll => |_| crate::rack::stretch_items(true),
        Sub::ClipsSel => |_| crate::rack::stretch_items(false),
        // spec: ui/toolbar-menu.md §8
        Sub::Toolbars => toolbar_items,
        // spec: ui/menu-submenus.md §2
        Sub::Arrange => crate::arrange::items,
        // spec: ui/menu-submenus.md §3
        Sub::Background => crate::wallpaper::items,
        // spec: ui/menus.md "HELP"
        Sub::Tutorials => |_| crate::help_links::tutorial_items(),
    })
}

/// The submenu of ▸ entry `label` of `menu` (`sub_items`; a test's or another view's way to it by name).
pub fn submenu(menu: usize, label: &str) -> Option<fn(&State) -> Vec<crate::playlist::PItem>> {
    MENUS
        .get(menu)?
        .cols
        .iter()
        .flat_map(|(_, items)| items.iter())
        .find(|it| it.label == label)
        .and_then(|it| sub_items(it.cmd))
}

/// The submenu that row `i` of `menu`'s dropdown opens: a ▸ entry's (`submenu`), or FILE's More ▸ with the older recent
/// projects.
pub fn sub_at(menu: usize, i: usize) -> Option<fn(&State) -> Vec<crate::playlist::PItem>> {
    if (menu, i) == (0, RECENT_MORE) {
        return Some(crate::recent::more_items);
    }
    item_at(menu, i).and_then(|it| sub_items(it.cmd))
}

/// A row of FILE's Recent projects section (spec: ui/recent-projects.md §2): the heading, a project with its key, More ▸.
#[derive(Debug, Clone, PartialEq)]
enum Recent {
    Head,
    Project(usize, std::path::PathBuf),
    More,
}

/// FILE's Recent projects section: nothing while the list is empty, else the heading, the ten newest, and More ▸ when
/// there are older ones.
fn recent_rows() -> Vec<Recent> {
    let list = crate::recent::list();
    if list.is_empty() {
        return Vec::new();
    }
    let mut rows = vec![Recent::Head];
    rows.extend(
        list.iter()
            .take(crate::recent::SHOWN)
            .cloned()
            .enumerate()
            .map(|(n, p)| Recent::Project(n, p)),
    );
    if list.len() > crate::recent::SHOWN {
        rows.push(Recent::More);
    }
    rows
}

/// Whether FILE's Recent projects section goes before item `i` of `items`: the separator over Revert to last backup,
/// so it follows the exports as in FL.
fn recent_before(menu: usize, items: &[Item], i: usize) -> bool {
    menu == 0
        && items
            .get(i + 1)
            .is_some_and(|n| n.cmd == MenuCmd::RestoreBackup)
}

/// An entry's tick or radio state now: window entries follow their window (the browser its panel), the typing keyboard
/// switch its toggle, ADD's display modes the plugin menus' mode; other ticks are drawn unticked.
fn mark_of(s: &State, _menu: usize, item: &Item) -> Mark {
    let on = match (item.mark, item.cmd) {
        (Mark::Radio(_), MenuCmd::View(v)) => return Mark::Radio(s.plugdb.prefs.menu_view == v),
        (Mark::Check(_), cmd) => match cmd {
            // The browser is a panel of its own, shown by its own switch.
            MenuCmd::Window(Win::Browser) => s.show_browser,
            MenuCmd::Window(w) => s.shown(w),
            MenuCmd::Typing => s.toggles.contains(&"typing"),
            MenuCmd::Metronome => crate::metronome::on(),
            MenuCmd::Record(o) => o.on(&s.session.settings),
            MenuCmd::Autoscroll => crate::autoscroll::on(),
            MenuCmd::Groups => crate::enable_groups::on(),
            MenuCmd::StepEdit => crate::step_edit::on(&s.session.settings),
            MenuCmd::Multilink => s.multilink.on,
            MenuCmd::Midi(sw) => sw.on(&s.session.settings),
            MenuCmd::AudioLog => crate::audio_log::enabled(&s.session.settings),
            _ => false,
        },
        (mk, _) => return mk,
    };
    Mark::Check(on)
}

// ---------------------------------------------------------------------------------------------------------------
// The menus as a native menu bar shows them (macOS): the same entries and what they do, built from `MENUS` and the
// project as the dropdown is, so the two never differ (but for the ▸ entries: no native submenus yet).

/// One row of a menu in the native menu bar.
#[derive(Clone, PartialEq)]
pub struct BarRow {
    pub kind: Kind,
    pub label: String,
    /// As written in `MENUS` ("Shift+Ctrl+S").
    pub shortcut: String,
    pub enabled: bool,
    pub mark: Mark,
    /// What choosing it does (`pick`): menu and flat item index (`PATTERN_PICK + n` for pattern `n`).
    pub pick: Option<(usize, usize)>,
}

/// A menu of the native menu bar: its title ("File") and rows; columns follow one another, a separator between them.
#[derive(Clone, PartialEq)]
pub struct BarMenu {
    pub title: String,
    pub rows: Vec<BarRow>,
}

/// The menu bar for the project and windows as they are now.
pub fn bar_model(s: &State) -> Vec<BarMenu> {
    MENUS
        .iter()
        .enumerate()
        .map(|(mi, m)| {
            let mut rows = Vec::new();
            let mut flat = 0usize;
            for (ci, (_, items)) in m.cols.iter().enumerate() {
                if ci > 0 && !rows.is_empty() {
                    rows.push(BarRow {
                        kind: Kind::Sep,
                        label: String::new(),
                        shortcut: String::new(),
                        enabled: false,
                        mark: Mark::None,
                        pick: None,
                    });
                }
                if mi == PROJECT_MENU && ci == 0 {
                    for n in crate::patterns::listed(s) {
                        let mark = Mark::Radio(n == s.pattern());
                        rows.push(BarRow {
                            kind: Kind::Item,
                            label: crate::patterns::name_of(&s.session, n),
                            shortcut: String::new(),
                            enabled: true,
                            mark,
                            pick: Some((mi, PATTERN_PICK + n as usize)),
                        });
                    }
                }
                for (i, item) in items.iter().enumerate() {
                    if recent_before(mi, items, i) {
                        rows.extend(recent_rows().into_iter().map(|r| match r {
                            Recent::Head => BarRow {
                                kind: Kind::Head,
                                label: crate::recent::HEADING.into(),
                                shortcut: String::new(),
                                enabled: false,
                                mark: Mark::None,
                                pick: None,
                            },
                            Recent::Project(n, p) => {
                                let pick = Some((mi, RECENT_PICK + n));
                                BarRow {
                                    kind: Kind::Item,
                                    label: crate::recent::hz_label(&p),
                                    shortcut: crate::recent::shortcut(&s.settings.bindings, n),
                                    enabled: true,
                                    mark: Mark::None,
                                    pick,
                                }
                            }
                            // Native submenus are not built yet.
                            Recent::More => BarRow {
                                kind: Kind::Item,
                                label: crate::recent::MORE.into(),
                                shortcut: String::new(),
                                enabled: false,
                                mark: Mark::None,
                                pick: None,
                            },
                        }));
                    }
                    if !in_menu(s, mi, item) {
                        flat += 1;
                        continue;
                    }
                    // Native submenus are not built yet: a ▸ entry the dropdown opens stays greyed out there.
                    let enabled =
                        item.kind == Kind::Item && active(s, mi, item) && !opens_sub(mi, item);
                    let pick = enabled.then_some((mi, flat));
                    rows.push(BarRow {
                        kind: item.kind,
                        label: label_now(s, mi, item).into_owned(),
                        shortcut: shortcut_for(s, item),
                        enabled,
                        mark: mark_of(s, mi, item),
                        pick,
                    });
                    flat += 1;
                }
            }
            BarMenu {
                title: bar_title(m.title),
                rows,
            }
        })
        .collect()
}

/// A menu's title as a native menu bar writes it: "FILE" is "File".
pub fn bar_title(title: &str) -> String {
    title
        .chars()
        .enumerate()
        .map(|(i, c)| if i == 0 { c } else { c.to_ascii_lowercase() })
        .collect()
}

/// What choosing the menu bar row `pick` (`BarRow::pick`) does: what the same row of the dropdown does.
pub fn pick(menu: usize, i: usize) -> Action {
    match item_at(menu, i) {
        Some(item) if i < PATTERN_PICK => item_action(menu, i, item),
        _ => Action::MenuItem(menu, i),
    }
}

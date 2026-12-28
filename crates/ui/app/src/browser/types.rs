// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// The menu bar's ways into the browser (spec: ui/browser-commands.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Jump {
    /// VIEW's Browser section: this section of the Current project tree (§1).
    Section(&'static str),
    /// VIEW > Plugin database (Shift+F8), ADD > Browse plugin database: the Plugin database tab (§1, §2).
    PluginDb,
    /// TOOLS > Browser find... (Ctrl+F): the keyboard goes to the search field (§3).
    Find,
    /// PATTERNS > Open in project browser (Shift+Ctrl+P): the Patterns section, the other sections left as they are (§4).
    Patterns,
    /// ADD > Browse all installed plugins: the Plugin database's Installed section (§2).
    Installed,
    /// The mixer's Plugin database entry (Shift+F8 in its effect list): the Plugin database's Effects.
    DbEffects,
    /// ADD > Browse presets: the All tab's Plugin presets.
    Presets,
}

impl Jump {
    /// Whether the jump has somewhere to go: a section the tree does not list (History, Remote control) has not, and
    /// its entry stays greyed out.
    pub fn available(self) -> bool {
        match self {
            Jump::Section(name) => view::section_key(name).is_some(),
            _ => true,
        }
    }
}

/// Options-menu commands (spec §4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BCmd {
    /// Find previous (-1) / next (1).
    Find(isize),
    Toggle(&'static str),
    /// Navigation history back (-1) / forward (1).
    History(isize),
    /// Send previous (-1) / next (1) sample to the selected channel.
    Send(isize),
    Collapse,
    Reread,
    Rescan,
    /// A row menu command (spec §8), on the selected row (the right click selected it).
    Row(RowCmd),
    /// A way into the browser from another menu (the mixer's Plugin database entry).
    Jump(Jump),
    /// Configure extra folders: File ▸ Browser extra search folders.
    Configure,
    /// "Add to plugin database (flag as favorite)" of the plugin at this hosted key: its star toggled (spec §10).
    Star(usize),
    /// Sort files by ▸ Name (0), Type (1), Date (2); 3 turns Group over (`crate::browser_pick`, spec §12).
    Sort(u8),
    /// Show icons and text on tabs ▸ Auto (0), Icons (1), Text (2) (spec §4).
    Tabs(u8),
}

/// What a row menu entry does (spec §8).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RowCmd {
    /// Open / close the node.
    Toggle,
    /// What a click on the row does: the pattern or channel selected, the project taken to the history step.
    Activate,
    /// The row's pattern made current, then this PATTERNS command.
    Pattern(crate::patterns::Cmd),
    /// The channel's window (its plugin's, Lemon Sampler's, or the channel settings).
    ChannelWindow,
    /// A sample played (§7), loaded into the selected channel, or into a new Lemon Sampler channel.
    Preview,
    Send,
    NewChannel,
    /// A disk folder opened in the system's file manager; a disk file shown there, selected in its folder.
    OpenFolder,
    ShowInFolder,
    /// A dropped folder root: its Browser name typed in File ▸ Browser extra search folders; out of the browser.
    Rename,
    Remove,
    /// The row's Favorite check: a plugin's star, a file in or out of the favorites (spec §10).
    Favorite,
    /// A project or MIDI file opened, as a double click or Enter opens it (spec §12).
    OpenFile,
}

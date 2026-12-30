// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// The row menu's way to the system's file manager: a folder, a file.
#[cfg(windows)]
pub(super) const FILE_MANAGER: [&str; 2] = ["Open in Explorer", "Show in Explorer"];
#[cfg(target_os = "macos")]
pub(super) const FILE_MANAGER: [&str; 2] = ["Open in Finder", "Show in Finder"];
#[cfg(all(unix, not(target_os = "macos")))]
pub(super) const FILE_MANAGER: [&str; 2] = ["Open in file manager", "Show in file manager"];

/// A row's menu (spec §8): Open / Close for a node, what the row's kind offers, the file manager for a disk entry, then
/// the structure commands every row has.
pub fn row_menu(s: &crate::app::State, row: &view::Row) -> Vec<PItem> {
    use crate::patterns::Cmd as P;
    use crate::rack::RCmd;
    let r = |label: &'static str, c: RowCmd| PItem::new(label, Cmd::Browser(BCmd::Row(c)));
    let sep = |items: &mut Vec<PItem>| {
        if items.last().is_some_and(|i| !i.sep) {
            items.push(PItem::sep());
        }
    };
    let mut items = Vec::new();
    if let Some(open) = row.open {
        // While searching every node shows open.
        let it = r(if open { "Close" } else { "Open" }, RowCmd::Toggle);
        items.push(if s.browser_search.is_empty() {
            it
        } else {
            it.off()
        });
    }
    match row.item {
        Item::Pattern(_) => {
            let p = |label: &'static str, c: P| r(label, RowCmd::Pattern(c));
            items.extend([
                r("Select pattern", RowCmd::Activate),
                PItem::sep(),
                p("Rename and colour...", P::Rename),
                p("Change color...", P::ChangeColor),
                p("Clone", P::Clone),
                p("Delete", P::Delete),
                PItem::sep(),
                p("Select in arranger", P::SelectInPlaylist),
                p("Split by instrument", P::SplitByChannel),
            ]);
        }
        Item::Channel(c) => {
            let k = |label: &'static str, rc: RCmd| PItem::new(label, Cmd::Rack(rc));
            items.extend([
                r("Select channel", RowCmd::Activate),
                r("Show window", RowCmd::ChannelWindow),
                k("Piano roll", RCmd::PianoRoll(c)),
                PItem::sep(),
                k("Rename, color and icon...", RCmd::Rename(c)),
                k("Clone", RCmd::Clone(c)),
                k("Delete...", RCmd::Delete(c)),
            ]);
        }
        Item::Sample(_) => {
            let send = r("Send to selected channel", RowCmd::Send);
            let sampler = s
                .session
                .project
                .channels
                .get(s.selected_channel)
                .is_some_and(|c| c.kind.is_sampler());
            items.extend([
                r("Preview", RowCmd::Preview),
                if sampler { send } else { send.off() },
                r("Add to channel rack", RowCmd::NewChannel),
            ]);
        }
        Item::Generator(index) => items.push(PItem::new(
            "Add to channel rack",
            Cmd::Plugin(crate::plugin_menu::PlugCmd::Generator { index, after: None }),
        )),
        Item::Effect(index) => items.push(PItem::new(
            "Add to selected mixer track",
            Cmd::Plugin(crate::plugin_menu::PlugCmd::Effect { index, slot: None }),
        )),
        Item::History(_) => items.push(r("Go to this step", RowCmd::Activate)),
        // Into the selected channel's plugin (spec: plugins/presets.md "Browser").
        Item::Preset(ref p) if crate::channel_states::is_state_file(std::path::Path::new(p)) => {
            items.push(PItem::new(
                "Add to channel rack",
                Cmd::ChannelState(crate::channel_states::CsCmd::Add(p.into())),
            ));
        }
        Item::Preset(ref p) => {
            let key = s.selected_channel;
            let it = PItem::new(
                "Load into selected channel",
                Cmd::Preset(crate::presets::PCmd::Load(key, p.into())),
            );
            items.push(if s.session.hosted_rows.contains(&key) {
                it
            } else {
                it.off()
            });
        }
        Item::File(_) if crate::browser_pick::openable(row).is_some() => {
            items.push(r("Open", RowCmd::OpenFile))
        }
        Item::None | Item::File(_) | Item::Param(..) | Item::Container => {}
    }
    if let Some(path) = &row.path {
        sep(&mut items);
        items.push(if row.open.is_some() {
            r(FILE_MANAGER[0], RowCmd::OpenFolder)
        } else {
            r(FILE_MANAGER[1], RowCmd::ShowInFolder)
        });
        if s.browser_folders.contains(path) && row.key == view::disk_key(path) {
            items.extend([
                r("Rename...", RowCmd::Rename),
                r("Remove from browser", RowCmd::Remove),
            ]);
        }
    }
    // Files and plugins can be favorites (§10; folders cannot).
    if matches!(
        row.item,
        Item::Sample(_) | Item::Preset(_) | Item::File(_) | Item::Generator(_) | Item::Effect(_)
    ) {
        sep(&mut items);
        items.push(r("Favorite", RowCmd::Favorite).mark(Mark::Check(view::is_favorite(s, row))));
    }
    sep(&mut items);
    items.extend([
        PItem::new("Collapse structure", Cmd::Browser(BCmd::Collapse)).key("Ctrl+Up"),
        PItem::new("Reread structure", Cmd::Browser(BCmd::Reread)).key("Ctrl+R"),
    ]);
    items
}

/// How far right of the browser the mouse goes before Auto-hide puts it away.
pub(super) const AUTOHIDE_MARGIN: f32 = 24.0;

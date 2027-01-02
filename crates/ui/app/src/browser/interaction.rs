// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Browser options > Auto-hide (spec §4), on a mouse move to (`x`, `y`): the browser goes away once the mouse is well
/// right of it, and comes back when the mouse reaches the window's left edge under the toolbar. It stays while its
/// search box has the keys or one of its menus is open. Returns whether it came or went.
pub fn autohide_move(s: &mut crate::app::State, x: f32, y: f32) -> bool {
    if !s.browser_legacy() {
        s.browser_tucked = false;
        return false;
    }
    let was = s.browser_tucked;
    if !s.show_browser || !view::opt(s, view::OPT_AUTOHIDE) {
        s.browser_tucked = false;
    } else if was {
        s.browser_tucked = !(x <= 1.0 && y >= crate::views::work_y(s));
    } else {
        let busy = s.browser_search_focus || s.playlist.popup.is_some() || s.menu_open.is_some();
        s.browser_tucked = !busy && x > crate::views::browser_w(s) + AUTOHIDE_MARGIN;
    }
    s.browser_tucked != was
}

/// The browser options menu, from the FL screenshot (spec §4).
pub fn options_menu(s: &crate::app::State) -> Vec<PItem> {
    let b = |label: &'static str, c: BCmd| PItem::new(label, Cmd::Browser(c));
    let t = |label: &'static str, k: &'static str| {
        b(label, BCmd::Toggle(k)).mark(Mark::Check(view::opt(s, k)))
    };
    // Options with no effect yet: greyed out, showing their default tick.
    let dead = |label: &'static str, k: &'static str| {
        PItem::not_yet(label).mark(Mark::Check(view::opt(s, k)))
    };
    let searching = !s.browser_search.is_empty();
    let find = |label, key, dir| {
        let it = b(label, BCmd::Find(dir)).key(key);
        if searching { it } else { it.off() }
    };
    vec![
        PItem::head("Search"),
        find("Find previous", "F2", -1),
        find("Find next", "F3", 1),
        PItem::sep(),
        t("Show parent folders in search results", view::OPT_PARENTS),
        t("Expand folders", view::OPT_EXPAND),
        t("Search for folders", view::OPT_FOLDERS),
        t("Type to filter", view::OPT_TYPE),
        dead("Load plugin tags", view::OPT_TAGS),
        t("Enable indexing", view::OPT_INDEX),
        t("Re-index changed folders on startup", view::OPT_REINDEX),
        PItem::head("Navigation history"),
        b("Previous", BCmd::History(-1)),
        b("Next", BCmd::History(1)),
        PItem::head("Actions"),
        b("Send previous to selected channel", BCmd::Send(-1)).key("Shift+Up"),
        b("Send next to selected channel", BCmd::Send(1)).key("Shift+Down"),
        PItem::head("View"),
        t("Auto-hide", view::OPT_AUTOHIDE),
        dead("Hide while dragging (when detached)", view::OPT_HIDEDRAG),
        dead("Auto contrast text", view::OPT_CONTRAST),
        PItem::sub(
            "Show icons and text on tabs",
            [("Auto", 0u8), ("Icons", 1), ("Text", 2)]
                .into_iter()
                .map(|(l, k)| b(l, BCmd::Tabs(k)).mark(Mark::Radio(view::tabs_mode(s) == k)))
                .collect(),
        ),
        t("Full sample preview", view::OPT_PREVIEW),
        crate::browser_pick::sort_menu(s),
        PItem::head("Structure"),
        b("Collapse structure", BCmd::Collapse).key("Ctrl+Up"),
        b("Reread structure", BCmd::Reread).key("Ctrl+R"),
        PItem::head("Content"),
        b("Configure extra folders", BCmd::Configure),
        b("Rescan plugins (fast)", BCmd::Rescan),
    ]
}

/// Reread structure (spec §4): folders are read from disk again, the index too (§11); open nodes and the selection
/// stay.
pub(super) fn reread(s: &mut crate::app::State) {
    s.browser_dirs.borrow_mut().clear();
    s.browser_index.clear();
    s.browser_scroll = s.browser_scroll.min(view::max_scroll(s));
}

/// Select a row and record it in the navigation history (spec §4).
pub fn select(s: &mut crate::app::State, key: &str) {
    s.browser_sel = Some(key.to_string());
    s.browser_pick.more.clear();
    if s.browser_hist.get(s.browser_hist_pos).map(String::as_str) != Some(key) {
        let keep = if s.browser_hist.is_empty() {
            0
        } else {
            s.browser_hist_pos + 1
        };
        s.browser_hist.truncate(keep);
        s.browser_hist.push(key.to_string());
        s.browser_hist_pos = s.browser_hist.len() - 1;
    }
}

/// Ctrl+Z with "Show undo history in the browser when undoing changes": the browser shows Current project ▸ History,
/// opened, where the project now is selected (spec: ui/settings-choices.md "Undo history: the four checks
/// (2026-10-16)"). The All tab shows it too; the others switch to the project's.
pub fn show_history(s: &mut crate::app::State) {
    s.show_browser = true;
    if s.browser_tab > 1 {
        s.browser_tab = 1;
    }
    clear_search(s);
    let root = format!("{}:Current project", s.browser_tab);
    let folder = format!("{root}/History");
    s.browser_sel = Some(format!("{folder}/{}", s.session.history.at()));
    s.browser_open.extend([root, folder]);
    reveal(s);
}

/// Scroll the selected row into view.
pub fn reveal(s: &mut crate::app::State) {
    let rows = view::rows(s);
    let Some(i) = rows
        .iter()
        .position(|r| Some(&r.key) == s.browser_sel.as_ref())
    else {
        return;
    };
    let y = i as f32 * view::ROW_H;
    let h = view::list_h(s);
    if y < s.browser_scroll {
        s.browser_scroll = y;
    } else if y + view::ROW_H > s.browser_scroll + h {
        s.browser_scroll = y + view::ROW_H - h;
    }
    s.browser_scroll = s.browser_scroll.clamp(0.0, view::max_scroll(s));
}

/// Index of the next row after the selection (wrapping) for which `ok` holds.
pub(super) fn step(
    s: &crate::app::State,
    rows: &[view::Row],
    dir: isize,
    ok: impl Fn(&view::Row) -> bool,
) -> Option<usize> {
    let n = rows.len() as isize;
    let cur = rows
        .iter()
        .position(|r| Some(&r.key) == s.browser_sel.as_ref())
        .map_or(if dir > 0 { -1 } else { n }, |i| i as isize);
    (1..=n)
        .map(|k| (cur + dir * k).rem_euclid(n.max(1)) as usize)
        .find(|&i| ok(&rows[i]))
}

/// Find previous / next match of the search text.
pub(super) fn find(s: &mut crate::app::State, dir: isize) -> Option<String> {
    let q = s.browser_search.to_lowercase();
    if q.is_empty() {
        return None;
    }
    let rows = view::rows(s);
    let Some(i) = step(s, &rows, dir, |r| view::matches(s, r, &q)) else {
        return Some(format!("\"{}\" not found", s.browser_search));
    };
    let key = rows[i].key.clone();
    select(s, &key);
    reveal(s);
    None
}

/// Send the previous / next sample row to the selected channel (`send_sample`).
pub(super) fn send(s: &mut crate::app::State, dir: isize) -> Option<String> {
    let rows = view::rows(s);
    let Some(i) = step(s, &rows, dir, |r| matches!(r.item, Item::Sample(_))) else {
        return Some("No samples in the browser to send".into());
    };
    let Item::Sample(path) = rows[i].item.clone() else {
        return None;
    };
    let key = rows[i].key.clone();
    select(s, &key);
    reveal(s);
    send_sample(s, &path, &rows[i].label)
}

/// Sample `path` (shown as `label`) into the selected channel, which takes the file's name while "Name channels after their sample or plugin"
/// is on (`rack::auto_name`). One history step (`Command::LoadSample`).
pub(super) fn send_sample(s: &mut crate::app::State, path: &str, label: &str) -> Option<String> {
    let row = s.selected_channel;
    if !s.session.project.channels.get(row)?.kind.is_sampler() {
        return Some("The selected channel is not a sampler".into());
    }
    // With Copy used samples to the project folder: the sample's copy in the data folder (`data_folder::adopt`).
    let path = crate::data_folder_ui::adopt(s, path);
    crate::mixer::track_ids(s);
    let channel = s.session.project.channels[row].id.0;
    if let Err(e) = crate::control_ui::command(
        s,
        crate::history::LOAD_SAMPLE,
        None,
        vec![crate::control::command::Command::LoadSample {
            channel,
            path,
            preserve_tuning: false,
        }],
    ) {
        return Some(e);
    }
    Some(format!("Sent {label} to the selected channel"))
}

/// Minimum sliver width for short one-shot cues and fallback placeholder width before async decode finishes.
pub const DROP_PREVIEW_MIN_W: f32 = 8.0;
pub const DROP_PREVIEW_MAX_W: f32 = 160.0;

/// Unified geometry for the playlist drop placement preview, shared by internal Browser drags
/// and external OS file drops. When `len_ticks` is known, preserves true clip duration (clipped to grid);
/// when `None` (before decoding completes), falls back to `DROP_PREVIEW_MAX_W`.
pub fn playlist_drop_rect_geom(
    g: &pl::PGeom,
    grid: Rect,
    track: u16,
    tick: u32,
    len_ticks: Option<u32>,
) -> Option<Rect> {
    playlist_drop_rect_precise(g, grid, track, f64::from(tick), len_ticks)
}

/// The same placement cue at a fractional audio-clip position.
pub fn playlist_drop_rect_precise(
    g: &pl::PGeom,
    grid: Rect,
    track: u16,
    tick: f64,
    len_ticks: Option<u32>,
) -> Option<Rect> {
    if track >= pl::TRACKS {
        return None;
    }
    let (top, bottom) = (
        g.y_of(track).max(grid.y),
        g.y_of(track + 1).min(grid.bottom()),
    );
    let x0 = (g.x64(tick) as f32).max(grid.x);
    let available = (grid.right() - x0).max(0.0);
    if bottom <= top || available < 1.0 {
        return None;
    }
    let min_w = DROP_PREVIEW_MIN_W.min(available);
    let w = match len_ticks {
        Some(n) => {
            let raw_w = (g.x64(tick + f64::from(n.max(1))) as f32 - x0).max(0.0);
            raw_w.max(min_w).min(available)
        }
        None => DROP_PREVIEW_MAX_W.max(min_w).min(available),
    };
    (w > 0.0).then(|| Rect::new(x0, top + 1.0, w, (bottom - top - 2.0).max(0.0)))
}

/// Clears the browser search text along with its caret, selection, and scroll offset.
pub fn clear_search(s: &mut crate::app::State) {
    s.browser_search.clear();
    s.browser_search_cursor = 0;
    s.browser_search_anchor = None;
    s.browser_search_view.reset_scroll();
}

/// Closest character boundary inside the painted search box for screen coordinate `x`.
pub fn search_hit_char(s: &crate::app::State, x: f32) -> usize {
    s.browser_search_view.hit_char(&s.browser_search, x)
}

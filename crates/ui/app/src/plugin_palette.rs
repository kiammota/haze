// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The plugin palette (Haze's design): a floating window with a search field listing the installed plugins,
//! opened where a plugin menu used to open on its own (F8, the toolbar's plugin button, the channel rack's "+", an
//! empty mixer slot, a container's Add). It lists what that menu listed and a pick does what its pick did; the window
//! keeps its size however many plugins there are.
// spec: ui/plugin-menu.md §6

use std::collections::BTreeMap;

use crate::keys::{Key, NamedKey};

use crate::app::{App, State, Win};
use crate::plugin_db::{self as db, Entry, MenuView};
use crate::plugin_menu::Target;
use crate::playlist::Cmd;

/// The window's size (§6.1); shorter when the workspace is.
pub const W: f32 = 380.0;
pub const H: f32 = 500.0;
/// Room kept under the window in a short workspace.
const MARGIN: f32 = 16.0;
/// Row heights: a plugin, a heading, a kind's heading.
pub const ROW_H: f32 = 24.0;
pub const HEAD_H: f32 = 22.0;
pub const MAJOR_H: f32 = 28.0;
/// Full-screen picker card geometry (View All).
pub const CARD_W: f32 = 180.0;
pub const CARD_H: f32 = 64.0;
pub const CARD_GAP: f32 = 8.0;
/// Maximum number of recently picked plugins surfaced at the top of the palette.
const MAX_RECENT: usize = 5;
/// Rows a wheel notch scrolls (§6.4).
const WHEEL_ROWS: f32 = 3.0;

/// Which kinds the palette lists when its target takes both (§6.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    All,
    Instruments,
    Effects,
}

pub const KINDS: [(Kind, &str); 3] = [
    (Kind::All, "All"),
    (Kind::Instruments, "Instruments"),
    (Kind::Effects, "Effects"),
];
/// The display modes as the palette's pills name them (§6.2).
pub const VIEWS: [(MenuView, &str); 3] = [
    (MenuView::Categories, "Type"),
    (MenuView::Simple, "A-Z"),
    (MenuView::Vendor, "Vendor"),
];

/// The palette's controls (`Action::Palette`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PalAct {
    /// The search field (a click gives the window the keyboard).
    Search,
    /// The search field's clear button.
    Clear,
    Kind(Kind),
    View(MenuView),
    /// The list's empty space (the wheel scrolls it).
    List,
    /// Row `.0` of `rows`: picks its plugin.
    Row(usize),
    /// Row `.0` of `rows`: toggles favorite star directly in the palette/picker.
    Star(usize),
    Scan,
    Manage,
    /// Toggles the full-workspace FL-style Plugin Picker view ("View All" / "Compact").
    ViewAll,
    /// The browser's Plugin library.
    Library,
}

/// The palette's state.
#[derive(Debug, Clone, PartialEq)]
pub struct PaletteUi {
    /// Top-left.
    pub pos: (f32, f32),
    /// What it lists and where a pick goes.
    pub target: Target,
    /// The mixer track a container's pick goes to (the container window's), else the selected one.
    pub track: Option<u16>,
    /// The window that summoned this palette: dragging or hiding that window moves or closes the palette with it.
    pub anchor_win: Option<Win>,
    /// True when opened in Replace mode (e.g. from Replace in Mixer, Channel Rack, or Plugin window).
    pub replacing: bool,
    /// True when expanded into the full-workspace FL-style Plugin Picker ("View All").
    pub expanded: bool,
    /// Recently picked plugin UIDs (most recent first, capped at `MAX_RECENT`).
    pub recent: Vec<String>,
    pub query: String,
    pub query_cursor: usize,
    pub query_anchor: Option<usize>,
    pub kind: Kind,
    /// The highlighted row (an index into `rows`).
    pub sel: usize,
    /// The list's scroll, in px.
    pub scroll: f32,
}

impl Default for PaletteUi {
    fn default() -> Self {
        PaletteUi {
            pos: (0.0, 0.0),
            target: Target::All,
            track: None,
            anchor_win: None,
            replacing: false,
            expanded: false,
            recent: Vec::new(),
            query: String::new(),
            query_cursor: 0,
            query_anchor: None,
            kind: Kind::All,
            sel: 0,
            scroll: 0.0,
        }
    }
}

/// A row of the list.
#[derive(Debug, Clone, PartialEq)]
pub enum Row {
    /// A heading; `major` for a kind's (with both kinds listed).
    Head { label: String, major: bool },
    /// Plugin `at` of the generator list (`effect` false) or the effect list (`plugdb.lists`).
    Plugin { effect: bool, at: usize },
    /// A line of faint text: an empty kind, no match.
    Note(&'static str),
}

impl Row {
    pub fn height(&self) -> f32 {
        match self {
            Row::Head { major: true, .. } => MAJOR_H,
            Row::Head { .. } => HEAD_H,
            Row::Plugin { .. } | Row::Note(_) => ROW_H,
        }
    }
}

/// Whether the palette's target lists generators and effects (`.0`, `.1`).
fn kinds_of(target: Target) -> (bool, bool) {
    match target {
        Target::All | Target::Container(crate::container::CHANNEL) => (true, true),
        Target::Gen(_) | Target::Replace(_) | Target::MemberInst(..) | Target::Track(_) => {
            (true, false)
        }
        Target::Fx(_) | Target::Container(_) | Target::Member(..) => (false, true),
    }
}

/// Whether the palette's target takes both kinds (it shows the kind pills).
pub fn mixed(p: &PaletteUi) -> bool {
    kinds_of(p.target) == (true, true)
}

/// The kinds listed now: the target's, narrowed by the kind pills.
fn shown_kinds(p: &PaletteUi) -> (bool, bool) {
    let (g, f) = kinds_of(p.target);
    match p.kind {
        Kind::Instruments if g && f => (true, false),
        Kind::Effects if g && f => (false, true),
        _ => (g, f),
    }
}

/// The title (§6.1): reflects Replace mode when replacing an existing plugin.
pub fn title(p: &PaletteUi) -> &'static str {
    let replace = p.replacing
        || matches!(
            p.target,
            Target::Replace(_) | Target::Member(..) | Target::MemberInst(..)
        );
    match (kinds_of(p.target), replace) {
        ((true, true), _) => "Add plugin",
        ((true, false), true) => "Replace instrument",
        ((true, false), false) => "Add instrument",
        (_, true) => "Replace effect",
        (_, false) => "Add effect",
    }
}

pub fn entry(s: &State, effect: bool, at: usize) -> Option<&Entry> {
    if effect {
        s.plugdb.lists.fx.get(at)
    } else {
        s.plugdb.lists.gens.get(at)
    }
}

/// A category as a row shows it: "Other" says which kind (§6.2).
pub fn category_text(e: &Entry, effect: bool) -> &'static str {
    match e.category {
        db::OTHER if effect => "Other effect",
        db::OTHER => "Other instrument",
        c => c,
    }
}

/// The dim text at a row's right (§6.2): the vendor in Categories, else the category.
pub fn detail(s: &State, e: &Entry, effect: bool) -> String {
    if s.plugdb.prefs.menu_view == MenuView::Categories && s.palette.query.trim().is_empty() {
        e.vendor.clone()
    } else {
        category_text(e, effect).to_string()
    }
}

/// The format badge text for a plugin entry (`built-in`, `VST3`, `CLAP`, etc.).
pub fn format_text(e: &Entry) -> &'static str {
    if e.builtin {
        return "built-in";
    }
    e.format.as_str()
}

fn rank(e: &Entry, effect: bool, pq: &crate::fuzzy::PreparedQuery) -> Option<i32> {
    let title = crate::fuzzy::PreparedText::new(&e.label);
    let vendor = crate::fuzzy::PreparedText::new(&e.vendor);
    let cat_s = if e.category == db::OTHER {
        ""
    } else {
        category_text(e, effect)
    };
    let cat = crate::fuzzy::PreparedText::new(cat_s);
    let fmt = crate::fuzzy::PreparedText::new(format_text(e));
    crate::fuzzy::match_fields(pq, &title, &[&vendor, &cat, &fmt]).map(|m| m.score)
}

/// Matched Unicode character indices for `label` given the current Plugin Palette query.
pub fn highlight_indices(s: &State, label: &str) -> Vec<usize> {
    if s.palette.query.trim().is_empty() {
        return Vec::new();
    }
    crate::fuzzy::fuzzy_match(&s.palette.query, label, "")
        .map_or_else(Vec::new, |m| m.title_indices)
}

/// The list's rows (§6.2, §6.3).
pub fn rows(s: &State) -> Vec<Row> {
    let p = &s.palette;
    let (gens, fx) = shown_kinds(p);
    let lists = &s.plugdb.lists;
    let pq = crate::fuzzy::PreparedQuery::new(&p.query);
    if !pq.is_empty() {
        let mut hits: Vec<(i32, bool, String, Row)> = Vec::new();
        for (effect, list, on) in [(false, &lists.gens, gens), (true, &lists.fx, fx)] {
            if !on {
                continue;
            }
            for (at, e) in list.iter().enumerate() {
                if let Some(sc) = rank(e, effect, &pq) {
                    hits.push((
                        sc,
                        e.favorite,
                        e.label.to_lowercase(),
                        Row::Plugin { effect, at },
                    ));
                }
            }
        }
        hits.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| b.1.cmp(&a.1))
                .then_with(|| a.2.cmp(&b.2))
        });
        if hits.is_empty() {
            return vec![Row::Note("No plugin matches")];
        }
        return hits.into_iter().map(|h| h.3).collect();
    }
    let mut v = Vec::new();
    // Surface up to MAX_RECENT recently picked plugins for the currently shown kinds.
    if !p.recent.is_empty() {
        let mut rec = Vec::new();
        for uid in &p.recent {
            if gens && let Some(at) = lists.gens.iter().position(|e| e.uid == *uid) {
                rec.push(Row::Plugin { effect: false, at });
            } else if fx && let Some(at) = lists.fx.iter().position(|e| e.uid == *uid) {
                rec.push(Row::Plugin { effect: true, at });
            }
        }
        if !rec.is_empty() {
            v.push(Row::Head {
                label: "Recent".into(),
                major: false,
            });
            v.extend(rec);
        }
    }
    for (effect, list, on) in [(false, &lists.gens, gens), (true, &lists.fx, fx)] {
        if !on {
            continue;
        }
        if gens && fx {
            v.push(Row::Head {
                label: if effect { "Effects" } else { "Instruments" }.into(),
                major: true,
            });
        }
        if list.is_empty() {
            v.push(Row::Note(if effect {
                "(no effect plugins found)"
            } else {
                "(no instruments found)"
            }));
            continue;
        }
        let row = |at: usize| Row::Plugin { effect, at };
        let favs: Vec<usize> = (0..list.len()).filter(|&i| list[i].favorite).collect();
        let rest: Vec<usize> = (0..list.len()).filter(|&i| !list[i].favorite).collect();
        let head = |label: &str| Row::Head {
            label: label.into(),
            major: false,
        };
        if !favs.is_empty() {
            v.push(head("Favourites"));
            v.extend(favs.iter().map(|&i| row(i)));
        }
        match s.plugdb.prefs.menu_view {
            MenuView::Simple => {
                if !favs.is_empty() && !rest.is_empty() {
                    v.push(head("Others"));
                }
                v.extend(rest.iter().map(|&i| row(i)));
            }
            MenuView::Categories => {
                for cat in db::categories(effect) {
                    let in_cat: Vec<usize> = rest
                        .iter()
                        .copied()
                        .filter(|&i| list[i].category == cat)
                        .collect();
                    if !in_cat.is_empty() {
                        let e = &list[in_cat[0]];
                        v.push(head(category_text(e, effect)));
                        v.extend(in_cat.into_iter().map(row));
                    }
                }
            }
            MenuView::Vendor => {
                let mut by: BTreeMap<String, (String, Vec<usize>)> = BTreeMap::new();
                for &i in &rest {
                    let e = &list[i];
                    by.entry(e.vendor.to_lowercase())
                        .or_insert_with(|| (e.vendor.clone(), Vec::new()))
                        .1
                        .push(i);
                }
                for (_, (vendor, is)) in by {
                    v.push(head(&vendor));
                    v.extend(is.into_iter().map(row));
                }
            }
        }
    }
    v
}

/// The plugins among `rows` (what a count counts).
fn plugins(rows: &[Row]) -> usize {
    rows.iter()
        .filter(|r| matches!(r, Row::Plugin { .. }))
        .count()
}

/// Total unique plugins available in the current view (generators + effects as filtered by kind).
pub fn total_count(s: &State) -> usize {
    let (gens, fx) = shown_kinds(&s.palette);
    (if gens { s.plugdb.lists.gens.len() } else { 0 })
        + if fx { s.plugdb.lists.fx.len() } else { 0 }
}

/// Compact footer count (§6.2): "12 plugins", while searching "3 of 12".
pub fn count_text(s: &State, rows: &[Row]) -> String {
    let all = total_count(s);
    let unit = if all == 1 { "plugin" } else { "plugins" };
    if s.palette.query.trim().is_empty() {
        format!("{all} {unit}")
    } else {
        format!("{} of {all}", plugins(rows))
    }
}

/// Full-screen picker count badge: "Total: 12" (or "Total: 12 · 3 shown" while filtering).
pub fn total_text(s: &State, rows: &[Row]) -> String {
    let all = total_count(s);
    if s.palette.query.trim().is_empty() {
        format!("Total: {all}")
    } else {
        format!("Total: {all}  ·  {} shown", plugins(rows))
    }
}

/// Responsive column count for the expanded FL-style Plugin Picker card grid.
pub fn grid_cols(area_w: f32) -> usize {
    ((area_w + CARD_GAP) / (CARD_W + CARD_GAP)).floor().max(2.0) as usize
}

/// Lays out `rows` into a multi-column card grid inside `area_w` px; returns each row's relative rect and total height.
pub fn grid_layout(rows: &[Row], area_w: f32) -> (Vec<ui::Rect>, f32) {
    let cols = grid_cols(area_w);
    let card_w = ((area_w - CARD_GAP * (cols.saturating_sub(1) as f32)) / cols as f32).max(120.0);
    let mut rects = Vec::with_capacity(rows.len());
    let mut y = 0.0_f32;
    let mut col = 0_usize;
    let finish_row = |y: &mut f32, col: &mut usize| {
        if *col > 0 {
            *y += CARD_H + CARD_GAP;
            *col = 0;
        }
    };
    for r in rows {
        match r {
            Row::Head { major, .. } => {
                finish_row(&mut y, &mut col);
                if y > 0.0 {
                    y += if *major { 8.0 } else { 4.0 };
                }
                let h = r.height();
                rects.push(ui::Rect::new(0.0, y, area_w, h));
                y += h + 4.0;
            }
            Row::Note(_) => {
                finish_row(&mut y, &mut col);
                let h = ROW_H;
                rects.push(ui::Rect::new(0.0, y, area_w, h));
                y += h + 4.0;
            }
            Row::Plugin { .. } => {
                let x = col as f32 * (card_w + CARD_GAP);
                rects.push(ui::Rect::new(x, y, card_w, CARD_H));
                col += 1;
                if col >= cols {
                    y += CARD_H + CARD_GAP;
                    col = 0;
                }
            }
        }
    }
    finish_row(&mut y, &mut col);
    (rects, y)
}

/// The window's rect: full workspace overlay when `expanded` ("View All"), else compact floating palette.
pub fn rect(s: &State) -> ui::Rect {
    let work = s.work_rect();
    if s.palette.expanded {
        let pad = 16.0_f32
            .min((work.w - W).max(0.0) * 0.5)
            .min((work.h - crate::views::plugin_palette::MIN_H).max(0.0) * 0.5);
        return ui::Rect::new(
            (work.x + pad).round(),
            (work.y + pad).round(),
            (work.w - 2.0 * pad).max(W).round(),
            (work.h - 2.0 * pad)
                .max(crate::views::plugin_palette::MIN_H)
                .round(),
        );
    }
    ui::Rect::new(s.palette.pos.0, s.palette.pos.1, W, height(work.h))
}

fn height(work_h: f32) -> f32 {
    H.min((work_h - MARGIN).max(crate::views::plugin_palette::MIN_H))
}

/// Whether the palette has the keyboard: it is the window in front (§6.1).
pub fn has_keys(s: &State) -> bool {
    s.z.last() == Some(&Win::PluginPalette)
        && !s.no_focus
        && s.menu_open.is_none()
        && s.playlist.popup.is_none()
        && !s.settings.open
}

/// Whether the palette is shown.
#[cfg(test)]
pub fn is_open(s: &State) -> bool {
    s.shown(Win::PluginPalette)
}

/// What picking the listed plugin `label` runs.
#[cfg(test)]
pub fn cmd_of(s: &State, label: &str) -> Option<Cmd> {
    rows(s)
        .iter()
        .find(|r| matches!(**r, Row::Plugin { effect, at } if entry(s, effect, at).is_some_and(|e| e.label == label)))
        .and_then(|r| pick_cmd(s, r))
}

/// The first plugin row at or after `from` going `dir` (1 or -1), else `from` itself.
fn step(rows: &[Row], from: usize, dir: isize) -> usize {
    let mut i = from as isize;
    loop {
        i += dir;
        if i < 0 || i as usize >= rows.len() {
            return from;
        }
        if matches!(rows[i as usize], Row::Plugin { .. }) {
            return i as usize;
        }
    }
}

fn first(rows: &[Row]) -> usize {
    rows.iter()
        .position(|r| matches!(r, Row::Plugin { .. }))
        .unwrap_or(0)
}

/// Each row's top in the list's content (px), and the content's height.
pub fn tops(rows: &[Row]) -> (Vec<f32>, f32) {
    let mut y = 0.0;
    let tops = rows
        .iter()
        .map(|r| {
            let t = y;
            y += r.height();
            t
        })
        .collect();
    (tops, y)
}

/// Back to the first plugin, the list at its top (a new search, another kind or arrangement).
pub fn reset(s: &mut State) {
    let rows = rows(s);
    s.palette.sel = first(&rows);
    s.palette.scroll = 0.0;
}

/// The list or grid scrolled to keep the highlighted item in view (a heading right above it comes into view too).
fn reveal(s: &mut State, rows: &[Row]) {
    let view = crate::views::plugin_palette::list_h(s);
    let sel = s.palette.sel;
    if s.palette.expanded {
        let area_w = crate::views::plugin_palette::list_w(s);
        let (rects, _) = grid_layout(rows, area_w);
        let Some(&r) = rects.get(sel) else { return };
        let from = match sel.checked_sub(1).map(|i| &rows[i]) {
            Some(Row::Head { .. }) => rects[sel - 1].y,
            _ => r.y,
        };
        let bottom = r.bottom();
        let p = &mut s.palette;
        if from < p.scroll {
            p.scroll = from;
        } else if bottom > p.scroll + view {
            p.scroll = bottom - view;
        }
        return;
    }
    let (tops, _) = tops(rows);
    let Some(&top) = tops.get(sel) else { return };
    let from = match sel.checked_sub(1).map(|i| &rows[i]) {
        Some(Row::Head { .. }) => tops[sel - 1],
        _ => top,
    };
    let bottom = top + rows[sel].height();
    let p = &mut s.palette;
    if from < p.scroll {
        p.scroll = from;
    } else if bottom > p.scroll + view {
        p.scroll = bottom - view;
    }
}

/// Steps up or down by one visual row in the expanded Plugin Picker grid.
fn step_grid_vertical(rows: &[Row], area_w: f32, from: usize, down: bool) -> usize {
    let (rects, _) = grid_layout(rows, area_w);
    let Some(&cur) = rects.get(from) else {
        return from;
    };
    let mut best: Option<(f32, f32, usize)> = None;
    for (i, r) in rows.iter().enumerate() {
        if !matches!(r, Row::Plugin { .. }) || i == from {
            continue;
        }
        let dy = rects[i].y - cur.y;
        let valid = if down { dy > 1.0 } else { dy < -1.0 };
        if !valid {
            continue;
        }
        let vdist = dy.abs();
        let hdist = (rects[i].cx() - cur.cx()).abs();
        let cand = (vdist, hdist, i);
        if best.is_none_or(|b| cand.0 < b.0 - 1.0 || ((cand.0 - b.0).abs() <= 1.0 && cand.1 < b.1))
        {
            best = Some(cand);
        }
    }
    best.map_or(from, |b| b.2)
}

/// What picking plugin row `row` runs: the plugin menu's pick for the target, on the container's track for a container.
pub fn pick_cmd(s: &State, row: &Row) -> Option<Cmd> {
    let Row::Plugin { effect, at } = *row else {
        return None;
    };
    let e = entry(s, effect, at)?;
    let cmd = crate::plugin_menu::pick(s.palette.target, effect, e.index);
    Some(match (s.palette.track, cmd) {
        (Some(t), c @ (Cmd::Mixer(_) | Cmd::Plugin(_))) => Cmd::SlotWin(t, Box::new(c)),
        (_, c) => c,
    })
}

/// Whether a Shift pick keeps the palette open for target `t`, and where the next pick goes then (§6.4).
fn after_pick(t: Target) -> Option<Target> {
    match t {
        Target::All | Target::Gen(None) => Some(t),
        // The slot is taken now: the next one goes into the first empty slot.
        Target::Fx(_) => Some(Target::Fx(None)),
        _ => None,
    }
}

/// Infers the summoning parent window for `target` when no explicit anchor is supplied.
fn infer_anchor(s: &State, target: Target) -> Option<Win> {
    let win = match target {
        Target::Fx(_) => Win::Mixer,
        Target::Gen(_) | Target::Replace(_) => Win::ChannelRack,
        Target::Container(_) | Target::Member(..) | Target::MemberInst(..) => Win::Container,
        Target::Track(_) => Win::Playlist,
        Target::All => return None,
    };
    s.shown(win).then_some(win)
}

impl App {
    /// Opens the plugin palette for `target` with its top-left at `at` (kept in the workspace); for a container,
    /// `track` is the container window's mixer track. Automatically anchors to the summoning window when shown.
    pub fn open_plugin_palette(&mut self, target: Target, at: (f32, f32), track: Option<u16>) {
        let anchor = infer_anchor(&self.state, target);
        self.open_plugin_palette_anchored(target, at, track, anchor, false);
    }

    /// Opens the plugin palette anchored to `anchor` so dragging or closing `anchor` moves or closes the palette too.
    pub fn open_plugin_palette_anchored(
        &mut self,
        target: Target,
        at: (f32, f32),
        track: Option<u16>,
        anchor: Option<Win>,
        replacing: bool,
    ) {
        self.state.keyboard_follows_pointer = false;
        let s = &mut self.state;
        s.menu_open = None;
        s.playlist.popup = None;
        s.settings.open = false;
        s.settings.finding = false;
        s.plugdb.finding = false;
        let work = s.work_rect();
        let h = height(work.h);
        let x = at.0.min(work.right() - W).max(work.x);
        let y = at.1.min(work.bottom() - h).max(work.y);
        let anchor = anchor.filter(|&w| w != Win::PluginPalette && s.shown(w));
        let p = &mut s.palette;
        p.pos = (x.round(), y.round());
        p.target = target;
        p.track = track;
        p.anchor_win = anchor;
        p.replacing = replacing;
        p.expanded = false;
        p.query.clear();
        p.query_cursor = 0;
        p.query_anchor = None;
        reset(s);
        s.raise(Win::PluginPalette);
        self.invalidate();
    }

    /// F8 (§6.1): closes the palette in front, else opens the all-plugins palette at the mouse.
    pub fn toggle_plugin_palette(&mut self) {
        if has_keys(&self.state) {
            self.close_plugin_palette();
        } else {
            self.open_plugin_palette(Target::All, self.mouse, None);
        }
    }

    pub fn close_plugin_palette(&mut self) {
        self.state.palette.expanded = false;
        self.state.hide(Win::PluginPalette);
        self.invalidate();
    }

    /// The palette's controls.
    pub fn palette_act(&mut self, a: PalAct) {
        let s = &mut self.state;
        match a {
            PalAct::Search | PalAct::List => {}
            PalAct::Clear => {
                s.palette.query.clear();
                s.palette.query_cursor = 0;
                s.palette.query_anchor = None;
                reset(s);
            }
            PalAct::Kind(k) => {
                s.palette.kind = k;
                reset(s);
            }
            PalAct::View(v) => {
                s.plugdb.prefs.menu_view = v;
                reset(s);
                self.prefs_changed();
            }
            PalAct::Row(i) => return self.palette_pick(i, self.shift),
            PalAct::Star(i) => {
                let rows = rows(s);
                if let Some(&Row::Plugin { effect, at }) = rows.get(i)
                    && let Some(e) = entry(s, effect, at)
                {
                    let uid = e.uid.clone();
                    s.plugdb.prefs.toggle_favorite(&uid);
                    self.prefs_changed();
                }
            }
            PalAct::Scan => {
                if s.plugdb.progress.is_none() {
                    self.start_scan(db::Mode::Changed);
                }
            }
            PalAct::Manage => self.open_settings(crate::views::settings::PLUGINS),
            PalAct::ViewAll => {
                s.palette.expanded = !s.palette.expanded;
                s.palette.scroll = 0.0;
                let r = rows(s);
                reveal(s, &r);
                self.invalidate();
                return;
            }
            PalAct::Library => {
                let fx_only = kinds_of(s.palette.target) == (false, true);
                let jump = if fx_only {
                    crate::browser::Jump::DbEffects
                } else {
                    crate::browser::Jump::PluginDb
                };
                if let Some(m) = self.browser_cmd(crate::browser::BCmd::Jump(jump)) {
                    self.state.message = Some(m);
                }
            }
        }
        self.damage_win(Win::PluginPalette);
        self.invalidate();
    }

    /// Picks row `i` (§6.4): adds/replaces its plugin, records it in `recent`, and closes the palette; with `keep`
    /// (Shift) it stays open where the target allows another pick.
    fn palette_pick(&mut self, i: usize, keep: bool) {
        let rows = rows(&self.state);
        let Some(row) = rows.get(i) else { return };
        let picked_uid = match *row {
            Row::Plugin { effect, at } => entry(&self.state, effect, at).map(|e| e.uid.clone()),
            _ => None,
        };
        let Some(cmd) = pick_cmd(&self.state, row) else {
            return;
        };
        if let Some(uid) = picked_uid {
            let rec = &mut self.state.palette.recent;
            rec.retain(|u| u != &uid);
            rec.insert(0, uid);
            rec.truncate(MAX_RECENT);
        }
        let next = after_pick(self.state.palette.target).filter(|_| {
            keep && self.state.palette.track.is_none() && !self.state.palette.replacing
        });
        if let Some(m) = crate::playlist::run(self, cmd) {
            self.say(m);
        }
        match next {
            Some(t) => {
                let p = &mut self.state.palette;
                p.target = t;
                p.sel = i;
                self.state.raise(Win::PluginPalette);
            }
            None => {
                self.state.palette.expanded = false;
                self.state.hide(Win::PluginPalette);
            }
        }
        self.invalidate();
    }

    /// The wheel over the list or expanded grid: three rows (or one card row) a notch (§6.4).
    pub fn palette_wheel(&mut self, notches: f32) {
        let s = &mut self.state;
        let r = rows(s);
        let (total, step_px) = if s.palette.expanded {
            let (_, total) = grid_layout(&r, crate::views::plugin_palette::list_w(s));
            (total, CARD_H + CARD_GAP)
        } else {
            let (_, total) = tops(&r);
            (total, WHEEL_ROWS * ROW_H)
        };
        let max = (total - crate::views::plugin_palette::list_h(s)).max(0.0);
        s.palette.scroll = (s.palette.scroll - notches * step_px).clamp(0.0, max);
    }

    /// The palette's keys while it has the keyboard (§6.1, §6.4); returns whether the key was taken. Typed text goes
    /// into the search; shortcuts with Ctrl or Alt (but AltGr's characters) and the function keys are left to the app.
    pub fn palette_key(&mut self, key: &Key, ctrl: bool, alt: bool) -> bool {
        if !self.plugin_palette_has_keyboard() {
            return false;
        }
        let shift = self.shift;
        let rows = rows(&self.state);
        let page =
            ((crate::views::plugin_palette::list_h(&self.state) / ROW_H).floor() as usize).max(1);
        let grid_w = crate::views::plugin_palette::list_w(&self.state);
        let s = &mut self.state;
        let p = &mut s.palette;
        match key {
            Key::Named(NamedKey::Escape) if p.query.is_empty() => {
                self.close_plugin_palette();
                return true;
            }
            Key::Named(NamedKey::Escape) => {
                p.query.clear();
                p.query_cursor = 0;
                p.query_anchor = None;
                reset(s);
            }
            Key::Named(NamedKey::Enter) => {
                let sel = p.sel;
                self.palette_pick(sel, shift);
                return true;
            }
            Key::Named(NamedKey::ArrowDown) => {
                p.sel = if p.expanded {
                    step_grid_vertical(&rows, grid_w, p.sel, true)
                } else {
                    step(&rows, p.sel, 1)
                };
            }
            Key::Named(NamedKey::ArrowUp) => {
                p.sel = if p.expanded {
                    step_grid_vertical(&rows, grid_w, p.sel, false)
                } else {
                    step(&rows, p.sel, -1)
                };
            }
            Key::Named(NamedKey::ArrowRight) if p.expanded && p.query.is_empty() => {
                p.sel = step(&rows, p.sel, 1)
            }
            Key::Named(NamedKey::ArrowLeft) if p.expanded && p.query.is_empty() => {
                p.sel = step(&rows, p.sel, -1)
            }
            Key::Named(NamedKey::PageDown) => {
                p.sel = (0..page).fold(p.sel, |i, _| step(&rows, i, 1))
            }
            Key::Named(NamedKey::PageUp) => {
                p.sel = (0..page).fold(p.sel, |i, _| step(&rows, i, -1))
            }
            Key::Named(NamedKey::Home) if !ctrl => p.sel = first(&rows),
            Key::Named(NamedKey::End) if !ctrl => {
                p.sel = rows
                    .iter()
                    .rposition(|r| matches!(r, Row::Plugin { .. }))
                    .unwrap_or(p.sel)
            }
            // Tab: the next kind, with both kinds listed.
            Key::Named(NamedKey::Tab) if mixed(p) => {
                let at = KINDS.iter().position(|k| k.0 == p.kind).unwrap_or(0);
                let n = KINDS.len();
                p.kind = KINDS[if shift {
                    (at + n - 1) % n
                } else {
                    (at + 1) % n
                }]
                .0;
                reset(s);
            }
            _ => {
                let outcome = crate::line_edit::handle_key(
                    &mut p.query,
                    &mut p.query_cursor,
                    &mut p.query_anchor,
                    key,
                    ctrl,
                    alt,
                    shift,
                );
                if !outcome.handled() {
                    return false;
                }
                if outcome == crate::line_edit::KeyOutcome::Changed {
                    reset(s);
                }
            }
        }
        let rows = self::rows(&self.state);
        reveal(&mut self.state, &rows);
        self.damage_win(Win::PluginPalette);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;

    fn app() -> App {
        let mut app = App::new(None);
        app.state.session.plugins = crate::plugins::Plugins::builtins();
        for name in ["Test Synth", "Bass Drum"] {
            app.state
                .session
                .plugins
                .available
                .push(db::fake(name, host::Kind::Instrument));
        }
        for name in ["Space Reverb", "Delay Lama"] {
            app.state
                .session
                .plugins
                .effects
                .push(db::fake(name, host::Kind::Effect));
        }
        app.state.plugdb.rebuild(&app.state.session.plugins);
        app
    }

    fn type_text(app: &mut App, t: &str) {
        for c in t.chars() {
            let k = if c == ' ' {
                Key::Named(NamedKey::Space)
            } else {
                Key::Character(c.to_string())
            };
            app.key(&k, false, false);
        }
    }

    fn labels(app: &App) -> Vec<String> {
        rows(&app.state)
            .iter()
            .filter_map(|r| match *r {
                Row::Plugin { effect, at } => {
                    entry(&app.state, effect, at).map(|e| e.label.clone())
                }
                _ => None,
            })
            .collect()
    }

    /// F8 opens the palette with the keyboard in its search; typing filters both kinds, ranked by where the text is
    /// found; Esc clears, Esc again closes; F8 closes it too (spec §6.1, §6.3).
    #[test]
    fn typing_searches_and_escape_clears_then_closes() {
        let mut app = app();
        app.key(&Key::Named(NamedKey::F8), false, false);
        assert!(is_open(&app.state) && has_keys(&app.state));
        assert!(rows(&app.state).iter().any(|r| *r
            == Row::Head {
                label: "Instruments".into(),
                major: true
            }));
        type_text(&mut app, "re");
        assert_eq!(app.state.palette.query, "re");
        let found = labels(&app);
        // "Reverb" starts a word of the label; "Delay Lama" holds no "re" (not in its label, vendor or category).
        assert!(found.iter().any(|l| l == "Space Reverb"));
        assert!(!found.iter().any(|l| l == "Delay Lama"));
        assert!(
            !rows(&app.state)
                .iter()
                .any(|r| matches!(r, Row::Head { .. })),
            "results have no headings"
        );
        app.key(&Key::Named(NamedKey::Escape), false, false);
        assert!(app.state.palette.query.is_empty() && is_open(&app.state));
        app.key(&Key::Named(NamedKey::Escape), false, false);
        assert!(!is_open(&app.state));
        app.key(&Key::Named(NamedKey::F8), false, false);
        app.key(&Key::Named(NamedKey::F8), false, false);
        assert!(!is_open(&app.state));
    }

    /// Every word must be found somewhere; the label's start ranks first (§6.3).
    #[test]
    fn search_words_and_ranking() {
        let mut app = app();
        app.open_plugin_palette(Target::All, (0.0, 0.0), None);
        type_text(&mut app, "delay");
        assert_eq!(labels(&app).first().map(String::as_str), Some("Delay Lama"));
        type_text(&mut app, " xyz");
        assert_eq!(rows(&app.state), vec![Row::Note("No plugin matches")]);
    }

    /// The letters typed while the palette has the keyboard never reach the app's shortcuts (L flips PAT / SONG) or
    /// the typing keyboard.
    #[test]
    fn letters_go_to_the_search_not_the_shortcuts() {
        let mut app = app();
        let song = app.state.song_mode();
        app.open_plugin_palette(Target::All, (0.0, 0.0), None);
        type_text(&mut app, "l");
        assert_eq!(app.state.song_mode(), song);
        assert_eq!(app.state.palette.query, "l");
        assert!(
            !app.typing_key(crate::keys::KeyCode::KeyZ, true, false, false),
            "the typing keyboard leaves it alone"
        );
    }

    /// Down / Enter picks the highlighted row: a generator goes to a new channel and the palette closes; Shift+Enter on
    /// an empty slot's palette adds and keeps it open, the next pick going into the first empty slot (§6.4).
    #[test]
    fn enter_picks_and_shift_keeps_it_open() {
        let mut app = app();
        app.open_plugin_palette(Target::Gen(None), (0.0, 0.0), None);
        type_text(&mut app, "test synth");
        let n = app.state.session.project.channels.len();
        app.key(&Key::Named(NamedKey::Enter), false, false);
        assert_eq!(app.state.session.project.channels.len(), n + 1);
        assert!(!is_open(&app.state));

        crate::mixer::select(&mut app.state, 1, false);
        app.open_plugin_palette(Target::Fx(Some(3)), (0.0, 0.0), None);
        type_text(&mut app, "space reverb");
        app.shift = true;
        app.key(&Key::Named(NamedKey::Enter), false, false);
        app.shift = false;
        assert!(is_open(&app.state), "Shift keeps it open");
        assert_eq!(
            crate::edit::mixer::slot_name(&app.state.session, 1, 3).as_deref(),
            Some("Space Reverb")
        );
        assert_eq!(app.state.palette.target, Target::Fx(None));
        app.key(&Key::Named(NamedKey::Enter), false, false);
        assert_eq!(
            crate::edit::mixer::slot_name(&app.state.session, 1, 0).as_deref(),
            Some("Space Reverb"),
            "the first empty slot"
        );
        assert!(!is_open(&app.state));
    }

    /// The kind pills narrow a mixed list; Tab steps through them; an effects-only target has none (§6.2).
    #[test]
    fn kinds_narrow_the_list() {
        let mut app = app();
        app.open_plugin_palette(Target::All, (0.0, 0.0), None);
        app.palette_act(PalAct::Kind(Kind::Effects));
        assert!(
            rows(&app.state)
                .iter()
                .all(|r| !matches!(r, Row::Plugin { effect: false, .. }))
        );
        app.key(&Key::Named(NamedKey::Tab), false, false);
        assert_eq!(app.state.palette.kind, Kind::All);
        app.palette_act(PalAct::Kind(Kind::Instruments));
        app.open_plugin_palette(Target::Fx(None), (0.0, 0.0), None);
        assert!(!mixed(&app.state.palette));
        assert!(
            rows(&app.state)
                .iter()
                .all(|r| !matches!(r, Row::Plugin { effect: false, .. })),
            "the kind pills do not apply"
        );
        assert_eq!(title(&app.state.palette), "Add effect");
    }

    /// The highlight skips headings and stays in view; the window stays its own size with hundreds of plugins and
    /// keeps inside the workspace (§6.1, §6.4).
    #[test]
    fn many_plugins_scroll_inside_a_fixed_window() {
        let mut app = app();
        for i in 0..400 {
            app.state.session.plugins.available.push(db::fake(
                &format!("Many Synth {i:03}"),
                host::Kind::Instrument,
            ));
        }
        app.state.plugdb.rebuild(&app.state.session.plugins);
        app.state.screen = (1366.0, 768.0);
        app.open_plugin_palette(Target::Gen(None), (1300.0, 700.0), None);
        let r = rect(&app.state);
        let work = app.state.work_rect();
        assert!(
            r.right() <= work.right() && r.bottom() <= work.bottom() && r.h <= H,
            "{r:?}"
        );
        let rows0 = rows(&app.state);
        assert!(matches!(rows0[app.state.palette.sel], Row::Plugin { .. }));
        for _ in 0..60 {
            app.key(&Key::Named(NamedKey::ArrowDown), false, false);
        }
        let rows1 = rows(&app.state);
        assert!(matches!(rows1[app.state.palette.sel], Row::Plugin { .. }));
        let (tops, _) = tops(&rows1);
        let top = tops[app.state.palette.sel];
        let view = crate::views::plugin_palette::list_h(&app.state);
        assert!(
            top >= app.state.palette.scroll && top + ROW_H <= app.state.palette.scroll + view,
            "in view"
        );
        app.key(&Key::Named(NamedKey::End), false, false);
        app.palette_wheel(-1000.0);
        assert!(app.state.palette.scroll > 0.0);
    }

    #[test]
    fn search_typing_does_not_animate_list_rows() {
        let mut app = app();
        crate::anim::set_clock(true);
        crate::anim::set_level(crate::anim::Level::Polished);
        app.open_plugin_palette(Target::All, (100.0, 100.0), None);
        // Settle past the open animation window.
        crate::anim::advance(400);
        let r0 = rows(&app.state);
        let (t0, _) = tops(&r0);
        app.state
            .motion
            .borrow_mut()
            .palette_list(&r0, &t0, 0.0, 300.0, &app.state.palette.query);
        type_text(&mut app, "re");
        let r1 = rows(&app.state);
        let (t1, _) = tops(&r1);
        app.state
            .motion
            .borrow_mut()
            .palette_list(&r1, &t1, 0.0, 300.0, &app.state.palette.query);
        assert!(
            !app.state.motion.borrow().list_moving(),
            "typing in search must not trigger row glide"
        );
        crate::anim::set_clock(false);
    }

    #[test]
    fn view_all_toggles_expanded_picker_with_total_count_and_star() {
        let mut app = app();
        app.open_plugin_palette(Target::All, (100.0, 100.0), None);
        assert!(is_open(&app.state) && !app.state.palette.expanded);
        app.palette_act(PalAct::ViewAll);
        assert!(is_open(&app.state) && app.state.palette.expanded);
        assert!(
            !app.state.settings.open,
            "View All opens the giant plugin picker, not Settings"
        );
        let r = rows(&app.state);
        assert!(total_text(&app.state, &r).starts_with("Total: "));
        // Direct star toggle inside the palette/picker.
        let idx = r
            .iter()
            .position(|row| matches!(row, Row::Plugin { .. }))
            .unwrap();
        let Row::Plugin { effect, at } = r[idx] else {
            unreachable!()
        };
        let uid = entry(&app.state, effect, at).unwrap().uid.clone();
        assert!(!app.state.plugdb.prefs.is_favorite(&uid));
        app.palette_act(PalAct::Star(idx));
        assert!(app.state.plugdb.prefs.is_favorite(&uid));
        // Compact toggle restores compact palette.
        app.palette_act(PalAct::ViewAll);
        assert!(is_open(&app.state) && !app.state.palette.expanded);
    }

    #[test]
    fn replace_mode_sets_replace_title() {
        let mut app = app();
        app.open_plugin_palette_anchored(
            Target::Fx(Some(0)),
            (100.0, 100.0),
            None,
            Some(Win::Mixer),
            true,
        );
        assert_eq!(title(&app.state.palette), "Replace effect");
        app.open_plugin_palette_anchored(
            Target::Replace(0),
            (100.0, 100.0),
            None,
            Some(Win::ChannelRack),
            true,
        );
        assert_eq!(title(&app.state.palette), "Replace instrument");
    }

    #[test]
    fn anchored_palette_follows_parent_window_hide() {
        let mut app = app();
        app.state.raise(Win::Mixer);
        app.open_plugin_palette(Target::Fx(Some(0)), (200.0, 200.0), None);
        assert_eq!(app.state.palette.anchor_win, Some(Win::Mixer));
        app.state.raise(Win::Mixer);
        assert_eq!(
            app.state.z.last(),
            Some(&Win::PluginPalette),
            "palette stays above anchored parent"
        );
        app.state.hide(Win::Mixer);
        assert!(
            !is_open(&app.state),
            "closing parent closes anchored palette"
        );
    }
}

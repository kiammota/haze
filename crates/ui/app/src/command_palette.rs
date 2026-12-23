// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Global Command Palette (`Ctrl+Shift+P`): unified fuzzy search across menu commands,
//! Settings categories & options, and installed Instruments / Effects.

use crate::app::{Action, App};
use crate::keys::{Key, NamedKey};
use crate::views::{command_palette as view, menus, settings};

#[derive(Debug, Clone, Default)]
pub struct CommandPaletteUi {
    pub open: bool,
    pub query: String,
    pub cursor: usize,
    pub anchor: Option<usize>,
    pub selected: usize,
    pub top: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PalCmd {
    Backdrop,
    Query,
    Clear,
    Row(usize),
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Command,
    Setting,
    Instrument,
    Effect,
}

impl EntryKind {
    pub fn tag(self) -> &'static str {
        match self {
            EntryKind::Command => "CMD",
            EntryKind::Setting => "SET",
            EntryKind::Instrument => "INST",
            EntryKind::Effect => "FX",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum PaletteCmd {
    MenuPick(usize, usize),
    OpenSettingsTab { tab: usize, find: Option<String> },
    AddGenerator(usize),
    AddEffect(usize),
    AppAction(Action),
}

#[derive(Debug, Clone, PartialEq)]
pub struct PaletteEntry {
    pub kind: EntryKind,
    pub label: String,
    pub subtitle: String,
    pub shortcut: String,
    pub cmd: PaletteCmd,
    pub score: i32,
}

/// Fuzzy & multi-word scorer: returns `None` when `query` does not match `title`/`subtitle`.
pub fn fuzzy_score(query: &str, title: &str, subtitle: &str) -> Option<i32> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Some(0);
    }
    let tl = title.to_ascii_lowercase();
    let sl = subtitle.to_ascii_lowercase();
    if tl == q {
        return Some(2_000);
    }
    if tl.starts_with(&q) {
        return Some(1_500 - (tl.len() as i32));
    }
    if let Some(pos) = tl.find(&q) {
        let word_start = pos == 0 || !tl.as_bytes()[pos - 1].is_ascii_alphanumeric();
        return Some(if word_start { 1_100 } else { 850 } - pos as i32 * 2);
    }
    let combined = format!("{tl} {sl}");
    let tokens: Vec<&str> = q.split_whitespace().collect();
    if tokens.len() > 1 && tokens.iter().all(|t| combined.contains(t)) {
        return Some(750 + tokens.iter().map(|t| if tl.contains(t) { 40 } else { 10 }).sum::<i32>());
    }
    if let Some(pos) = sl.find(&q) {
        return Some(620 - pos as i32);
    }
    subseq_score(&q, &tl).map(|s| s + 200).or_else(|| subseq_score(&q, &sl))
}

fn subseq_score(needle: &str, hay: &str) -> Option<i32> {
    let mut nb = needle.chars().filter(|c| !c.is_whitespace());
    let mut cur = nb.next()?;
    let mut score = 100i32;
    let mut last_idx: Option<usize> = None;
    let hchars: Vec<char> = hay.chars().collect();
    for (idx, &hc) in hchars.iter().enumerate() {
        if hc == cur {
            let boundary = idx == 0 || !hchars[idx - 1].is_ascii_alphanumeric();
            if boundary {
                score += 24;
            }
            if let Some(prev) = last_idx {
                if idx == prev + 1 {
                    score += 18;
                } else {
                    score -= (idx - prev) as i32;
                }
            }
            last_idx = Some(idx);
            match nb.next() {
                Some(next) => cur = next,
                None => return Some(score.max(1)),
            }
        }
    }
    None
}

fn row_searchable_labels(row: &settings::Row, out: &mut Vec<String>) {
    match row {
        settings::Row::Check(l, _)
        | settings::Row::Off(l, _)
        | settings::Row::Combo(_, _, l)
        | settings::Row::Value(_, l)
        | settings::Row::ValueR(l, _)
        | settings::Row::Slider(l, _) => out.push((*l).to_string()),
        settings::Row::Check2(a, _, b, _) => {
            out.push((*a).to_string());
            out.push((*b).to_string());
        }
        settings::Row::Buttons(bs) => {
            for &(l, _) in bs {
                out.push(l.to_string());
            }
        }
        settings::Row::Pair(a, b) => {
            row_searchable_labels(a, out);
            row_searchable_labels(b, out);
        }
        settings::Row::ShortcutItem(i) => {
            if let Some(c) = crate::shortcuts::ROWS.get(*i) {
                out.push(c.label.to_string());
            }
        }
        settings::Row::ShortcutRef(act, _) => out.push((*act).to_string()),
        _ => {}
    }
}

/// Builds the filtered, ranked list of palette entries from the current application state.
pub fn collect_entries(s: &crate::app::State, query: &str) -> Vec<PaletteEntry> {
    let mut entries = Vec::new();
    let q_trimmed = query.trim();

    // 1. Direct workspace actions & menu commands across the 6 unified menus.
    for (menu_title, shortcut, label, act) in [
        ("Project", "Space", "Play / Pause transport", Action::Play),
        ("Project", "Ctrl+Space", "Stop transport", Action::Stop),
        ("Settings", "Ctrl+,", "Open Settings...", Action::OpenSettings),
        ("Plugins", "", "Install plugin bundle / file...", Action::Settings(settings::SAct::Plug(settings::Plug::Install))),
    ] {
        if let Some(score) = fuzzy_score(query, label, menu_title) {
            entries.push(PaletteEntry {
                kind: EntryKind::Command,
                label: label.to_string(),
                subtitle: menu_title.to_string(),
                shortcut: shortcut.to_string(),
                cmd: PaletteCmd::AppAction(act),
                score: score + if q_trimmed.is_empty() { 40 } else { 80 },
            });
        }
    }

    for menu in menus::bar_model(s) {
        for row in menu.rows {
            let Some((mi, i)) = row.pick else { continue };
            if row.label.starts_with("Command palette") || row.label.starts_with("Settings...") {
                continue;
            }
            if let Some(score) = fuzzy_score(query, &row.label, &menu.title) {
                entries.push(PaletteEntry {
                    kind: EntryKind::Command,
                    label: row.label,
                    subtitle: menu.title.clone(),
                    shortcut: row.shortcut.to_string(),
                    cmd: PaletteCmd::MenuPick(mi, i),
                    score: score + 50,
                });
            }
        }
    }

    // 2. Unified Settings tabs & groups.
    for (idx, (title, desc, _scope)) in settings::TABS.iter().enumerate() {
        let label = format!("Settings: {title}");
        if let Some(score) = fuzzy_score(query, &label, desc) {
            entries.push(PaletteEntry {
                kind: EntryKind::Setting,
                label,
                subtitle: (*desc).to_string(),
                shortcut: if idx == settings::GENERAL { "Ctrl+," } else { "" }.into(),
                cmd: PaletteCmd::OpenSettingsTab { tab: idx, find: None },
                score: score + 30,
            });
        }
        if !q_trimmed.is_empty() {
            for gr in settings::page(idx, s) {
                let mut child_labels = Vec::new();
                for r in &gr.rows {
                    row_searchable_labels(r, &mut child_labels);
                }
                let extra = format!("{title} {}", child_labels.join(" "));
                if !gr.title.is_empty()
                    && let Some(score) = fuzzy_score(query, gr.title, &extra)
                {
                    entries.push(PaletteEntry {
                        kind: EntryKind::Setting,
                        label: format!("Setting: {} › {}", title, gr.title),
                        subtitle: if child_labels.is_empty() {
                            (*title).to_string()
                        } else {
                            child_labels.into_iter().take(3).collect::<Vec<_>>().join(" • ")
                        },
                        shortcut: String::new(),
                        cmd: PaletteCmd::OpenSettingsTab { tab: idx, find: Some(gr.title.to_string()) },
                        score: score + 20,
                    });
                }
            }
        }
    }
    if let Some(score) = fuzzy_score(query, "Settings: About Haze", "Version, updates & links") {
        entries.push(PaletteEntry {
            kind: EntryKind::Setting,
            label: "Settings: About Haze".into(),
            subtitle: "Version, build info & links".into(),
            shortcut: String::new(),
            cmd: PaletteCmd::OpenSettingsTab { tab: settings::ABOUT, find: None },
            score: score + 25,
        });
    }

    // 3. Installed instruments & effects (respecting Hidden filters; favorites rank higher).
    for g in &s.plugdb.lists.gens {
        let sub = format!("Add instrument to Channel Rack • {} • {}", crate::plugin_db::format_label(g.format), g.vendor);
        if let Some(score) = fuzzy_score(query, &g.name, &sub) {
            entries.push(PaletteEntry {
                kind: EntryKind::Instrument,
                label: g.name.clone(),
                subtitle: sub,
                shortcut: String::new(),
                cmd: PaletteCmd::AddGenerator(g.index),
                score: score + if g.favorite { 35 } else { 0 },
            });
        }
    }
    for fx in &s.plugdb.lists.fx {
        let sub = format!("Add effect to Mixer track • {} • {}", crate::plugin_db::format_label(fx.format), fx.vendor);
        if let Some(score) = fuzzy_score(query, &fx.name, &sub) {
            entries.push(PaletteEntry {
                kind: EntryKind::Effect,
                label: fx.name.clone(),
                subtitle: sub,
                shortcut: String::new(),
                cmd: PaletteCmd::AddEffect(fx.index),
                score: score + if fx.favorite { 35 } else { 0 },
            });
        }
    }

    if !q_trimmed.is_empty() {
        entries.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.label.cmp(&b.label)));
    }
    entries
}

impl App {
    pub fn toggle_command_palette(&mut self) {
        if self.state.cmd_palette.open {
            self.close_command_palette();
        } else {
            self.open_command_palette();
        }
    }

    pub fn open_command_palette(&mut self) {
        let p = &mut self.state.cmd_palette;
        p.open = true;
        p.selected = 0;
        p.top = 0;
        p.cursor = p.query.len();
        p.anchor = (!p.query.is_empty()).then_some(0);
        self.state.menu_open = None;
        self.state.menu_sub = None;
        self.state.menu_sel = None;
        self.invalidate();
    }

    pub fn close_command_palette(&mut self) {
        self.state.cmd_palette.open = false;
        self.invalidate();
    }

    pub fn command_palette_act(&mut self, a: PalCmd) {
        match a {
            PalCmd::Backdrop | PalCmd::Close => self.close_command_palette(),
            PalCmd::Query => {}
            PalCmd::Clear => {
                let p = &mut self.state.cmd_palette;
                p.query.clear();
                p.cursor = 0;
                p.anchor = None;
                p.selected = 0;
                p.top = 0;
                self.invalidate();
            }
            PalCmd::Row(i) => {
                let entries = collect_entries(&self.state, &self.state.cmd_palette.query);
                if let Some(entry) = entries.into_iter().nth(i) {
                    self.execute_palette_entry(entry);
                }
            }
        }
    }

    pub fn execute_palette_entry(&mut self, entry: PaletteEntry) {
        self.state.cmd_palette.open = false;
        match entry.cmd {
            PaletteCmd::MenuPick(mi, i) => match menus::pick(mi, i) {
                Action::MenuItem(m, it) => self.menu_item(m, it),
                other => self.act(other),
            },
            PaletteCmd::OpenSettingsTab { tab, find } => {
                self.open_settings(tab);
                if let Some(q) = find {
                    self.state.settings.find = q;
                    self.state.settings.find_cursor = self.state.settings.find.len();
                    self.state.settings.find_anchor = None;
                    self.state.settings.scroll = 0.0;
                } else {
                    self.state.settings.find.clear();
                    self.state.settings.find_cursor = 0;
                    self.state.settings.find_anchor = None;
                }
            }
            PaletteCmd::AddGenerator(idx) => {
                if let Some(msg) = crate::plugin_menu::add_generator(self, idx, None) {
                    self.state.message = Some(msg);
                } else {
                    self.state.message = Some(format!("Added instrument {}", entry.label));
                }
            }
            PaletteCmd::AddEffect(idx) => {
                if let Some(msg) = crate::plugin_menu::add_effect(self, idx, None) {
                    self.state.message = Some(msg);
                }
            }
            PaletteCmd::AppAction(Action::Settings(settings::SAct::Plug(settings::Plug::Install))) => {
                self.install_plugin_dialog();
            }
            PaletteCmd::AppAction(act) => self.act(act),
        }
        self.invalidate();
    }

    pub fn command_palette_key(&mut self, key: &Key, ctrl: bool, alt: bool, shift: bool) -> bool {
        if !self.state.cmd_palette.open {
            return false;
        }
        let n = collect_entries(&self.state, &self.state.cmd_palette.query).len();
        let p = &mut self.state.cmd_palette;
        match key {
            Key::Named(NamedKey::Escape) => {
                if p.query.is_empty() {
                    self.close_command_palette();
                } else {
                    p.query.clear();
                    p.cursor = 0;
                    p.anchor = None;
                    p.selected = 0;
                    p.top = 0;
                    self.invalidate();
                }
                return true;
            }
            Key::Named(NamedKey::ArrowDown) => {
                if n > 0 {
                    p.selected = (p.selected + 1).min(n - 1);
                    if p.selected >= p.top + view::VISIBLE_ROWS {
                        p.top = p.selected + 1 - view::VISIBLE_ROWS;
                    }
                }
                self.invalidate();
                return true;
            }
            Key::Named(NamedKey::ArrowUp) => {
                if p.selected > 0 {
                    p.selected -= 1;
                    if p.selected < p.top {
                        p.top = p.selected;
                    }
                }
                self.invalidate();
                return true;
            }
            Key::Named(NamedKey::PageDown) => {
                if n > 0 {
                    p.selected = (p.selected + view::VISIBLE_ROWS).min(n - 1);
                    if p.selected >= p.top + view::VISIBLE_ROWS {
                        p.top = p.selected + 1 - view::VISIBLE_ROWS;
                    }
                }
                self.invalidate();
                return true;
            }
            Key::Named(NamedKey::PageUp) => {
                p.selected = p.selected.saturating_sub(view::VISIBLE_ROWS);
                if p.selected < p.top {
                    p.top = p.selected;
                }
                self.invalidate();
                return true;
            }
            Key::Named(NamedKey::Enter) => {
                let (idx, q) = (p.selected, p.query.clone());
                let entries = collect_entries(&self.state, &q);
                if let Some(entry) = entries.into_iter().nth(idx) {
                    self.execute_palette_entry(entry);
                }
                return true;
            }
            _ => {}
        }

        let outcome = crate::line_edit::handle_key(
            &mut p.query,
            &mut p.cursor,
            &mut p.anchor,
            key,
            ctrl,
            alt,
            shift,
        );
        if outcome == crate::line_edit::KeyOutcome::Changed {
            p.selected = 0;
            p.top = 0;
        }
        self.invalidate();
        true
    }

    pub fn command_palette_wheel(&mut self, delta: f32) {
        let entries = collect_entries(&self.state, &self.state.cmd_palette.query);
        let max_top = entries.len().saturating_sub(view::VISIBLE_ROWS);
        let p = &mut self.state.cmd_palette;
        let next = (p.top as f32 - delta * 3.0).round().clamp(0.0, max_top as f32) as usize;
        p.top = next;
        self.invalidate();
    }
}

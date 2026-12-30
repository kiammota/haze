// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Global Command Palette (`Ctrl+Shift+P`): unified fuzzy search across menu commands,
//! Settings categories & options, and installed Instruments / Effects.

use crate::app::{Action, App};
use crate::keys::{Key, NamedKey};
use crate::views::{command_palette as view, menus, settings};

#[derive(Debug, Clone, Default)]
pub struct PaletteCache {
    catalog_key: (usize, usize, usize, usize),
    catalog: Vec<CatalogEntry>,
    last_query: Option<(String, usize)>,
    last_entries: Vec<PaletteEntry>,
}

#[derive(Debug, Clone)]
struct CatalogEntry {
    id: String,
    kind: EntryKind,
    label: String,
    subtitle: String,
    shortcut: String,
    cmd: PaletteCmd,
    base_bonus: i32,
    only_when_querying: bool,
    prep_label: crate::fuzzy::PreparedText,
    prep_sub: crate::fuzzy::PreparedText,
}

#[derive(Debug, Clone, Default)]
pub struct CommandPaletteUi {
    pub open: bool,
    pub query: String,
    pub cursor: usize,
    pub anchor: Option<usize>,
    pub selected: usize,
    pub top: usize,
    pub history: crate::fuzzy::UsageHistory,
    pub cache: std::cell::RefCell<PaletteCache>,
    pub history_epoch: usize,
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
    pub id: String,
    pub kind: EntryKind,
    pub label: String,
    pub subtitle: String,
    pub shortcut: String,
    pub cmd: PaletteCmd,
    pub score: i32,
    pub label_indices: Vec<usize>,
    pub sub_indices: Vec<usize>,
}

/// Shared fuzzy scorer backed by [`crate::fuzzy`].
pub fn fuzzy_score(query: &str, title: &str, subtitle: &str) -> Option<i32> {
    crate::fuzzy::fuzzy_match(query, title, subtitle).map(|m| m.score)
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
        settings::Row::Binding(slot, _) => out.push(
            crate::shortcuts::bindings::COMMANDS[slot.command]
                .label
                .into(),
        ),
        settings::Row::MotionTuning => {
            out.push("Smooth & animation tuning (debug)".to_string());
            for p in &crate::motion::TUNING_PARAMS {
                out.push(p.label.to_string());
            }
        }
        _ => {}
    }
}

// The catalog entry fields are provided explicitly at each call site.
#[allow(clippy::too_many_arguments)]
fn push_catalog_item(
    out: &mut Vec<CatalogEntry>,
    id: String,
    kind: EntryKind,
    label: String,
    subtitle: String,
    shortcut: String,
    cmd: PaletteCmd,
    base_bonus: i32,
    only_when_querying: bool,
) {
    let prep_label = crate::fuzzy::PreparedText::new(&label);
    let prep_sub = crate::fuzzy::PreparedText::new(&subtitle);
    out.push(CatalogEntry {
        id,
        kind,
        label,
        subtitle,
        shortcut,
        cmd,
        base_bonus,
        only_when_querying,
        prep_label,
        prep_sub,
    });
}

fn build_catalog(s: &crate::app::State) -> Vec<CatalogEntry> {
    let mut out = Vec::with_capacity(256);

    // 1. Direct workspace actions & menu commands across the 6 unified menus.
    for (id, menu_title, shortcut, label, act) in [
        (
            "act:play",
            "Project",
            "global_play_pause",
            "Play / Pause transport",
            Action::Play,
        ),
        ("act:stop", "Project", "", "Stop transport", Action::Stop),
        (
            "act:settings",
            "Settings",
            "global_settings",
            "Open Settings...",
            Action::OpenSettings,
        ),
        (
            "act:install_plugin",
            "Plugins • VST2 VST3 CLAP",
            "",
            "Install plugin bundle / file...",
            Action::Settings(settings::SAct::Plug(settings::Plug::Install)),
        ),
    ] {
        push_catalog_item(
            &mut out,
            id.into(),
            EntryKind::Command,
            label.into(),
            menu_title.into(),
            s.settings.bindings.primary_label(shortcut),
            PaletteCmd::AppAction(act),
            80,
            false,
        );
    }

    for menu in menus::bar_model(s) {
        for row in menu.rows {
            let Some((mi, i)) = row.pick else { continue };
            if row.label.starts_with("Command palette") || row.label.starts_with("Settings...") {
                continue;
            }
            let id = format!("menu:{mi}:{i}:{}", row.label);
            push_catalog_item(
                &mut out,
                id,
                EntryKind::Command,
                row.label,
                menu.title.clone(),
                row.shortcut,
                PaletteCmd::MenuPick(mi, i),
                50,
                false,
            );
        }
    }

    // 2. Unified Settings tabs & groups.
    for (idx, (title, desc, _scope)) in settings::TABS.iter().enumerate() {
        let label = format!("Settings: {title}");
        push_catalog_item(
            &mut out,
            format!("set:tab:{idx}"),
            EntryKind::Setting,
            label,
            (*desc).into(),
            if idx == settings::GENERAL {
                s.settings.bindings.primary_label("global_settings")
            } else {
                String::new()
            },
            PaletteCmd::OpenSettingsTab {
                tab: idx,
                find: None,
            },
            30,
            false,
        );
        for gr in settings::page(idx, s) {
            if gr.title.is_empty() {
                continue;
            }
            let mut child_labels = Vec::new();
            for r in &gr.rows {
                row_searchable_labels(r, &mut child_labels);
            }
            let sub = if child_labels.is_empty() {
                (*title).to_string()
            } else {
                format!("{title} • {}", child_labels.join(" • "))
            };
            push_catalog_item(
                &mut out,
                format!("set:group:{idx}:{}", gr.title),
                EntryKind::Setting,
                format!("Setting: {} › {}", title, gr.title),
                sub,
                String::new(),
                PaletteCmd::OpenSettingsTab {
                    tab: idx,
                    find: Some(gr.title.to_string()),
                },
                20,
                true,
            );
            for cl in child_labels {
                if !cl.is_empty() && !cl.eq_ignore_ascii_case(gr.title) {
                    push_catalog_item(
                        &mut out,
                        format!("set:opt:{idx}:{}:{cl}", gr.title),
                        EntryKind::Setting,
                        format!("Setting: {title} › {cl}"),
                        format!("{title} • {}", gr.title),
                        String::new(),
                        PaletteCmd::OpenSettingsTab {
                            tab: idx,
                            find: Some(cl),
                        },
                        18,
                        true,
                    );
                }
            }
        }
    }
    push_catalog_item(
        &mut out,
        "set:about".into(),
        EntryKind::Setting,
        "Settings: About Haze".into(),
        "Version, updates & links".into(),
        String::new(),
        PaletteCmd::OpenSettingsTab {
            tab: settings::ABOUT,
            find: None,
        },
        25,
        false,
    );

    // 3. Installed instruments & effects (favorites receive slight boost).
    for g in &s.plugdb.lists.gens {
        let sub = format!(
            "Add instrument to Channel Rack • {} • {}",
            crate::plugin_db::format_label(g.format),
            g.vendor
        );
        push_catalog_item(
            &mut out,
            format!("inst:{}", g.name),
            EntryKind::Instrument,
            g.name.clone(),
            sub,
            String::new(),
            PaletteCmd::AddGenerator(g.index),
            if g.favorite { 35 } else { 0 },
            false,
        );
    }
    for fx in &s.plugdb.lists.fx {
        let sub = format!(
            "Add effect to Mixer track • {} • {}",
            crate::plugin_db::format_label(fx.format),
            fx.vendor
        );
        push_catalog_item(
            &mut out,
            format!("fx:{}", fx.name),
            EntryKind::Effect,
            fx.name.clone(),
            sub,
            String::new(),
            PaletteCmd::AddEffect(fx.index),
            if fx.favorite { 35 } else { 0 },
            false,
        );
    }

    out
}

/// Returns filtered, ranked, and highlighted Command Palette entries using cached catalog & query memoization.
pub fn collect_entries(s: &crate::app::State, query: &str) -> Vec<PaletteEntry> {
    let key = (
        s.plugdb.lists.gens.len(),
        s.plugdb.lists.fx.len(),
        s.plugdb.lists.gens.iter().filter(|g| g.favorite).count(),
        s.plugdb.lists.fx.iter().filter(|f| f.favorite).count(),
    );
    let mut cache = s.cmd_palette.cache.borrow_mut();
    if cache.catalog_key != key || cache.catalog.is_empty() {
        cache.catalog = build_catalog(s);
        cache.catalog_key = key;
        cache.last_query = None;
    }

    let q_trimmed = query.trim();
    if let Some((ref lq, epoch)) = cache.last_query
        && lq == q_trimmed
        && epoch == s.cmd_palette.history_epoch
    {
        return cache.last_entries.clone();
    }

    let pq = crate::fuzzy::PreparedQuery::new(q_trimmed);
    let mut entries = Vec::with_capacity(cache.catalog.len());
    for item in &cache.catalog {
        if pq.is_empty() && item.only_when_querying {
            continue;
        }
        let m = if pq.is_empty() {
            crate::fuzzy::Match::default()
        } else {
            let Some(m) = crate::fuzzy::match_prepared(&pq, &item.prep_label, Some(&item.prep_sub))
            else {
                continue;
            };
            m
        };
        let hist_boost = s.cmd_palette.history.boost(&item.id);
        let score = if pq.is_empty() {
            item.base_bonus / 2 + hist_boost
        } else {
            m.score + item.base_bonus + hist_boost
        };
        entries.push(PaletteEntry {
            id: item.id.clone(),
            kind: item.kind,
            label: item.label.clone(),
            subtitle: item.subtitle.clone(),
            shortcut: item.shortcut.clone(),
            cmd: item.cmd.clone(),
            score,
            label_indices: m.title_indices,
            sub_indices: m.subtitle_indices,
        });
    }

    if !pq.is_empty() {
        entries.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.label.cmp(&b.label)));
    }
    cache.last_query = Some((q_trimmed.to_string(), s.cmd_palette.history_epoch));
    cache.last_entries = entries.clone();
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
        crate::focus::blur_inline_text_inputs_except(self, None);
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
        self.state.cmd_palette.history.record(&entry.id);
        self.state.cmd_palette.history_epoch = self.state.cmd_palette.history_epoch.wrapping_add(1);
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
            PaletteCmd::AppAction(Action::Settings(settings::SAct::Plug(
                settings::Plug::Install,
            ))) => {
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
        let next = (p.top as f32 - delta * 3.0)
            .round()
            .clamp(0.0, max_top as f32) as usize;
        p.top = next;
        self.invalidate();
    }
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

impl App {
    /// Browser actions; returns whether `a` was one.
    pub fn browser_act(&mut self, a: &Action) -> bool {
        if *a == Action::BrowserSplitter {
            self.browser_split_press();
            return true;
        }
        match *a {
            Action::BrowserWavePlay => {
                self.browser_wave_play();
                return true;
            }
            // A click on the waveform plays the sample again from its start, wherever it lands (§7b).
            Action::BrowserWave => {
                if let Some(path) = view::wave_sample(&self.state) {
                    self.preview_sample(&path);
                }
                return true;
            }
            _ => {}
        }
        let s = &mut self.state;
        match *a {
            Action::BrowserTab(i) => {
                s.browser_tab = i;
                s.browser_scroll = 0.0;
            }
            Action::BrowserCollapse => {
                let tab = format!("{}:", s.browser_tab);
                s.browser_open.retain(|k| !k.starts_with(&tab));
                s.browser_scroll = 0.0;
            }
            Action::BrowserReread => reread(s),
            Action::BrowserList => {}
            Action::BrowserMenu => {
                let (x, y) = view::menu_at(s);
                let open = s.playlist.popup.as_ref().is_some_and(|p| p.x == x && p.y == y);
                s.playlist.popup =
                    if open { None } else { Some(Popup { x, y, items: options_menu(s), sub: None, scroll: [0; 2] }) };
            }
            Action::BrowserSearch => {
                let x = self.mouse.0;
                let shift = self.shift;
                let s = &mut self.state;
                let now = crate::anim::now();
                let ch = search_hit_char(s, x);
                let double = s.browser_search_focus
                    && s.browser_search_click
                        .is_some_and(|(t, prev)| prev == ch && now.duration_since(t).as_millis() < 400);
                s.browser_search_click = if double { None } else { Some((now, ch)) };
                s.browser_search_focus = true;
                if double && !s.browser_search.is_empty() {
                    let (lo, hi) = word_bounds(&s.browser_search, ch);
                    s.browser_search_anchor = (lo != hi).then_some(lo);
                    s.browser_search_cursor = hi;
                    self.drag = None;
                } else {
                    let anchor = if shift {
                        s.browser_search_anchor
                            .unwrap_or(s.browser_search_cursor.min(search_char_len(&s.browser_search)))
                    } else {
                        ch
                    };
                    s.browser_search_cursor = ch;
                    s.browser_search_anchor = (ch != anchor).then_some(anchor);
                    self.drag = Some(Drag::BrowserSearchSelect { anchor });
                }
                self.invalidate();
                crate::focus::sync_focus_midi_guard(self);
                return true;
            }
            // The cross that stands in for the magnifier while there is text (spec §5).
            Action::BrowserClear => {
                clear_search(s);
                s.browser_search_focus = false;
                s.browser_scroll = 0.0;
            }
            Action::BrowserRow(i) => {
                let rows = view::rows(s);
                let Some(row) = rows.get(i).cloned() else { return true };
                // Ctrl and Shift select several rows; a double click opens a project or MIDI file (spec §12).
                let click = crate::browser_pick::click(s, &rows, i, self.ctrl, self.shift);
                let several = matches!(click, crate::browser_pick::Click::Extend | crate::browser_pick::Click::Keep);
                if click == crate::browser_pick::Click::Double
                    && let Some(path) = crate::browser_pick::openable(&row)
                {
                    self.browser_open_file(path);
                    self.invalidate();
                    return true;
                }
                let s = &mut self.state;
                // The selection is `click`'s when several rows are; the row's own action is done all the same.
                if !several {
                    select(s, &row.key);
                }
                if row.open.is_some() && !s.browser_open.remove(&row.key) {
                    s.browser_open.insert(row.key.clone());
                }
                match row.item {
                    Item::Pattern(n) => {
                        s.set_pattern(n);
                    }
                    Item::Channel(c) => {
                        s.selected_channel = c;
                        s.rack.select_only(c);
                    }
                    Item::History(e) => s.message = crate::history_ui::go_to(s, e),
                    _ => {}
                }
                if let Item::Sample(path) = &row.item {
                    self.preview_sample(path);
                } else if !several {
                    self.stop_browser_preview();
                }
                let s = &mut self.state;
                s.browser_scroll = s.browser_scroll.min(view::max_scroll(s));
                if !matches!(row.item, Item::None | Item::File(_) | Item::History(_)) {
                    self.drag =
                        Some(Drag::Transfer { item: row.item, label: row.label, m0: self.mouse, started: false });
                }
            }
            _ => return false,
        }
        self.invalidate();
        true
    }

    /// A browser options-menu command (spec §4); returns a message.
    pub fn browser_cmd(&mut self, c: BCmd) -> Option<String> {
        self.invalidate();
        let s = &mut self.state;
        match c {
            BCmd::Find(dir) => return find(s, dir),
            BCmd::Tabs(k) => {
                s.browser_opts.remove(view::OPT_TABS_ICONS);
                s.browser_opts.remove(view::OPT_TABS_TEXT);
                match k {
                    1 => drop(s.browser_opts.insert(view::OPT_TABS_ICONS)),
                    2 => drop(s.browser_opts.insert(view::OPT_TABS_TEXT)),
                    _ => {}
                }
                save_opts(&s.browser_opts);
            }
            BCmd::Sort(k) => {
                crate::browser_pick::set_sort(s, k);
                save_opts(&s.browser_opts);
            }
            BCmd::Toggle(k) => {
                if !s.browser_opts.remove(k) {
                    s.browser_opts.insert(k);
                }
                save_opts(&s.browser_opts);
                s.browser_scroll = s.browser_scroll.min(view::max_scroll(s));
                // Auto-hide: the browser stays until the mouse next leaves it (`autohide_move`).
                s.browser_tucked = false;
            }
            BCmd::History(dir) => {
                let pos = s.browser_hist_pos as isize + dir;
                let Some(key) = usize::try_from(pos).ok().and_then(|p| s.browser_hist.get(p)).cloned() else {
                    return Some("No more browser history".into());
                };
                s.browser_hist_pos = pos as usize;
                s.browser_sel = Some(key);
                reveal(s);
            }
            BCmd::Send(dir) => return send(s, dir),
            BCmd::Collapse => {
                let tab = format!("{}:", s.browser_tab);
                s.browser_open.retain(|k| !k.starts_with(&tab));
                s.browser_scroll = 0.0;
            }
            BCmd::Reread => reread(s),
            // A background scan (spec: ui/plugin-manager.md §4); plugins in use stay where they are.
            BCmd::Rescan => self.start_scan(crate::plugin_db::Mode::Changed),
            BCmd::Row(c) => return self.browser_row_cmd(c),
            BCmd::Jump(j) => self.browser_jump(j),
            // File ▸ Browser extra search folders (spec §4).
            BCmd::Configure => self.open_settings(crate::views::settings::FILE),
            BCmd::Star(key) => {
                let Some(d) = self.state.session.plugins.descriptor(key) else { return Some("No plugin here".into()) };
                return Some(self.star_plugin(&d.uid(), &d.name));
            }
        }
        None
    }

    /// The plugin manager's star on plugin `uid` (spec §10: a favorite plugin; ui/plugin-manager.md §2), toggled.
    pub(super) fn star_plugin(&mut self, uid: &str, name: &str) -> String {
        self.state.plugdb.prefs.toggle_favorite(uid);
        self.prefs_changed();
        if self.state.plugdb.prefs.is_favorite(uid) {
            format!("{name} is a favorite: listed first in the plugin menus and in the browser's Favorites")
        } else {
            format!("{name} is no longer a favorite")
        }
    }

    /// The row's Favorite (spec §10): a plugin's star, or the file in or out of the favorites.
    pub(super) fn toggle_favorite(&mut self, row: &view::Row) -> Option<String> {
        let s = &mut self.state;
        let path = match &row.item {
            Item::Generator(i) | Item::Effect(i) => {
                let list =
                    if matches!(row.item, Item::Generator(_)) { &s.plugdb.lists.gens } else { &s.plugdb.lists.fx };
                let e = list.iter().find(|e| e.index == *i)?;
                let (uid, name) = (e.uid.clone(), e.label.clone());
                return Some(self.star_plugin(&uid, &name));
            }
            Item::Sample(p) | Item::Preset(p) | Item::File(p) => p.clone(),
            _ => return None,
        };
        let on = if let Some(i) = s.browser_favs.iter().position(|f| f.path == path) {
            s.browser_favs.remove(i);
            false
        } else {
            s.browser_favs.push(Fav { path, label: row.label.clone() });
            true
        };
        save_favs(&s.browser_favs);
        s.browser_scroll = s.browser_scroll.min(view::max_scroll(s));
        Some(if on {
            format!("{} added to the favorites", row.label)
        } else {
            format!("{} removed from the favorites", row.label)
        })
    }

    /// Keeps the folder index up to date (spec §11): read again when the indexed folders change, at once with "Re-index
    /// changed folders on startup", else when a search needs it; a search repaints when its index arrives.
    pub fn browser_index_tick(&mut self) {
        let s = &mut self.state;
        if s.browser_index.poll() {
            if s.browser_index.cut() {
                s.message = Some(format!(
                    "Browser index: the folders hold more than {} entries; a search finds the first ones",
                    crate::browser_index::MAX_ENTRIES
                ));
            }
            if !s.browser_search.is_empty() {
                s.browser_scroll = s.browser_scroll.min(view::max_scroll(s));
                self.invalidate();
            }
            return;
        }
        if !view::opt(s, view::OPT_INDEX) || s.browser_index.building() {
            return;
        }
        let roots = index_roots(s);
        if roots.is_empty() || s.browser_index.covers(&roots) {
            return;
        }
        if view::opt(s, view::OPT_REINDEX) || !s.browser_search.is_empty() {
            s.browser_index.start(roots);
            if cfg!(test) {
                self.invalidate();
            }
        }
    }

    /// A way into the browser from the menu bar or its keys (spec: ui/browser-commands.md): the browser is shown first
    /// when hidden.
    pub fn browser_jump(&mut self, j: Jump) {
        self.state.show_browser = true;
        let s = &mut self.state;
        match j {
            // §1: the Current project tab with that section alone open, and selected. The search is cleared so that it
            // shows (as Browse parameters does).
            Jump::Section(name) => {
                let Some(key) = view::section_key(name) else { return };
                if s.browser_tab != view::PROJECT_TAB {
                    s.browser_tab = view::PROJECT_TAB;
                    s.browser_scroll = 0.0;
                }
                clear_search(s);
                for other in view::sections().filter(|&l| l != name).filter_map(view::section_key) {
                    s.browser_open.remove(&other);
                }
                s.browser_open.insert(view::project_root());
                s.browser_open.insert(key.clone());
                select(s, &key);
                reveal(s);
            }
            // §1-2: the tab as it was left, its open nodes and selection kept.
            Jump::PluginDb => {
                if s.browser_tab != view::PLUGIN_TAB {
                    s.browser_tab = view::PLUGIN_TAB;
                    s.browser_scroll = 0.0;
                }
            }
            // §3: focus the search field and select any existing text.
            Jump::Find => {
                self.state.keyboard_follows_pointer = false;
                let s = &mut self.state;
                s.browser_search_focus = true;
                let len = search_char_len(&s.browser_search);
                s.browser_search_cursor = len;
                s.browser_search_anchor = (len > 0).then_some(0);
            }
            // ADD ▸ Browse all installed plugins, the mixer's Plugin database entry, ADD ▸ Browse presets (§2, §5): that
            // node of its tab opened and selected.
            Jump::Installed | Jump::DbEffects | Jump::Presets => {
                let (tab, key) = match j {
                    Jump::Installed => {
                        (view::PLUGIN_TAB, format!("{}:Plugin library/{}", view::PLUGIN_TAB, view::INSTALLED))
                    }
                    Jump::DbEffects => (view::PLUGIN_TAB, format!("{}:Plugin library/Effects", view::PLUGIN_TAB)),
                    _ => (0, view::presets_key()),
                };
                if s.browser_tab != tab {
                    s.browser_tab = tab;
                    s.browser_scroll = 0.0;
                }
                clear_search(s);
                if tab == view::PLUGIN_TAB {
                    s.browser_open.insert(format!("{tab}:Plugin library"));
                }
                s.browser_open.insert(key.clone());
                select(s, &key);
                reveal(s);
            }
            // §4-5: Patterns opened, the current pattern's row selected when listed (else the section's).
            Jump::Patterns => {
                let Some(key) = view::section_key("Patterns") else { return };
                if s.browser_tab != view::PROJECT_TAB {
                    s.browser_tab = view::PROJECT_TAB;
                    s.browser_scroll = 0.0;
                }
                clear_search(s);
                s.browser_open.insert(view::project_root());
                s.browser_open.insert(key.clone());
                let cur = view::Item::Pattern(s.pattern());
                let row = view::rows(s).into_iter().find(|r| r.item == cur).map(|r| r.key);
                select(s, row.as_ref().unwrap_or(&key));
                reveal(s);
            }
        }
        self.invalidate();
    }
}

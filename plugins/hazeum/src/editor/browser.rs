// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Shared, platform-independent preset browser. File dialogs and parameter gestures are handled by the editor.

use std::collections::BTreeSet;

use plugkit::inline::EditorKey;
use theme::Palette;
use ui::{Canvas, Font, Rect};

use crate::hzum::PresetKey;
use crate::library::{ConflictPolicy, ImportPreview, Library, LibraryEntry};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserAction {
    None,
    Close,
    Search,
    Open,
    Save,
    Load(PresetKey),
    Favorite(PresetKey),
    Import(Vec<PresetKey>),
}

#[derive(Default)]
pub struct Browser {
    query: String,
    favorites_only: bool,
    category: Option<String>,
    offset: usize,
    focus: usize,
    preview: Option<ImportPreview>,
    selected: BTreeSet<PresetKey>,
    policy: ConflictPolicy,
}

const ROWS: usize = 12;

// Coordinates are relative to the supplied editor bounds, so native and hosted views share hit testing.
fn rect(bounds: Rect, x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(bounds.x + bounds.w * x, bounds.y + bounds.h * y, bounds.w * w, bounds.h * h)
}

fn row(bounds: Rect, i: usize) -> Rect {
    rect(bounds, 0.035, 0.245 + i as f32 * 0.049, 0.93, 0.046)
}

impl Browser {
    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn set_query(&mut self, query: String) {
        self.query = query.chars().take(256).collect();
        self.offset = 0;
        self.focus = 0;
    }

    pub fn show_import(&mut self, preview: ImportPreview) {
        self.preview = Some(preview);
        self.selected.clear();
        self.query.clear();
        self.category = None;
        self.favorites_only = false;
        self.offset = 0;
        self.focus = 0;
        self.policy = ConflictPolicy::Reject;
    }

    pub fn is_importing(&self) -> bool {
        self.preview.is_some()
    }
    pub fn take_import(&mut self) -> Option<ImportPreview> {
        self.selected.clear();
        self.offset = 0;
        self.preview.take()
    }
    pub fn conflict_policy(&self) -> ConflictPolicy {
        self.policy
    }

    fn all<'a>(&'a self, library: &'a Library) -> Vec<&'a LibraryEntry> {
        if let Some(preview) = &self.preview {
            let query = self.query.to_lowercase();
            preview.entries().iter().filter(|entry| entry.matches(&query)).collect()
        } else {
            library.entries(&self.query, self.favorites_only)
        }
    }

    fn visible<'a>(&'a self, library: &'a Library) -> Vec<&'a LibraryEntry> {
        self.all(library).into_iter().filter(|e| self.category.as_ref().is_none_or(|c| e.category() == c)).collect()
    }

    fn cycle_category(&mut self, library: &Library) {
        let categories: BTreeSet<_> = self.all(library).into_iter().map(|e| e.category().to_owned()).collect();
        self.category = match &self.category {
            None => categories.first().cloned(),
            Some(current) => categories
                .range((std::ops::Bound::Excluded(current.clone()), std::ops::Bound::Unbounded))
                .next()
                .cloned(),
        };
        self.offset = 0;
        self.focus = 0;
    }

    pub fn wheel(&mut self, delta: f32) {
        if delta > 0.0 {
            self.offset = self.offset.saturating_sub(3);
        }
        if delta < 0.0 {
            self.offset = self.offset.saturating_add(3);
        }
    }

    fn activate(&mut self, key: PresetKey) -> BrowserAction {
        if self.is_importing() {
            if !self.selected.remove(&key) {
                self.selected.insert(key);
            }
            BrowserAction::None
        } else {
            BrowserAction::Load(key)
        }
    }

    pub fn down(&mut self, x: f32, y: f32, bounds: Rect, library: &Library) -> BrowserAction {
        if rect(bounds, 0.86, 0.025, 0.105, 0.055).contains(x, y) {
            if self.is_importing() {
                self.take_import();
                return BrowserAction::None;
            }
            return BrowserAction::Close;
        }
        if rect(bounds, 0.035, 0.105, 0.54, 0.06).contains(x, y) {
            return BrowserAction::Search;
        }
        if rect(bounds, 0.59, 0.105, 0.17, 0.06).contains(x, y) {
            if !self.is_importing() {
                self.favorites_only = !self.favorites_only;
                self.offset = 0;
                self.focus = 0;
            }
            return BrowserAction::None;
        }
        if rect(bounds, 0.775, 0.105, 0.19, 0.06).contains(x, y) {
            self.cycle_category(library);
            return BrowserAction::None;
        }
        if self.is_importing() && rect(bounds, 0.035, 0.175, 0.23, 0.055).contains(x, y) {
            let keys: Vec<_> = self.visible(library).into_iter().map(|e| e.key().clone()).collect();
            if keys.iter().all(|k| self.selected.contains(k)) {
                for key in keys {
                    self.selected.remove(&key);
                }
            } else {
                self.selected.extend(keys);
            }
            return BrowserAction::None;
        }
        if self.is_importing() && rect(bounds, 0.28, 0.175, 0.40, 0.055).contains(x, y) {
            self.policy = match self.policy {
                ConflictPolicy::Reject => ConflictPolicy::KeepExisting,
                ConflictPolicy::KeepExisting => ConflictPolicy::Replace,
                ConflictPolicy::Replace => ConflictPolicy::Reject,
            };
            return BrowserAction::None;
        }
        let clicked_row = (0..ROWS).find(|&i| row(bounds, i).contains(x, y));
        if let Some(i) = clicked_row {
            let clicked = {
                let entries = self.visible(library);
                let index = self.offset.min(entries.len().saturating_sub(ROWS)).saturating_add(i);
                entries.get(index).map(|entry| (index, entry.key().clone()))
            };
            if let Some((index, key)) = clicked {
                self.focus = index;
                if !self.is_importing() && x >= rect(bounds, 0.87, 0.0, 0.095, 1.0).x {
                    return BrowserAction::Favorite(key);
                }
                return self.activate(key);
            }
        }
        if rect(bounds, 0.035, 0.88, 0.26, 0.075).contains(x, y) {
            return if self.is_importing() {
                self.take_import();
                BrowserAction::None
            } else {
                BrowserAction::Open
            };
        }
        if rect(bounds, 0.32, 0.88, 0.26, 0.075).contains(x, y) && !self.is_importing() {
            return BrowserAction::Save;
        }
        if rect(bounds, 0.64, 0.88, 0.325, 0.075).contains(x, y) && self.is_importing() && !self.selected.is_empty() {
            return BrowserAction::Import(self.selected.iter().cloned().collect());
        }
        BrowserAction::None
    }

    pub fn key(&mut self, key: EditorKey, library: &Library) -> BrowserAction {
        let len = self.visible(library).len();
        self.offset = self.offset.min(len.saturating_sub(ROWS));
        self.focus = self.focus.min(len.saturating_sub(1));
        match key {
            EditorKey::Escape => {
                if self.take_import().is_some() {
                    BrowserAction::None
                } else {
                    BrowserAction::Close
                }
            }
            EditorKey::Char('\n' | '\r') | EditorKey::Space if len > 0 => {
                let start = self.offset;
                let focus = self.focus.clamp(start, (start + ROWS - 1).min(len - 1));
                let key = self.visible(library)[focus].key().clone();
                self.focus = focus;
                self.activate(key)
            }
            EditorKey::Up
            | EditorKey::Down
            | EditorKey::PageUp
            | EditorKey::PageDown
            | EditorKey::Home
            | EditorKey::End
                if len > 0 =>
            {
                self.focus = match key {
                    EditorKey::Up => self.focus.saturating_sub(1),
                    EditorKey::Down => self.focus.saturating_add(1).min(len - 1),
                    EditorKey::PageUp => self.focus.saturating_sub(ROWS),
                    EditorKey::PageDown => self.focus.saturating_add(ROWS).min(len - 1),
                    EditorKey::Home => 0,
                    EditorKey::End => len - 1,
                    _ => unreachable!(),
                };
                if self.focus < self.offset {
                    self.offset = self.focus;
                }
                if self.focus >= self.offset.saturating_add(ROWS) {
                    self.offset = self.focus + 1 - ROWS;
                }
                BrowserAction::None
            }
            _ => BrowserAction::None,
        }
    }

    pub fn paint(&self, c: &mut Canvas, t: &Palette, bounds: Rect, library: &Library) {
        c.fill_rrect(bounds, 8.0, t.window_body);
        let title = if self.is_importing() { "Import HZUM presets" } else { "Preset browser" };
        c.text(Font::condensed(24, 0).bold(), bounds.x + bounds.w * 0.035, bounds.y + bounds.h * 0.025, t.text, title);
        let button = |c: &mut Canvas, r: Rect, text: &str, active: bool| {
            c.fill_rrect(r, 5.0, if active { t.accent_dim } else { t.sunken_dark });
            c.text_center(Font::new(12).bold(), r, t.text, text);
        };
        button(c, rect(bounds, 0.86, 0.025, 0.105, 0.055), "Close", false);
        button(
            c,
            rect(bounds, 0.035, 0.105, 0.54, 0.06),
            if self.query.is_empty() { "Search presets..." } else { &self.query },
            false,
        );
        button(c, rect(bounds, 0.59, 0.105, 0.17, 0.06), "Favorites", self.favorites_only);
        button(
            c,
            rect(bounds, 0.775, 0.105, 0.19, 0.06),
            self.category.as_deref().unwrap_or("All categories"),
            self.category.is_some(),
        );
        if self.is_importing() {
            button(c, rect(bounds, 0.035, 0.175, 0.23, 0.055), "Select / clear all", false);
            let policy = match self.policy {
                ConflictPolicy::Reject => "Conflicts: reject",
                ConflictPolicy::KeepExisting => "Conflicts: keep existing",
                ConflictPolicy::Replace => "Conflicts: replace user",
            };
            button(c, rect(bounds, 0.28, 0.175, 0.40, 0.055), policy, false);
            if let Some(preview) = &self.preview
                && let Some(issue) = preview.issues().first()
            {
                let note = rect(bounds, 0.69, 0.175, 0.275, 0.055);
                c.push_clip(note);
                c.text(
                    Font::new(10),
                    note.x + 3.0,
                    note.y + 7.0,
                    t.text_dim,
                    &format!("{} issue(s): {}", preview.issues().len(), issue.code),
                );
                c.pop_clip();
            }
        } else {
            c.text(
                Font::new(11).bold(),
                bounds.x + bounds.w * 0.04,
                bounds.y + bounds.h * 0.19,
                t.text_dim,
                "PRESETS  /  CATEGORY",
            );
        }
        let entries = self.visible(library);
        let start = self.offset.min(entries.len().saturating_sub(ROWS));
        for (i, entry) in entries.iter().skip(start).take(ROWS).enumerate() {
            let r = row(bounds, i);
            let selected = self.selected.contains(entry.key());
            c.fill_rrect(r, 4.0, if selected || start + i == self.focus { t.accent_dim } else { t.sunken_dark });
            c.push_clip(r);
            let mark = if self.is_importing() { if selected { "[x] " } else { "[ ] " } } else { "" };
            c.text(Font::new(13).bold(), r.x + 8.0, r.y + 3.0, t.text, &format!("{mark}{}", entry.name()));
            c.text(Font::new(10), r.x + 8.0, r.y + r.h * 0.53, t.text_dim, entry.category());
            if !self.is_importing() {
                c.text_center(
                    Font::new(15).bold(),
                    rect(bounds, 0.87, 0.245 + i as f32 * 0.049, 0.095, 0.046),
                    if library.is_favorite(entry.key()) { t.accent } else { t.text_dim },
                    if library.is_favorite(entry.key()) { "★" } else { "☆" },
                );
            }
            c.pop_clip();
        }
        if entries.is_empty() {
            c.text_center(Font::new(14), rect(bounds, 0.1, 0.32, 0.8, 0.12), t.text_dim, "No matching presets");
        }
        if self.is_importing() {
            button(c, rect(bounds, 0.035, 0.88, 0.26, 0.075), "Cancel", false);
            button(
                c,
                rect(bounds, 0.64, 0.88, 0.325, 0.075),
                &format!("Import ({})", self.selected.len()),
                !self.selected.is_empty(),
            );
        } else {
            button(c, rect(bounds, 0.035, 0.88, 0.26, 0.075), "Open HZUM", false);
            button(c, rect(bounds, 0.32, 0.88, 0.26, 0.075), "Save preset", false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOUNDS: Rect = Rect::new(0.0, 0.0, 660.0, 735.0);

    fn click(browser: &mut Browser, library: &Library, r: Rect) -> BrowserAction {
        browser.down(r.cx(), r.cy(), BOUNDS, library)
    }

    #[test]
    fn search_favorites_and_rows_use_the_same_catalog() {
        let mut library = Library::memory();
        let mut browser = Browser::default();
        let first = browser.visible(&library)[0].key().clone();
        assert_eq!(click(&mut browser, &library, row(BOUNDS, 0)), BrowserAction::Load(first.clone()));
        let star = rect(BOUNDS, 0.87, 0.245, 0.095, 0.046);
        assert_eq!(click(&mut browser, &library, star), BrowserAction::Favorite(first.clone()));
        library.toggle_favorite(&first).unwrap();
        click(&mut browser, &library, rect(BOUNDS, 0.59, 0.105, 0.17, 0.06));
        assert_eq!(browser.visible(&library).len(), 1);
        browser.set_query("no such preset".into());
        assert!(browser.visible(&library).is_empty());
        browser.set_query(String::new());
        assert_eq!(browser.visible(&library)[0].key(), &first);
    }

    #[test]
    fn import_requires_explicit_selection_and_exposes_conflict_policy() {
        let library = Library::memory();
        let preview = ImportPreview::from_container(crate::presets::factory_bank()).unwrap();
        let mut browser = Browser::default();
        browser.show_import(preview);
        let expected = browser.visible(&library)[0].key().clone();
        assert_eq!(browser.conflict_policy(), ConflictPolicy::Reject);
        let confirm = rect(BOUNDS, 0.64, 0.88, 0.325, 0.075);
        assert_eq!(click(&mut browser, &library, confirm), BrowserAction::None);
        click(&mut browser, &library, row(BOUNDS, 0));
        let policy = rect(BOUNDS, 0.28, 0.175, 0.40, 0.055);
        click(&mut browser, &library, policy);
        assert_eq!(browser.conflict_policy(), ConflictPolicy::KeepExisting);
        assert_eq!(click(&mut browser, &library, confirm), BrowserAction::Import(vec![expected]));
        assert!(browser.take_import().is_some());
        assert!(!browser.is_importing());
    }

    #[test]
    fn keyboard_activates_focused_rows_and_toggles_import_selection() {
        let library = Library::memory();
        let mut browser = Browser::default();
        let next = browser.visible(&library)[1].key().clone();
        assert_eq!(browser.key(EditorKey::Down, &library), BrowserAction::None);
        assert_eq!(browser.key(EditorKey::Char('\n'), &library), BrowserAction::Load(next));

        browser.show_import(ImportPreview::from_container(crate::presets::factory_bank()).unwrap());
        let first = browser.visible(&library)[0].key().clone();
        assert_eq!(browser.key(EditorKey::Space, &library), BrowserAction::None);
        assert!(browser.selected.contains(&first));
        assert_eq!(browser.key(EditorKey::Char('\r'), &library), BrowserAction::None);
        assert!(!browser.selected.contains(&first));
    }
}

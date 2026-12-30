// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Shared, platform-independent preset browser. File dialogs and parameter gestures are handled by the editor.

use std::collections::BTreeSet;
use std::time::Instant;

use plugkit::inline::{EditorKey, Mods};
use theme::Palette;
use ui::{Canvas, Font, Rect};

use crate::hzum::PresetKey;
use crate::library::{BankScope, ConflictPolicy, ImportPreview, Library, LibraryEntry};

mod categories;
mod debounce;
mod search;
use categories::CategoryMenu;
use debounce::SearchFilter;
use search::SearchField;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserAction {
    None,
    Close,
    Open,
    Save,
    Load(PresetKey),
    Favorite(PresetKey),
    Import(Vec<PresetKey>),
    Export(PresetKey),
    Duplicate(PresetKey),
    Prev,
    Next,
}

#[derive(Default)]
pub struct Browser {
    search: SearchField,
    filter: SearchFilter,
    favorites_only: bool,
    scope: BankScope,
    tag: Option<String>,
    category: Option<String>,
    category_menu: Option<CategoryMenu>,
    offset: usize,
    focus: usize,
    preview: Option<ImportPreview>,
    selected: BTreeSet<PresetKey>,
    policy: ConflictPolicy,
}

const ROWS: usize = 12;

// Coordinates are relative to the supplied editor bounds, so native and hosted views share hit testing.
fn rect(bounds: Rect, x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(
        bounds.x + bounds.w * x,
        bounds.y + bounds.h * y,
        bounds.w * w,
        bounds.h * h,
    )
}

fn row(bounds: Rect, i: usize) -> Rect {
    rect(bounds, 0.035, 0.245 + i as f32 * 0.049, 0.93, 0.046)
}

fn search_rect(bounds: Rect) -> Rect {
    rect(bounds, 0.035, 0.105, 0.54, 0.06)
}

impl Browser {
    pub fn query(&self) -> &str {
        self.search.text()
    }

    pub fn set_query(&mut self, query: String) {
        if self.search.text() == query {
            return;
        }
        self.search.set_text(&query);
        self.filter.edited(self.search.text(), Instant::now());
        if self.search.text().is_empty() {
            self.offset = 0;
            self.focus = 0;
        }
    }

    /// Keep the editor ticking until the last edit has been applied.
    pub fn search_pending(&self) -> bool {
        self.filter.pending()
    }

    pub fn poll_search(&mut self) -> bool {
        self.poll_search_at(Instant::now())
    }

    fn poll_search_at(&mut self, now: Instant) -> bool {
        if !self.filter.poll(self.search.text(), now) {
            return false;
        }
        self.offset = 0;
        self.focus = 0;
        true
    }

    pub fn search_focused(&self) -> bool {
        self.search.focused()
    }

    /// Hit testing for the host's optional text editor.
    pub fn search_at(&self, x: f32, y: f32, bounds: Rect) -> bool {
        search_rect(bounds).contains(x, y)
    }

    pub fn captured(&self) -> bool {
        self.search.captured()
    }

    pub fn blur_search(&mut self) {
        self.search.blur();
        self.category_menu = None;
    }

    pub fn move_to(&mut self, x: f32, bounds: Rect) {
        self.search.drag(x, search_rect(bounds));
    }

    pub fn up(&mut self) {
        self.search.release();
    }

    pub fn show_import(&mut self, preview: ImportPreview) {
        self.preview = Some(preview);
        self.selected.clear();
        self.search.set_text("");
        self.filter = SearchFilter::default();
        self.search.blur();
        self.category = None;
        self.category_menu = None;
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
            let query = self.filter.query().to_lowercase();
            preview
                .entries()
                .iter()
                .filter(|entry| entry.matches(&query))
                .collect()
        } else {
            library.entries(self.filter.query(), self.favorites_only)
        }
    }

    fn visible<'a>(&'a self, library: &'a Library) -> Vec<&'a LibraryEntry> {
        if self.preview.is_some() {
            self.all(library)
                .into_iter()
                .filter(|e| self.category.as_ref().is_none_or(|c| e.category() == c))
                .collect()
        } else {
            library.entries_filtered(
                self.filter.query(),
                self.favorites_only,
                self.category.as_deref(),
                self.tag.as_deref(),
                self.scope,
            )
        }
    }

    pub fn focused_key(&self, library: &Library) -> Option<PresetKey> {
        let entries = self.visible(library);
        entries
            .get(self.focus.min(entries.len().saturating_sub(1)))
            .map(|e| e.key().clone())
    }

    pub fn adjacent_in_view(
        &self,
        library: &Library,
        current: Option<&PresetKey>,
        delta: isize,
    ) -> Option<PresetKey> {
        library.adjacent(
            current,
            delta,
            self.filter.query(),
            self.favorites_only,
            self.category.as_deref(),
            self.tag.as_deref(),
            self.scope,
        )
    }

    fn open_categories(&mut self, library: &Library) {
        let categories = self
            .preview
            .as_ref()
            .map_or_else(|| library.categories(), ImportPreview::categories);
        self.category_menu = Some(CategoryMenu::new(categories, self.category.as_deref()));
    }

    fn select_category(&mut self, category: Option<String>) {
        self.category = category;
        self.category_menu = None;
        self.offset = 0;
        self.focus = 0;
    }

    pub fn wheel(&mut self, delta: f32) {
        if let Some(menu) = &mut self.category_menu {
            menu.wheel(delta);
            return;
        }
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

    pub fn down(
        &mut self,
        x: f32,
        y: f32,
        double: bool,
        bounds: Rect,
        library: &Library,
    ) -> BrowserAction {
        let category_button = rect(bounds, 0.775, 0.105, 0.19, 0.06);
        if let Some(menu) = &mut self.category_menu {
            if menu.click_scrollbar(x, y, bounds) {
                return BrowserAction::None;
            }
            if let Some(category) = menu.click(x, y, bounds) {
                self.select_category(category);
                return BrowserAction::None;
            }
            self.category_menu = None;
            if category_button.contains(x, y) {
                return BrowserAction::None;
            }
        }
        if search_rect(bounds).contains(x, y) {
            self.search.down(x, search_rect(bounds), double);
            return BrowserAction::None;
        }
        self.search.blur();
        if rect(bounds, 0.86, 0.025, 0.105, 0.055).contains(x, y) {
            if self.is_importing() {
                self.take_import();
                return BrowserAction::None;
            }
            return BrowserAction::Close;
        }
        if rect(bounds, 0.59, 0.105, 0.17, 0.06).contains(x, y) {
            if !self.is_importing() {
                self.favorites_only = !self.favorites_only;
                self.offset = 0;
                self.focus = 0;
            }
            return BrowserAction::None;
        }
        if category_button.contains(x, y) {
            self.open_categories(library);
            return BrowserAction::None;
        }
        if self.is_importing() && rect(bounds, 0.035, 0.175, 0.23, 0.055).contains(x, y) {
            let keys: Vec<_> = self
                .visible(library)
                .into_iter()
                .map(|e| e.key().clone())
                .collect();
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
                let index = self
                    .offset
                    .min(entries.len().saturating_sub(ROWS))
                    .saturating_add(i);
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
        if !self.is_importing() && rect(bounds, 0.42, 0.175, 0.15, 0.055).contains(x, y) {
            self.scope = match self.scope {
                BankScope::All => BankScope::Factory,
                BankScope::Factory => BankScope::User,
                BankScope::User => BankScope::All,
            };
            self.offset = 0;
            self.focus = 0;
            return BrowserAction::None;
        }
        if !self.is_importing() && rect(bounds, 0.585, 0.175, 0.19, 0.055).contains(x, y) {
            let tags = library.all_tags();
            self.tag = match (&self.tag, tags.is_empty()) {
                (_, true) => None,
                (None, false) => tags.first().cloned(),
                (Some(cur), false) => tags
                    .iter()
                    .position(|t| t == cur)
                    .and_then(|i| tags.get(i + 1).cloned()),
            };
            self.offset = 0;
            self.focus = 0;
            return BrowserAction::None;
        }
        if !self.is_importing() && rect(bounds, 0.79, 0.175, 0.08, 0.055).contains(x, y) {
            return BrowserAction::Prev;
        }
        if !self.is_importing() && rect(bounds, 0.885, 0.175, 0.08, 0.055).contains(x, y) {
            return BrowserAction::Next;
        }
        if rect(bounds, 0.035, 0.88, 0.21, 0.075).contains(x, y) {
            return if self.is_importing() {
                self.take_import();
                BrowserAction::None
            } else {
                BrowserAction::Open
            };
        }
        if rect(bounds, 0.265, 0.88, 0.21, 0.075).contains(x, y) && !self.is_importing() {
            return BrowserAction::Save;
        }
        if rect(bounds, 0.495, 0.88, 0.21, 0.075).contains(x, y)
            && !self.is_importing()
            && let Some(key) = self.focused_key(library)
        {
            return BrowserAction::Duplicate(key);
        }
        if rect(bounds, 0.725, 0.88, 0.24, 0.075).contains(x, y)
            && !self.is_importing()
            && let Some(key) = self.focused_key(library)
        {
            return BrowserAction::Export(key);
        }
        if rect(bounds, 0.64, 0.88, 0.325, 0.075).contains(x, y)
            && self.is_importing()
            && !self.selected.is_empty()
        {
            return BrowserAction::Import(self.selected.iter().cloned().collect());
        }
        BrowserAction::None
    }

    pub fn key(&mut self, key: EditorKey, mods: Mods, library: &Library) -> BrowserAction {
        if let Some(menu) = &mut self.category_menu {
            if key == EditorKey::Escape {
                self.category_menu = None;
            } else if let Some(category) = menu.key(key) {
                self.select_category(category);
            }
            return BrowserAction::None;
        }
        if self.search.focused() {
            match key {
                EditorKey::Escape | EditorKey::Char('\n' | '\r') => {
                    self.search.blur();
                    return BrowserAction::None;
                }
                EditorKey::Up | EditorKey::Down => self.search.blur(),
                _ => {
                    if self.search.key(key, mods) {
                        self.filter.edited(self.search.text(), Instant::now());
                        if self.search.text().is_empty() {
                            self.offset = 0;
                            self.focus = 0;
                        }
                    }
                    return BrowserAction::None;
                }
            }
        }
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
            EditorKey::Left if !self.is_importing() => BrowserAction::Prev,
            EditorKey::Right if !self.is_importing() => BrowserAction::Next,
            _ => BrowserAction::None,
        }
    }

    pub fn paint(&mut self, c: &mut Canvas, t: &Palette, bounds: Rect, library: &Library) {
        c.fill_rrect(bounds, 8.0, t.window_body);
        let title = if self.is_importing() {
            "Import HZUM presets"
        } else {
            "Preset browser"
        };
        c.text(
            Font::condensed(24, 0).bold(),
            bounds.x + bounds.w * 0.035,
            bounds.y + bounds.h * 0.025,
            t.text,
            title,
        );
        let button = |c: &mut Canvas, r: Rect, text: &str, active: bool| {
            c.fill_rrect(r, 5.0, if active { t.accent_dim } else { t.sunken_dark });
            let font = c.fit_font(Font::new(12).bold(), text, (r.w - 8.0).max(1.0));
            c.push_clip(r.inset(2.0));
            c.text_center(font, r, t.text, text);
            c.pop_clip();
        };
        button(c, rect(bounds, 0.86, 0.025, 0.105, 0.055), "Close", false);
        self.search.paint(c, t, search_rect(bounds));
        button(
            c,
            rect(bounds, 0.59, 0.105, 0.17, 0.06),
            "Favorites",
            self.favorites_only,
        );
        button(
            c,
            rect(bounds, 0.775, 0.105, 0.19, 0.06),
            &format!("{} ▾", self.category.as_deref().unwrap_or("All categories")),
            self.category.is_some(),
        );
        if self.is_importing() {
            button(
                c,
                rect(bounds, 0.035, 0.175, 0.23, 0.055),
                "Select / clear all",
                false,
            );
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
            let scope_label = match self.scope {
                BankScope::All => "Bank: All",
                BankScope::Factory => "Bank: Factory",
                BankScope::User => "Bank: User",
            };
            button(
                c,
                rect(bounds, 0.42, 0.175, 0.15, 0.055),
                scope_label,
                self.scope != BankScope::All,
            );
            let tag_label = self
                .tag
                .as_ref()
                .map_or_else(|| "Tag: All".into(), |tag| format!("#{tag}"));
            button(
                c,
                rect(bounds, 0.585, 0.175, 0.19, 0.055),
                &tag_label,
                self.tag.is_some(),
            );
            button(c, rect(bounds, 0.79, 0.175, 0.08, 0.055), "< Prev", false);
            button(c, rect(bounds, 0.885, 0.175, 0.08, 0.055), "Next >", false);
        }
        let entries = self.visible(library);
        let start = self.offset.min(entries.len().saturating_sub(ROWS));
        for (i, entry) in entries.iter().skip(start).take(ROWS).enumerate() {
            let r = row(bounds, i);
            let selected = self.selected.contains(entry.key());
            c.fill_rrect(
                r,
                4.0,
                if selected || start + i == self.focus {
                    t.accent_dim
                } else {
                    t.sunken_dark
                },
            );
            c.push_clip(r);
            let mark = if self.is_importing() {
                if selected { "[x] " } else { "[ ] " }
            } else {
                ""
            };
            c.text(
                Font::new(13).bold(),
                r.x + 8.0,
                r.y + 3.0,
                t.text,
                &format!("{mark}{}", entry.name()),
            );
            c.text(
                Font::new(10),
                r.x + 8.0,
                r.y + r.h * 0.53,
                t.text_dim,
                entry.category(),
            );
            if !self.is_importing() {
                c.text_center(
                    Font::new(15).bold(),
                    rect(bounds, 0.87, 0.245 + i as f32 * 0.049, 0.095, 0.046),
                    if library.is_favorite(entry.key()) {
                        t.accent
                    } else {
                        t.text_dim
                    },
                    if library.is_favorite(entry.key()) {
                        "★"
                    } else {
                        "☆"
                    },
                );
            }
            c.pop_clip();
        }
        if entries.is_empty() {
            c.text_center(
                Font::new(14),
                rect(bounds, 0.1, 0.32, 0.8, 0.12),
                t.text_dim,
                "No matching presets",
            );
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
            button(
                c,
                rect(bounds, 0.035, 0.88, 0.21, 0.075),
                "Open HZUM",
                false,
            );
            button(
                c,
                rect(bounds, 0.265, 0.88, 0.21, 0.075),
                "Save preset",
                false,
            );
            button(
                c,
                rect(bounds, 0.495, 0.88, 0.21, 0.075),
                "Duplicate",
                false,
            );
            button(
                c,
                rect(bounds, 0.725, 0.88, 0.24, 0.075),
                "Export HZUM",
                false,
            );
        }
        if let Some(menu) = &self.category_menu {
            menu.paint(c, t, bounds);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOUNDS: Rect = Rect::new(0.0, 0.0, 660.0, 735.0);

    fn click(browser: &mut Browser, library: &Library, r: Rect) -> BrowserAction {
        browser.down(r.cx(), r.cy(), false, BOUNDS, library)
    }

    #[test]
    fn search_favorites_and_rows_use_the_same_catalog() {
        let mut library = Library::memory();
        let mut browser = Browser::default();
        let first = browser.visible(&library)[0].key().clone();
        assert_eq!(
            click(&mut browser, &library, row(BOUNDS, 0)),
            BrowserAction::Load(first.clone())
        );
        let star = rect(BOUNDS, 0.87, 0.245, 0.095, 0.046);
        assert_eq!(
            click(&mut browser, &library, star),
            BrowserAction::Favorite(first.clone())
        );
        library.toggle_favorite(&first).unwrap();
        click(
            &mut browser,
            &library,
            rect(BOUNDS, 0.59, 0.105, 0.17, 0.06),
        );
        assert_eq!(browser.visible(&library).len(), 1);
        browser.set_query("no such preset".into());
        assert!(browser.poll_search_at(Instant::now() + std::time::Duration::from_secs(1)));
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
        assert_eq!(
            click(&mut browser, &library, confirm),
            BrowserAction::Import(vec![expected])
        );
        assert!(browser.take_import().is_some());
        assert!(!browser.is_importing());
    }

    #[test]
    fn keyboard_activates_focused_rows_and_toggles_import_selection() {
        let library = Library::memory();
        let mut browser = Browser::default();
        let next = browser.visible(&library)[1].key().clone();
        assert_eq!(
            browser.key(EditorKey::Down, Mods::default(), &library),
            BrowserAction::None
        );
        assert_eq!(
            browser.key(EditorKey::Char('\n'), Mods::default(), &library),
            BrowserAction::Load(next)
        );

        browser.show_import(ImportPreview::from_container(crate::presets::factory_bank()).unwrap());
        let first = browser.visible(&library)[0].key().clone();
        assert_eq!(
            browser.key(EditorKey::Space, Mods::default(), &library),
            BrowserAction::None
        );
        assert!(browser.selected.contains(&first));
        assert_eq!(
            browser.key(EditorKey::Char('\r'), Mods::default(), &library),
            BrowserAction::None
        );
        assert!(!browser.selected.contains(&first));
    }

    #[test]
    fn search_edits_filter_live_without_loading_a_preset() {
        let library = Library::memory();
        let mut browser = Browser::default();
        let field = search_rect(BOUNDS);
        assert_eq!(click(&mut browser, &library, field), BrowserAction::None);
        assert!(browser.search_focused());
        assert!(browser.captured());
        browser.up();
        for ch in "Bass é".chars() {
            assert_eq!(
                browser.key(EditorKey::Char(ch), Mods::default(), &library),
                BrowserAction::None
            );
        }
        assert_eq!(browser.query(), "Bass é");
        assert!(browser.search_pending());
        assert!(!browser.visible(&library).is_empty());
        assert!(browser.poll_search_at(Instant::now() + std::time::Duration::from_secs(1)));
        assert!(browser.visible(&library).is_empty());
        browser.key(EditorKey::Char('\u{8}'), Mods::default(), &library);
        assert_eq!(browser.query(), "Bass ");
        browser.key(
            EditorKey::Char('A'),
            Mods {
                ctrl: true,
                ..Mods::default()
            },
            &library,
        );
        browser.key(EditorKey::Char('x'), Mods::default(), &library);
        assert_eq!(browser.query(), "x");
        assert_eq!(
            browser.key(EditorKey::Char('\n'), Mods::default(), &library),
            BrowserAction::None
        );
        assert!(!browser.search_focused());
        click(&mut browser, &library, field);
        assert_eq!(
            browser.key(EditorKey::Escape, Mods::default(), &library),
            BrowserAction::None
        );
        assert!(!browser.search_focused());
        assert_eq!(
            browser.key(EditorKey::Escape, Mods::default(), &library),
            BrowserAction::Close
        );
    }

    #[test]
    fn category_popup_selects_directly_even_when_search_has_no_results() {
        let library = Library::memory();
        let mut browser = Browser::default();
        let category_button = rect(BOUNDS, 0.775, 0.105, 0.19, 0.06);
        let first_category = library.categories().first().unwrap().clone();
        browser.set_query("no matching preset".into());
        browser.poll_search_at(Instant::now() + std::time::Duration::from_secs(1));
        assert!(browser.visible(&library).is_empty());
        click(&mut browser, &library, category_button);
        assert!(browser.category_menu.is_some());
        let first_category_row = rect(BOUNDS, 0.565, 0.17 + 0.048, 0.40, 0.048);
        click(&mut browser, &library, first_category_row);
        assert_eq!(browser.category.as_deref(), Some(first_category.as_str()));
        assert!(browser.category_menu.is_none());
        click(&mut browser, &library, category_button);
        click(
            &mut browser,
            &library,
            rect(BOUNDS, 0.565, 0.17, 0.40, 0.048),
        );
        assert_eq!(browser.category, None);
    }

    #[test]
    fn category_popup_supports_keyboard_navigation_and_cancellation() {
        let library = Library::memory();
        let mut browser = Browser::default();
        let category_button = rect(BOUNDS, 0.775, 0.105, 0.19, 0.06);
        click(&mut browser, &library, category_button);
        browser.key(EditorKey::End, Mods::default(), &library);
        browser.key(EditorKey::Char('\n'), Mods::default(), &library);
        assert_eq!(browser.category.as_ref(), library.categories().last());
        click(&mut browser, &library, category_button);
        assert_eq!(
            browser.key(EditorKey::Escape, Mods::default(), &library),
            BrowserAction::None
        );
        assert!(browser.category_menu.is_none());
        assert!(browser.category.is_some());
    }
}

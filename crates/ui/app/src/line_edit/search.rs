// Copyright (C) 2026 Haze contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The Settings search field, shared with the Browser and Mixer.

use std::cell::{Cell, RefCell};
use std::time::Instant;

use ui::{Font, Rect};

use crate::app::{Action, App, Drag, State, Ui};
use crate::icons::{self, Icon};
use crate::line_edit::{self, Style, ViewCache};

/// Layout and click history for one search field.
#[derive(Debug, Default)]
pub struct SearchView {
    pub(crate) rect: Cell<Option<Rect>>,
    pub(crate) scroll: Cell<f32>,
    pub(crate) xs: RefCell<Vec<f32>>,
    click: Cell<Option<(Instant, usize)>>,
}

impl SearchView {
    pub fn reset_scroll(&self) {
        self.scroll.set(0.0);
    }

    pub fn hit_char(&self, text: &str, x: f32) -> usize {
        let len = line_edit::char_len(text);
        let Some(rect) = self.rect.get() else {
            return len;
        };
        line_edit::hit_char(len, rect.x, self.scroll.get(), &self.xs.borrow(), x)
    }

    fn press(
        &self,
        text: &str,
        cursor: &mut usize,
        anchor: &mut Option<usize>,
        focus: (bool, bool, bool),
        x: f32,
    ) -> Option<usize> {
        let (focused, select_on_focus, shift) = focus;
        let ch = self.hit_char(text, x);
        let now = crate::anim::now();
        let double = focused
            && self
                .click
                .get()
                .is_some_and(|(t, prev)| prev == ch && now.duration_since(t).as_millis() < 400);
        self.click.set(if double { None } else { Some((now, ch)) });
        if double && !text.is_empty() {
            let (lo, hi) = line_edit::word_bounds(text, ch);
            *anchor = (lo != hi).then_some(lo);
            *cursor = hi;
            return None;
        }
        if !focused && select_on_focus && !shift {
            select_all(text, cursor, anchor);
            return Some(ch);
        }
        let start = if shift { anchor.unwrap_or(*cursor) } else { ch };
        *cursor = ch;
        *anchor = (ch != start).then_some(start);
        Some(start)
    }
}

/// Select the current query when focusing a search shortcut.
pub fn select_all(text: &str, cursor: &mut usize, anchor: &mut Option<usize>) {
    *cursor = line_edit::char_len(text);
    *anchor = (*cursor > 0).then_some(0);
}

/// The screen owns the query, actions and placeholder. The field owns its presentation.
pub struct SearchInput<'a> {
    pub rect: Rect,
    pub text: &'a str,
    pub cursor: usize,
    pub anchor: Option<usize>,
    pub focused: bool,
    pub placeholder: &'a str,
    pub action: Action,
    pub clear_action: Action,
    pub hint: std::borrow::Cow<'static, str>,
    pub view: &'a SearchView,
}

impl SearchInput<'_> {
    pub fn paint(self, ui: &mut Ui) {
        let r = self.rect;
        let t = ui.t;
        let hov = ui.hit(r, self.action, self.hint);
        let divider = t.window_border.mix(t.window_body, 0.55);
        let edge = if self.focused {
            t.accent
        } else if hov {
            t.window_border
        } else {
            divider
        };
        ui.c.fill_rrect(r, 4.0, t.sunken_dark);
        ui.c.stroke_rrect(r, 4.0, 1.0, edge);
        icons::draw(
            ui.c,
            Icon::Search,
            Rect::new(r.x + 8.0, r.cy() - 7.0, 14.0, 14.0),
            t.text_dim,
        );

        let font = Font::new(13);
        let y = (r.cy() - ui.c.line_height(font) / 2.0).round();
        let clear_w = if self.text.is_empty() { 0.0 } else { 24.0 };
        let inner = Rect::new(
            r.x + 26.0,
            r.y + 3.0,
            (r.w - 30.0 - clear_w).max(0.0),
            r.h - 6.0,
        );
        let style = Style {
            font,
            text: t.text,
            sel_bg: t.accent.with_alpha(90),
            sel_text: Some(t.text),
            caret: t.accent,
            caret_w: 1.5,
            sel_pad_x: 1.0,
            sel_inset_y: 1.0,
            caret_inset_y: 1.0,
        };
        let cache = ViewCache {
            rect: &self.view.rect,
            scroll: &self.view.scroll,
            xs: &self.view.xs,
            hit_rect: inner,
        };
        line_edit::draw(
            ui,
            style,
            inner,
            y,
            self.text,
            self.cursor,
            self.anchor,
            self.focused,
            Some(cache),
        );
        if self.text.is_empty() && !self.focused {
            ui.c.text_clip(font, inner.x, y, inner.w, t.text_dim, self.placeholder);
        }
        if !self.text.is_empty() {
            let clear = Rect::new(r.right() - 22.0, r.cy() - 9.0, 18.0, 18.0);
            let hov = ui.hit(clear, self.clear_action, "Clear search (Esc)");
            if hov {
                ui.c.fill_rrect(clear, 3.0, t.window_border.with_alpha(70));
            }
            ui.c.icon(
                &ui::tabler::X,
                clear.inset(3.0),
                if hov { t.glyph } else { t.text_dim },
            );
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchField {
    Settings,
    Plugins,
    Browser,
    Mixer,
}

fn parts(
    s: &mut State,
    field: SearchField,
) -> (&str, &mut usize, &mut Option<usize>, &mut bool, &SearchView) {
    match field {
        SearchField::Settings => (
            &s.settings.find,
            &mut s.settings.find_cursor,
            &mut s.settings.find_anchor,
            &mut s.settings.finding,
            &s.settings.find_view,
        ),
        SearchField::Plugins => (
            &s.plugdb.find,
            &mut s.plugdb_find_cursor,
            &mut s.plugdb_find_anchor,
            &mut s.plugdb.finding,
            &s.plugdb_find_view,
        ),
        SearchField::Browser => (
            &s.browser_search,
            &mut s.browser_search_cursor,
            &mut s.browser_search_anchor,
            &mut s.browser_search_focus,
            &s.browser_search_view,
        ),
        SearchField::Mixer => (
            &s.mixer.find,
            &mut s.mixer.find_cursor,
            &mut s.mixer.find_anchor,
            &mut s.mixer.finding,
            &s.mixer.find_view,
        ),
    }
}

impl App {
    pub(crate) fn search_press(&mut self, field: SearchField, select_on_focus: bool) {
        let (text, cursor, anchor, focused, view) = parts(&mut self.state, field);
        let start = view.press(
            text,
            cursor,
            anchor,
            (*focused, select_on_focus, self.shift),
            self.mouse.0,
        );
        *focused = true;
        self.drag = if self.pressed.is_some() {
            start.map(|anchor| Drag::SearchSelect { field, anchor })
        } else {
            None
        };
        self.invalidate();
    }

    pub(crate) fn search_drag(&mut self, field: SearchField, anchor: usize, x: f32) {
        let (text, cursor, selection, _, view) = parts(&mut self.state, field);
        let anchor = anchor.min(line_edit::char_len(text));
        let ch = view.hit_char(text, x);
        if *cursor != ch || *selection != (ch != anchor).then_some(anchor) {
            *cursor = ch;
            *selection = (ch != anchor).then_some(anchor);
            self.invalidate();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn search_view(text: &str) -> SearchView {
        let view = SearchView::default();
        view.rect.set(Some(Rect::new(20.0, 0.0, 200.0, 28.0)));
        *view.xs.borrow_mut() = (0..=text.chars().count())
            .map(|i| i as f32 * 10.0)
            .collect();
        view
    }

    #[test]
    fn pointer_selection_uses_character_boundaries_and_words() {
        let text = "café kick";
        let view = search_view(text);
        let (mut cursor, mut anchor) = (0, None);
        assert_eq!(
            view.press(text, &mut cursor, &mut anchor, (false, false, false), 40.0),
            Some(2)
        );
        assert_eq!((cursor, anchor), (2, None));
        assert_eq!(
            view.press(text, &mut cursor, &mut anchor, (true, false, false), 40.0),
            None
        );
        assert_eq!((cursor, anchor), (4, Some(0)));
        assert_eq!(
            view.press(text, &mut cursor, &mut anchor, (true, false, true), 90.0),
            Some(0)
        );
        assert_eq!((cursor, anchor), (7, Some(0)));
    }

    #[test]
    fn settings_selects_on_focus_and_both_fields_share_drag_selection() {
        let mut app = App::new(None);
        app.state.settings.find = "café kick".into();
        app.state.settings.find_view = search_view("café kick");
        app.state.browser_search = "café kick".into();
        app.state.browser_search_view = search_view("café kick");
        app.mouse = (40.0, 10.0);
        app.pressed = Some(Action::BrowserSearch);
        app.search_press(SearchField::Settings, true);
        assert_eq!(
            (
                app.state.settings.find_cursor,
                app.state.settings.find_anchor
            ),
            (9, Some(0))
        );
        app.search_drag(SearchField::Settings, 2, 90.0);
        assert_eq!(
            (
                app.state.settings.find_cursor,
                app.state.settings.find_anchor
            ),
            (7, Some(2))
        );
        app.search_press(SearchField::Browser, false);
        assert_eq!(
            (
                app.state.browser_search_cursor,
                app.state.browser_search_anchor
            ),
            (2, None)
        );
        app.search_drag(SearchField::Browser, 2, 90.0);
        assert_eq!(
            (
                app.state.browser_search_cursor,
                app.state.browser_search_anchor
            ),
            (7, Some(2))
        );
    }
}

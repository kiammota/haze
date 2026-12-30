// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Category popup state and its shared pointer, keyboard, and drawing geometry.

use std::collections::BTreeSet;

use plugkit::inline::EditorKey;
use theme::Palette;
use ui::{Canvas, Font, Rect};

use super::rect;

const VISIBLE_ROWS: usize = 12;

pub(super) struct CategoryMenu {
    // The first entry clears the category filter.
    entries: Vec<Option<String>>,
    focus: usize,
    offset: usize,
}

impl CategoryMenu {
    pub fn new(categories: BTreeSet<String>, selected: Option<&str>) -> Self {
        let mut entries = vec![None];
        entries.extend(categories.into_iter().map(Some));
        let focus = entries
            .iter()
            .position(|entry| entry.as_deref() == selected)
            .unwrap_or(0);
        let offset = focus.saturating_sub(VISIBLE_ROWS - 1);
        Self {
            entries,
            focus,
            offset,
        }
    }

    fn row(bounds: Rect, index: usize) -> Rect {
        rect(bounds, 0.565, 0.17 + index as f32 * 0.048, 0.40, 0.048)
    }

    fn visible_count(&self) -> usize {
        (self.entries.len() - self.offset).min(VISIBLE_ROWS)
    }

    fn reveal_focus(&mut self) {
        if self.focus < self.offset {
            self.offset = self.focus;
        } else if self.focus >= self.offset + VISIBLE_ROWS {
            self.offset = self.focus + 1 - VISIBLE_ROWS;
        }
    }

    /// The outer option indicates a hit, the inner option is the category filter.
    pub fn click(&self, x: f32, y: f32, bounds: Rect) -> Option<Option<String>> {
        (0..self.visible_count())
            .find(|&row| Self::row(bounds, row).contains(x, y))
            .map(|row| self.entries[self.offset + row].clone())
    }

    fn scrollbar_track(&self, bounds: Rect) -> Rect {
        let first = Self::row(bounds, 0);
        let last = Self::row(bounds, self.visible_count() - 1);
        Rect::new(
            first.right() - 12.0,
            first.y + 3.0,
            10.0,
            last.bottom() - first.y - 6.0,
        )
    }

    /// Clicking the scrollbar lets pointer users reach every category without a wheel.
    pub fn click_scrollbar(&mut self, x: f32, y: f32, bounds: Rect) -> bool {
        let max_offset = self.entries.len().saturating_sub(VISIBLE_ROWS);
        let track = self.scrollbar_track(bounds);
        if max_offset == 0 || !track.contains(x, y) {
            return false;
        }
        let position = ((y - track.y) / track.h).clamp(0.0, 1.0);
        self.offset = (position * max_offset as f32).round() as usize;
        true
    }

    pub fn wheel(&mut self, delta: f32) {
        if delta > 0.0 {
            self.offset = self.offset.saturating_sub(3);
        } else if delta < 0.0 {
            self.offset = (self.offset + 3).min(self.entries.len().saturating_sub(VISIBLE_ROWS));
        }
    }

    /// Navigation changes focus, and Enter returns the chosen filter.
    pub fn key(&mut self, key: EditorKey) -> Option<Option<String>> {
        match key {
            EditorKey::Up => self.focus = self.focus.saturating_sub(1),
            EditorKey::Down => self.focus = (self.focus + 1).min(self.entries.len() - 1),
            EditorKey::Home => self.focus = 0,
            EditorKey::End => self.focus = self.entries.len() - 1,
            EditorKey::Char('\n' | '\r') | EditorKey::Space => {
                return Some(self.entries[self.focus].clone());
            }
            _ => return None,
        }
        self.reveal_focus();
        None
    }

    pub fn paint(&self, canvas: &mut Canvas, palette: &Palette, bounds: Rect) {
        let first = Self::row(bounds, 0);
        let last = Self::row(bounds, self.visible_count() - 1);
        let popup = Rect::new(first.x, first.y, first.w, last.bottom() - first.y);
        canvas.fill_rrect(popup, 5.0, palette.window_body);
        canvas.stroke_rrect(popup, 5.0, 1.0, palette.text_dim);
        for row in 0..self.visible_count() {
            let index = self.offset + row;
            let r = Self::row(bounds, row).inset(2.0);
            if index == self.focus {
                canvas.fill_rrect(r, 3.0, palette.accent_dim);
            }
            let label = self.entries[index].as_deref().unwrap_or("All categories");
            let reserved = if self.entries.len() > VISIBLE_ROWS {
                22.0
            } else {
                8.0
            };
            let font = canvas.fit_font(Font::new(13), label, (r.w - reserved).max(1.0));
            canvas.push_clip(r);
            canvas.text(
                font,
                r.x + 7.0,
                r.y + (r.h - 14.0).max(0.0) * 0.5,
                palette.text,
                label,
            );
            canvas.pop_clip();
        }
        let max_offset = self.entries.len().saturating_sub(VISIBLE_ROWS);
        if max_offset > 0 {
            let track = self.scrollbar_track(bounds);
            let thumb_height = (track.h * VISIBLE_ROWS as f32 / self.entries.len() as f32).max(8.0);
            let travel = (track.h - thumb_height).max(0.0);
            let thumb_y = track.y + travel * self.offset as f32 / max_offset as f32;
            canvas.fill_rrect(
                Rect::new(track.x + 3.0, track.y, 4.0, track.h),
                2.0,
                palette.sunken_dark,
            );
            canvas.fill_rrect(
                Rect::new(track.x + 3.0, thumb_y, 4.0, thumb_height),
                2.0,
                palette.text_dim,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOUNDS: Rect = Rect::new(10.0, 20.0, 900.0, 700.0);

    #[test]
    fn all_categories_are_reachable_by_wheel_scrollbar_and_keyboard() {
        let categories = (0..30).map(|i| format!("Category {i:02}")).collect();
        let mut menu = CategoryMenu::new(categories, None);
        menu.wheel(-1.0);
        let first_row = CategoryMenu::row(BOUNDS, 0);
        assert_eq!(
            menu.click(first_row.cx(), first_row.cy(), BOUNDS),
            Some(Some("Category 02".into()))
        );
        let track = menu.scrollbar_track(BOUNDS);
        assert!(menu.click_scrollbar(track.cx(), track.bottom() - 1.0, BOUNDS));
        assert_eq!(menu.offset, 19);
        menu.key(EditorKey::End);
        assert_eq!(
            menu.key(EditorKey::Char('\n')),
            Some(Some("Category 29".into()))
        );
        menu.key(EditorKey::Home);
        assert_eq!(menu.key(EditorKey::Space), Some(None));
    }
}

// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use plugkit::inline::{EditorKey, Mods};
use theme::Palette;
use ui::{Canvas, Font, Rect};

const MAX_CHARS: usize = 256;
const PADDING: f32 = 10.0;

#[derive(Default)]
pub(super) struct SearchField {
    text: String,
    caret: usize,
    anchor: usize,
    focused: bool,
    dragging: bool,
    scroll: f32,
    // Byte offsets and measured advances, refreshed when the text or scale changes.
    advances: Vec<(usize, f32)>,
    scale: f32,
}

impl SearchField {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn focused(&self) -> bool {
        self.focused
    }

    pub fn captured(&self) -> bool {
        self.dragging
    }

    pub fn blur(&mut self) {
        self.focused = false;
        self.dragging = false;
        self.anchor = self.caret;
        self.scroll = 0.0;
    }

    pub fn release(&mut self) {
        self.dragging = false;
    }

    pub fn set_text(&mut self, text: &str) {
        self.text = text.chars().take(MAX_CHARS).collect();
        self.caret = self.text.len();
        self.anchor = self.caret;
        self.scroll = 0.0;
        self.advances.clear();
    }

    fn selection(&self) -> std::ops::Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    fn previous(&self, pos: usize) -> usize {
        self.text[..pos]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i)
    }

    fn next(&self, pos: usize) -> usize {
        self.text[pos..]
            .chars()
            .next()
            .map_or(pos, |c| pos + c.len_utf8())
    }

    fn move_caret(&mut self, pos: usize, extend: bool) {
        self.caret = pos;
        if !extend {
            self.anchor = pos;
        }
    }

    fn replace_selection(&mut self, value: &str) -> bool {
        let range = self.selection();
        let available = MAX_CHARS
            .saturating_sub(self.text.chars().count() - self.text[range.clone()].chars().count());
        let value: String = value
            .chars()
            .filter(|c| !c.is_control())
            .take(available)
            .collect();
        if range.is_empty() && value.is_empty() {
            return false;
        }
        let changed = self.text[range.clone()] != value;
        self.text.replace_range(range.clone(), &value);
        self.move_caret(range.start + value.len(), false);
        self.advances.clear();
        changed
    }

    /// Returns whether the query changed. Navigation and selection still need a repaint.
    pub fn key(&mut self, key: EditorKey, mods: Mods) -> bool {
        if mods.ctrl && matches!(key, EditorKey::Char('a' | 'A')) {
            self.anchor = 0;
            self.caret = self.text.len();
            return false;
        }
        match key {
            EditorKey::Left => {
                let range = self.selection();
                let pos = if !mods.shift && !range.is_empty() {
                    range.start
                } else {
                    self.previous(self.caret)
                };
                self.move_caret(pos, mods.shift);
            }
            EditorKey::Right => {
                let range = self.selection();
                let pos = if !mods.shift && !range.is_empty() {
                    range.end
                } else {
                    self.next(self.caret)
                };
                self.move_caret(pos, mods.shift);
            }
            EditorKey::Home => self.move_caret(0, mods.shift),
            EditorKey::End => self.move_caret(self.text.len(), mods.shift),
            EditorKey::Char('\u{8}') | EditorKey::Delete => {
                if self.selection().is_empty() {
                    self.anchor = if key == EditorKey::Delete {
                        self.next(self.caret)
                    } else {
                        self.previous(self.caret)
                    };
                }
                return self.replace_selection("");
            }
            EditorKey::Space if !mods.ctrl && !mods.alt => return self.replace_selection(" "),
            EditorKey::Char(c) if !mods.ctrl && !mods.alt && !c.is_control() => {
                let mut buffer = [0; 4];
                return self.replace_selection(c.encode_utf8(&mut buffer));
            }
            _ => (),
        }
        false
    }

    fn advance(&self, pos: usize) -> f32 {
        self.advances
            .iter()
            .find(|(i, _)| *i == pos)
            .map_or(0.0, |(_, x)| *x)
    }

    fn position_at(&self, x: f32, bounds: Rect) -> usize {
        let target = x - bounds.x - PADDING + self.scroll;
        self.advances
            .iter()
            .min_by(|a, b| (a.1 - target).abs().total_cmp(&(b.1 - target).abs()))
            .map_or(self.text.len(), |(i, _)| *i)
    }

    pub fn down(&mut self, x: f32, bounds: Rect, double: bool) {
        self.focused = true;
        self.dragging = true;
        let pos = self.position_at(x, bounds);
        self.move_caret(pos, false);
        if double {
            let mut start = pos;
            let mut end = pos;
            while start > 0
                && !self.text[..start]
                    .chars()
                    .next_back()
                    .is_some_and(char::is_whitespace)
            {
                start = self.previous(start);
            }
            while end < self.text.len()
                && !self.text[end..]
                    .chars()
                    .next()
                    .is_some_and(char::is_whitespace)
            {
                end = self.next(end);
            }
            self.anchor = start;
            self.caret = end;
        }
    }

    pub fn drag(&mut self, x: f32, bounds: Rect) {
        if self.dragging {
            self.caret = self.position_at(x, bounds);
        }
    }

    pub fn paint(&mut self, c: &mut Canvas, t: &Palette, bounds: Rect) {
        let font = Font::new(14);
        let scale = c.scale;
        if self.advances.is_empty() || self.scale != scale {
            self.scale = scale;
            self.advances.clear();
            self.advances.push((0, 0.0));
            for (i, ch) in self.text.char_indices() {
                let end = i + ch.len_utf8();
                let width = c.text_width(font, &self.text[..end]);
                self.advances.push((end, width));
            }
        }
        c.fill_rrect(bounds, 5.0, t.sunken_dark);
        c.stroke_rrect(
            bounds,
            5.0,
            if self.focused { 1.5 } else { 1.0 },
            if self.focused { t.accent } else { t.text_dim },
        );
        let inner = Rect::new(
            bounds.x + PADDING,
            bounds.y + 2.0,
            (bounds.w - PADDING * 2.0).max(1.0),
            (bounds.h - 4.0).max(1.0),
        );
        let caret_x = self.advance(self.caret);
        let total = self.advances.last().map_or(0.0, |(_, x)| *x);
        if self.focused {
            self.scroll = self
                .scroll
                .min(caret_x)
                .max(caret_x + 2.0 - inner.w)
                .max(0.0);
            self.scroll = self.scroll.min((total + 2.0 - inner.w).max(0.0));
        } else {
            self.scroll = 0.0;
        }
        c.push_clip(inner);
        let line_height = c.line_height(font);
        let y = bounds.cy() - line_height * 0.5;
        let x = inner.x - self.scroll;
        let selection = self.selection();
        if self.focused && !selection.is_empty() {
            let left = self.advance(selection.start);
            let right = self.advance(selection.end);
            c.fill_rrect(
                Rect::new(x + left, y, (right - left).max(1.0), line_height),
                2.0,
                t.accent_dim,
            );
        }
        if self.text.is_empty() {
            c.text(font, inner.x, y, t.text_dim, "Search presets…");
        } else {
            c.text(font, x, y, t.text, &self.text);
        }
        if self.focused && selection.is_empty() {
            c.line(
                x + caret_x,
                y + 2.0,
                x + caret_x,
                y + line_height - 2.0,
                1.0,
                t.accent,
            );
        }
        c.pop_clip();
    }
}

#[cfg(test)]
mod tests;

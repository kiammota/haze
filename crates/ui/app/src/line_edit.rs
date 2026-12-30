// Copyright (C) 2026 Haze contributors
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Shared single-line text editing engine and renderer used across the entire UI.
//!
//! Covers the browser search field, the F2/rename/new-pattern `NameBox`, `dialog::Field`
//! (file dialogs, save/export forms, rename project, project info, search folders, theme
//! library, and inline settings cells) so every single-line input behaves identically.

use std::cell::{Cell, RefCell};

use ui::{Color, Font, Rect};

use crate::keys::{Key, NamedKey};
use crate::app::Ui;

mod search;
pub use search::{select_all, SearchField, SearchView, SearchInput};

/// Outcome of handling a key event inside a single-line text buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyOutcome {
    /// Key is not an editing key for single-line text (caller may handle Escape/Enter/shortcuts).
    Ignored,
    /// Caret or selection moved (or clipboard copied) without mutating text.
    Moved,
    /// Buffer text changed.
    Changed,
}

impl KeyOutcome {
    pub fn handled(self) -> bool {
        !matches!(self, KeyOutcome::Ignored)
    }
}

/// Visual styling for drawing a single-line text field.
#[derive(Debug, Clone, Copy)]
pub struct Style {
    pub font: Font,
    pub text: Color,
    pub sel_bg: Color,
    pub sel_text: Option<Color>,
    pub caret: Color,
    pub caret_w: f32,
    pub sel_pad_x: f32,
    pub sel_inset_y: f32,
    pub caret_inset_y: f32,
}

/// Optional layout cache updated by [`draw`] for exact click/drag/double-click hit-testing.
pub struct ViewCache<'a> {
    pub rect: &'a Cell<Option<Rect>>,
    pub scroll: &'a Cell<f32>,
    pub xs: &'a RefCell<Vec<f32>>,
    pub hit_rect: Rect,
}

/// Length of `s` in Unicode scalar values (chars).
pub fn char_len(s: &str) -> usize {
    s.chars().count()
}

/// Byte offset of character index `ch` inside `s` (clamped to `s.len()`).
pub fn byte_at(s: &str, ch: usize) -> usize {
    s.char_indices().nth(ch).map_or(s.len(), |(b, _)| b)
}

/// Active selection range `(lo, hi)` in char indices, if non-empty.
pub fn selection(s: &str, cursor: usize, anchor: Option<usize>) -> Option<(usize, usize)> {
    let len = char_len(s);
    let c = cursor.min(len);
    let a = anchor?.min(len);
    (a != c).then_some((a.min(c), a.max(c)))
}

pub fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

pub fn prev_word(s: &str, cursor: usize) -> usize {
    let chars: Vec<char> = s.chars().collect();
    let mut i = cursor.min(chars.len());
    while i > 0 && !is_word_char(chars[i - 1]) {
        i -= 1;
    }
    while i > 0 && is_word_char(chars[i - 1]) {
        i -= 1;
    }
    i
}

pub fn next_word(s: &str, cursor: usize) -> usize {
    let chars: Vec<char> = s.chars().collect();
    let mut i = cursor.min(chars.len());
    while i < chars.len() && is_word_char(chars[i]) {
        i += 1;
    }
    while i < chars.len() && !is_word_char(chars[i]) {
        i += 1;
    }
    i
}

pub fn word_bounds(s: &str, ch: usize) -> (usize, usize) {
    let chars: Vec<char> = s.chars().collect();
    let len = chars.len();
    if len == 0 {
        return (0, 0);
    }
    let idx = if ch < len { ch } else { len - 1 };
    let word = is_word_char(chars[idx]);
    let mut lo = idx;
    while lo > 0 && is_word_char(chars[lo - 1]) == word {
        lo -= 1;
    }
    let mut hi = idx + 1;
    while hi < len && is_word_char(chars[hi]) == word {
        hi += 1;
    }
    (lo, hi)
}

pub fn move_cursor(cursor: &mut usize, anchor: &mut Option<usize>, to: usize, shift: bool) {
    if shift {
        if anchor.is_none() {
            *anchor = Some(*cursor);
        }
        if *anchor == Some(to) {
            *anchor = None;
        }
    } else {
        *anchor = None;
    }
    *cursor = to;
}

pub fn delete_selection(s: &mut String, cursor: &mut usize, anchor: &mut Option<usize>) -> bool {
    let Some((lo, hi)) = selection(s, *cursor, *anchor) else {
        *anchor = None;
        return false;
    };
    let b0 = byte_at(s, lo);
    let b1 = byte_at(s, hi);
    s.drain(b0..b1);
    *cursor = lo;
    *anchor = None;
    true
}

pub fn insert_text(s: &mut String, cursor: &mut usize, anchor: &mut Option<usize>, text: &str) {
    delete_selection(s, cursor, anchor);
    let b = byte_at(s, *cursor);
    s.insert_str(b, text);
    *cursor += text.chars().count();
}

/// Closest character boundary for screen coordinate `x`, given the text origin `text_x`,
/// horizontal `scroll`, and cumulative prefix widths `xs` produced by [`draw`].
pub fn hit_char(len: usize, text_x: f32, scroll: f32, xs: &[f32], x: f32) -> usize {
    if xs.len() != len + 1 {
        return len;
    }
    let rel = x - (text_x - scroll);
    if rel <= xs[0] {
        return 0;
    }
    for i in 0..len {
        let mid = (xs[i] + xs[i + 1]) * 0.5;
        if rel < mid {
            return i;
        }
    }
    len
}

/// Unified key handling for any single-line editable buffer.
pub fn handle_key(
    s: &mut String,
    cursor: &mut usize,
    anchor: &mut Option<usize>,
    key: &Key,
    ctrl: bool,
    alt: bool,
    shift: bool,
) -> KeyOutcome {
    let len = char_len(s);
    *cursor = (*cursor).min(len);
    *anchor = anchor.map(|a| a.min(len));
    let mut changed = false;
    match key {
        Key::Named(NamedKey::ArrowLeft) if !alt => {
            let to = if ctrl {
                prev_word(s, *cursor)
            } else if !shift && let Some((lo, _)) = selection(s, *cursor, *anchor) {
                lo
            } else {
                cursor.saturating_sub(1)
            };
            move_cursor(cursor, anchor, to, shift);
        }
        Key::Named(NamedKey::ArrowRight) if !alt => {
            let to = if ctrl {
                next_word(s, *cursor)
            } else if !shift && let Some((_, hi)) = selection(s, *cursor, *anchor) {
                hi
            } else {
                (*cursor + 1).min(len)
            };
            move_cursor(cursor, anchor, to, shift);
        }
        Key::Named(NamedKey::Home) if !alt => {
            move_cursor(cursor, anchor, 0, shift);
        }
        Key::Named(NamedKey::End) if !alt => {
            move_cursor(cursor, anchor, len, shift);
        }
        Key::Named(NamedKey::Backspace) if !alt => {
            if delete_selection(s, cursor, anchor) {
                changed = true;
            } else if ctrl {
                let start = prev_word(s, *cursor);
                if start < *cursor {
                    let b0 = byte_at(s, start);
                    let b1 = byte_at(s, *cursor);
                    s.drain(b0..b1);
                    *cursor = start;
                    changed = true;
                }
            } else if *cursor > 0 {
                *cursor -= 1;
                let b = byte_at(s, *cursor);
                s.remove(b);
                changed = true;
            }
        }
        Key::Named(NamedKey::Delete) if !alt => {
            if delete_selection(s, cursor, anchor) {
                changed = true;
            } else if ctrl {
                let end = next_word(s, *cursor);
                if end > *cursor {
                    let b0 = byte_at(s, *cursor);
                    let b1 = byte_at(s, end);
                    s.drain(b0..b1);
                    changed = true;
                }
            } else if *cursor < len {
                let b = byte_at(s, *cursor);
                s.remove(b);
                changed = true;
            }
        }
        Key::Named(NamedKey::Space) if !ctrl && !alt => {
            insert_text(s, cursor, anchor, " ");
            changed = true;
        }
        Key::Character(c) if ctrl && !alt && c.eq_ignore_ascii_case("a") => {
            *anchor = (len > 0).then_some(0);
            *cursor = len;
        }
        Key::Character(c)
            if ctrl && !alt && (c.eq_ignore_ascii_case("c") || c.eq_ignore_ascii_case("x")) =>
        {
            if let Some((lo, hi)) = selection(s, *cursor, *anchor) {
                let b0 = byte_at(s, lo);
                let b1 = byte_at(s, hi);
                crate::text_clipboard::set(&s[b0..b1]);
                if c.eq_ignore_ascii_case("x") {
                    delete_selection(s, cursor, anchor);
                    changed = true;
                }
            }
        }
        Key::Character(c) if ctrl && !alt && c.eq_ignore_ascii_case("v") => {
            if let Some(t) = crate::text_clipboard::get() {
                let line = crate::text_clipboard::one_line(&t);
                if !line.is_empty() {
                    insert_text(s, cursor, anchor, line);
                    changed = true;
                }
            }
        }
        // Ctrl+Alt is AltGr on Windows: it types characters.
        Key::Character(c) if (!ctrl || alt) && !c.chars().any(char::is_control) => {
            insert_text(s, cursor, anchor, c);
            changed = true;
        }
        _ => return KeyOutcome::Ignored,
    }
    if changed {
        KeyOutcome::Changed
    } else {
        KeyOutcome::Moved
    }
}

/// Renders a single-line editable text region with selection highlight, cursor-following
/// horizontal scroll, clipping, and caret.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    ui: &mut Ui,
    style: Style,
    clip: Rect,
    text_y: f32,
    text: &str,
    cursor: usize,
    anchor: Option<usize>,
    focused: bool,
    cache: Option<ViewCache<'_>>,
) {
    let len = char_len(text);
    let cursor = cursor.min(len);
    let mut xs = Vec::with_capacity(len + 1);
    xs.push(0.0);
    for (byte, ch) in text.char_indices() {
        xs.push(ui.c.text_width(style.font, &text[..byte + ch.len_utf8()]));
    }
    let total_w = *xs.last().unwrap_or(&0.0);
    let caret_rel = xs[cursor];
    let text_w = clip.w.max(0.0);
    let mut scroll = cache.as_ref().map_or(0.0, |c| c.scroll.get());
    if total_w <= text_w {
        scroll = 0.0;
    } else {
        if caret_rel - scroll > text_w - 2.0 {
            scroll = caret_rel - (text_w - 2.0);
        }
        if caret_rel - scroll < 0.0 {
            scroll = caret_rel;
        }
        scroll = scroll.clamp(0.0, (total_w - text_w + 2.0).max(0.0));
    }
    if let Some(c) = cache {
        c.rect.set(Some(c.hit_rect));
        c.scroll.set(scroll);
        *c.xs.borrow_mut() = xs.clone();
    }
    let draw_x = clip.x - scroll;
    let sel = if focused {
        selection(text, cursor, anchor)
    } else {
        None
    };
    ui.c.push_clip(clip);
    if let Some((lo, hi)) = sel {
        let sx = draw_x + xs[lo] - style.sel_pad_x;
        let sw = (xs[hi] - xs[lo]).max(1.0) + style.sel_pad_x * 2.0;
        let sy = clip.y + style.sel_inset_y;
        let sh = (clip.h - style.sel_inset_y * 2.0).max(1.0);
        ui.c.fill_rect(Rect::new(sx, sy, sw, sh), style.sel_bg);
    }
    let ink = if sel.is_some() {
        style.sel_text.unwrap_or(style.text)
    } else {
        style.text
    };
    ui.c.text(style.font, draw_x, text_y, ink, text);
    if focused {
        let max_cx = clip.x + (text_w - style.caret_w).max(0.0);
        let cx = (draw_x + caret_rel).clamp(clip.x, max_cx);
        let cy = clip.y + style.caret_inset_y;
        let ch = (clip.h - style.caret_inset_y * 2.0).max(1.0);
        ui.c.fill_rect(Rect::new(cx, cy, style.caret_w, ch), style.caret);
    }
    ui.c.pop_clip();
}

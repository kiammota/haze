// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Pointer geometry and rendering for the audition keyboard.

use theme::Palette;
use ui::piano_keys as keys;
use ui::{Canvas, Font, Rect};

use crate::preview::PreviewKey;

const BOUNDS: Rect = Rect::new(18.0, 704.0, 1044.0, 68.0);
const FIRST_KEY: u8 = 48;
const OCTAVES: usize = 3;
const WHITE: [u8; 7] = [0, 2, 4, 5, 7, 9, 11];
const BLACK: [u8; 5] = [1, 3, 6, 8, 10];
const BLACK_AFTER_WHITE: [usize; 5] = [1, 2, 4, 5, 6];

fn white_rect(index: usize) -> Rect {
    let width = BOUNDS.w / (OCTAVES * WHITE.len()) as f32;
    Rect::new(BOUNDS.x + index as f32 * width, BOUNDS.y, width, BOUNDS.h)
}

fn black_rect(octave: usize, index: usize) -> Rect {
    let white = white_rect(octave * WHITE.len());
    let width = white.w * 0.62;
    let center = white.x + BLACK_AFTER_WHITE[index] as f32 * white.w;
    Rect::new(center - width * 0.5, BOUNDS.y, width, BOUNDS.h * 0.62)
}

fn key_at(x: f32, y: f32) -> Option<u8> {
    if !BOUNDS.contains(x, y) {
        return None;
    }
    for octave in 0..OCTAVES {
        for (index, semitone) in BLACK.into_iter().enumerate() {
            if black_rect(octave, index).contains(x, y) {
                return Some(FIRST_KEY + octave as u8 * 12 + semitone);
            }
        }
    }
    for index in 0..OCTAVES * WHITE.len() {
        if white_rect(index).contains(x, y) {
            return Some(FIRST_KEY + (index / WHITE.len()) as u8 * 12 + WHITE[index % WHITE.len()]);
        }
    }
    None
}

#[derive(Default)]
pub(super) struct State {
    dragging: bool,
    held: Option<u8>,
}

impl State {
    pub(super) fn captured(&self) -> bool {
        self.dragging
    }

    pub(super) fn down(&mut self, x: f32, y: f32, preview: &PreviewKey) -> bool {
        let Some(key) = key_at(x, y) else {
            return false;
        };
        self.dragging = true;
        self.held = Some(key);
        preview.set(self.held);
        true
    }

    pub(super) fn move_to(&mut self, x: f32, y: f32, preview: &PreviewKey) {
        if self.dragging {
            let key = key_at(x, y);
            if key != self.held {
                self.held = key;
                preview.set(key);
            }
        }
    }

    pub(super) fn release(&mut self, preview: &PreviewKey) {
        if self.dragging {
            self.dragging = false;
            self.held = None;
            preview.set(None);
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn paint(&self, canvas: &mut Canvas, palette: &Palette) {
        self.paint_with_active(canvas, palette, 0);
    }

    pub(super) fn paint_with_active(
        &self,
        canvas: &mut Canvas,
        palette: &Palette,
        active_mask: u128,
    ) {
        canvas.text(
            Font::new(10).bold(),
            BOUNDS.x,
            BOUNDS.y - 17.0,
            palette.text_dim,
            "AUDITION KEYBOARD",
        );
        let last_key = FIRST_KEY + (OCTAVES * 12) as u8;
        if active_mask != 0 {
            let dot = Rect::new(BOUNDS.x + 122.0, BOUNDS.y - 14.0, 6.0, 6.0);
            canvas.fill_rrect(dot, 3.0, palette.accent);
            canvas.text(
                Font::new(9).bold(),
                BOUNDS.x + 132.0,
                BOUNDS.y - 16.0,
                palette.accent,
                "MIDI / PIANO ROLL",
            );
            let low_mask = (1u128 << FIRST_KEY) - 1;
            if (active_mask & low_mask) != 0 {
                let badge = Rect::new(BOUNDS.x + 244.0, BOUNDS.y - 18.0, 48.0, 14.0);
                canvas.fill_rrect(badge, 3.0, palette.accent.with_alpha(36));
                canvas.text_center(Font::new(9).bold(), badge, palette.accent, "‹ LOW");
            }
            let high_mask = !((1u128 << last_key) - 1);
            if (active_mask & high_mask) != 0 {
                let badge = Rect::new(BOUNDS.right() - 52.0, BOUNDS.y - 18.0, 52.0, 14.0);
                canvas.fill_rrect(badge, 3.0, palette.accent.with_alpha(36));
                canvas.text_center(Font::new(9).bold(), badge, palette.accent, "HIGH ›");
            }
        }
        for index in 0..OCTAVES * WHITE.len() {
            let rect = white_rect(index);
            let key = FIRST_KEY + (index / WHITE.len()) as u8 * 12 + WHITE[index % WHITE.len()];
            canvas.fill_rrect(rect, 2.0, keys::WHITE_LIGHT);
            canvas.stroke_rrect(rect, 2.0, 1.0, keys::WHITE_EDGE);
            let midi_active = ((active_mask >> key) & 1) != 0;
            if midi_active {
                piano_roll_marker(canvas, rect, palette, false);
            } else if self.held == Some(key) {
                audition_marker(canvas, rect, false);
            }
            if index % WHITE.len() == 0 {
                let label = format!("C{}", key / 12);
                canvas.text_center(
                    Font::new(10).bold(),
                    Rect::new(rect.x, rect.bottom() - 16.0, rect.w, 14.0),
                    keys::WHITE_LABEL,
                    &label,
                );
            }
        }
        for octave in 0..OCTAVES {
            for (index, semitone) in BLACK.into_iter().enumerate() {
                let rect = black_rect(octave, index);
                let key = FIRST_KEY + octave as u8 * 12 + semitone;
                canvas.fill_rrect(rect, 2.0, keys::BLACK_LIGHT);
                canvas.stroke_rrect(rect, 2.0, 1.0, keys::BLACK_EDGE);
                let midi_active = ((active_mask >> key) & 1) != 0;
                if midi_active {
                    piano_roll_marker(canvas, rect, palette, true);
                } else if self.held == Some(key) {
                    audition_marker(canvas, rect, true);
                }
            }
        }
    }
}

/// A held note is marked without changing the physical key's color.
fn audition_marker(canvas: &mut Canvas, key: Rect, black: bool) {
    canvas.fill_rect(
        Rect::new(key.x + 3.0, key.bottom() - 5.0, key.w - 6.0, 3.0),
        keys::marks(black).1,
    );
}

/// Live Piano Roll / MIDI note highlight: translucent accent wash plus luminous tip bar.
fn piano_roll_marker(canvas: &mut Canvas, key: Rect, palette: &Palette, black: bool) {
    let wash_alpha = if black { 85 } else { 52 };
    canvas.fill_rrect(key.inset(1.0), 2.0, palette.accent.with_alpha(wash_alpha));
    canvas.fill_rect(
        Rect::new(key.x + 2.0, key.bottom() - 6.0, key.w - 4.0, 4.0),
        palette.accent,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_keys_take_precedence_and_drag_out_releases() {
        let preview = PreviewKey::default();
        let mut state = State::default();
        let black = black_rect(0, 0);
        assert_eq!(key_at(black.cx(), black.cy()), Some(49));
        assert!(state.down(black.cx(), black.cy(), &preview));
        assert_eq!(state.held, Some(49));
        state.move_to(white_rect(2).cx(), BOUNDS.bottom() - 2.0, &preview);
        assert_eq!(state.held, Some(52));
        state.move_to(0.0, 0.0, &preview);
        assert_eq!(state.held, None);
        state.release(&preview);
        assert!(!state.captured());
    }

    #[test]
    fn each_key_has_a_distinct_hit_area() {
        for octave in 0..OCTAVES {
            for (i, semitone) in WHITE.into_iter().enumerate() {
                let r = white_rect(octave * WHITE.len() + i);
                assert_eq!(
                    key_at(r.cx(), r.bottom() - 2.0),
                    Some(FIRST_KEY + octave as u8 * 12 + semitone)
                );
            }
            for (i, semitone) in BLACK.into_iter().enumerate() {
                let r = black_rect(octave, i);
                assert_eq!(
                    key_at(r.cx(), r.cy()),
                    Some(FIRST_KEY + octave as u8 * 12 + semitone)
                );
            }
        }
    }
}

#[cfg(test)]
mod color_tests;

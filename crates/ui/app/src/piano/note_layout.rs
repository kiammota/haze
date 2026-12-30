// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Visible note rectangles in paint order. Overlapping notes retain their
//! full pitch row; later notes cover earlier ones, just as they are hit-tested.

use model::Note;
use ui::Rect;

use super::Geom;

/// Screen-space note rectangles for the visible portion of one channel.
pub struct NoteLayout {
    rects: Vec<Option<Rect>>,
    grid: Rect,
}

impl NoteLayout {
    pub fn new(geom: &Geom, notes: &[Note], channel: Option<u16>) -> Self {
        let rects = notes
            .iter()
            .map(|note| {
                if Some(note.channel) != channel {
                    return None;
                }
                geom.note_rect(note)
                    .filter(|rect| !rect.intersect(&geom.grid).is_empty())
            })
            .collect();
        Self {
            rects,
            grid: geom.grid,
        }
    }

    /// The untrimmed rectangle, so labels remain at the note's true start.
    pub fn rect(&self, index: usize) -> Option<Rect> {
        self.rects.get(index).copied().flatten()
    }

    /// Return the last painted note under the pointer.
    pub fn at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.grid.contains(x, y) {
            return None;
        }
        self.rects
            .iter()
            .rposition(|r| r.is_some_and(|r| r.contains(x, y)))
    }
}

#[cfg(test)]
mod tests;

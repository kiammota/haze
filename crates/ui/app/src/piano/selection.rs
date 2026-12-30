// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Conversion and hit testing for the piano roll's content-space selection.

use super::{channel, notes, Geom, State, TOP_KEY};
use crate::timeline_selection::{TimelinePoint, TimelineSelection};
use ui::Rect;

impl Geom {
    pub fn selection_point(&self, x: f32, y: f32) -> TimelinePoint {
        let tick =
            (f64::from(x - self.grid.x) / f64::from(self.ppt) + f64::from(self.scroll_x)).max(0.0);
        let lane = ((y - self.grid.y + self.scroll_y) / self.row).clamp(0.0, (TOP_KEY + 1) as f32);
        TimelinePoint { tick, lane }
    }

    pub fn selection_rect(&self, selection: TimelineSelection) -> Rect {
        selection.screen_rect(|p| {
            (
                self.x_of(p.tick as f32),
                self.grid.y - self.scroll_y + p.lane * self.row,
            )
        })
    }
}

/// Notes intersecting the selection, including notes scrolled out of view.
pub fn notes_in_selection(s: &State, g: &Geom, selection: TimelineSelection) -> Vec<usize> {
    let selected_channel = channel(s);
    notes(&s.session)
        .iter()
        .enumerate()
        .filter(|(_, n)| Some(n.channel) == selected_channel && i32::from(n.key) <= TOP_KEY)
        .filter(|(_, n)| {
            let start = f64::from(n.position);
            let length = if n.length == 0 { g.step } else { n.length };
            let lane = (TOP_KEY - i32::from(n.key)) as f32;
            selection.intersects(start, start + f64::from(length), lane, lane + 1.0)
        })
        .map(|(index, _)| index)
        .collect()
}

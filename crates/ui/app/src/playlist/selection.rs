// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Conversion and hit testing for the playlist's content-space selection.

use super::{clips, PGeom, State};
use crate::timeline_selection::{TimelinePoint, TimelineSelection};
use ui::Rect;

impl PGeom {
    /// Track coordinates preserve the fractional position within a resized track.
    pub fn selection_point(&self, x: f32, y: f32) -> TimelinePoint {
        let tick = self.tick_at64(x).max(0.0);
        let content_y = (y - self.grid.y + self.scroll_y).clamp(0.0, self.rows.total());
        let track = self.rows.at(content_y);
        let lane = f32::from(track) + (content_y - self.rows.top(track)) / self.rows.height(track);
        TimelinePoint { tick, lane }
    }

    pub fn selection_rect(&self, selection: TimelineSelection) -> Rect {
        selection.screen_rect(|p| {
            let track = p.lane.floor() as u16;
            let fraction = p.lane - p.lane.floor();
            let y = self.y_of(track) + fraction * self.rows.height(track);
            (self.x64(p.tick) as f32, y)
        })
    }
}

/// Clips intersecting the selection, including clips scrolled out of view.
pub fn clips_in_selection(s: &State, selection: TimelineSelection) -> Vec<usize> {
    clips(&s.session)
        .iter()
        .enumerate()
        .filter(|(_, clip)| {
            let (start, end) = clip.precise_range();
            let track = f32::from(clip.track);
            selection.intersects(start, end, track, track + 1.0)
        })
        .map(|(index, _)| index)
        .collect()
}

/// Screen-space bounding box of a multi-clip selection (`sel.len() >= 2`), using live drag previews
/// when moving. Returns `None` when fewer than two valid clips are selected.
pub fn selection_bounds(s: &State, g: &PGeom) -> Option<Rect> {
    if s.playlist.sel.len() < 2 {
        return None;
    }
    let list = clips(&s.session);
    let mut bounds: Option<Rect> = None;
    let mut count = 0usize;
    for &i in &s.playlist.sel {
        let Some(raw) = list.get(i) else { continue };
        let c = super::display_clip(s, i, raw);
        let r = g.clip_rect(c);
        bounds = Some(match bounds {
            Some(acc) => acc.union(&r),
            None => r,
        });
        count += 1;
    }
    (count >= 2).then_some(bounds).flatten()
}

// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! A selection box in editor content coordinates. The editor defines a lane as
//! a track or pitch row. Keeping both endpoints here makes scrolling, zooming
//! and moving a window change the projection without changing the selection.

use ui::Rect;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimelinePoint {
    /// Position in project ticks, including fractional ticks.
    pub tick: f64,
    /// Row index plus the fractional distance down that row.
    pub lane: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TimelineSelection {
    pub anchor: TimelinePoint,
    pub end: TimelinePoint,
}

impl TimelineSelection {
    pub fn new(anchor: TimelinePoint, end: TimelinePoint) -> Self {
        Self { anchor, end }
    }

    /// Project with the current viewport, including when the anchor is offscreen.
    pub fn screen_rect(self, project: impl Fn(TimelinePoint) -> (f32, f32)) -> Rect {
        let ((x0, y0), (x1, y1)) = (project(self.anchor), project(self.end));
        Rect::span(x0.min(x1), x0.max(x1), y0.min(y1), y0.max(y1))
    }

    /// True for a dragged selection (`anchor != end`) intersecting a content-space item.
    ///
    /// Allows axis-aligned sweeps (horizontal across one lane or vertical across one instant) as long as
    /// the drag moved along at least one axis and falls strictly inside the orthogonal span.
    pub fn intersects(self, start: f64, end: f64, first_lane: f32, last_lane: f32) -> bool {
        self.anchor.tick.min(self.end.tick) < end
            && self.anchor.tick.max(self.end.tick) > start
            && self.anchor.lane.min(self.end.lane) < last_lane
            && self.anchor.lane.max(self.end.lane) > first_lane
            && (self.anchor.tick != self.end.tick || self.anchor.lane != self.end.lane)
    }
}

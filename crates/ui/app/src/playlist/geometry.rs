// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Vertical layout of the tracks (§6a): every track's top in content pixels. Rows are `row_h` tall (`ROW_H` unless
/// zoomed); members of a collapsed group are `STRIP_H` strips.
#[derive(Debug, Clone, PartialEq)]
pub struct Rows {
    pub(super) top: [f32; TRACKS as usize + 1],
    pub row_h: f32,
}

impl Rows {
    pub fn new(s: &State) -> Rows {
        let tracks = s
            .session
            .project
            .arrangement()
            .map(|a| a.tracks.as_slice())
            .unwrap_or(&[]);
        // On the drawing grid, so tops and heights add up exactly (`PGeom::xs64`).
        let row_h = snap(f64::from(s.playlist.row_h.clamp(ROW_MIN, ROW_MAX)));
        let mut top = [0.0; TRACKS as usize + 1];
        let (mut y, mut collapsed) = (0.0, false);
        for (t, top_at) in top.iter_mut().take(usize::from(TRACKS)).enumerate() {
            *top_at = y;
            let tr = tracks.get(t);
            let grouped = t > 0 && tr.is_some_and(|x| x.grouped);
            if !grouped {
                collapsed = tr.is_some_and(|x| x.collapsed);
            }
            y += if grouped && collapsed {
                STRIP_H
            } else if let Some(&scale) = s.playlist.track_scales.get(&(t as u16)) {
                snap(
                    f64::from(((row_h * scale) / 2.0).round() * 2.0)
                        .clamp(f64::from(TRACK_MIN_H), f64::from(ROW_MAX)),
                )
            } else {
                row_h
            };
        }
        top[usize::from(TRACKS)] = y;
        Rows { top, row_h }
    }

    /// A clip's height: its row less the 3 px gap.
    pub fn clip_h(&self) -> f32 {
        self.row_h - 3.0
    }

    /// Clip height for a specific track `t`, respecting per-track height overrides.
    pub fn clip_h_for(&self, t: u16) -> f32 {
        (self.height(t) - 3.0).max(1.0)
    }

    pub fn top(&self, t: u16) -> f32 {
        self.top[usize::from(t.min(TRACKS))]
    }

    pub fn height(&self, t: u16) -> f32 {
        let i = usize::from(t.min(TRACKS - 1));
        self.top[i + 1] - self.top[i]
    }

    /// A collapsed group's member: drawn as a strip.
    pub fn strip(&self, t: u16) -> bool {
        self.height(t) <= STRIP_H + 0.5
    }

    /// The track at content height `y`.
    pub fn at(&self, y: f32) -> u16 {
        self.top
            .partition_point(|&v| v <= y)
            .saturating_sub(1)
            .min(usize::from(TRACKS) - 1) as u16
    }

    pub fn total(&self) -> f32 {
        self.top[usize::from(TRACKS)]
    }
}

/// Mapping between grid pixels and ticks / tracks for one frame.
#[derive(Debug, Clone)]
pub struct PGeom {
    pub grid: Rect,
    /// Pixels per tick.
    pub ppt: f32,
    pub scroll_x: f32,
    pub scroll_y: f32,
    pub ppq: u32,
    pub bar_w: f32,
    pub rows: std::rc::Rc<Rows>,
}

impl PGeom {
    pub fn new(s: &State, grid: Rect) -> PGeom {
        let ppq = u32::from(s.session.project.ppq.max(4));
        let bar_w = s.playlist_bar_w;
        let rows = std::rc::Rc::new(Rows::new(s));
        PGeom {
            grid,
            ppt: bar_w / (ppq * 4) as f32,
            scroll_x: s.playlist_scroll.0,
            scroll_y: s.playlist_scroll.1,
            ppq,
            bar_w,
            rows,
        }
    }

    /// Screen x of content x `px` (pixels from the song start), exact on the 1/256 px grid. Every position the
    /// playlist draws is such a point plus a fixed offset, computed in f64: a scroll by whole device pixels then moves
    /// every shape by exactly that much, so moving the drawn pixels (`App::playlist_scrolled`) equals a repaint.
    pub fn xs64(&self, px: f64) -> f64 {
        snap64(f64::from(self.grid.x) - f64::from(self.scroll_x) + px)
    }

    pub fn xs(&self, px: f64) -> f32 {
        self.xs64(px) as f32
    }

    /// Screen x of `tick`, unrounded to f32 (see [`PGeom::xs64`]).
    pub fn x64(&self, tick: f64) -> f64 {
        self.xs64(tick * f64::from(self.ppt))
    }

    pub fn x_of(&self, tick: f32) -> f32 {
        self.x64(f64::from(tick)) as f32
    }

    pub fn tick_at(&self, x: f32) -> f32 {
        self.tick_at64(x) as f32
    }

    pub fn tick_at64(&self, x: f32) -> f64 {
        (f64::from(x) - f64::from(self.grid.x) + f64::from(self.scroll_x)) / f64::from(self.ppt)
    }

    pub fn y_of(&self, track: u16) -> f32 {
        snap(f64::from(self.grid.y) - f64::from(self.scroll_y) + f64::from(self.rows.top(track)))
    }

    pub fn track_at(&self, y: f32) -> u16 {
        self.rows.at(y - self.grid.y + self.scroll_y)
    }

    /// A clip's rectangle: the row less its 3 px gap, or a thin bar on a collapsed group's strip (§6a).
    pub fn clip_rect(&self, c: &Clip) -> Rect {
        let (start, end) = c.precise_range();
        let x = self.x64(start);
        let w = ((self.x64(end) - x) as f32).max(3.0);
        let x = x as f32;
        if self.rows.strip(c.track) {
            return Rect::new(x, self.y_of(c.track) + 1.0, w, STRIP_H - 2.0);
        }
        Rect::new(x, self.y_of(c.track), w, self.rows.clip_h_for(c.track))
    }

    /// `clip_rect` for drawing: an edge further than 2048 px outside the grid is pulled in to that distance, so every
    /// drawn position stays small and exact on the drawing grid (`PGeom::xs64`); nothing drawn from an edge reaches
    /// that far. Also the clip's left edge in f64, where the content is measured from.
    pub fn clip_draw_rect(&self, c: &Clip) -> (Rect, f64) {
        self.clip_draw_rect_at(c, self.clip_rect(c))
    }

    pub fn clip_draw_rect_at(&self, c: &Clip, r: Rect) -> (Rect, f64) {
        const FAR: f64 = 2048.0;
        let x = self.x64(c.precise_range().0);
        let x0 = x.max(f64::from(self.grid.x) - FAR);
        let x1 = (x + f64::from(r.w)).min(f64::from(self.grid.right()) + FAR);
        (Rect::new(x0 as f32, r.y, (x1 - x0).max(0.0) as f32, r.h), x)
    }

    /// The body of a clip below its title strip (automation curves, notes, waveforms).
    pub fn body(&self, c: &Clip) -> Rect {
        let r = self.clip_rect(c);
        Rect::new(
            r.x,
            r.y + TITLE_H,
            r.w,
            (self.rows.clip_h_for(c.track) - TITLE_H - 1.0).max(1.0),
        )
    }
}

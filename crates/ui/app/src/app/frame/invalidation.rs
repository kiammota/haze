// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl App {
    /// Paint the whole frame.
    /// Mark everything dirty (state changed in a way that can affect any view).
    pub fn invalidate(&mut self) {
        self.damage = Damage::Full;
    }

    pub fn damage_rect(&mut self, r: Rect) {
        if r.is_empty() {
            return;
        }
        match &mut self.damage {
            Damage::Full => {}
            Damage::None => self.damage = Damage::Rects(vec![r]),
            Damage::Rects(v) => add_damage(v, r),
        }
    }

    /// The mouse in the top band's own px (`views::band_k`), for its controls laid out there (the tempo digits, the song
    /// position slider, the monitor's columns).
    pub fn band_mouse(&self) -> (f32, f32) {
        let k = views::band_k(&self.state);
        (self.mouse.0 / k, self.mouse.1 / k)
    }

    /// The mouse in the home px of toolbar panel `p` (`toolbar::Panel::home`), wherever the layout puts it: for what
    /// is laid out there (the song position slider, the monitor's columns).
    pub fn panel_mouse(&self, p: crate::toolbar::Panel) -> (f32, f32) {
        let (x, y) = self.band_mouse();
        let a = views::panel_at(&self.state, p).unwrap_or_default();
        (x - a.dx, y - a.dy)
    }

    /// Damage rect `r` of the top band, given in the home px of its panels (`HINT_RECT`, `TEMPO_RECT`, `CPU_RECT`, ...):
    /// repainted where the layout and Toolbars scaling put those panels (spec: ui/toolbar-menu.md Â§8, ui/ui-scaling.md
    /// Â§1). The floating hint bar repeats the hint panel.
    pub fn damage_band(&mut self, r: Rect) {
        for d in views::band_rects(&self.state, r) {
            self.damage_rect(d);
        }
        if self.state.toolbar.hint_bar && !r.intersect(&HINT_RECT).is_empty() {
            self.damage_rect(views::toolbar::hint_bar_rect(&self.state));
        }
    }

    /// Whether a paint is due: damage, or a playlist scroll waiting to move its pixels (`playlist_scrolled` adds no
    /// damage of its own; without this a scroll-bar drag or middle-drag grab showed nothing until the release).
    pub fn has_damage(&self) -> bool {
        self.damage != Damage::None || self.scrolled.is_some()
    }

    /// True when the Master monitor received new telemetry and damaged `MONITOR_RECT` since the last frame.
    pub fn monitor_dirty(&self) -> bool {
        self.monitor_dirty
    }

    /// Take the pending damage: `None` = nothing to paint, `Some(None)` = whole frame, else the regions to repaint
    /// (all in one `paint_region`).
    /// A playlist scroll is resolved here (`resolve_scroll`): call it right before `paint_region`.
    pub fn take_damage(&mut self) -> Option<Option<Vec<Rect>>> {
        // An input's paint can come before the next tick (Windows paints before `about_to_wait`): what follows the
        // settings is brought up to date first, so the frame shows it.
        self.follow_settings();
        if self.state.surface.is_none() {
            crate::win_clamp::keep_all(&mut self.state);
        }
        self.damage_layout();
        // What moves paints with it: this paint forgets what it doesn't draw (`Motion::begin_frame`), which would stop
        // there, half way.
        let live_len = self.state.motion.get_mut().damage().len();
        for i in 0..live_len {
            let l = self.state.motion.get_mut().damage()[i];
            if l.win.is_none() {
                self.damage_rect(l.r);
            }
        }
        self.resolve_scroll();
        if let Some(toast) = self.project_save_damage() {
            self.damage_rect(toast);
        }
        if let Some(bar) = views::plugin_install::bottom_bar_damage(&self.state) {
            self.damage_rect(bar);
        }
        if let Some(stack) = views::notifications::stack_bounds(&self.state) {
            self.damage_rect(stack);
        }
        if self.state.surface.is_none()
            && super::layout_damage::debug_enabled()
            && self.damage != Damage::None
        {
            for rect in std::mem::take(&mut self.debug_damage_cleanup) {
                self.damage_rect(rect);
            }
        }
        self.monitor_dirty = false;
        let damage = std::mem::replace(&mut self.damage, Damage::None);
        // A change that repaints the whole main window may show in a detached one too (the colours, a project opened);
        // the detached windows' own changes mark them (`damage_win`, `on_surface`).
        if damage == Damage::Full {
            self.mark_detached(None);
        }
        match damage {
            Damage::None => None,
            Damage::Full => Some(None),
            Damage::Rects(mut v) => {
                // The Toolbars menu (spec: ui/toolbar-menu.md Â§2): without separators the rows' pixels move after
                // painting, so the toolbar repaints whole. The band's parts damage themselves where they are drawn
                // (`damage_band`).
                let o = self.state.toolbar;
                let k = views::band_k(&self.state);
                let band = views::scale_rect(
                    views::toolbar::band(&self.state, self.state.screen.0 / k),
                    k,
                );
                if !o.separators && !o.hidden && v.iter().any(|r| !r.intersect(&band).is_empty()) {
                    add_damage(&mut v, band);
                }
                Some(Some(v))
            }
        }
    }

    /// The areas the last paint moved instead of repainting (a playlist scroll; `ui::shift_area` rounds the area,
    /// `ui::keep_area` the kept rects): the shell moves the same pixels of its window buffer and presents them.
    pub fn take_moved(&mut self) -> Vec<Moved> {
        std::mem::take(&mut self.moved)
    }

    /// The smallest playlist scroll step whose drawn pixels can move (`blit_step` at the last paint's scale).
    pub fn playlist_blit_step(&self) -> Option<f32> {
        blit_step(self.px_scale)
    }

    /// The playlist view scrolled from `before` (its horizontal and vertical scroll). The next paint moves the pixels
    /// already drawn for it instead of repainting the window when that gives exactly what a repaint would
    /// (`resolve_scroll`). Damage waiting inside the moving parts moves along: those pixels are stale wherever they go.
    pub fn playlist_scrolled(&mut self, before: (f32, f32)) {
        let now = self.state.playlist_scroll;
        let d = (
            f64::from(before.0) - f64::from(now.0),
            f64::from(before.1) - f64::from(now.1),
        );
        if d == (0.0, 0.0) {
            return;
        }
        if let Damage::Rects(v) = &self.damage {
            let stale: Vec<Rect> = self
                .scroll_moves(d)
                .into_iter()
                .flat_map(|(r, sx, sy)| {
                    v.iter()
                        .map(move |o| moved_by(o.intersect(&r), sx, sy).outset(1.0).intersect(&r))
                })
                .collect();
            for r in stale {
                self.damage_rect(r);
            }
        }
        let s = self.scrolled.get_or_insert((0.0, 0.0));
        *s = (s.0 + d.0, s.1 + d.1);
    }

    /// The playlist parts a scroll by `d` (logical px) moves, with their move: the grid both ways, the ruler and
    /// marker lane sideways, the track headers up and down (as laid out by the last paint).
    pub(in crate::app) fn scroll_moves(&self, d: (f64, f64)) -> Vec<(Rect, f64, f64)> {
        let Some(grid) = self.pl_grid else {
            return Vec::new();
        };
        let p = views::playlist::scroll_parts(&self.state, grid);
        let mut v = vec![(p.grid, d.0, d.1)];
        if d.0 != 0.0 {
            v.push((p.ruler, d.0, 0.0));
            v.extend(p.lane.map(|l| (l, d.0, 0.0)));
        }
        if d.1 != 0.0 {
            v.push((p.heads, 0.0, d.1));
        }
        v
    }

    /// What is drawn over the playlist: the drawn windows above it and the toolbar.
    pub(in crate::app) fn playlist_covers(&self) -> Vec<Cover> {
        let s = &self.state;
        // Docked panels are painted before floating windows, independently of `z`.
        // Use the compositor's order so a floating browser cannot be copied by a scroll blit.
        let mut v: Vec<_> = s
            .internal_windows()
            .map(|(_, w)| w)
            .skip_while(|&w| w != Win::Playlist)
            .skip(1)
            .filter(|&w| match w {
                Win::Browser | Win::Mixer | Win::PianoRoll | Win::ChannelRack => true,
                Win::Hosted(row) => s.editor_host.inline(row).is_some(),
                w => crate::floating::placed(w).is_some(),
            })
            .map(|w| Cover {
                bounds: self.win_bounds(w).outset(1.0),
                win: Some(w),
                solid: self.win_solid(w),
            })
            .collect();
        if !s.toolbar.hidden {
            v.push(Cover {
                bounds: Rect::new(0.0, 0.0, s.screen.0, views::work_y(s) + 1.0),
                win: None,
                solid: None,
            });
        }
        // The toolbar editor's palette (spec: ui/toolbar-menu.md Â§8).
        if let Some(p) = views::palette_rect(s) {
            v.push(Cover {
                bounds: p.outset(1.0),
                win: None,
                solid: None,
            });
        }
        // The floating hint bar (spec: ui/toolbar-menu.md Â§4).
        if s.toolbar.hint_bar {
            v.push(Cover {
                bounds: views::toolbar::hint_bar_rect(s).outset(1.0),
                win: None,
                solid: None,
            });
        }
        v
    }

    /// The part of window `w` its frame fills with opaque colour first, when it floats: the pixels there depend
    /// on the window alone, not on what is under it.
    pub(in crate::app) fn win_solid(&self, w: Win) -> Option<Rect> {
        let s = &self.state;
        // Browser contents do not fill every edge opaquely. Repaint its overlap on scroll.
        if w == Win::Browser {
            return None;
        }
        let r = match w {
            // The channel window without a channel draws no frame.
            Win::Plugin if s.session.project.channels.get(s.plugin_channel).is_none() => None,
            w if crate::floating::placed(w).is_some() => {
                crate::floating::placed(w).map(|p| (p.rect)(s))
            }
            Win::Hosted(row) => {
                s.editor_host.inline(row)?;
                let ws = s.window_state(w)?;
                let r = s.win_rect(w);
                (!ws.maxed && !ws.mini && r.h >= 2.0 * TITLE_H).then_some(r)
            }
            w => {
                let ws = &s.wins[w.slot()?];
                let r = s.win_rect(w);
                (!ws.maxed && !ws.mini && r.h >= 2.0 * TITLE_H).then_some(r)
            }
        }?;
        Some(r)
    }

    /// Before a paint: turn the pending playlist scroll into canvas moves (`shifts`) and the damage they leave: the
    /// strips scrolled into view, the scroll bars, what covers the playlist (where it is and where its pixels moved
    /// to; a window that did not change keeps the pixels inside its frame, so only its edge and the content it
    /// uncovers paint), the hovered control. The window is repainted instead when moving would not equal a repaint: a
    /// distance off the drawing grid (`PGeom::xs64`) or not whole device pixels, a window moved or resized since the
    /// last paint, an open popup or menu, something fading away over the frame, a drag other than scrolling, a progress
    /// panel, the monitor debug panel.
    pub(in crate::app) fn resolve_scroll(&mut self) {
        self.shifts.clear();
        let Some(d) = self.scrolled.take() else {
            return;
        };
        if self.damage == Damage::Full {
            return;
        }
        let k = f64::from(self.px_scale);
        let exact = |v: f64| (v * 256.0).fract() == 0.0 && (v * k).fract() == 0.0;
        // Vertical row blits require a device-aligned grid origin. Fractional
        // floating or docked positions can change text and row-edge coverage.
        let aligned = |v: f32| {
            let pixels = f64::from(v) * k;
            (pixels - pixels.round()).abs() < 0.0001
        };
        let raster_aligned = self
            .pl_grid
            .is_some_and(|grid| d.1 == 0.0 || aligned(grid.y));
        let can = exact(d.0)
            && exact(d.1)
            && raster_aligned
            && self.dock_layout_is_painted()
            && self.state.internal_windows().any(|(_, w)| w == Win::Playlist)
            && self.pl_grid.is_some()
            && views::playlist::grid_of(&self.state) == self.pl_grid
            && self.overlays.is_empty()
            && matches!(self.drag, None | Some(Drag::Scroll { .. }))
            && self.state.session.loading.is_none()
            && self.state.session.export.is_none()
            && self.state.playlist.overlay.is_none()
            && !self.state.monitor.debug
            && !self.state.motion.get_mut().over_frame(None)
            // A see-through window's pixels aren't its own to move, nor those of what shows through one.
            && crate::prefs::index(&crate::prefs::TRANSPARENT_WINDOWS) != 1;
        if !can {
            return self.damage_win(Win::Playlist);
        }
        let grid = self.pl_grid.expect("checked");
        // A window that is where it was at the last paint keeps the pixels its frame fills; around them it is
        // painted where it draws (`views::paint_area`: its resize zones are hits only) and where those pixels moved.
        // A window that moved or changed is painted where it was and where it is, with all it may paint.
        let now = self.playlist_covers();
        let mut covers: Vec<(Rect, Option<Rect>)> = now
            .iter()
            .map(|c| match (c.win, c.solid) {
                (Some(w), Some(solid)) if self.pl_covers.contains(c) => {
                    (views::paint_area(&self.state, w), Some(solid))
                }
                _ => (c.bounds, None),
            })
            .collect();
        covers.extend(
            self.pl_covers
                .iter()
                .filter(|c| !now.contains(c))
                .map(|c| (c.bounds, None)),
        );
        // The save indicator is fixed to the screen. Repaint its old and shifted locations so the
        // scroll cannot copy its pixels into the playlist.
        if let Some(toast) = self.project_save_damage() {
            covers.push((toast, None));
        }
        if let Some(bar) = views::plugin_install::bottom_bar_damage(&self.state) {
            covers.push((bar, None));
        }
        if let Some(stack) = views::notifications::stack_bounds(&self.state) {
            covers.push((stack, None));
        }
        covers.extend(self.debug_damage_cleanup.iter().map(|&rect| (rect, None)));
        for (r, sx, sy) in self.scroll_moves(d) {
            if sx.abs() >= f64::from(r.w) || sy.abs() >= f64::from(r.h) {
                self.damage_rect(r);
                continue;
            }
            // What the move leaves to paint, but for the kept pixels: those show the same as before. (Damage
            // waiting from before stays whole: it is what changed.)
            let mut paint = Vec::new();
            // The viewport may start between device pixels. Its rounded boundary can contain a pixel
            // from the previous view that is no longer inside the clip after scrolling.
            let edge = 2.0 / self.px_scale;
            paint.push(Rect::new(r.x, r.y, edge.min(r.w), r.h));
            paint.push(Rect::new(
                (r.right() - edge).max(r.x),
                r.y,
                edge.min(r.w),
                r.h,
            ));
            // Covers are painted where they are; the pixels of them that moved are content's.
            for &(c, _) in &covers {
                paint.push(c.intersect(&r));
                paint.push(moved_by(c, sx, sy).intersect(&r));
            }
            let keep: Vec<Rect> = covers
                .iter()
                .filter_map(|c| c.1)
                .map(|s| s.intersect(&r))
                .filter(|k| !k.is_empty())
                .collect();
            self.shifts.push(Moved {
                area: r,
                dx: (sx * k) as i32,
                dy: (sy * k) as i32,
                keep: keep.clone(),
            });
            let (sx, sy) = (sx as f32, sy as f32);
            // The strips scrolled into view (damage reaches out to whole device pixels, past the moved area's rounded edge).
            if sx != 0.0 {
                let x = if sx > 0.0 { r.x } else { r.right() + sx };
                paint.push(Rect::new(x, r.y, sx.abs(), r.h));
            }
            if sy != 0.0 {
                let y = if sy > 0.0 { r.y } else { r.bottom() + sy };
                paint.push(Rect::new(r.x, y, r.w, sy.abs()));
            }
            // The hovered control's look moved off the mouse.
            if let (Some(a), Some(h)) = (&self.hover, self.hover_rect)
                && hover_is_visible(a)
            {
                paint.push(moved_by(h.outset(3.0), f64::from(sx), f64::from(sy)).intersect(&r));
            }
            for k in &keep {
                let kept = ui::inner_rect(*k, self.px_scale);
                paint = paint
                    .into_iter()
                    .flat_map(|p| rect_minus(p, kept))
                    .collect();
            }
            for p in paint {
                self.damage_rect(p);
            }
        }
        if d.0 != 0.0 {
            // Sticky clip titles do not move with the timeline pixels. Repaint the headers
            // that touched the left viewport edge before or after the blit.
            let geom = crate::playlist::PGeom::new(&self.state, grid);
            let from = geom.tick_at64(grid.x - 5.0).floor().max(0.0) as u32;
            let to = geom
                .tick_at64(grid.x + d.0.max(0.0) as f32 + 5.0)
                .ceil()
                .max(0.0) as u32;
            let clips = crate::playlist::clips(&self.state.session);
            self.state
                .playlist
                .render_index
                .borrow_mut()
                .ensure(&self.state.session);
            let candidates = self
                .state
                .playlist
                .render_index
                .borrow()
                .candidates(clips, from, to);
            let mut titles = Vec::new();
            for i in candidates {
                let clip = crate::playlist::display_clip(&self.state, i, &clips[i]);
                if geom.rows.strip(clip.track) {
                    continue;
                }
                let r = geom.clip_rect(clip);
                if r.x < grid.x + d.0.max(0.0) as f32 + 2.0 {
                    let title = Rect::new(r.x, r.y, r.w, crate::playlist::TITLE_H).intersect(&grid);
                    titles.push(title);
                }
            }
            for title in titles {
                self.damage_rect(title);
            }
        }
        // The playhead uses a pixel-aligned glow. Repaint it after a scroll so the shifted
        // pixels match its position and opacity in the new view.
        let tick = if self.shown.playing && self.shown.song {
            self.shown.tick
        } else {
            f64::from(self.state.session.song_pos)
        };
        let x = crate::playlist::PGeom::new(&self.state, grid).x_of(tick as f32);
        let top = grid.y - 22.0 - crate::playlist::MARKER_H;
        let beam = Rect::new(
            x - ui::kit::playhead::DAMAGE_LEFT,
            top,
            ui::kit::playhead::DAMAGE_WIDTH,
            grid.bottom() - top,
        );
        let viewport = Rect::new(grid.x, top, grid.w, grid.bottom() - top);
        self.damage_rect(beam.intersect(&viewport));
        let parts = views::playlist::scroll_parts(&self.state, grid);
        self.damage_rect(parts.overview);
        self.damage_rect(parts.vbar);
    }

    /// Repaint what scroll target `t` scrolls.
    pub fn damage_scroll(&mut self, t: Scroll) {
        match scroll_win(t) {
            Some(w) => self.damage_win(w),
            None => self.invalidate(),
        }
    }

    pub fn damage_win(&mut self, w: Win) {
        if !self.state.shown(w) {
            return self.invalidate();
        }
        if self.state.is_detached(w) {
            return self.mark_detached(Some(w));
        }
        match w {
            Win::Playlist if self.damage_playlist_zoom() => {}
            Win::ChannelRack => self.damage_rect(views::rack::bounds(&self.state)),
            Win::Playlist | Win::Mixer | Win::PianoRoll => self.damage_rect(self.state.win_area(w)),
            w => match crate::floating::placed(w) {
                Some(p) => self.damage_rect((p.bounds)(&self.state)),
                None => self.invalidate(),
            },
        }
    }

    /// A time-zoom step changes only the Playlist timeline. Its grid contents, ruler, marker lane, and overview all
    /// need repainting, while the picker, track headers, title and toolbar remain pixel-identical.
    fn damage_playlist_zoom(&mut self) -> bool {
        let Some((zoom, scroll_y, row_h)) = self.keep.playlist_view else {
            return false;
        };
        if zoom == self.state.playlist_bar_w
            || scroll_y != self.state.playlist_scroll.1
            || row_h != self.state.playlist.row_h
            || !self.overlays.is_empty()
            || self.state.playlist.popup.is_some()
            || self.state.menu_open.is_some()
            || self.state.session.loading.is_some()
            || self.state.session.export.is_some()
            || self.state.monitor.debug
        {
            return false;
        }
        let Some(grid) = self.pl_grid else {
            return false;
        };
        if views::playlist::grid_of(&self.state) != Some(grid) {
            return false;
        }
        let parts = views::playlist::scroll_parts(&self.state, grid);
        self.damage_rect(parts.grid);
        self.damage_rect(parts.ruler);
        if let Some(lane) = parts.lane {
            self.damage_rect(lane);
        }
        self.damage_rect(parts.overview);
        true
    }

    /// Repaint the live regions of `kind` from the last paint.
    pub(in crate::app) fn damage_live(&mut self, kind: Live) {
        let rs: Vec<Rect> = self
            .live
            .iter()
            .filter(|(k, _)| *k == kind)
            .map(|(_, r)| *r)
            .collect();
        for r in rs {
            self.damage_rect(r);
        }
    }

    /// Damage what playback moved since the shown state, then show the new one: the clock, both playheads (old and
    /// new place), the rack's playing step and the lights of sounding notes. Starting, stopping, pausing and switching
    /// between pattern and song repaint everything.
    pub(in crate::app) fn playback_damage(&mut self) {
        let now = self.play_state();
        self.show_playback(now);
    }

    /// Repaint the piano roll body (note edits change the grid, overview and velocity panel).
    pub fn damage_piano(&mut self) {
        match self.piano_win {
            Some(r) => self.damage_rect(r),
            None => self.invalidate(),
        }
        // In PAT mode the song position slider shows the play-start marker within the pattern's length.
        if !self.state.song_mode() {
            self.damage_band(crate::song_pos_ui::PANEL);
        }
    }

    /// Repaints the current track's equaliser: graph, faders and knobs (a change to one moves the others).
    pub(in crate::app) fn damage_eq(&mut self) {
        use crate::{knobs::KnobId, mixer::MHit};
        let eq =
            |a: &Action| matches!(a, Action::Knob(KnobId::Eq(..)) | Action::Mix(MHit::EqGraph));
        match self
            .hits
            .iter()
            .filter(|h| eq(&h.action))
            .map(|h| h.rect)
            .reduce(|a, b| a.union(&b))
        {
            Some(r) => self.damage_rect(r.outset(8.0)),
            None => self.invalidate(),
        }
    }

    /// Damage note rects (old and new) and the velocity-panel columns under them. The overview
    /// mini-map is refreshed when the drag ends.
    pub(in crate::app) fn damage_notes(&mut self, rects: &[Rect]) {
        let (Some(grid), Some(panel)) = (self.piano_grid, self.piano_panel) else {
            return self.invalidate();
        };
        let Some(first) = rects.first() else { return };
        let mut u = rects
            .iter()
            .fold(*first, |a, r| a.union(r))
            .outset(2.0)
            .intersect(&grid);
        // Moving a note can repartition an entire overlap group on its pitch.
        // Repaint the affected rows so neighboring notes cannot leave stale lanes.
        u.x = grid.x;
        u.w = grid.w;
        if u.w > 0.0 && u.h > 0.0 {
            self.damage_rect(u);
        }
        let (x0, x1) = rects.iter().fold((f32::MAX, f32::MIN), |(a, b), r| {
            (a.min(r.x), b.max(r.right()))
        });
        self.damage_rect(
            Rect::new(x0 - 6.0, panel.y, x1 - x0 + 12.0, panel.h).intersect(&panel.outset(1.0)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui::Canvas;

    #[test]
    fn scrolling_populated_playlist_matches_full_paint_docked_and_floating() {
        for scale in [1.0, 1.25, 1.5] {
            for arrangement in ["floating", "docked", "overlapping"] {
                let mut app = App::new(None);
                app.state.session.project = crate::locked::Locked::new(test_project());
                app.state.z = vec![Win::Playlist, Win::Browser];
                app.state.show_browser = true;
                app.state.browser_float =
                    (arrangement != "docked").then(|| Rect::new(410.0, 230.0, 300.0, 300.0));
                app.state.dock.root = match arrangement {
                    "docked" => Some(crate::dock::Node::Split {
                        axis: crate::dock::Axis::Horizontal,
                        ratio: 0.28,
                        first: Box::new(crate::dock::Node::panel(Win::Browser)),
                        second: Box::new(crate::dock::Node::panel(Win::Playlist)),
                    }),
                    "overlapping" => Some(crate::dock::Node::panel(Win::Playlist)),
                    _ => None,
                };
                let playlist = &mut app.state.wins[Win::Playlist.slot().unwrap()];
                playlist.maxed = false;
                playlist.rect = Rect::new(140.3, 100.2, 1000.0, 620.0);
                for track in 0..24 {
                    for bar in 0..8 {
                        if (track + bar) % 3 != 0 {
                            crate::playlist::place(&mut app.state, track, u32::from(bar) * 384);
                        }
                    }
                }
                let mut partial = Canvas::new(1200, 800, scale).unwrap();
                let mut full = Canvas::new(1200, 800, scale).unwrap();
                app.paint(&mut partial, None);
                let _ = app.take_damage();
                for delta in [32.0, 48.0, -16.0, 64.0, -80.0, 24.0] {
                    let before = app.state.playlist_scroll;
                    app.state.playlist_scroll.1 = (before.1 + delta).max(0.0);
                    app.playlist_scrolled(before);
                    let Some(Some(damage)) = app.take_damage() else {
                        panic!("expected scroll damage");
                    };
                    app.paint_region(&mut partial, Some(&damage));
                    app.paint(&mut full, None);
                    assert!(
                        partial.pixmap.data() == full.pixmap.data(),
                        "scale {scale}, arrangement {arrangement}, scroll {delta}"
                    );
                }
            }
        }
    }

    #[test]
    fn scrolling_docked_playlist_preserves_floating_browser_above_it() {
        for scale in [1.0, 1.25] {
            let mut app = App::new(None);
            app.state.z = vec![Win::Browser, Win::Playlist];
            app.state.show_browser = true;
            app.state.browser_float = Some(Rect::new(340.0, 180.0, 300.0, 340.0));
            app.state.dock.root = Some(crate::dock::Node::panel(Win::Playlist));
            let mut partial = Canvas::new(1200, 800, scale).unwrap();
            let mut full = Canvas::new(1200, 800, scale).unwrap();
            app.paint(&mut partial, None);
            let _ = app.take_damage();
            let before = app.state.playlist_scroll;
            app.state.playlist_scroll.1 += 32.0;
            app.playlist_scrolled(before);
            let Some(Some(damage)) = app.take_damage() else {
                panic!("expected partial scroll damage");
            };
            app.paint_region(&mut partial, Some(&damage));
            app.paint(&mut full, None);
            assert!(
                partial.pixmap.data() == full.pixmap.data(),
                "scale {scale}: scroll must match a full repaint"
            );
        }
    }

    #[test]
    fn restored_fractional_dock_paints_playlist_scroll_parts() {
        let saved = r#"{"axis":"h","ratio":0.27872195839881897,"first":{"tabs":["browser"],"active":"browser"},"second":{"axis":"v","ratio":0.4823950529098511,"first":{"tabs":["playlist"],"active":"playlist"},"second":{"tabs":["mixer"],"active":"mixer"}}}"#;
        for width in [1375, 1845] {
            let mut app = App::new(None);
            app.state.show_browser = true;
            app.state.z = vec![Win::Playlist, Win::Mixer];
            app.state.dock = crate::dock::Dock::decode(saved).unwrap();
            let mut canvas = Canvas::new(width, 963, 1.25).unwrap();
            app.paint(&mut canvas, None);
            assert!(app.pl_grid.is_some());
        }
    }

    #[test]
    fn randomized_dock_damage_matches_full_paint() {
        use crate::dock::{Node, Placement};

        crate::anim::set_level(crate::anim::Level::Off);
        for scale in [1.0, 1.25, 1.5] {
            let mut app = App::new(None);
            app.state.z = vec![Win::Playlist, Win::Mixer];
            app.state.show_browser = true;
            app.state.dock.root = Some(Node::panel(Win::Playlist));
            assert!(
                app.state
                    .dock
                    .place(Win::Browser, Win::Playlist, Placement::Left)
            );
            assert!(
                app.state
                    .dock
                    .place(Win::Mixer, Win::Playlist, Placement::Below)
            );
            let mut partial = Canvas::new(1200, 800, scale).unwrap();
            let mut full = Canvas::new(1200, 800, scale).unwrap();
            app.paint(&mut partial, None);
            let _ = app.take_damage();
            let mut seed = 0x72b4_19d3_u32;
            for step in 0..30 {
                app.drag = None;
                app.mouse = (-10.0, -10.0);
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let geometry = app.state.dock.geometry(&app.state);
                match (seed >> 16) % 7 {
                    0 | 1 if !geometry.dividers.is_empty() => {
                        let divider = &geometry.dividers[seed as usize % geometry.dividers.len()];
                        let x = divider.parent.x
                            + divider.parent.w * (0.2 + (seed % 60) as f32 / 100.0);
                        let y = divider.parent.y
                            + divider.parent.h * (0.2 + (seed % 60) as f32 / 100.0);
                        let _ = app.dock_resize(&divider.path, divider.axis, divider.parent, x, y);
                    }
                    2 => {
                        if app.state.shown(Win::Mixer) {
                            app.state.hide(Win::Mixer);
                        } else {
                            app.state.raise(Win::Mixer);
                        }
                    }
                    3 => {
                        let original = app.state.browser_rect();
                        if app.state.dock_manages(Win::Browser) {
                            app.mouse = (-20.0, 110.0);
                            app.finish_panel_drag(
                                Win::Browser,
                                (original.x + 50.0, original.y + 10.0),
                                original,
                            );
                        } else {
                            let target = app.state.win_rect(Win::Playlist);
                            app.mouse = (target.x + 2.0, target.cy());
                            app.finish_panel_drag(
                                Win::Browser,
                                (original.x + 50.0, original.y + 10.0),
                                original,
                            );
                        }
                    }
                    4 => {
                        let original = app.state.browser_rect();
                        app.drag = Some(Drag::Panel {
                            win: Win::Browser,
                            start: (original.x + 20.0, original.y + 10.0),
                            original,
                        });
                        app.mouse = (200.0 + (seed % 400) as f32, 200.0 + (seed % 200) as f32);
                    }
                    5 if app.state.browser_float.is_some() => {
                        let mut rect = app.state.browser_float.unwrap();
                        rect.x = (seed % 300) as f32;
                        rect.y = 100.0 + (seed % 180) as f32;
                        app.state.browser_float = Some(rect);
                    }
                    _ => {
                        let before = app.state.playlist_scroll;
                        app.state.playlist_scroll.1 = (before.1 + 8.0) % 64.0;
                        app.playlist_scrolled(before);
                    }
                }
                app.damage_layout();
                let damage = app.take_damage();
                match damage {
                    Some(Some(rects)) => app.paint_region(&mut partial, Some(&rects)),
                    None => {}
                    Some(None) => {
                        panic!("scale {scale}, step {step}: unexpected full invalidation")
                    }
                }
                app.paint(&mut full, None);
                let difference = partial
                    .pixmap
                    .data()
                    .iter()
                    .zip(full.pixmap.data())
                    .position(|(a, b)| a != b);
                assert_eq!(
                    difference, None,
                    "scale {scale}, step {step}, seed {seed}: first differing byte"
                );
            }
        }
        crate::anim::set_level(crate::anim::Level::Playful);
    }

    #[test]
    fn playlist_zoom_repaints_timeline_only_and_matches_a_full_render() {
        let mut app = App::new(None);
        app.state.z = vec![Win::Playlist];
        let mut canvas = Canvas::new(1920, 1080, 1.0).unwrap();
        app.paint(&mut canvas, None);
        let grid = app.pl_grid.expect("the Playlist grid is painted");
        let parts = views::playlist::scroll_parts(&app.state, grid);
        let header_area = parts.heads;
        let window_area = views::paint_area(&app.state, Win::Playlist);
        let window_pixels = window_area.w * window_area.h;
        let _ = app.take_damage();

        app.state.playlist_bar_w *= 1.5;
        app.state.playlist_scroll.0 += 37.0;
        app.damage_win(Win::Playlist);
        let Some(Some(rects)) = app.take_damage() else {
            panic!("zoom damage")
        };

        let damaged_pixels: f32 = rects.iter().map(|r| r.w * r.h).sum();
        assert!(
            damaged_pixels < window_pixels * 0.85,
            "{damaged_pixels} / {window_pixels}"
        );
        assert!(
            rects.iter().all(|r| r.intersect(&header_area).is_empty()),
            "headers are not zoom-dependent"
        );
        for area in [parts.grid, parts.ruler, parts.overview] {
            assert!(
                rects.iter().any(|r| {
                    r.x <= area.x
                        && r.y <= area.y
                        && r.right() >= area.right()
                        && r.bottom() >= area.bottom()
                }),
                "missing {area:?}"
            );
        }

        app.paint_region(&mut canvas, Some(&rects));
        let partial: Vec<_> = (0..canvas.pixmap.height())
            .flat_map(|y| (0..canvas.pixmap.width()).map(move |x| (x, y)))
            .map(|(x, y)| {
                let p = canvas.pixmap.pixel(x, y).unwrap();
                (p.red(), p.green(), p.blue(), p.alpha())
            })
            .collect();
        app.invalidate();
        app.paint(&mut canvas, None);
        for (i, (x, y)) in (0..canvas.pixmap.height())
            .flat_map(|y| (0..canvas.pixmap.width()).map(move |x| (x, y)))
            .enumerate()
        {
            let p = canvas.pixmap.pixel(x, y).unwrap();
            assert_eq!(
                partial[i],
                (p.red(), p.green(), p.blue(), p.alpha()),
                "pixel ({x}, {y})"
            );
        }
    }

    #[test]
    fn playlist_scroll_preserves_inline_hosted_window_and_excludes_detached_covers() {
        let mut app = App::new(None);
        app.state.session.plugins = crate::plugins::Plugins::builtins();
        let sampler = app
            .state
            .session
            .plugins
            .available
            .iter()
            .position(|p| p.desc.name == crate::plugins::HAZE_SAMPLER)
            .expect("built-in sampler plugin");
        app.state.session.plugins.create(0, sampler).unwrap();
        app.state
            .editor_host
            .open_inline(&app.state.session.plugins, 0)
            .unwrap();

        // Float the sampler over the Playlist and also put a detached Mixer above it in z-order.
        app.state.z = vec![Win::Playlist, Win::Hosted(0), Win::Mixer];
        app.state.detached.push((Win::Mixer, (600.0, 400.0)));

        let mut partial_canvas = Canvas::new(1600, 900, 1.0).unwrap();
        app.paint(&mut partial_canvas, None);
        let _ = app.take_damage();

        let covers = app.playlist_covers();
        assert!(
            covers
                .iter()
                .any(|c| c.win == Some(Win::Hosted(0)) && c.solid.is_some()),
            "floating inline hosted window must be tracked as a solid playlist cover"
        );
        assert!(
            covers.iter().all(|c| c.win != Some(Win::Mixer)),
            "detached windows are not painted on the main surface and must not cover the playlist"
        );

        let sampler_inside = app.state.win_rect(Win::Hosted(0)).inset(3.0);
        for delta in [(40.0, 0.0), (0.0, 32.0), (-24.0, -16.0)] {
            let before = app.state.playlist_scroll;
            app.state.playlist_scroll =
                ((before.0 + delta.0).max(0.0), (before.1 + delta.1).max(0.0));
            app.playlist_scrolled(before);
            let Some(Some(rects)) = app.take_damage() else {
                panic!("expected partial scroll damage")
            };
            let painted_inside: f32 = rects
                .iter()
                .map(|r| r.intersect(&sampler_inside))
                .map(|r| r.w * r.h)
                .sum();
            assert!(
                painted_inside < sampler_inside.w * sampler_inside.h / 10.0,
                "kept sampler interior should not be repainted on scroll: {painted_inside} px^2"
            );
            app.paint_region(&mut partial_canvas, Some(&rects));
            let moved = app.take_moved();
            assert!(
                !moved.is_empty(),
                "scroll blit optimization must remain active"
            );
            assert!(
                moved.iter().any(|m| !m.keep.is_empty()),
                "sampler interior must be protected in Moved::keep during scroll blits"
            );

            let mut full_canvas = Canvas::new(1600, 900, 1.0).unwrap();
            app.invalidate();
            let _ = app.take_damage();
            app.paint(&mut full_canvas, None);
            assert_eq!(
                partial_canvas.pixmap.data(),
                full_canvas.pixmap.data(),
                "partial scroll with inline sampler over playlist must match full repaint for delta {delta:?}"
            );
        }
    }
}

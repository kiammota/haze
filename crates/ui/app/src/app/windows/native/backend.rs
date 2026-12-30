// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl App {
    /// Options ▸ Detached on window `w` (the Mixer, the Channel rack; spec: ui/mixer.md §6.2, Haze's design):
    /// `on` shows it in a native window of its own, at the size it has in the main window, and brings it to the front;
    /// off puts it back in the main window where it was. A maximized or collapsed window detaches floating.
    pub fn set_detached(&mut self, w: Win, on: bool) {
        if !w.can_detach() || (on && !WindowManagement::native_allowed()) {
            return;
        }
        let s = &mut self.state;
        if on == s.is_detached(w) {
            return;
        }
        if on {
            s.detach_window(w);
            self.screen_of(w);
        } else {
            s.detached.retain(|d| d.0 != w);
            // Re-attached from its own window (its menu): `on_surface` drops the surface once done with it.
            if s.surface != Some(w) {
                self.screens.retain(|d| d.0 != w);
            }
            if s.overlay_on == Some(w) {
                s.overlay_on = None;
            }
        }
        self.state.raise(w);
        self.drag = None;
        self.invalidate();
    }

    /// The detached windows that are shown: each needs its native window (the shell opens and closes them to match).
    pub fn detached_windows(&self) -> Vec<Win> {
        self.state
            .detached
            .iter()
            .map(|d| d.0)
            .filter(|&w| self.state.shown(w))
            .collect()
    }

    /// Where detached window `w` was in the main window (logical px), to open its native window over that place.
    pub fn detached_origin(&self, w: Win) -> Option<Rect> {
        let s = &self.state;
        match w {
            Win::ChannelRack => {
                let ((dx, dy), (aw, ah)) = s.rack_area();
                Some(Rect::new(
                    s.wins[3].rect.x - dx,
                    s.wins[3].rect.y - dy,
                    aw,
                    ah,
                ))
            }
            w => w.slot().map(|i| s.wins[i].rect),
        }
    }

    /// The native window that `w` was last in (outer x, y and inner w, h in window-system px), from this run or the
    /// settings.
    pub fn detached_frame(&self, w: Win) -> Option<[i32; 4]> {
        self.state
            .detached_frames
            .iter()
            .find(|d| d.0 == w)
            .map(|d| d.1)
    }

    /// The shell's native window for `w` now has this size (logical px): it is painted again at that size. The Channel
    /// rack takes it as its own size, less the graph editor below it.
    pub fn set_detached_size(&mut self, w: Win, size: (f32, f32)) {
        let s = &mut self.state;
        if w == Win::ChannelRack && s.is_detached(w) {
            let (_, (aw, ah)) = s.rack_area();
            let (ew, eh) = (aw - s.wins[3].rect.w, ah - s.wins[3].rect.h);
            let to = (
                (size.0 - ew).max(views::rack::min_w(s)),
                (size.1 - eh).max(views::rack::MIN_H),
            );
            if to != (s.wins[3].rect.w, s.wins[3].rect.h) {
                (s.wins[3].rect.w, s.wins[3].rect.h) = to;
                self.mark_detached(Some(w));
            }
            return;
        }
        if let Some(d) = s.detached.iter_mut().find(|d| d.0 == w)
            && d.1 != size
        {
            d.1 = size;
            self.mark_detached(Some(w));
        }
    }

    /// The native window for `w` sits at `frame` (outer x, y and inner w, h in window-system px), kept for `layout`.
    pub fn set_detached_frame(&mut self, w: Win, frame: [i32; 4]) {
        let f = &mut self.state.detached_frames;
        f.retain(|d| d.0 != w);
        f.push((w, frame));
    }

    /// Marks detached window `w` (all of them with `None`) for painting again.
    pub fn mark_detached(&mut self, w: Option<Win>) {
        for (win, sc) in &mut self.screens {
            if w.is_none_or(|w| w == *win) {
                sc.dirty = true;
            }
        }
    }

    /// Detached window `w`'s surface (`Screen`), made on first use (a window detached by the settings at the start,
    /// `layout::restore`, has none yet).
    pub(in crate::app) fn screen_of(&mut self, w: Win) -> Option<usize> {
        if !self.state.is_detached(w) {
            return None;
        }
        Some(
            self.screens
                .iter()
                .position(|d| d.0 == w)
                .unwrap_or_else(|| {
                    self.screens.push((
                        w,
                        Screen {
                            mouse: (-1.0, -1.0),
                            dirty: true,
                            ..Screen::default()
                        },
                    ));
                    self.screens.len() - 1
                }),
        )
    }

    /// How opaque detached window `w` shows now (General ▸ Display ▸ Transparent windows, spec: ui/animations.md §4.9).
    pub fn detached_opacity(&mut self, w: Win) -> f32 {
        let s = &self.state;
        let inactive =
            s.z.last() != Some(&w) && crate::prefs::index(&crate::prefs::TRANSPARENT_WINDOWS) == 1;
        let (width, height) = s.detached_size(w).unwrap_or((1.0, 1.0));
        s.motion.borrow_mut().window_opacity(
            w,
            Some(w),
            inactive,
            Rect::new(0.0, 0.0, width, height),
        )
    }

    /// Whether detached window `w` has something new to show (painting it, `paint_detached`, clears that).
    pub fn detached_dirty(&self, w: Win) -> bool {
        self.state.is_detached(w)
            && self
                .screens
                .iter()
                .find(|d| d.0 == w)
                .is_none_or(|d| d.1.dirty)
    }
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl App {
    /// A wheel notch at `now`: after a pause (`history::WHEEL_PAUSE`) the run of notches before ends, so this one starts
    /// a step of its own (spec: ui/undo-steps.md).
    pub(crate) fn wheel_pause(&mut self, now: std::time::Instant) {
        if self
            .wheel_at
            .is_some_and(|t| now.duration_since(t) >= crate::history::WHEEL_PAUSE)
        {
            self.state.session.history.end_gesture_run();
        }
        self.wheel_at = Some(now);
    }

    /// Screen point -> canvas logical px (an X11 main window: Linux; macOS).
    #[cfg(all(plugin_windows, not(windows)))]
    pub(in crate::app) fn screen_to_canvas(&self, x: i32, y: i32) -> (f32, f32) {
        let (x, y) = self
            .state
            .editor_host
            .frames
            .screen_to_main(x, y)
            .unwrap_or((x, y));
        let k = self.state.session.plugins.scale;
        (
            (x - self.canvas_off.0) as f32 / k,
            (y - self.canvas_off.1) as f32 / k,
        )
    }

    /// Screen point -> canvas logical px.
    #[cfg(windows)]
    pub(in crate::app) fn screen_to_canvas(&self, x: i32, y: i32) -> (f32, f32) {
        let mut p = windows_sys::Win32::Foundation::POINT { x, y };
        // SAFETY: plain coordinate conversion against our own window.
        unsafe {
            windows_sys::Win32::Graphics::Gdi::ScreenToClient(
                self.state.session.plugins.owner as _,
                &mut p,
            )
        };
        let k = self.state.session.plugins.scale;
        (
            (p.x - self.canvas_off.0) as f32 / k,
            (p.y - self.canvas_off.1) as f32 / k,
        )
    }

    /// A drag that carries something from one window to another: a browser item (a sample, a plugin, a preset, a
    /// pattern or a channel of the project). The shell gives its moves and its release to the surface under the
    /// cursor on screen, the main window's or a detached window's (`State::drag_on`).
    pub fn cross_drag(&self) -> bool {
        matches!(self.drag, Some(Drag::Transfer { .. }))
    }

    /// Runs `f` on surface `on`: a detached window's (`on_surface`), or the main window's (`None`).
    pub fn on<R>(&mut self, on: Option<Win>, f: impl FnOnce(&mut Self) -> R) -> R {
        match on {
            Some(w) => self.on_surface(w, f),
            None => f(self),
        }
    }

    /// The button released in the native window of surface `from` (`None`: the main window's). A drag between windows
    /// (`cross_drag`) ends on the surface it was last moved over, where it drops.
    pub fn mouse_up_from(&mut self, from: Option<Win>) {
        let to = if self.cross_drag() {
            self.state.drag_on.filter(|&w| self.state.is_detached(w))
        } else {
            from
        };
        self.on(to, Self::mouse_up);
    }

    /// Runs `f` (input or a paint) on detached window `w`'s surface: its hits, mouse and hover are swapped in, the state
    /// knows the surface (`State::surface`) and its screen is that window's size. Not detached: `f` runs on the main
    /// window's.
    pub fn on_surface<R>(&mut self, w: Win, f: impl FnOnce(&mut Self) -> R) -> R {
        let (Some(i), Some(size)) = (self.screen_of(w), self.state.detached_size(w)) else {
            return f(self);
        };
        self.swap_screen(i);
        let main_screen = std::mem::replace(&mut self.state.screen, size);
        self.state.surface = Some(w);
        // The Channel rack is laid out from its place (`views::rack::rect`): at its window's top-left meanwhile.
        let rack_pos = (w == Win::ChannelRack).then(|| {
            let (off, _) = self.state.rack_area();
            let r = &mut self.state.wins[3].rect;
            let pos = (r.x, r.y);
            (r.x, r.y) = off;
            pos
        });
        let r = f(self);
        if let Some(p) = rack_pos {
            (self.state.wins[3].rect.x, self.state.wins[3].rect.y) = p;
        }
        self.state.surface = None;
        self.state.screen = main_screen;
        // (`f` may have detached or re-attached other windows.)
        let i = self.screens.iter().position(|d| d.0 == w).unwrap_or(i);
        self.swap_screen(i);
        // Its look changed with its hover or what was done there. Re-attached meanwhile (`set_detached`), its surface
        // goes.
        if self.state.is_detached(w) {
            self.screens[i].1.dirty = true;
        } else {
            self.screens.remove(i);
        }
        r
    }

    pub(in crate::app) fn swap_screen(&mut self, i: usize) {
        let sc = &mut self.screens[i].1;
        std::mem::swap(&mut self.hits, &mut sc.hits);
        std::mem::swap(&mut self.bars, &mut sc.bars);
        std::mem::swap(&mut self.live, &mut sc.live);
        std::mem::swap(&mut self.keep, &mut sc.keep);
        std::mem::swap(&mut self.overlays, &mut sc.overlays);
        std::mem::swap(&mut self.mouse, &mut sc.mouse);
        std::mem::swap(&mut self.hover, &mut sc.hover);
        std::mem::swap(&mut self.hover_rect, &mut sc.hover_rect);
        std::mem::swap(&mut self.pl_grid, &mut sc.pl_grid);
        std::mem::swap(&mut self.pl_covers, &mut sc.pl_covers);
        std::mem::swap(&mut self.piano_grid, &mut sc.piano_grid);
        std::mem::swap(&mut self.piano_panel, &mut sc.piano_panel);
        std::mem::swap(&mut self.piano_win, &mut sc.piano_win);
    }

    pub fn top_hit(&self, x: f32, y: f32) -> Option<&Hit> {
        let hit = self.hits.iter().rev().find(|h| h.rect.contains(x, y));
        // Dock dividers are only a few pixels wide. Give them a small grab area
        // on either side, while leaving floating windows and popups on top.
        if self.state.surface.is_some()
            || self.state.docked().is_some()
            || self.state.dock_zoom.is_some()
            || self.overlays.iter().any(|r| r.contains(x, y))
            || hit.is_some_and(|h| h.win.is_some_and(|w| !self.state.dock_manages(w)))
        {
            return hit;
        }
        const GRAB_MARGIN: f32 = 3.0;
        let divider = self
            .state
            .dock
            .geometry(&self.state)
            .dividers
            .into_iter()
            .find(|divider| {
                let r = divider.rect;
                let grab = match divider.axis {
                    crate::dock::Axis::Horizontal => {
                        Rect::new(r.x - GRAB_MARGIN, r.y, r.w + 2.0 * GRAB_MARGIN, r.h)
                    }
                    crate::dock::Axis::Vertical => {
                        Rect::new(r.x, r.y - GRAB_MARGIN, r.w, r.h + 2.0 * GRAB_MARGIN)
                    }
                };
                grab.contains(x, y)
            });
        divider
            .and_then(|divider| {
                self.hits.iter().rev().find(
                    |h| matches!(&h.action, Action::DockDivider(path) if *path == divider.path),
                )
            })
            .or(hit)
    }

    /// Clicking any part of a child window brings it to the front (spec: ui/channel-rack.md §5).
    pub(in crate::app) fn raise_under_mouse(&mut self) {
        let (x, y) = self.mouse;
        self.raise_at_point(x, y);
    }

    /// The window at (`x`, `y`) to the front, the keyboard to it; a press on the empty workspace takes it from all.
    pub(in crate::app) fn raise_at_point(&mut self, x: f32, y: f32) {
        let target = self.pointer_target(x, y);
        if let Some(w) = self.top_hit(x, y).and_then(|h| h.win) {
            if self.state.z.last() != Some(&w) {
                self.state.raise(w);
                self.invalidate();
            }
            self.state.no_focus = false;
        } else if self.state.work_rect().contains(x, y) {
            self.state.no_focus = true;
        }
        self.state.pointer_focus = Some(target);
        self.state.keyboard_follows_pointer = true;
    }

    /// True while a drag moves a value rather than the cursor (knobs, the tempo, scroll-bar right-drags): the shell
    /// hides the cursor and keeps it where the drag started, feeding relative movement.
    pub fn cursor_locked(&self) -> bool {
        match self.drag {
            Some(Drag::InlinePlugin { row, .. }) => self
                .state
                .editor_host
                .inline(row)
                .is_some_and(|e| e.borrow().locked()),
            _ => matches!(
                self.drag,
                Some(
                    Drag::BarZoom { .. }
                        | Drag::BarRows { .. }
                        | Drag::Knob { .. }
                        | Drag::Tempo { .. }
                )
            ),
        }
    }

    /// A double right click on a ghost note (another channel's, shown with Ghost channels on) makes its channel the
    /// piano roll's, as in FL: the notes selected are let go, the ruler's time selection stays (spec:
    /// ui/piano-roll.md §8). Returns whether this press was the second click.
    pub(in crate::app) fn ghost_double(&mut self, x: f32, y: f32) -> bool {
        let s = &self.state;
        let Some(g) = self.piano_geom().filter(|_| s.piano.ghosts) else {
            return false;
        };
        let ch = piano::channel(s);
        let ghost = piano::notes(&s.session)
            .iter()
            .rev()
            .filter(|n| Some(n.channel) != ch)
            .find(|n| g.note_rect(n).is_some_and(|r| r.contains(x, y)));
        let Some(row) = ghost.and_then(|n| {
            s.session
                .project
                .channels
                .iter()
                .position(|c| c.index == n.channel)
        }) else {
            self.ghost_right = None;
            return false;
        };
        let now = std::time::Instant::now();
        let double = self
            .ghost_right
            .is_some_and(|(r, at)| r == row && now.duration_since(at).as_millis() < 450);
        self.ghost_right = (!double).then_some((row, now));
        if double {
            let range = self.state.piano.range;
            self.state.message = Some(crate::piano_tools::target(&mut self.state, row));
            self.state.piano.range = range;
            self.invalidate();
        }
        double
    }

    /// Move (`resize == None`) or resize the dragged notes from their originals (left or right edge);
    /// the distance follows the snap (spec: ui/piano-snap.md §5, §8).
    pub fn drag_notes(
        &mut self,
        x0: f32,
        y0: f32,
        orig: &[(usize, Note)],
        resize: Option<piano::NoteEdge>,
    ) {
        let Some(g) = self.piano_geom() else { return };
        let (x, y) = self.mouse;
        // A drag is not the first click of a double-click (spec: ui/piano-note-properties.md §1).
        if (x - x0).abs() > 3.0 || (y - y0).abs() > 3.0 {
            crate::note_props::moved(&mut self.state);
        }
        let length = |n: &Note| if n.length == 0 { g.step } else { n.length };
        let from = orig.first().map_or(0, |&(_, o)| match resize {
            Some(piano::NoteEdge::Right) => o.position.saturating_add(length(&o)),
            _ => o.position,
        });
        let skip: Vec<usize> = orig.iter().map(|&(i, _)| i).collect();
        let mut dt =
            crate::piano_snap::delta(&self.state, &g, from, (x - x0) / g.ppt, self.alt, &skip);
        let mut held = None;
        let was_held = self.state.piano.held;
        let rects = |s: &State| -> Vec<Rect> {
            let notes = piano::notes(&s.session);
            orig.iter()
                .filter_map(|&(i, _)| notes.get(i).and_then(|n| g.note_rect(n)))
                .collect()
        };
        let mut dirty = rects(&self.state);
        let s = &mut self.state;
        let snap_scale = resize.is_none() && s.piano.scale_snap.notes;
        let spans = if snap_scale {
            piano::scale_spans(s)
        } else {
            Vec::new()
        };
        let scale_at = |t: u32| {
            spans
                .iter()
                .take_while(|&&(at, _)| at <= t)
                .last()
                .map_or(0xFFF, |&(_, k)| k)
        };
        let p = piano::pattern_mut(&mut s.session);
        if let Some(edge) = resize {
            // All selected notes share the same delta, even when one reaches its minimum length or tick 0.
            let min_len = orig
                .iter()
                .map(|(_, n)| i64::from(length(n)))
                .min()
                .unwrap_or(1);
            match edge {
                piano::NoteEdge::Right => {
                    let max_len = orig
                        .iter()
                        .map(|(_, n)| i64::from(length(n)))
                        .max()
                        .unwrap_or(1);
                    dt = dt.clamp(1 - min_len, i64::from(u32::MAX) - max_len);
                    for &(i, o) in orig {
                        if let Some(n) = p.notes.get_mut(i) {
                            n.length = if dt == 0 {
                                o.length
                            } else {
                                (i64::from(length(&o)) + dt) as u32
                            };
                        }
                    }
                }
                piano::NoteEdge::Left => {
                    let min_pos = orig
                        .iter()
                        .map(|(_, n)| i64::from(n.position))
                        .min()
                        .unwrap_or(0);
                    dt = dt.clamp(-min_pos, min_len - 1);
                    for &(i, o) in orig {
                        if let Some(n) = p.notes.get_mut(i) {
                            if dt == 0 {
                                n.position = o.position;
                                n.length = o.length;
                            } else {
                                n.position = (i64::from(o.position) + dt) as u32;
                                n.length = (i64::from(length(&o)) - dt) as u32;
                            }
                        }
                    }
                }
            }
            let first = orig
                .first()
                .and_then(|&(i, _)| p.notes.get(i))
                .map(|n| n.length);
            if let Some(len) = first {
                s.piano.last_len = len;
            }
        } else {
            // Shift held keeps the notes on their keys (spec: ui/piano-roll.md §8).
            let dk = if self.shift {
                0
            } else {
                (g.key_at(y) - g.key_at(y0)).clamp(-131, 131)
            };
            // Keep every note at or after tick 0 and inside the key range.
            let min_pos = orig
                .iter()
                .map(|(_, o)| i64::from(o.position))
                .min()
                .unwrap_or(0);
            let max_pos = orig
                .iter()
                .map(|(_, o)| i64::from(o.position))
                .max()
                .unwrap_or(0);
            dt = dt.clamp(-min_pos, i64::from(u32::MAX) - max_pos);
            let lo = orig
                .iter()
                .map(|(_, o)| i32::from(o.key))
                .min()
                .unwrap_or(0);
            let hi = orig
                .iter()
                .map(|(_, o)| i32::from(o.key))
                .max()
                .unwrap_or(0);
            let dk = dk.clamp(-lo, crate::piano::TOP_KEY - hi);
            // The grabbed note (first) is auditioned again whenever its key changes (§8).
            if let Some(&(_, o)) = orig.first() {
                let k = i32::from(o.key) + dk;
                if was_held != Some(k) {
                    held = Some(k);
                }
            }
            for &(i, o) in orig {
                if let Some(n) = p.notes.get_mut(i) {
                    n.position = (i64::from(o.position) + dt) as u32;
                    // Snap to scale: a moved note lands on the scale at its new time, even on its own row; halfway goes
                    // down (spec: ui/piano-scale-snap.md §3).
                    let key = if snap_scale {
                        crate::scale_snap::snap_key_in(
                            i32::from(o.key) + dk,
                            scale_at(n.position),
                            false,
                            0,
                            crate::piano::TOP_KEY,
                        )
                    } else {
                        i32::from(o.key) + dk
                    };
                    n.key = key.clamp(0, crate::piano::TOP_KEY) as u16;
                }
            }
        }
        dirty.extend(rects(&self.state));
        self.damage_notes(&dirty);
        if held.is_some() {
            if let Some(&(_, o)) = orig.first() {
                self.key_velocity = o.velocity;
            }
            let play = self.audition();
            self.hold_key(held, play);
        }
    }

    /// Delete this channel's note under (x, y), if any.
    pub(in crate::app) fn erase_at(&mut self, x: f32, y: f32) {
        let Some(g) = self.piano_geom() else { return };
        if !g.grid.contains(x, y) {
            return;
        }
        let hit = piano::note_at(&self.state, &g, x, y);
        if let Some(i) = hit {
            // A grouped note takes its group along (spec: ui/piano-note-groups.md §3).
            let idx = crate::note_groups::with_groups(piano::notes(&self.state.session), vec![i]);
            piano::delete(&mut self.state, idx);
            self.state.session.dirty = true;
            self.damage_piano();
        }
    }

    /// Mute tool: give the note under (x, y) the mute state `on`.
    pub(in crate::app) fn mute_at(&mut self, x: f32, y: f32, on: bool) {
        let Some(g) = self.piano_geom() else { return };
        if !g.grid.contains(x, y) {
            return;
        }
        let Some(i) = piano::note_at(&self.state, &g, x, y) else {
            return;
        };
        let p = piano::pattern_mut(&mut self.state.session);
        if p.notes[i].muted() != on {
            p.notes[i].set_muted(on);
            let r = g.note_rect(&p.notes[i]);
            self.state.session.dirty = true;
            match r {
                Some(r) => self.damage_notes(&[r]),
                None => self.damage_piano(),
            }
        }
    }

    /// Playback tool: the line moved from tick `from` to `to` (the same tick for a press). The notes it touches sound at
    /// their velocities for as long as it stays on them with the button held, the shown ghost notes' too, each on its
    /// own channel; a note it passes in one jump sounds until the next move (spec: ui/piano-roll.md §9).
    pub(in crate::app) fn scrub(&mut self, from: f32, to: f32) {
        let Some(ch) = piano::channel(&self.state) else {
            return;
        };
        let channels = &self.state.session.project.channels;
        let want: Vec<(usize, u16, u8)> =
            piano::scrub_keys(&self.state.session, ch, self.state.piano.ghosts, from, to)
                .into_iter()
                .filter_map(|(c, k, v)| Some((channels.iter().position(|x| x.index == c)?, k, v)))
                .collect();
        let session = &mut self.state.session;
        self.scrub_notes.retain(|&(row, key, _)| {
            let keep = want.iter().any(|&(r, k, _)| (r, k) == (row, key));
            if !keep {
                preview_note_off_in(session, row, key);
            }
            keep
        });
        let new: Vec<(usize, u16, u8)> = want
            .into_iter()
            .filter(|&(r, k, _)| !self.scrub_notes.iter().any(|n| (n.0, n.1) == (r, k)))
            .collect();
        if !new.is_empty() {
            self.sync_live();
        }
        for (row, k, velocity) in new {
            self.preview_note_on(row, k, velocity);
            self.scrub_notes.push((row, k, velocity));
        }
    }

    /// The Playback tool's notes stop with the button.
    pub(in crate::app) fn scrub_release(&mut self) {
        for (row, key, _) in std::mem::take(&mut self.scrub_notes) {
            self.preview_note_off(row, key);
        }
    }
}

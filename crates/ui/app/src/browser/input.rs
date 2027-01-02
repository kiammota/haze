// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

impl App {
    /// Whether the mouse is over the docked browser.
    pub fn over_browser(&self) -> bool {
        if self.pointer_keyboard_target().is_some_and(|target| {
            target != crate::focus::PointerFocus::Window(crate::app::Win::Browser)
        }) {
            return false;
        }
        self.browser_at(self.mouse.0, self.mouse.1)
    }

    pub(crate) fn browser_at(&self, x: f32, y: f32) -> bool {
        self.state.surface.is_none()
            && self.state.browser_shown()
            && self.state.browser_rect().contains(x, y)
            && self
                .top_hit(x, y)
                .and_then(|hit| hit.win)
                .is_none_or(|win| win == Win::Browser)
            && !(self.state.settings.open
                && crate::views::settings::rect(&self.state).contains(x, y))
    }

    /// Whether typed letters belong to the browser search (the typing keyboard leaves them alone).
    pub fn browser_takes_typing(&self) -> bool {
        self.state.browser_search_focus
            || (view::opt(&self.state, view::OPT_TYPE) && self.over_browser())
    }

    /// Browser keys (spec §4, §5); returns whether the key was used.
    pub fn browser_key(&mut self, key: &crate::keys::Key, ctrl: bool, alt: bool) -> bool {
        use crate::keys::{Key, NamedKey};
        // The playlist's value box and the rack's fill box have the keys while open (their Enter is theirs).
        if self.state.playlist.edit.is_some() || self.state.rack.fill.is_some() {
            return false;
        }
        let shift = self.shift;
        let focus = self.state.browser_search_focus;
        // While the search field has keyboard focus, full text-editing keys take priority over browser/global shortcuts.
        if focus {
            if let Key::Named(k @ (NamedKey::ArrowUp | NamedKey::ArrowDown)) = key
                && !ctrl
                && !alt
                && !shift
            {
                self.browser_arrow(*k);
                return true;
            }
            let find_cmd = match key {
                Key::Named(NamedKey::F2) if !self.state.browser_search.is_empty() => {
                    Some(BCmd::Find(-1))
                }
                Key::Named(NamedKey::F3) if !self.state.browser_search.is_empty() => {
                    Some(BCmd::Find(1))
                }
                _ => None,
            };
            if let Some(c) = find_cmd {
                if let Some(m) = self.browser_cmd(c) {
                    self.state.message = Some(m);
                }
                return true;
            }
            let s = &mut self.state;
            match key {
                Key::Named(NamedKey::Escape) => {
                    clear_search(s);
                    s.browser_search_focus = false;
                    s.browser_scroll = 0.0;
                    self.invalidate();
                    return true;
                }
                Key::Named(NamedKey::Enter) => {
                    if let Some(m) = find(s, 1) {
                        s.message = Some(m);
                    }
                    self.invalidate();
                    return true;
                }
                _ => {}
            }
            let outcome = crate::line_edit::handle_key(
                &mut s.browser_search,
                &mut s.browser_search_cursor,
                &mut s.browser_search_anchor,
                key,
                ctrl,
                alt,
                shift,
            );
            if !outcome.handled() {
                return false;
            }
            if outcome == crate::line_edit::KeyOutcome::Changed {
                s.browser_scroll = 0.0;
            }
            self.invalidate();
            return true;
        }
        let over = self.over_browser();
        if let Key::Named(
            k @ (NamedKey::ArrowUp
            | NamedKey::ArrowDown
            | NamedKey::ArrowLeft
            | NamedKey::ArrowRight),
        ) = key
            && over
            && !ctrl
            && !alt
            && !shift
        {
            self.browser_arrow(*k);
            return true;
        }
        let cmd = match key {
            Key::Named(NamedKey::F2) if over && !self.state.browser_search.is_empty() => {
                Some(BCmd::Find(-1))
            }
            Key::Named(NamedKey::F3) if over && !self.state.browser_search.is_empty() => {
                Some(BCmd::Find(1))
            }
            Key::Named(NamedKey::ArrowUp) if over && ctrl => Some(BCmd::Collapse),
            Key::Named(NamedKey::ArrowUp) if over && shift => Some(BCmd::Send(-1)),
            Key::Named(NamedKey::ArrowDown) if over && shift => Some(BCmd::Send(1)),
            Key::Character(c) if over && ctrl && c.eq_ignore_ascii_case("r") => Some(BCmd::Reread),
            _ => None,
        };
        if let Some(c) = cmd {
            if let Some(m) = self.browser_cmd(c) {
                self.state.message = Some(m);
            }
            return true;
        }
        // Enter opens the selected project or MIDI file (spec §12).
        if over
            && !ctrl
            && !alt
            && matches!(key, Key::Named(NamedKey::Enter))
            && self.browser_enter()
        {
            return true;
        }
        let s = &mut self.state;
        // "Type to filter": letters typed over the browser start a search.
        if let Key::Character(c) = key
            && (!ctrl || alt)
            && !c.chars().any(char::is_control)
            && view::opt(s, view::OPT_TYPE)
            && self.over_browser()
        {
            let s = &mut self.state;
            s.browser_search_focus = true;
            let len = search_char_len(&s.browser_search);
            let mut cursor = s.browser_search_cursor.min(len);
            let mut anchor = s.browser_search_anchor.map(|a| a.min(len));
            insert_search_text(&mut s.browser_search, &mut cursor, &mut anchor, c);
            s.browser_search_cursor = cursor;
            s.browser_search_anchor = anchor;
            s.browser_scroll = 0.0;
            self.invalidate();
            return true;
        }
        false
    }

    /// The arrows over the browser: Up / Down select the row above / below; Right opens a closed node, steps into an
    /// open one and plays a sample again; Left closes an open node, else selects the row's parent. With nothing selected
    /// Up selects the last row, the others the first. A sample the selection lands on plays (§7), as a click does; other
    /// rows are only selected, not acted on (a history step is not gone to, a pattern not made current).
    pub(super) fn browser_arrow(&mut self, k: crate::keys::NamedKey) {
        use crate::keys::NamedKey::*;
        let s = &mut self.state;
        let rows = view::rows(s);
        if rows.is_empty() {
            return;
        }
        // While searching every node shows open and stays so.
        let searching = !s.browser_search.is_empty();
        let mut play = None;
        let to = match rows
            .iter()
            .position(|r| Some(&r.key) == s.browser_sel.as_ref())
        {
            None => Some(if k == ArrowUp { rows.len() - 1 } else { 0 }),
            Some(i) => {
                let row = &rows[i];
                match k {
                    ArrowUp => i.checked_sub(1),
                    ArrowDown => Some(i + 1).filter(|&j| j < rows.len()),
                    ArrowRight => match row.open {
                        Some(false) if !searching => {
                            s.browser_open.insert(row.key.clone());
                            None
                        }
                        Some(_) => Some(i + 1)
                            .filter(|&j| rows.get(j).is_some_and(|r| r.depth > row.depth)),
                        None => {
                            if let Item::Sample(path) = &row.item {
                                play = Some(path.clone());
                            }
                            None
                        }
                    },
                    ArrowLeft => match row.open {
                        Some(true) if !searching => {
                            s.browser_open.remove(&row.key);
                            None
                        }
                        _ => (0..i).rev().find(|&j| rows[j].depth < row.depth),
                    },
                    _ => None,
                }
            }
        };
        if let Some(j) = to {
            select(s, &rows[j].key);
            if let Item::Sample(path) = &rows[j].item {
                play = Some(path.clone());
            }
        }
        reveal(s);
        if let Some(path) = play {
            self.preview_sample(&path);
        } else if to.is_some() {
            self.stop_browser_preview();
        }
        self.invalidate();
    }

    /// Whether a held key repeats in the browser: editing keys repeat while the search box is focused,
    /// and Up/Down keep walking rows over the browser.
    pub fn browser_repeats(&self, key: &crate::keys::Key, ctrl: bool, alt: bool) -> bool {
        use crate::keys::{Key, NamedKey};
        if self.state.browser_search_focus {
            return match key {
                Key::Named(
                    NamedKey::Backspace
                    | NamedKey::Delete
                    | NamedKey::ArrowLeft
                    | NamedKey::ArrowRight
                    | NamedKey::ArrowUp
                    | NamedKey::ArrowDown
                    | NamedKey::Home
                    | NamedKey::End,
                ) => !alt,
                Key::Named(NamedKey::Space) => !ctrl && !alt,
                Key::Character(c) => (!ctrl || alt) && !c.chars().any(char::is_control),
                _ => false,
            };
        }
        matches!(key, Key::Named(NamedKey::ArrowUp | NamedKey::ArrowDown))
            && !ctrl
            && !alt
            && !self.shift
            && self.over_browser()
    }

    /// A press on the browser's splitter: drags it; a double click gives the browser its default width (spec §9).
    pub(super) fn browser_split_press(&mut self) {
        let now = crate::anim::now();
        let s = &mut self.state;
        let double = s
            .browser_split_click
            .is_some_and(|t| now.duration_since(t).as_millis() < 400);
        s.browser_split_click = if double { None } else { Some(now) };
        if double {
            s.browser_w = crate::views::BROWSER_W;
            save_width(s.browser_w);
            return self.invalidate();
        }
        self.drag = Some(Drag::BrowserSplit {
            dx: self.mouse.0 - crate::views::browser_w(&self.state),
        });
    }

    /// The splitter dragged so that the browser (its splitter included) ends at `right`: whole px, from its default width
    /// to half the window. Everything right of it moves, so the whole frame is repainted.
    pub fn browser_split_drag(&mut self, right: f32) {
        let s = &mut self.state;
        let w = right
            .min(s.screen.0 / 2.0)
            .max(crate::views::BROWSER_W)
            .round();
        if w != s.browser_w {
            s.browser_w = w;
            self.invalidate();
        }
    }

    /// A hovered row's scrolling label (spec §9): repainted whenever its offset moves; the scroll ends with the hover.
    pub fn marquee_tick(&mut self, now: std::time::Instant) {
        let hovered =
            self.state.browser_shown() && matches!(self.hover, Some(Action::BrowserRow(_)));
        let m = self.state.browser_marquee.get_mut();
        let Some(mq) = m.as_ref() else { return };
        if !hovered {
            *m = None;
            return;
        }
        let r = mq.rect;
        if view::marquee_offset(now.duration_since(mq.since).as_secs_f32(), mq.over) != mq.off {
            self.damage_rect(r);
        }
    }

    /// Wheel over the browser list.
    pub fn browser_wheel(&mut self, dy: f32) {
        let s = &mut self.state;
        let prev = s.browser_scroll;
        s.browser_scroll =
            (s.browser_scroll - dy * 3.0 * view::ROW_H).clamp(0.0, view::max_scroll(s));
        if (s.browser_scroll - prev).abs() > 0.01 {
            let bw = crate::views::browser_w(&self.state);
            let top = view::list_top(&self.state);
            let h = (self.state.screen.1 - top).max(0.0);
            self.damage_rect(Rect::new(0.0, top, bw, h));
        }
    }

    /// Mouse moved while an item is pressed: start the drag, track logical target 1:1, and update smoothed card motion.
    pub fn browser_drag_move(&mut self, label: String, m0: (f32, f32), started: bool, item: Item) {
        use crate::views::drag_preview::{DragGhost, DragKind};
        let (x, y) = self.mouse;
        if !started && (x - m0.0).hypot(y - m0.1) < DRAG_START {
            return;
        }
        if !started {
            self.drag = Some(Drag::Transfer {
                item: item.clone(),
                label: label.clone(),
                m0,
                started: true,
            });
        }
        if let Item::Sample(path) = &item {
            self.transfer_sample_preview(path);
        }
        let (target, status, track) = self.drop_target_info(&item);
        if target != self.state.drop_on {
            for (w, r) in [self.state.drop_on, target].into_iter().flatten() {
                if self.state.is_detached(w) {
                    self.mark_detached(Some(w));
                } else {
                    self.damage_rect(r);
                }
            }
            self.state.drop_on = target;
        }
        if track != self.state.drop_track || (track.is_some() && status != self.state.drop_status) {
            if self.state.is_detached(Win::Playlist) {
                self.mark_detached(Some(Win::Playlist));
            } else {
                self.damage_win(Win::Playlist);
            }
        }
        self.state.drop_status = status;
        self.state.drop_track = track;

        let wave_path = match &item {
            Item::Sample(path) => Some(path.clone()),
            Item::Channel(row) => self
                .state
                .session
                .project
                .channels
                .get(*row)
                .and_then(|c| c.sample_path.clone()),
            _ => None,
        };
        let mut ghost = if let Some(mut existing) = self.state.browser_drag.take() {
            existing.label = label;
            existing.x = x;
            existing.y = y;
            existing.status = status;
            existing
        } else {
            DragGhost::new(label, x, y, DragKind::from_item(&item), wave_path.clone())
        };
        if ghost.wave.is_none() {
            if let Some(preview_wave) = self.external_preview_data.as_ref().map(|d| &d.wave) {
                ghost.attach_wave(Some(preview_wave));
            } else if let Some(ref wp) = wave_path {
                let wave = self
                    .state
                    .session
                    .samples
                    .display_wave(&self.state.session.settings, wp);
                ghost.attach_wave(wave.as_ref());
            }
        }
        let dirty =
            self.state
                .motion
                .get_mut()
                .drag_move(x, y, ghost.has_waveform, self.state.screen);
        self.state.browser_drag = Some(ghost);
        if let Some(r) = dirty {
            self.damage_rect(r);
        }
        self.update_playlist_drag_scroll();
    }

    /// Escape cancels a list transfer, including one that has not crossed the drag threshold.
    pub fn browser_cancel(&mut self) -> bool {
        if !matches!(self.drag, Some(Drag::Transfer { .. })) {
            return false;
        }
        self.drag = None;
        self.pressed = None;
        self.cancel_hovered_file();
        self.stop_playlist_drag_scroll();
        let s = &mut self.state;
        let on = s.drag_on.filter(|&w| s.is_detached(w));
        if let Some(ghost) = s.browser_drag.take() {
            s.motion.get_mut().begin_drag_release(ghost, None, on, true);
        } else {
            s.motion.get_mut().end_drag();
        }
        s.drag_on = None;
        s.drop_on = None;
        s.drop_status = Default::default();
        s.drop_track = None;
        self.mark_detached(on);
        self.invalidate();
        true
    }
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl App {
    /// The playlist grid from the last paint.
    pub fn pl_grid(&self) -> Option<Rect> {
        self.pl_grid
    }

    /// The playlist takes the editing keys: it is shown and above the piano roll (or the piano roll is hidden),
    /// or its text box is open.
    pub fn pl_focus(&self) -> bool {
        let s = &self.state;
        if s.playlist
            .popup
            .as_ref()
            .is_some_and(crate::playlist::Popup::is_tool_menu)
            && s.overlay_on == s.surface
        {
            return true;
        }
        if self.pointer_keyboard_target().is_some() {
            return self.keyboard_window() == Some(Win::Playlist);
        }
        if s.playlist.edit.is_some() {
            return true;
        }
        let pos = |w: Win| s.z.iter().position(|&x| x == w);
        match (pos(Win::Playlist), pos(Win::PianoRoll)) {
            (Some(p), Some(r)) => p > r,
            (Some(_), None) => true,
            _ => false,
        }
    }

    /// Playlist actions (spec: ui/playlist.md). `right` = the right button.
    pub(in crate::app) fn playlist_act(&mut self, a: &Action, right: bool) -> bool {
        use crate::playlist as pl;
        let grid = self.pl_grid;
        match *a {
            Action::PlaylistArea => {
                if let Some(g) = grid {
                    if right && self.ctrl {
                        // Ctrl+right-drag zooms to a box (§3).
                        self.drag = Some(Drag::Pl(pl::PlDrag::ZoomBox {
                            x0: self.mouse.0,
                            y0: self.mouse.1,
                        }));
                    } else {
                        pl::press_grid(self, g, right);
                    }
                }
            }
            Action::PlRuler => {
                if let Some(g) = grid {
                    pl::press_ruler(self, g, right);
                }
            }
            Action::PlMarkers => {
                if let Some(g) = grid {
                    pl::press_markers(self, g, right);
                }
            }
            Action::PlHeader(t) => {
                let at = self
                    .top_hit(self.mouse.0, self.mouse.1)
                    .map_or(self.mouse, |h| (h.rect.x, h.rect.y));
                pl::press_header(self, t, right, at);
            }
            Action::PlLed(t) => pl::press_led(self, t, right),
            Action::PlGroupArrow(t) => {
                pl::toggle_collapse(&mut self.state.session, t);
                self.invalidate();
            }
            Action::PlToolMenu if !right => {
                let r = self
                    .top_hit(self.mouse.0, self.mouse.1)
                    .map(|h| h.rect)
                    .unwrap_or(Rect::new(self.mouse.0, self.mouse.1, 1.0, 18.0));
                self.state.playlist.popup = Some(pl::tool_menu(&self.state, r.x, r.bottom() + 2.0));
            }
            Action::PlSnap => {
                let (x, y) = self.mouse;
                self.state.playlist.popup = Some(pl::snap_menu(&self.state, x, y + 10.0));
            }
            Action::PlOptions => {
                let (x, y) = self.mouse;
                self.state.playlist.popup = Some(pl::options_menu(&self.state, x - 6.0, y + 10.0));
            }
            Action::PlStretch => {
                self.state.message = pl::run(self, pl::Cmd::StretchMode);
            }
            Action::PlArrangement => {
                let r = self
                    .top_hit(self.mouse.0, self.mouse.1)
                    .map(|h| h.rect)
                    .unwrap_or(Rect::new(self.mouse.0, self.mouse.1, 1.0, 20.0));
                self.state.playlist.arr_anchor = (r.x - 4.0, r.y);
                self.state.playlist.popup =
                    Some(pl::arrangement_menu(&self.state, r.x, r.bottom() + 2.0));
            }
            Action::PlPickTab(k) => {
                if self.state.playlist.picker != k {
                    self.state.playlist.picker = k;
                    self.state.playlist.pick_sel.clear();
                    self.state.playlist.pick_anchor = None;
                    self.state.playlist.pick_drag_pending_solo = None;
                }
            }
            Action::PlPick(src) => {
                if !self.state.playlist.pick_sel.contains(&src) {
                    self.state.playlist.pick_sel = vec![src];
                    self.state.playlist.pick_anchor = Some(src);
                }
                self.state.playlist.pick_drag_pending_solo = None;
                pl::pick_source(&mut self.state, src);
                if right {
                    let (x, y) = self.mouse;
                    match src {
                        // Right-click on a pattern: the PATTERNS commands for it (spec: ui/pattern-menu.md §3).
                        model::ClipSource::Pattern(_) => {
                            self.state.playlist.popup = Some(views::menus::pattern_popup(x, y))
                        }
                        // On an audio or automation clip: its channel's menu, the channel selected in the rack (spec:
                        // ui/playlist.md §10a).
                        model::ClipSource::Channel(ch) => {
                            if let Some(row) = self
                                .state
                                .session
                                .project
                                .channels
                                .iter()
                                .position(|c| c.index == ch)
                            {
                                self.state.rack.select_only(row);
                            }
                            self.state.playlist.popup =
                                Some(pl::pick_menu(&self.state.session, ch, x, y));
                        }
                    }
                }
            }
            Action::PlPopup(i) => {
                let Some(p) = self.state.playlist.popup.as_mut() else {
                    return true;
                };
                let Some(item) = p.items.get(i).cloned() else {
                    return true;
                };
                if !item.children.is_empty() {
                    p.sub = if p.sub == Some(i) { None } else { Some(i) };
                    p.scroll[1] = 0;
                } else if item.enabled && !item.head {
                    if let Some(m) = pl::run(self, item.cmd) {
                        self.state.message = Some(m);
                    }
                } else if let pl::Cmd::NotYet(name) = item.cmd {
                    // A greyed-out entry only says so; the menu stays open.
                    self.state.message = Some(off_text(name));
                }
            }
            Action::PlPopupSub(i) => {
                let item = self
                    .state
                    .playlist
                    .popup
                    .as_ref()
                    .and_then(|p| p.sub.and_then(|s| p.items.get(s)))
                    .and_then(|it| it.children.get(i))
                    .cloned();
                match item.filter(|it| !it.head && !it.sep) {
                    Some(item) if item.enabled => {
                        if let Some(m) = pl::run(self, item.cmd) {
                            self.state.message = Some(m);
                        }
                    }
                    Some(pl::PItem {
                        cmd: pl::Cmd::NotYet(name),
                        ..
                    }) => self.state.message = Some(off_text(name)),
                    _ => {}
                }
            }
            _ => return false,
        }
        // A pick in a dropdown's submenu closes the dropdown with it.
        if matches!(a, Action::PlPopup(_) | Action::PlPopupSub(_))
            && self.state.playlist.popup.is_none()
            && self.state.menu_sub.take().is_some()
        {
            self.state.menu_open = None;
        }
        self.invalidate();
        true
    }
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl App {
    /// Linux and macOS: mouse input on a lifted popup (`sync_lift`) goes to the app as if it happened in the main window.
    #[cfg(all(plugin_windows, not(windows)))]
    pub(in crate::app) fn lift_input(&mut self) {
        let input = self.state.editor_host.frames.take_lift_input();
        let k = self.state.session.plugins.scale;
        let (ox, oy) = self.canvas_off;
        for i in &input {
            match *i {
                crate::plugin_window::LiftInput::Move(x, y) => {
                    self.mouse_move((x - ox) as f32 / k, (y - oy) as f32 / k);
                }
                crate::plugin_window::LiftInput::Down(1) => self.mouse_down(),
                crate::plugin_window::LiftInput::Down(2) => self.mouse_down_middle(),
                crate::plugin_window::LiftInput::Down(3) => self.mouse_down_right(),
                crate::plugin_window::LiftInput::Down(_) => {}
                crate::plugin_window::LiftInput::Up => self.mouse_up(),
            }
        }
    }

    /// After a paint: a popup opened from a detached plugin window is shown above that window (it is painted in the
    /// main window, which the detached window covers).
    #[cfg(plugin_windows)]
    pub fn sync_lift(&mut self, canvas: &Canvas) {
        let lifted = self
            .popup_lift
            .filter(|_| self.state.playlist.popup.is_some())
            .and_then(|r| self.state.editor_host.window_of(r));
        let bounds = self.overlays.iter().copied().reduce(|a, b| a.union(&b));
        match (lifted, bounds) {
            (Some((frame, true)), Some(b)) => {
                let (x, y, w, h) = canvas.device_rect(b);
                let stride = canvas.pixmap.width() as usize;
                let px = canvas.pixmap.pixels();
                let mut buf = Vec::with_capacity(w * h);
                for row in y..y + h {
                    for p in &px[row * stride + x..row * stride + x + w] {
                        buf.push(
                            u32::from(p.red()) << 16
                                | u32::from(p.green()) << 8
                                | u32::from(p.blue()),
                        );
                    }
                }
                let origin = (x as i32 + self.canvas_off.0, y as i32 + self.canvas_off.1);
                self.state.editor_host.frames.lift_show(
                    self.state.session.plugins.owner,
                    frame,
                    origin,
                    (w as i32, h as i32),
                    buf,
                );
            }
            _ => {
                self.popup_lift = None;
                self.state.editor_host.frames.lift_hide();
            }
        }
    }

    /// Docked plugin windows (native children) join `State::z` and are clipped to the workspace minus the drawn
    /// windows above them and the overlays (spec: ui/plugin-window.md "Docking"). Detached windows leave `State::z`.
    #[cfg(plugin_windows)]
    pub(in crate::app) fn clip_docked(&mut self) {
        let docked = self.state.editor_host.docked();
        self.state
            .z
            .retain(|w| !matches!(w, Win::Hosted(r) if !docked.contains(r)));
        for &r in &docked {
            if !self.state.z.contains(&Win::Hosted(r)) {
                self.state.z.push(Win::Hosted(r));
            }
        }
        let k = self.state.session.plugins.scale;
        let (ox, oy) = self.canvas_off;
        let px = |r: Rect| {
            [
                (r.x * k).floor() as i32 + ox,
                (r.y * k).floor() as i32 + oy,
                (r.right() * k).ceil() as i32 + ox,
                (r.bottom() * k).ceil() as i32 + oy,
            ]
        };
        let work = px(self.state.work_rect());
        let over: Vec<[i32; 4]> = if self.state.session.plugins.owner == 0 {
            // Wayland cannot partially XShape-clip an XWayland plugin window against the main Wayland
            // surface; auto-stow only for interactive blocking overlays (menus, popups, dialogs), never
            // for passive overlays such as toast notifications or bottom status bars.
            let blocking_overlay = self.state.menu_open.is_some()
                || self.state.playlist.popup.is_some()
                || self.state.settings.open
                || self.state.cmd_palette.open
                || self.state.link_box.is_some()
                || self.state.bar.editing
                || !self.state.dialogs.is_empty()
                || crate::timesig::form_open(&self.state);
            blocking_overlay.then_some(work).into_iter().collect()
        } else {
            self.overlays.iter().map(|&r| px(r.outset(2.0))).collect()
        };
        let z = self.state.z.clone();
        let stacked: Vec<usize> = z
            .iter()
            .filter_map(|w| {
                if let Win::Hosted(r) = w {
                    Some(*r)
                } else {
                    None
                }
            })
            .collect();
        self.state
            .editor_host
            .stack(&self.state.session.plugins, &stacked);
        let docked_at = z.iter().rposition(|&w| self.state.is_max(w));
        for (i, &w) in z.iter().enumerate() {
            let Win::Hosted(row) = w else { continue };
            if self.state.editor_host.inline(row).is_some() {
                continue;
            }
            let mut covers = over.clone();
            for &a in &z[i + 1..] {
                if !matches!(a, Win::Hosted(r) if self.state.editor_host.inline(r).is_none())
                    && !self.state.is_detached(a)
                {
                    covers.push(px(self.win_bounds(a)));
                }
            }
            // Below a maximized window: covered entirely.
            if docked_at.is_some_and(|d| i < d) {
                covers.push(work);
            }
            self.state.editor_host.clip(row, work, &covers);
        }
    }

    /// VIEW > Close all windows (F12), Close all unfocused windows (Ctrl+F12), Close all plugin windows (Alt+F12)
    /// (spec: ui/close-windows.md). The browser is a panel and stays.
    pub fn close_windows(&mut self, what: CloseAll) {
        let plugin = |w: Win| matches!(w, Win::Plugin | Win::Hosted(_));
        // The focused window is the one in front, unless the empty workspace took the last click.
        let keep = match what {
            CloseAll::Unfocused if !self.state.no_focus => self.state.z.last().copied(),
            _ => None,
        };
        let closing: Vec<Win> = self
            .state
            .z
            .iter()
            .copied()
            .filter(|&w| Some(w) != keep && (what != CloseAll::Plugins || plugin(w)))
            .collect();
        // each as its × closes it: the monitor resets, a piano roll tool dialog puts the notes back
        for w in closing {
            self.act(Action::CloseWin(w));
        }
        // Hosted plugin windows (rack rows and mixer slots; detached ones are not in the stack).
        let rows: Vec<usize> = self.state.session.plugins.hosted.keys().copied().collect();
        for row in rows.into_iter().filter(|&r| keep != Some(Win::Hosted(r))) {
            self.cancel_inline_editor(row);
            self.state
                .editor_host
                .close_if_open(&mut self.state.session.plugins, row);
        }
        self.invalidate();
    }

    /// Area a floating window paints (for damage).
    pub(in crate::app) fn win_bounds(&self, w: Win) -> Rect {
        if w == Win::ChannelRack {
            return views::rack::bounds(&self.state);
        }
        crate::floating::placed(w).map_or_else(
            || self.state.win_rect(w).outset(5.0),
            |p| (p.bounds)(&self.state),
        )
    }
}

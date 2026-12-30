// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl App {
    /// Scroll value of an axis in content pixels.
    pub fn scroll_get(&self, t: Scroll) -> f32 {
        let s = &self.state;
        match t {
            Scroll::PianoX => {
                s.piano.scroll_x * s.piano.px_per_beat / f32::from(s.session.project.ppq.max(4))
            }
            Scroll::PianoY => s.piano.scroll_y,
            Scroll::PitchY => piano::PITCH_RANGE as f32 - (s.piano.pitch_center as f32 + 241.0),
            Scroll::PlaylistX => s.playlist_scroll.0,
            Scroll::PlaylistY => s.playlist_scroll.1,
            Scroll::MixerX => s.mixer_scroll,
            Scroll::MixerSlots => s.mixer.slot_scroll(s.selected_mixer),
            Scroll::RackX => s.rack_scroll_x,
            Scroll::RackY => s.rack_scroll,
            Scroll::PlPick => s.playlist.pick_scroll,
            Scroll::Settings => s.settings.scroll,
            Scroll::PlugTable => s.plugdb.top as f32 * views::settings::TABLE_ROW_H,
            Scroll::Palette => s.palette.scroll,
            Scroll::CommandPalette => s.cmd_palette.top as f32 * views::command_palette::ROW_H,
            Scroll::PluginInstallLogs => s
                .plugin_install
                .as_ref()
                .map_or(0.0, |st| st.log_top as f32 * 16.0),
            Scroll::PluginInstallCandidates => s.plugin_install.as_ref().map_or(0.0, |st| {
                st.candidate_scroll.min(self.bar(t).map_or(0.0, |b| b.max))
            }),
            Scroll::Popup | Scroll::PopupSub => s
                .playlist
                .popup
                .as_ref()
                .map_or(0.0, |p| p.scroll[usize::from(t == Scroll::PopupSub)] as f32),
        }
    }

    /// Set an axis, clamped to what its scroll bar allows (last frame).
    pub fn scroll_set(&mut self, t: Scroll, v: f32) {
        let unbounded = if matches!(t, Scroll::RackX | Scroll::RackY) {
            0.0
        } else {
            f32::MAX
        };
        let max = self.bar(t).map_or(unbounded, |b| b.max);
        let v = v.clamp(0.0, max.max(0.0));
        let s = &mut self.state;
        match t {
            Scroll::PianoX => {
                s.piano.scroll_x =
                    v / (s.piano.px_per_beat / f32::from(s.session.project.ppq.max(4)))
            }
            Scroll::PianoY => s.piano.scroll_y = v.round(),
            Scroll::PitchY => {
                s.piano.pitch_center = piano::clamp_pitch_center(
                    (piano::PITCH_RANGE as f32 - 241.0 - v).round() as i32,
                )
            }
            Scroll::PlaylistX => s.playlist_scroll.0 = v,
            Scroll::PlaylistY => s.playlist_scroll.1 = v,
            Scroll::MixerX => s.mixer_scroll = v,
            Scroll::MixerSlots => {
                let t = s.selected_mixer;
                s.mixer.set_slot_scroll(t, v);
            }
            Scroll::RackX => s.rack_scroll_x = v,
            Scroll::RackY => s.rack_scroll = v,
            Scroll::PlPick => s.playlist.pick_scroll = v,
            Scroll::Settings => s.settings.scroll = v,
            Scroll::PlugTable => s.plugdb.top = (v / views::settings::TABLE_ROW_H).round() as usize,
            Scroll::Palette => s.palette.scroll = v,
            Scroll::CommandPalette => {
                s.cmd_palette.top = (v / views::command_palette::ROW_H).round() as usize;
            }
            Scroll::PluginInstallLogs => {
                if let Some(st) = &mut s.plugin_install {
                    st.log_top = (v / 16.0).round() as usize;
                }
            }
            Scroll::PluginInstallCandidates => {
                if let Some(st) = &mut s.plugin_install {
                    st.candidate_scroll = v;
                }
            }
            Scroll::Popup | Scroll::PopupSub => {
                let Some(p) = s.playlist.popup.as_mut() else {
                    return;
                };
                let (k, col) = (usize::from(t == Scroll::PopupSub), v.round() as usize);
                // Scrolling the list closes its submenu (its row may go out of view).
                if k == 0 && p.scroll[0] != col {
                    p.sub = None;
                    p.scroll[1] = 0;
                }
                p.scroll[k] = col;
            }
        }
    }

    /// Zoom of an axis in pixels per content unit, where it can zoom.
    pub(in crate::app) fn zoom_get(&self, t: Scroll) -> Option<f32> {
        match t {
            Scroll::PianoX => Some(self.state.piano.px_per_beat),
            Scroll::PlaylistX => Some(self.state.playlist_bar_w),
            _ => None,
        }
    }

    pub(in crate::app) fn zoom_set(&mut self, t: Scroll, z: f32) {
        match t {
            Scroll::PianoX => self.state.piano.px_per_beat = z.clamp(6.0, 1600.0),
            Scroll::PlaylistX => {
                self.state.playlist_bar_w =
                    z.clamp(crate::playlist::MIN_BAR_W, crate::playlist::MAX_BAR_W)
            }
            _ => {}
        }
    }

    /// Row height of a vertical scroll bar's content, where its rows can be resized (spec: ui/scroll-bars.md).
    pub(in crate::app) fn rows_get(&self, t: Scroll) -> Option<f32> {
        match t {
            Scroll::PianoY => Some(self.state.piano.row_h),
            Scroll::PlaylistY => Some(self.state.playlist.row_h),
            Scroll::PlPick => Some(self.state.playlist.pick_row()),
            _ => None,
        }
    }

    /// Resize a vertical scroll bar's rows to `row` (clamped and rounded by the view), keeping the row at the view
    /// centre in place.
    pub(in crate::app) fn set_rows(&mut self, t: Scroll, row: f32) {
        match t {
            Scroll::PianoY => {
                if let Some(g) = self.piano_geom() {
                    let at = g.grid.cy();
                    piano::set_rows(&mut self.state, g.grid, at, row);
                }
            }
            Scroll::PlaylistY => {
                if let Some(g) = self.pl_grid {
                    crate::playlist::set_row_h(&mut self.state, g, g.cy(), row);
                }
            }
            Scroll::PlPick => {
                if let Some(b) = self.bar(t) {
                    crate::playlist::set_pick_row(&mut self.state, b.view, row);
                }
            }
            _ => {}
        }
    }

    /// Zoom tool: zoom the time axis to the dragged box (a click zooms in 2x around the mouse).
    pub(in crate::app) fn zoom_to(&mut self, x0: f32, y0: f32) {
        let Some(g) = self.piano_geom() else { return };
        let (x1, y1) = self.mouse;
        let p = &mut self.state.piano;
        let back = (p.px_per_beat, p.scroll_x, p.scroll_y);
        let ppq = f32::from(self.state.session.project.ppq.max(4));
        if (x1 - x0).abs() < 4.0 {
            let tick = g.tick_at(x1);
            p.px_per_beat = (p.px_per_beat * 2.0).min(1600.0);
            p.scroll_x = (tick - (x1 - g.grid.x) * ppq / p.px_per_beat).max(0.0);
        } else {
            let (t0, t1) = (
                g.tick_at(x0.min(x1)).max(0.0),
                g.tick_at(x0.max(x1)).max(0.0),
            );
            p.px_per_beat = (g.grid.w / ((t1 - t0).max(1.0) / ppq)).clamp(6.0, 1600.0);
            p.scroll_x = t0;
            p.scroll_y = (p.scroll_y + y0.min(y1) - g.grid.y).max(0.0);
        }
        p.zoom_back = Some(back);
        piano::clamp_scroll(&mut self.state, g.grid.h);
        self.invalidate();
    }

    /// Zoom tool right-click: fully zoomed out (the normal 96 px/beat view) <-> the last zoom.
    pub(in crate::app) fn zoom_toggle(&mut self) {
        let Some(g) = self.piano_geom() else { return };
        let p = &mut self.state.piano;
        let normal = PianoState::default().px_per_beat;
        if (p.px_per_beat - normal).abs() > 0.01 {
            p.zoom_back = Some((p.px_per_beat, p.scroll_x, p.scroll_y));
            p.px_per_beat = normal;
            p.scroll_x = 0.0;
        } else if let Some((z, sx, sy)) = p.zoom_back {
            p.zoom_back = Some((p.px_per_beat, p.scroll_x, p.scroll_y));
            p.px_per_beat = z;
            p.scroll_x = sx;
            p.scroll_y = sy;
        }
        piano::clamp_scroll(&mut self.state, g.grid.h);
        self.invalidate();
    }

    pub fn wheel(&mut self, dx: f32, dy: f32, shift: bool, ctrl: bool) {
        self.wheel_pause(crate::time::now());
        if self.modal_open() {
            return self.dialog_wheel(dy);
        }
        if self.menu_wheel(dx, dy, shift) {
            return;
        }
        if self.right_down && self.tool_wheel(dy + dx) {
            return;
        }
        // Scrolling or zooming one window repaints just that window; scrolling the playlist moves its pixels.
        let s = &self.state;
        let view = (
            s.playlist_scroll,
            s.playlist_bar_w,
            s.playlist.row_h,
            s.playlist.pick_scroll,
        );
        // A scroll eases to where the wheel sends it (General ▸ Display ▸ Smoothing, `crate::smooth`).
        if let Some(w) = self.eased(|app| app.wheel_act(dx, dy, shift, ctrl)) {
            let s = &self.state;
            if w == Win::Playlist
                && (s.playlist_bar_w, s.playlist.row_h, s.playlist.pick_scroll)
                    == (view.1, view.2, view.3)
            {
                self.playlist_scrolled(view.0);
            } else {
                self.damage_win(w);
            }
        } else {
            self.invalidate();
        }
    }

    /// The wheel with the right button held over the arranger's or the piano roll's grid picks the next tool along
    /// the title bar, down for the one to the right, stopping at the first and the last, as in FL. The right button's
    /// own drag (deleting while held) ends there. Returns whether it took the wheel.
    pub(in crate::app) fn tool_wheel(&mut self, d: f32) -> bool {
        if d == 0.0 {
            return false;
        }
        let (x, y) = self.mouse;
        let area = self.top_hit(x, y).map(|h| h.action.clone());
        let step = |n: usize, at: usize| {
            if d < 0.0 {
                (at + 1).min(n - 1)
            } else {
                at.saturating_sub(1)
            }
        };
        match area {
            Some(Action::PlaylistArea) => {
                let all = crate::playlist::PlTool::ALL;
                let at = all
                    .iter()
                    .position(|&t| t == self.state.playlist.tool)
                    .unwrap_or(0);
                let t = all[step(all.len(), at)];
                self.state.playlist.tool = t;
                self.state.playlist.overlay = None;
                self.hint = Cow::Owned(self.state.settings.bindings.scoped_hint(
                    crate::shortcuts::bindings::Scope::Playlist,
                    t.presentation().1,
                    t.hint(self.typing_on()),
                ));
            }
            Some(Action::PianoGrid | Action::PianoNote(_)) => {
                let all = piano::Tool::ALL;
                let at = all
                    .iter()
                    .position(|&t| t == self.state.piano.tool)
                    .unwrap_or(0);
                self.state.piano.tool = all[step(all.len(), at)];
                self.state.piano.overlay = None;
            }
            _ => return false,
        }
        self.drag = None;
        self.invalidate();
        true
    }

    /// Whole notches from a wheel report of `d` notches (up positive) over `area`, for the controls that step by the
    /// notch (value boxes, the pattern picker, knobs, faders, moving tracks, channels and effects): a wheel reporting
    /// fractions of a notch (a high-resolution wheel or a touchpad; Linux often sends quarter notches) adds them up, so
    /// four quarters are one step and not four (issue #484, as #411 for Alt+wheel). A turn the other way, or another
    /// control, starts counting afresh.
    pub(in crate::app) fn notches(&mut self, area: Option<&Action>, d: f32) -> i32 {
        let (at, sum) = &mut self.step_notch;
        if at.as_ref() != area || *sum * d < 0.0 {
            *at = area.cloned();
            *sum = 0.0;
        }
        *sum += d;
        let n = sum.trunc();
        *sum -= n;
        n as i32
    }

    /// `notches` for the controls that step once a report however far the wheel turned (one a notch, -1, 0 or 1).
    pub(in crate::app) fn notch(&mut self, area: Option<&Action>, d: f32) -> i32 {
        self.notches(area, d).signum()
    }

    /// The wheel over an open menu, as in FL (spec: ui/menus.md "The wheel in menus"): each notch lights the next row
    /// down (or up) that can be picked, skipping separators, headings and greyed-out rows, on into the next column and
    /// round from the last row to the first; the cursor moves to the row's middle. Returns whether a menu was open (it
    /// takes the wheel).
    ///
    /// A popup list wider than the window (spec: ui/menus.md "Menus wider than the window") scrolls to show the row lit
    /// in a column out of view; sideways (Shift, a sideways wheel) or over its scroll bar, the wheel scrolls it a column
    /// a notch instead.
    pub(in crate::app) fn menu_wheel(&mut self, dx: f32, dy: f32, shift: bool) -> bool {
        if self.state.playlist.popup.is_none() && self.state.menu_open.is_none() {
            self.menu_notch = 0.0;
            return false;
        }
        self.menu_notch += dy + dx;
        let notches = self.menu_notch.trunc();
        self.menu_notch -= notches;
        let (x, y) = self.mouse;
        let bar = match self.top_hit(x, y).map(|h| &h.action) {
            Some(Action::Scrollbar(t @ (Scroll::Popup | Scroll::PopupSub))) => Some(*t),
            _ => None,
        };
        // The menu under the cursor; else the popup, else the dropdown (a submenu only under the cursor).
        let under = self
            .hits
            .iter()
            .rev()
            .find(|h| h.menu > 0 && h.rect.contains(x, y))
            .map(|h| h.menu);
        let Some(menu) = under.or_else(|| {
            self.hits
                .iter()
                .map(|h| h.menu)
                .filter(|&m| m > 0 && m != MENU_SUB)
                .max()
        }) else {
            return true;
        };
        // The list's scroll, when it is wider than the window.
        let list = bar
            .or(match menu {
                MENU_POPUP => Some(Scroll::Popup),
                MENU_SUB => Some(Scroll::PopupSub),
                _ => None,
            })
            .filter(|&t| self.bar(t).is_some_and(|b| b.max > 0.0));
        if let Some(t) = list.filter(|_| bar.is_some() || shift || dx.abs() > dy.abs()) {
            if notches != 0.0 {
                self.scroll_set(t, self.scroll_get(t) - notches);
                self.invalidate();
            }
            return true;
        }
        let rows: Vec<(Rect, Option<usize>, &Action)> = self
            .hits
            .iter()
            .filter(|h| h.menu == menu)
            .map(|h| (h.rect, h.reveal, &h.action))
            .collect();
        let n = rows.len();
        let mut at = rows.iter().position(|(r, ..)| r.contains(x, y));
        for _ in 0..notches.abs() as usize {
            // Up is positive; from off the rows the first notch down lights the first row, up the last.
            at = Some(match (at, notches < 0.0) {
                (Some(i), true) => (i + 1) % n,
                (Some(i), false) => (i + n - 1) % n,
                (None, true) => 0,
                (None, false) => n - 1,
            });
        }
        let Some((r, reveal, action)) = at.map(|i| rows[i]).filter(|_| notches != 0.0) else {
            return true;
        };
        let action = action.clone();
        // The cursor keeps its x over the row's column, else goes three quarters of the way across it.
        let to = (
            if x > r.x && x < r.right() {
                x
            } else {
                r.x + r.w * 0.75
            },
            r.y + r.h / 2.0,
        );
        self.warp = Some(to);
        let reveal = reveal.zip(list);
        if let Some((v, t)) = reveal {
            self.scroll_set(t, v as f32);
            self.invalidate();
        }
        self.mouse_move(to.0, to.1);
        if reveal.is_some() {
            // Its column scrolled into view: the row is under the cursor from the next frame on (these hits are stale).
            self.hover = Some(action);
        }
        true
    }

    /// The wheel's work; returns the window when only that window's view moved (else everything is repainted).
    pub(in crate::app) fn wheel_act(
        &mut self,
        dx: f32,
        dy: f32,
        shift: bool,
        ctrl: bool,
    ) -> Option<Win> {
        let (x, y) = self.mouse;
        let area = self.top_hit(x, y).map(|h| h.action.clone());
        if let Some(Action::InlinePlugin(row)) = area {
            self.inline_input(row, InlineInput::Wheel(dy + dx));
            return None;
        }
        if matches!(area, Some(Action::Tempo)) {
            let steps = self.notches(area.as_ref(), dy);
            if steps != 0 {
                let bpm = (self.state.tempo() + f64::from(steps)).clamp(10.0, 522.0);
                if bpm != self.state.tempo() {
                    self.tempo_edit(bpm, Some(crate::history::Run::Tempo));
                    self.record_control(&Action::Tempo);
                    self.hint = Cow::Owned(format!("Tempo {bpm:.3} BPM"));
                }
            }
            return None;
        }
        if matches!(
            area,
            Some(Action::BrowserList | Action::BrowserRow(_) | Action::BrowserTab(_))
        ) {
            self.browser_wheel(dy + dx);
            return None;
        }
        // The Limit dialog's keyboard: a white key a notch, up toward the high keys (spec: ui/piano-limit.md §5).
        if let Some(Action::PianoDlg(
            crate::piano_dlg::Act::Keys
            | crate::piano_dlg::Act::Ruler
            | crate::piano_dlg::Act::Scroll,
        )) = area
        {
            let d = &mut self.state.piano_dlg;
            d.kb_scroll = (d.kb_scroll + (dy + dx) * crate::piano_dlg::KEY_W)
                .round()
                .clamp(0.0, crate::piano_dlg::kb_max());
            self.invalidate();
            return None;
        }
        // The event editor: time scrolls, Ctrl zooms (spec: ui/event-editor.md §3).
        if let Some(Action::Events(crate::events::EvAct::Graph | crate::events::EvAct::Ruler)) =
            area
        {
            self.events_wheel(dy + dx, ctrl);
            return None;
        }
        if matches!(
            area,
            Some(Action::PluginInstall(
                crate::plugin_install_ui::PluginInstallAct::CandidatesArea
                    | crate::plugin_install_ui::PluginInstallAct::ToggleCandidate(_)
            )) | Some(Action::Scrollbar(Scroll::PluginInstallCandidates))
        ) {
            let target = Scroll::PluginInstallCandidates;
            if self.bar(target).is_some() {
                self.scroll_set(target, self.scroll_get(target) - (dy + dx) * 52.0);
            }
            return None;
        }
        if matches!(
            area,
            Some(Action::Scrollbar(Scroll::PluginInstallLogs))
                | Some(Action::PluginInstall(
                    crate::plugin_install_ui::PluginInstallAct::LogArea
                ))
        ) {
            if let Some(st) = &mut self.state.plugin_install {
                let top = st.log_top as f32 - (dy + dx) * 2.0;
                st.log_top = (top.max(0.0) as usize).min(st.logs.len().saturating_sub(1));
            }
            return None;
        }
        if matches!(
            area,
            Some(Action::Settings(views::settings::SAct::Plug(
                views::settings::Plug::Table
                    | views::settings::Plug::Row(_)
                    | views::settings::Plug::Star(_)
                    | views::settings::Plug::Show(_)
            ))) | Some(Action::Scrollbar(Scroll::PlugTable))
        ) {
            let n = self.state.plugdb.rows.len();
            let top = self.state.plugdb.top as f32 - (dy + dx) * 3.0;
            self.state.plugdb.top =
                (top.max(0.0) as usize).min(n.saturating_sub(views::settings::TABLE_ROWS));
            return None;
        }
        // General ▸ Input's scrolling speeds: a notch moves a slider by its step, up for more (spec:
        // ui/settings-choices.md "Input: Vertical and Horizontal scrolling speed").
        if let Some(Action::Settings(views::settings::SAct::Slider(label, ..))) = area {
            let n = self.notch(area.as_ref(), dy + dx);
            if n != 0 {
                self.pref_slider_wheel(label, n);
            }
            return None;
        }
        if let Some(Action::Settings(
            views::settings::SAct::MotionSlider(idx, ..) | views::settings::SAct::MotionEdit(idx),
        )) = area
        {
            let n = self.notch(area.as_ref(), dy + dx);
            if n != 0 {
                self.motion_param_step(idx, n);
            }
            return None;
        }
        // General ▸ Display's PPI ruler: 1 PPI a notch, up for more (spec: ui/settings-choices.md "Display: PPI ruler,
        // Force refreshes, Thick lines, High visibility (2026-10-16)").
        // Theme ▸ Adjustments: a knob steps its value, up for more (`crate::theme_adjust`).
        if let Some(Action::Settings(views::settings::SAct::ThemeKnob(i))) = area {
            let n = self.notch(area.as_ref(), dy + dx);
            if n != 0 {
                self.theme_knob_wheel(usize::from(i), n);
            }
            return None;
        }
        if let Some(Action::Settings(views::settings::SAct::Ppi)) = area {
            let n = self.notch(area.as_ref(), dy + dx);
            if n != 0 {
                self.ppi_wheel(n);
            }
            return None;
        }
        // Project ▸ a time division's value box: one per notch, up for more (spec: ui/settings-choices.md "Set as time
        // division").
        if let Some(Action::Remote(r)) = area {
            if r.is_value() {
                let n = self.notch(area.as_ref(), dy + dx);
                if n != 0 {
                    self.link_box_step(r, n);
                }
            }
            return None;
        }
        if let Some(Action::Settings(views::settings::SAct::Midi(m))) = area {
            let n = self.notch(area.as_ref(), dy + dx);
            if n != 0 {
                self.midi_page_wheel(m, n);
            }
            return None;
        }
        if let Some(Action::Settings(views::settings::SAct::Number(label))) = area {
            let n = self.notch(area.as_ref(), dy + dx);
            if n != 0
                && let Some(m) = self.settings_number(label, n)
            {
                self.state.message = Some(m);
            }
            return None;
        }
        if matches!(
            area,
            Some(Action::Settings(_) | Action::Scrollbar(Scroll::Settings))
        ) {
            let s = &self.state;
            let max = (views::settings::content_h(s) - views::settings::page_h(s)).max(0.0);
            self.state.settings.scroll = (self.state.settings.scroll - (dy + dx) * 63.0)
                .min(max)
                .max(0.0);
            return None;
        }
        if matches!(
            area,
            Some(
                Action::CmdPalette(crate::command_palette::PalCmd::Row(_))
                    | Action::Scrollbar(Scroll::CommandPalette)
            )
        ) {
            self.command_palette_wheel(dy + dx);
            return None;
        }
        if matches!(
            area,
            Some(
                Action::Palette(
                    crate::plugin_palette::PalAct::List
                        | crate::plugin_palette::PalAct::Row(_)
                        | crate::plugin_palette::PalAct::Star(_),
                ) | Action::Scrollbar(Scroll::Palette)
            )
        ) {
            self.palette_wheel(dy + dx);
            return Some(Win::PluginPalette);
        }
        if matches!(
            area,
            Some(Action::Perf(
                crate::perf::PerfAct::List | crate::perf::PerfAct::Row(_)
            ))
        ) {
            self.perf_wheel(dy + dx);
            return Some(Win::Perf);
        }
        if matches!(area, Some(Action::SongPos)) {
            let n = self.notches(area.as_ref(), dy);
            self.song_pos_wheel(n);
            return None;
        }
        if matches!(area, Some(Action::PianoTarget)) && dy != 0.0 {
            // spec: ui/piano-target-channel.md §3
            let n = self.notch(area.as_ref(), dy);
            if n != 0 {
                crate::piano_tools::cycle_channel(self, -n, true);
            }
            return Some(Win::PianoRoll);
        }
        if matches!(area, Some(Action::GlobalSnap)) && dy != 0.0 {
            // One setting per notch, down toward Bar (spec: ui/global-snap.md §1).
            let n = self.notches(area.as_ref(), dy);
            if n != 0 {
                self.state.message = Some(crate::snap::wheel(&mut self.state, -n));
            }
            return None;
        }
        if matches!(area, Some(Action::PlPick(_) | Action::PlPickList))
            && !ctrl
            && !self.alt
            && !shift
        {
            let max_pick = self.bar(Scroll::PlPick).map_or(0.0, |b| b.max);
            if max_pick > 0.5 {
                let prev = self.scroll_get(Scroll::PlPick);
                self.scroll_set(
                    Scroll::PlPick,
                    prev - (dy + dx) * self.state.playlist.pick_row(),
                );
                if (self.scroll_get(Scroll::PlPick) - prev).abs() > 0.01 {
                    return Some(Win::Playlist);
                }
            }
        }
        if matches!(area, Some(Action::PatternNext)) {
            let d = self.notch(area.as_ref(), dy + dx);
            if d != 0 {
                let n = (i32::from(self.state.pattern().max(1)) + d)
                    .clamp(1, i32::from(crate::patterns::MAX)) as u16;
                crate::patterns::select(&mut self.state, n);
            }
            return None;
        }
        if let Some(Action::Scrollbar(t)) = area {
            let empty_pick_bar =
                t == Scroll::PlPick && self.bar(Scroll::PlPick).map_or(0.0, |b| b.max) <= 0.5;
            if !empty_pick_bar {
                let step = if t == Scroll::PianoY {
                    self.state.piano.row_h * 3.0
                } else {
                    60.0
                };
                // An editor's bar scrolls at the scrolling speeds (`crate::scroll_speed`); the picker list keeps its step.
                let (dx, dy) = if shift || t == Scroll::PlPick {
                    (dx, dy)
                } else {
                    crate::scroll_speed::scaled(dx, dy)
                };
                self.scroll_set(t, self.scroll_get(t) - (dy + dx) * step);
                return scroll_win(t);
            }
        }
        // Piano roll (spec: ui/piano-roll.md §3a): Alt+wheel over the ruler zooms time; the keyboard takes the wheel
        // like the grid (scroll, Ctrl = time zoom); the keys zoom with Ctrl+middle-drag.
        // A time zoom by the wheel eases (`crate::smooth`): a notch during its ease zooms on from where it is going.
        if matches!(area, Some(Action::PianoRuler)) && self.alt {
            let g = self.piano_geom()?;
            let from = self.zoom_from(crate::smooth::TimeZoom::Piano);
            piano::zoom_time(&mut self.state, &g, x, from, dy + dx);
            return Some(Win::PianoRoll);
        }
        if matches!(area, Some(Action::PianoZoomFit)) {
            let g = self.piano_geom()?;
            let delta = dy + dx;
            if delta != 0.0 {
                let from = self.row_zoom_target(crate::smooth::TimeZoom::Piano);
                let target = from * piano::ROW_ZOOM_STEP.powf(delta);
                self.smooth_row_zoom(crate::smooth::TimeZoom::Piano, g.grid.cy(), target);
            }
            return Some(Win::PianoRoll);
        }
        if matches!(area, Some(Action::PlaylistZoomFit)) {
            let g = self
                .pl_grid
                .or_else(|| views::playlist::grid_of(&self.state))?;
            let delta = dy + dx;
            if delta != 0.0 {
                let from = self.row_zoom_target(crate::smooth::TimeZoom::Playlist);
                let target = from * piano::ROW_ZOOM_STEP.powf(delta);
                self.smooth_row_zoom(crate::smooth::TimeZoom::Playlist, g.cy(), target);
            }
            return Some(Win::Playlist);
        }
        if matches!(
            area,
            Some(
                Action::PianoGrid
                    | Action::PianoNote(_)
                    | Action::PianoKeys
                    | Action::PianoVelocity
            )
        ) {
            let g = self.piano_geom()?;
            if ctrl && shift {
                // FL Studio smooth vertical key zoom around the cursor Y.
                let delta = dy + dx;
                if delta != 0.0 {
                    let from = self.row_zoom_target(crate::smooth::TimeZoom::Piano);
                    let target = from * piano::ROW_ZOOM_STEP.powf(delta);
                    self.smooth_row_zoom(crate::smooth::TimeZoom::Piano, y, target);
                }
                return Some(Win::PianoRoll);
            }
            if ctrl {
                // Zoom time around the mouse.
                let from = self.zoom_from(crate::smooth::TimeZoom::Piano);
                piano::zoom_time(&mut self.state, &g, x, from, dy + dx);
                piano::clamp_scroll(&mut self.state, g.grid.h);
                return Some(Win::PianoRoll);
            }
            // FL Studio Alt+Wheel over a note (or grid): smoothly adjust active note lane (Velocity, Pan, etc.).
            if self.alt && matches!(area, Some(Action::PianoNote(_) | Action::PianoGrid)) {
                let lane = self.state.piano.lane;
                if !lane.is_channel() {
                    let notches = self.notches(area.as_ref(), dy + dx);
                    if notches != 0 {
                        let ch = piano::channel(&self.state);
                        let sel = self.state.piano.selection(self.state.pattern(), ch);
                        let targets: Vec<usize> = match area {
                            Some(Action::PianoNote(i)) => {
                                if sel.contains(&i) {
                                    sel
                                } else {
                                    vec![i]
                                }
                            }
                            _ => piano::targets(&self.state),
                        };
                        if !targets.is_empty() {
                            let step = match lane {
                                piano::Lane::Repeat => 1_i32,
                                piano::Lane::Cutoff
                                | piano::Lane::Resonance
                                | piano::Lane::FinePitch => 6,
                                _ => 4,
                            };
                            let max_v = lane.max() as i32;
                            piano::snapshot(&mut self.state.session);
                            let mut last_note = None;
                            {
                                let pat = piano::pattern_mut(&mut self.state.session);
                                for &idx in &targets {
                                    if let Some(n) = pat.notes.get_mut(idx) {
                                        let cur = i32::from(lane.get(n));
                                        let next = (cur + notches * step).clamp(0, max_v) as u8;
                                        lane.set(n, next);
                                        last_note = Some(*n);
                                    }
                                }
                            }
                            if let Some(n) = last_note {
                                self.state.piano.last_controls = Some(n);
                                let v = lane.get(&n);
                                let pct = (f32::from(v) / lane.scale() * 100.0).round() as i32;
                                self.hint = Cow::Owned(format!("{}: {}%", lane.name(), pct));
                            }
                            piano::finish_edit(&mut self.state);
                            self.state.session.dirty = true;
                            return Some(Win::PianoRoll);
                        }
                    }
                }
            }
            let row = self.state.piano.row_h;
            let p = &mut self.state.piano;
            if shift {
                p.scroll_x = (p.scroll_x - (dy + dx) * 120.0 / g.ppt).max(0.0);
            } else {
                let (dx, dy) = crate::scroll_speed::scaled(dx, dy);
                p.scroll_y -= dy * row * 3.0;
                p.scroll_x = (p.scroll_x - dx * 120.0 / g.ppt).max(0.0);
            }
            piano::clamp_scroll(&mut self.state, g.grid.h);
            return Some(Win::PianoRoll);
        }
        if let Some(Action::SamplerPitch(row)) = area {
            let n = self.notches(Some(&Action::SamplerPitch(row)), dy + dx);
            if n != 0
                && let Some(c) = self.state.session.project.channels.get(row)
            {
                let range = i32::from(c.misc.pitch_range.max(1)) * 100;
                let v = (c.pitch_cents + n * 100).clamp(-range, range);
                if v != c.pitch_cents {
                    self.channel_control(row, ChannelControl::Pitch, |c| c.pitch_cents = v);
                    self.invalidate();
                }
                self.hint = Cow::Owned(format!("Channel pitch: {v:+} cents"));
            }
            return None;
        }
        if let Some(Action::Knob(id)) = area {
            let n = self.notch(area.as_ref(), dy);
            if n == 0 {
                return None;
            }
            let mut v = self.state.knob(id);
            if id == crate::knobs::KnobId::MasterPitch {
                v = (v * 24.0).round() / 24.0; // wheel steps from the nearest semitone
            }
            let v = v + n as f32 * id.notch();
            if v.clamp(0.0, 1.0) != self.state.knob(id) {
                crate::history::knob(&mut self.state.session, id, true);
            }
            self.state.set_knob(id, v);
            self.record_knob(id);
            self.multilink_knob(id.target());
            self.hint = Cow::Owned(self.state.knob_text(id));
            return None;
        }
        // Shift+wheel over a mixer strip moves its track, as Move left / right (spec: ui/mixer.md §6.1).
        if shift && dy + dx != 0.0 {
            use crate::mixer::MHit;
            let track = match area {
                Some(
                    Action::Fader(t)
                    | Action::Mix(
                        MHit::Strip(t)
                        | MHit::Led(t)
                        | MHit::Solo(t)
                        | MHit::Arm(t)
                        | MHit::Latency(t),
                    ),
                ) => Some(t),
                _ => None,
            };
            if let Some(t) = track {
                let notches = self.notches(Some(&Action::Mix(MHit::Strip(t))), dy + dx);
                if notches != 0 {
                    crate::mixer::wheel_move(self, t, notches);
                }
                return Some(Win::Mixer);
            }
        }
        // The wheel over a mixer fader moves it, not the mixer's scroll (spec: ui/mixer.md §4).
        if let Some(Action::Fader(t)) = area
            && dy != 0.0
        {
            let n = self.notch(area.as_ref(), dy);
            if n == 0 {
                return None;
            }
            let s = &mut self.state;
            let v0 = crate::edit::mixer::track(&s.session, t).map(|m| m.volume.unwrap_or(0.8))?;
            let v = (v0 + f64::from(n) * views::mixer::FADER_NOTCH).clamp(0.0, 1.0);
            if v != v0 {
                // One step for a run of notches on the fader, as on a knob (none with Undo knob tweaks off).
                crate::history::knob(&mut s.session, crate::knobs::KnobId::MixVol(t), true);
                crate::mixer::track_ids(s);
                if let Some(track) = crate::edit::mixer::track(&s.session, t).map(|m| m.id.0) {
                    let mut c = crate::control::command::Command::set_track(track);
                    if let crate::control::command::Command::SetTrack { volume, .. } = &mut c {
                        *volume = Some(v);
                    }
                    if let Err(e) = crate::control_ui::run(s, vec![c]) {
                        s.message = Some(e);
                    }
                }
                s.session.dirty = true;
                self.record_control(&Action::Fader(t));
            }
            self.hint = Cow::Owned(crate::mixer::level_text("Volume", v));
            return None;
        }
        // Over a filled mixer slot (without Shift), the wheel moves the effect up or down the chain (spec: ui/mixer.md
        // §7). Over empty slots, background, '+', LED, or with Shift, the wheel scrolls the effect slot list vertically.
        if let Some(Action::Mix(crate::mixer::MHit::SlotName(k) | crate::mixer::MHit::SlotArrow(k))) =
            area
            && dy + dx != 0.0
        {
            let t = self.state.selected_mixer;
            let active_grab = self
                .state
                .mixer
                .wheel_grab
                .is_some_and(|(gt, _, m)| gt == t && m == (x, y));
            let filled = crate::edit::mixer::slot_name(&self.state.session, t, k).is_some();
            if !shift && (filled || active_grab) {
                let notches = self.notches(area.as_ref(), dy + dx);
                if notches != 0 {
                    crate::mixer::slot_wheel(self, k, notches);
                }
                return None;
            }
            let (_, sy) = crate::scroll_speed::scaled(dx, dy);
            let step = self
                .bar(Scroll::MixerSlots)
                .map_or(33.0, |b| (b.view / 10.0).max(16.0));
            self.scroll_set(
                Scroll::MixerSlots,
                self.scroll_get(Scroll::MixerSlots) - sy * step,
            );
            return Some(Win::Mixer);
        }
        if matches!(
            area,
            Some(Action::Mix(
                crate::mixer::MHit::SlotsArea
                    | crate::mixer::MHit::AddSlot
                    | crate::mixer::MHit::SlotLed(_)
            ))
        ) && dy + dx != 0.0
        {
            let (_, sy) = crate::scroll_speed::scaled(dx, dy);
            let step = self
                .bar(Scroll::MixerSlots)
                .map_or(33.0, |b| (b.view / 10.0).max(16.0));
            self.scroll_set(
                Scroll::MixerSlots,
                self.scroll_get(Scroll::MixerSlots) - sy * step,
            );
            return Some(Win::Mixer);
        }
        // Channel rack value boxes (spec: ui/channel-rack.md §7, §12, §15): one per notch.
        let moves = shift && matches!(area, Some(Action::ChannelSelect(_)));
        let steps = moves
            || matches!(
                area,
                Some(
                    Action::RackMixer(_)
                        | Action::SamplerRoute(_)
                        | Action::RackLen
                        | Action::RackLoopBox(_)
                )
            );
        let n = if steps {
            self.notches(area.as_ref(), dy + dx)
        } else {
            0
        };
        if steps && n == 0 {
            return None;
        }
        let d = n.signum();
        match area {
            Some(Action::RackMixer(i) | Action::SamplerRoute(i)) => {
                let max = crate::mixer::max_insert(&self.state.session.project);
                if let Some(now) = self
                    .state
                    .session
                    .project
                    .channels
                    .get(i)
                    .map(|c| c.mixer_track)
                {
                    let v = (i32::from(now) + d).clamp(0, i32::from(max)) as u16;
                    self.channel_control(i, ChannelControl::Track, |c| c.mixer_track = v);
                    self.hint = Cow::Owned(format!(
                        "Target mixer track: {}",
                        views::rack::insert_name(v)
                    ));
                    self.state.session.dirty = true;
                }
                return None;
            }
            Some(Action::RackLen) => {
                let v = (crate::edit::rack::len_value(&self.state.session) as i32 + d)
                    .clamp(0, crate::edit::rack::max_steps(&self.state.session) as i32)
                    as u32;
                crate::rack::set_length(&mut self.state, (v > 0).then_some(v));
                return None;
            }
            Some(Action::RackLoopBox(i)) => {
                let v = crate::edit::rack::loop_box_value(&self.state.session, i) + d;
                crate::rack::loop_box(&mut self.state, i, v, false);
                return None;
            }
            // Shift+wheel over a channel's name button moves the channel (spec: ui/channel-rack.md §13).
            Some(Action::ChannelSelect(i)) if moves => {
                crate::rack::wheel_move(self, i, n);
                return None;
            }
            _ => {}
        }
        let rack_area = self
            .top_hit(x, y)
            .is_some_and(|h| h.win == Some(Win::ChannelRack));
        if rack_area {
            let (rx, ry) = if shift {
                (dy + dx, 0.0)
            } else {
                crate::scroll_speed::scaled(dx, dy)
            };
            self.scroll_set(
                Scroll::RackY,
                self.scroll_get(Scroll::RackY) - ry * views::rack::ROW_H,
            );
            self.scroll_set(
                Scroll::RackX,
                self.scroll_get(Scroll::RackX) - rx * 4.0 * views::rack::STEP_W,
            );
            return Some(Win::ChannelRack);
        }
        let alt = self.alt;
        let pl_grid = self.pl_grid;
        let zoom_from = self.zoom_from(crate::smooth::TimeZoom::Playlist);
        let pl_picker_area = matches!(
            area,
            Some(
                Action::PlPick(_)
                    | Action::PlPickList
                    | Action::PlPickTab(_)
                    | Action::PlPickAdd
                    | Action::Scrollbar(Scroll::PlPick)
            )
        );
        let pl_win_bg = self
            .top_hit(x, y)
            .is_some_and(|h| h.win == Some(Win::Playlist));
        let pl_area = matches!(
            area,
            Some(
                Action::PlaylistArea
                    | Action::PlRuler
                    | Action::PlMarkers
                    | Action::PlHeader(_)
                    | Action::PlLed(_)
                    | Action::PlGroupArrow(_)
            )
        ) || pl_picker_area;
        let s = &mut self.state;
        let (dx, dy) = if shift { (dy, dx) } else { (dx, dy) };
        // What the playlist and the mixer scroll by (`crate::scroll_speed`); zooms take the wheel's own steps.
        let (sx, sy) = if shift {
            (dx, dy)
        } else {
            crate::scroll_speed::scaled(dx, dy)
        };
        let row_h = s.playlist.row_h;
        match area {
            Some(Action::Fader(_) | Action::Mix(_) | Action::MixerArea) => {
                s.mixer_scroll = (s.mixer_scroll - (sy + sx) * 44.0).max(0.0);
                Some(Win::Mixer)
            }
            // Alt+wheel anywhere in the playlist: track height (spec: ui/playlist.md §3, §6), at once (only the time
            // zoom eases, `crate::smooth`).
            // A wheel reporting fractions of a notch (a high-resolution wheel or a touchpad, as Linux often sends them)
            // adds them up to whole notches: each report rounded on its own lost a step under half a notch and made a
            // whole one of half (issue #411).
            _ if pl_area && alt => {
                let grid = pl_grid.unwrap_or(Rect::new(481.0, 150.0, 1400.0, 800.0));
                if self.row_notch * (dy + dx) < 0.0 {
                    self.row_notch = 0.0;
                }
                self.row_notch += dy + dx;
                let notches = self.row_notch.trunc();
                self.row_notch -= notches;
                crate::playlist::zoom_rows(s, grid, y, notches);
                Some(Win::Playlist)
            }
            // Ctrl+wheel anywhere in the playlist, the plain wheel over the ruler: time zoom around the mouse (§3). It
            // eases (`crate::smooth`): a notch during its ease zooms on from where it is going.
            _ if pl_area
                && (ctrl
                    || (!shift && matches!(area, Some(Action::PlRuler | Action::PlMarkers)))) =>
            {
                let gx = self.pl_grid.map_or(481.0, |g| g.x);
                let bar = (s.playlist_scroll.0 + x - gx) / s.playlist_bar_w;
                s.playlist_bar_w = (zoom_from * 1.25f32.powf(dy + dx))
                    .clamp(crate::playlist::MIN_BAR_W, crate::playlist::MAX_BAR_W);
                s.playlist_scroll.0 = (bar * s.playlist_bar_w - (x - gx)).max(0.0);
                Some(Win::Playlist)
            }
            // Shift+wheel over the track headers moves the selected track (spec: ui/playlist.md §6).
            Some(Action::PlHeader(_) | Action::PlLed(_) | Action::PlGroupArrow(_)) if shift => {
                let d = if dx + dy > 0.0 { -1 } else { 1 };
                crate::edit::playlist::snapshot(&mut s.session);
                crate::playlist::shift_tracks(s, d);
                None
            }
            Some(Action::PlHeader(_) | Action::PlLed(_) | Action::PlGroupArrow(_)) => {
                s.playlist_scroll.1 = (s.playlist_scroll.1 - sy * row_h).max(0.0);
                Some(Win::Playlist)
            }
            _ if matches!(area, Some(Action::PlaylistArea)) || pl_picker_area || pl_win_bg => {
                s.playlist_scroll.0 = (s.playlist_scroll.0 - sx * 60.0).max(0.0);
                s.playlist_scroll.1 = (s.playlist_scroll.1 - sy * row_h).max(0.0);
                Some(Win::Playlist)
            }
            _ => None,
        }
    }
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl App {
    /// Plain buttons, switches and menu entries act on the release over the same control instead of on the press, like
    /// the system's own (owner, 2026-10-15 for the window buttons, 2026-10-18 for the rest: acting on the press made
    /// accidental clicks easy). The press arms one; moving off it before releasing lets it go. What a press starts stays
    /// on the press: drags (knobs, faders, sliders, value boxes, scroll bars, grids, steps, window title bars), menu and
    /// list openers, list rows, text fields, scroll bar arrows and the tempo tapper's pad.
    pub(in crate::app) fn acts_on_release(&self, a: &Action) -> bool {
        use crate::dialog::DHit;
        use crate::mixer::MHit;
        use crate::project_forms::FHit;
        use crate::views::settings::{Plug, SAct};
        match a {
            Action::BrowserConfigure => true,
            Action::Settings(sa) => matches!(
                sa,
                SAct::Close
                    | SAct::Tab(_)
                    | SAct::Check(_)
                    | SAct::Group(_)
                    | SAct::Button(_)
                    | SAct::Preset(_)
                    | SAct::FolderPick(_)
                    | SAct::Plug(
                        Plug::Folder(_)
                            | Plug::Remove(_)
                            | Plug::Prefer(_)
                            | Plug::Sort(_)
                            | Plug::Row(_)
                            | Plug::Star(_)
                            | Plug::Show(_)
                            | Plug::Filter(_)
                            | Plug::CancelScan
                            | Plug::Install
                            | Plug::RescanOne
                            | Plug::ToggleQuarantine
                            | Plug::RemoveSelected
                    )
            ),
            // A filled effect slot's name opens its window; an empty one's opens the effect menu.
            Action::Mix(MHit::SlotName(i)) => {
                crate::edit::mixer::slot_name(&self.state.session, self.state.selected_mixer, *i)
                    .is_some()
            }
            Action::Mix(h) => matches!(
                h,
                MHit::Led(_)
                    | MHit::Solo(_)
                    | MHit::Route(_)
                    | MHit::RoutingMenu(_)
                    | MHit::Unroute(_)
                    | MHit::Add
                    | MHit::AddAfter
                    | MHit::AddSlot
                    | MHit::SlotLed(_)
            ),
            Action::Dlg(h) => matches!(
                h,
                DHit::Close
                    | DHit::Button(_)
                    | DHit::Remember
                    | DHit::Back
                    | DHit::Up
                    | DHit::NewFolder
                    | DHit::Place(_)
                    | DHit::Header(_)
                    | DHit::FilterItem(_)
                    | DHit::Accept
                    | DHit::Cancel
                    | DHit::ShortcutChoice(_)
                    | DHit::ResetAll
                    | DHit::Apply
                    | DHit::Form(
                        FHit::Check(_)
                            | FHit::Main
                            | FHit::Skip
                            | FHit::Auto
                            | FHit::Folder
                            | FHit::Item(_)
                            | FHit::Fold
                    )
            ),
            Action::Perf(p) => matches!(
                p,
                crate::perf::PerfAct::Sort(_)
                    | crate::perf::PerfAct::ResetOnTransport
                    | crate::perf::PerfAct::Freeze
            ),
            Action::PluginInstall(_)
            | Action::NotifyDismiss(_)
            | Action::NotifyOpenUpdate(_)
            | Action::NotifyToggleDetails(_) => true,
            Action::Palette(p) => !matches!(
                p,
                crate::plugin_palette::PalAct::Search | crate::plugin_palette::PalAct::List
            ),
            Action::CmdPalette(p) => !matches!(p, crate::command_palette::PalCmd::Query),
            Action::Tapper(t) => *t == crate::tapper::TapAct::Apply,
            Action::Touch(t) => !matches!(t, crate::touch::TouchAct::Note(_)),
            Action::Events(a) => matches!(a, crate::events::EvAct::Tool(_)),
            Action::CableDebug(d) => !matches!(d, crate::cable::DebugAct::Param(_)),
            Action::TypeIn(t) => !matches!(t, crate::typein::TiAct::Field),
            Action::Pat(h) => {
                use crate::patterns::Hit;
                matches!(
                    h,
                    Hit::Accept
                        | Hit::Cancel
                        | Hit::Suggest(..)
                        | Hit::Swatch(_)
                        | Hit::CustomColor
                        | Hit::ConfirmOk
                        | Hit::ConfirmCancel
                        | Hit::ConfirmRemember
                )
            }
            Action::RackFill(h) => !matches!(h, crate::rack::FillHit::Inside),
            Action::Bar(h) => matches!(
                h,
                crate::toolbar::BarHit::Rows(_) | crate::toolbar::BarHit::Done
            ),
            _ => matches!(
                a,
                Action::Placeholder(_)
                    | Action::Typing
                    | Action::Metronome
                    | Action::AutoScroll
                    | Action::EnableGroups
                    | Action::StepEdit
                    | Action::Clock
                    | Action::GlobalSnapToggle
                    | Action::PlaylistTempoGrid
                    | Action::Monitor
                    | Action::MonReset
                    | Action::MonSave
                    | Action::MonClose
                    | Action::Minimize
                    | Action::Maximize
                    | Action::Close
                    | Action::Play
                    | Action::Stop
                    | Action::PatSong(_)
                    | Action::MenuItem(..)
                    | Action::ToggleWin(_)
                    | Action::PatternAdd
                    | Action::ChannelSelect(_)
                    | Action::ChannelEnable(_)
                    | Action::RackRollView
                    | Action::RackRoll(_)
                    | Action::CloseWin(_)
                    | Action::MinWin(_)
                    | Action::MaxWin(_)
                    | Action::BrowserTab(_)
                    | Action::BrowserCollapse
                    | Action::BrowserReread
                    | Action::PianoUndo
                    | Action::PianoTool(_)
                    | Action::PianoLanePick(_)
                    | Action::PlLed(_)
                    | Action::PlGroupArrow(_)
                    | Action::PlStretch
                    | Action::PlPickTab(_)
                    | Action::PlPickAdd
                    | Action::PlPopup(_)
                    | Action::RackSpeaker
                    | Action::RackLoop
                    | Action::RackGraph
                    | Action::RackGraphTab(_)
                    | Action::SongInfo
            ),
        }
    }

    pub fn mouse_down(&mut self) {
        if self.state.surface.is_none()
            && self
                .project_save_cancel_rect()
                .is_some_and(|r| r.contains(self.mouse.0, self.mouse.1))
            && self.cancel_project_save()
        {
            return;
        }
        // The popups and boxes this press opens go on the surface it was made on (a detached window's, `on_surface`).
        self.state.overlay_on = self.state.surface;
        self.hold = None;
        let (x, y) = self.mouse;
        let action = self.top_hit(x, y).map(|h| h.action.clone());
        if matches!(action, Some(Action::DockDivider(_))) {
            if let Some(rect) = self.top_hit(x, y).map(|h| h.rect) {
                self.damage_rect(rect.outset(2.0));
            }
        } else {
            self.invalidate();
        }
        if !matches!(
            action,
            Some(Action::Settings(views::settings::SAct::ResolveBinding(_)))
        ) {
            self.state.settings.bindings.pending = None;
        }
        self.state.settings.bindings.recording = None;
        if self.state.playlist.edit.as_ref().is_some_and(|e| {
            !matches!(e.target, crate::playlist::EditTarget::TypeIn(..))
                && e.field_rect().contains(x, y)
        }) {
            return;
        }
        // A press stops the views easing where they are drawn; a scroll bar's arrow steps on from where its ease is
        // going (`crate::smooth`).
        if !matches!(action, Some(Action::ScrollStep(..))) {
            self.smooth.stop();
        }
        // Any press takes the Song info box away at once; one outside it goes on to what it is over.
        if action != Some(Action::SongInfo) {
            self.close_song_info();
        }
        self.pressed = action.clone();
        self.armed = None;
        self.armed_right = None;
        if let Some(
            a @ (Action::NotifyDismiss(_)
            | Action::NotifyToggleDetails(_)
            | Action::NotifyOpenUpdate(_)),
        ) = action
        {
            self.armed = Some(a);
            return;
        }
        if self.state.plugin_install.as_ref().is_some_and(|st| st.open) && !self.modal_open() {
            if let Some(a) = action
                && matches!(
                    a,
                    Action::PluginInstall(_)
                        | Action::Scrollbar(
                            Scroll::PluginInstallLogs | Scroll::PluginInstallCandidates
                        )
                )
            {
                if self.acts_on_release(&a) {
                    self.armed = Some(a);
                } else {
                    self.act(a);
                }
            }
            return;
        }
        // A dialog takes every click (spec: ui/dialogs.md §3).
        if self.modal_open() {
            // The time signature dialog's value list (the app's popup) takes its own; a click anywhere else closes it.
            if crate::timesig::list_open(&self.state).is_some() {
                match action {
                    Some(a @ (Action::PlPopup(_) | Action::PlPopupSub(_))) => {
                        self.act(a);
                    }
                    _ => self.state.playlist.popup = None,
                }
                return;
            }
            if let Some(Action::Dlg(h)) = action {
                if self.acts_on_release(&Action::Dlg(h)) {
                    self.armed = Some(Action::Dlg(h));
                } else {
                    self.dialog_click(h);
                }
            }
            return;
        }
        // So is the Remote control settings box; a press on one of its value boxes starts a vertical drag of it.
        if crate::remote_ui::is_open(&self.state) {
            if let Some(Action::Remote(r)) = action {
                if r.is_value() {
                    self.drag = Some(Drag::LinkBox {
                        part: r,
                        y0: self.mouse.1,
                        steps: 0,
                    });
                } else {
                    self.link_box_act(r);
                }
            }
            return;
        }
        // The value box is modal: only its own parts take clicks (spec: ui/type-in-value.md §1).
        if crate::typein_ui::is_open(&self.state) {
            if let Some(a @ Action::TypeIn(_)) = action {
                if self.acts_on_release(&a) {
                    self.armed = Some(a);
                } else {
                    self.act(a);
                }
            }
            return;
        }
        if action == Some(Action::PlToolMenu)
            && self
                .state
                .playlist
                .popup
                .as_ref()
                .is_some_and(|p| p.is_tool_menu())
        {
            self.state.playlist.popup = None;
            return;
        }
        // Playlist popup menus close on any click outside them (their scroll bars are in them); a click elsewhere
        // accepts an open text box.
        if self.state.playlist.popup.is_some()
            && !matches!(
                action,
                Some(
                    Action::PlPopup(_)
                        | Action::PlPopupSub(_)
                        | Action::Scrollbar(Scroll::Popup | Scroll::PopupSub)
                )
            )
        {
            self.state.playlist.popup = None;
            // A dropdown's submenu: the click goes on to the dropdown (below), but one on the submenu's own ▸ entry only
            // closes it.
            match self.state.menu_sub.take() {
                Some(i)
                    if self.state.menu_open.is_some()
                        && !matches!(action, Some(Action::MenuSub(_, j)) if j == i) => {}
                _ => return,
            }
        }
        // The pattern name box / delete confirmation are modal: a click outside accepts the box.
        if (self.state.pat_ui.name_box.is_some() || self.state.pat_ui.confirm)
            && !matches!(action, Some(Action::Pat(_)))
        {
            if self.state.pat_ui.name_box.is_some() {
                crate::patterns::accept(&mut self.state);
            }
            return;
        }
        if let Some(Action::Pat(
            h @ (crate::patterns::Hit::ColorSv | crate::patterns::Hit::ColorHue),
        )) = action
        {
            if let Some(r) = self.top_hit(x, y).map(|hit| hit.rect) {
                let hue = h == crate::patterns::Hit::ColorHue;
                crate::patterns::drag_color(&mut self.state, r, x, y, hue);
                self.drag = Some(if hue {
                    Drag::ColorHue(r)
                } else {
                    Drag::ColorSv(r)
                });
            }
            return;
        }
        // The Advanced fill dialog is modal (spec: ui/channel-rack.md §22).
        if self.state.rack.fill.is_some() && !matches!(action, Some(Action::RackFill(_))) {
            return;
        }
        if self.state.playlist.edit.is_some() && !matches!(action, Some(Action::TypeIn(_))) {
            crate::playlist::commit_edit(&mut self.state);
        }
        // Blur inline search/edit boxes unless that exact control was clicked.
        crate::focus::blur_inline_text_inputs_except(self, action.as_ref());
        if self.state.lane_menu && !matches!(action, Some(Action::PianoLanePick(_))) {
            self.state.lane_menu = false;
            return;
        }
        // Any click outside an open menu closes it. VIEW's window entries are window toggles: one clicked in the menu
        // closes the menu and toggles its window. Its open submenu takes its own clicks.
        if self.state.menu_open.is_some()
            && !matches!(
                action,
                Some(
                    Action::MenuItem(..)
                        | Action::MenuSub(..)
                        | Action::Menu(_)
                        | Action::PlPopup(_)
                        | Action::PlPopupSub(_)
                        | Action::Scrollbar(Scroll::Popup | Scroll::PopupSub)
                )
            )
        {
            self.state.menu_open = None;
            if !(matches!(action, Some(Action::ToggleWin(_)))
                && self.overlays.iter().any(|r| r.contains(x, y)))
            {
                return;
            }
        }
        // A button that acts on its release brings its window to the front then too: raised at the press, the window
        // showed in front of what the button was about to change for as long as the button was held (the channel
        // name button over an open plugin window hid it only after the rack had come over it).
        if action.as_ref().is_some_and(|a| self.acts_on_release(a)) {
            self.raise_at = Some((x, y));
        } else {
            self.raise_at = None;
            self.raise_under_mouse();
        }
        if let Some(a) = action {
            if let Action::PlPick(source) = &a {
                self.picker_transfer(*source);
                return;
            }
            if let Action::ChannelSelect(row) = a
                && !self.shift
                && !self.ctrl
                && !self.alt
            {
                self.state.rack.select_only(row);
                self.focus_channel(row);
                self.drag = Some(Drag::RackChannel {
                    from: row,
                    start: self.mouse,
                    started: false,
                });
                return;
            }
            if self.acts_on_release(&a) {
                self.armed = Some(a);
            } else {
                self.act(a);
            }
        }
        self.rack_pending();
    }

    /// Press on a scroll bar. Left: a press on an end of a horizontal thumb that zooms drags that end; a press
    /// off the thumb first centres the thumb on the mouse, then dragging scrolls. Right: the cursor is held; on a horizontal bar sideways scrolls and up/down zooms,
    /// on a vertical bar up/down scrolls and sideways resizes the rows (spec: ui/scroll-bars.md).
    pub(in crate::app) fn scrollbar_press(&mut self, t: Scroll, right: bool) {
        let Some(b) = self.bar(t) else { return };
        let (x, y) = self.mouse;
        let along = if b.vertical {
            y - b.track.y
        } else {
            x - b.track.x
        };
        let pos = self.scroll_get(t);
        let thumb0 = b.thumb_at(pos);
        if let (false, Some(end), Some(z)) = (right, b.edge_at(pos, along), self.zoom_get(t)) {
            let (units, start, stop) = ((b.max + b.view) / z, pos / z, (pos + b.view) / z);
            let (fixed, moved) = if end { (start, stop) } else { (stop, start) };
            // Measured from the end's time rather than the drawn thumb, so the press itself does not zoom.
            let grab = along - moved / units * b.len();
            if t == Scroll::PianoX {
                self.state.piano.bar_span =
                    Some(units * f32::from(self.state.session.project.ppq.max(4)));
            }
            self.drag = Some(Drag::BarEdge {
                t,
                right: end,
                fixed,
                units,
                grab,
            });
            return self.invalidate();
        }
        if !right && (along < thumb0 || along > thumb0 + b.thumb) {
            self.scroll_set(t, (along - b.thumb / 2.0) * b.ratio());
        }
        let p0 = self.scroll_get(t);
        self.drag = Some(if right && b.vertical {
            Drag::BarRows {
                t,
                last: (x, y),
                row: self.rows_get(t),
            }
        } else if right {
            let z0 = self.zoom_get(t).unwrap_or(1.0);
            Drag::BarZoom {
                t,
                m0: (x, y),
                p0,
                ratio: b.ratio(),
                z0,
                center: p0 + b.view / 2.0,
                view: b.view,
            }
        } else {
            Drag::Scroll {
                m0: (x, y),
                axes: vec![(t, b.vertical, p0, b.ratio())],
            }
        });
        self.invalidate();
    }

    /// Middle button: grab-scroll the Piano roll and Playlist (FL manual: middle-drag scrolls
    /// both directions).
    pub fn mouse_down_middle(&mut self) {
        self.state.settings.bindings.recording = None;
        self.state.settings.bindings.pending = None;
        // The popups and boxes this press opens go on the surface it was made on (a detached window's, `on_surface`).
        self.state.overlay_on = self.state.surface;
        self.close_song_info();
        if crate::typein_ui::is_open(&self.state)
            || crate::remote_ui::is_open(&self.state)
            || self.modal_open()
        {
            return;
        }
        self.smooth.stop();
        self.raise_under_mouse();
        let (x, y) = self.mouse;
        let action = self.top_hit(x, y).map(|h| h.action.clone());
        if let Some(Action::InlinePlugin(row)) = action {
            return self.inline_input(
                row,
                InlineInput::Down(haze_sampler::editor::Btn::Middle, false),
            );
        }
        if let Some(Action::Mix(h)) = action
            && crate::mixer::middle(self, h)
        {
            return self.invalidate();
        }
        if let Some(Action::BrowserRow(i)) = action
            && self.browser_row_middle(i)
        {
            return;
        }
        // Knobs, faders and sliders go back to their default (spec: ui/knobs.md "Owner decisions").
        if let Some(c) = action.as_ref().and_then(crate::knobs::Control::of) {
            return self.reset_control(c);
        }
        if self.ctrl
            && matches!(
                action,
                Some(Action::PianoGrid | Action::PianoNote(_) | Action::PianoKeys)
            )
        {
            let row0 = self.row_zoom_target(crate::smooth::TimeZoom::Piano);
            self.drag = Some(Drag::PianoRowZoom {
                y0: y,
                row0,
                anchor_y: y,
            });
            return;
        }
        let targets: &[Scroll] = match action {
            Some(Action::PianoGrid | Action::PianoNote(_)) => &[Scroll::PianoX, Scroll::PianoY],
            Some(Action::PianoKeys) => &[Scroll::PianoY],
            Some(Action::PianoVelocity) => &[Scroll::PianoX],
            Some(Action::PlaylistArea) => &[Scroll::PlaylistX, Scroll::PlaylistY],
            _ => return,
        };
        let axes = targets
            .iter()
            .map(|&t| {
                (
                    t,
                    matches!(t, Scroll::PianoY | Scroll::PlaylistY),
                    self.scroll_get(t),
                    -1.0,
                )
            })
            .collect();
        self.drag = Some(Drag::Scroll { m0: (x, y), axes });
    }

    /// Right button: delete notes in the piano roll (spec: ui/piano-roll.md §8); right-drag on
    /// a scroll bar scrolls.
    pub fn mouse_down_right(&mut self) {
        self.state.settings.bindings.recording = None;
        self.state.settings.bindings.pending = None;
        self.right_down = true;
        // The popups and boxes this press opens go on the surface it was made on (a detached window's, `on_surface`).
        self.state.overlay_on = self.state.surface;
        self.close_song_info();
        if crate::typein_ui::is_open(&self.state)
            || crate::remote_ui::is_open(&self.state)
            || self.modal_open()
        {
            return;
        }
        self.smooth.stop();
        let (x, y) = self.mouse;
        let action = self.top_hit(x, y).map(|h| h.action.clone());
        if self.state.playlist.edit.as_ref().is_some_and(|e| {
            !matches!(e.target, crate::playlist::EditTarget::TypeIn(..))
                && e.field_rect().contains(x, y)
        }) {
            return;
        }
        if let Some(Action::InlinePlugin(row)) = action {
            return self.inline_input(
                row,
                InlineInput::Down(haze_sampler::editor::Btn::Right, false),
            );
        }
        if self.state.menu_open.is_some() {
            self.state.menu_open = None;
            // With its submenu.
            if self.state.menu_sub.take().is_some() {
                self.state.playlist.popup = None;
            }
            self.invalidate();
            return;
        }
        if self.state.pat_ui.name_box.is_some() || self.state.pat_ui.confirm {
            return;
        }
        // Pattern selector (spec: ui/pattern-menu.md §1): box = menu at the mouse, "+" = find next empty.
        match &action {
            Some(Action::Settings(views::settings::SAct::Preset(i))) => {
                return self.theme_menu(*i, x, y);
            }
            // The settings window's sliders and theme knobs: their default is all the menu offers.
            Some(
                a @ Action::Settings(
                    views::settings::SAct::Slider(..) | views::settings::SAct::ThemeKnob(_),
                ),
            ) => {
                if let Some(c) = crate::knobs::Control::of(a) {
                    self.state.playlist.popup = Some(crate::knobs::reset_menu(c, x, y));
                }
                return self.invalidate();
            }
            // Settings > Appearance smooth-tuning table: right-click resets that parameter to default live.
            Some(Action::Settings(
                views::settings::SAct::MotionSlider(idx, ..)
                | views::settings::SAct::MotionEdit(idx),
            )) => {
                if let Some(p) = crate::motion::TUNING_PARAMS.get(*idx) {
                    let v = crate::motion::tuning_set(*idx, p.default);
                    self.state.settings.motion_edit = None;
                    let msg = format!(
                        "{}: reset to {}",
                        p.label,
                        crate::motion::tuning_format(*idx, v)
                    );
                    self.state.settings.feedback = Some(msg.clone());
                    self.hint = Cow::Owned(msg);
                    self.invalidate();
                }
                return;
            }
            // Settings > MIDI's Port and offset boxes: right-click resets (spec: ui/midi-settings.md §1).
            Some(Action::Settings(views::settings::SAct::Midi(m))) if m.is_value() => {
                return self.midi_page_reset(*m);
            }
            Some(Action::PatternNext) => {
                self.state.pat_ui.menu_at = Some((x, y));
                self.state.menu_open = Some(views::menus::PROJECT_MENU);
                self.state.menu_sub = None;
                self.state.menu_sel = None;
                return self.invalidate();
            }
            Some(Action::PatternAdd) => {
                let at = views::band_rect(
                    &self.state,
                    Rect::new(
                        crate::patterns::PLUS_BOX_AT.0,
                        crate::patterns::PLUS_BOX_AT.1,
                        0.0,
                        0.0,
                    ),
                );
                crate::patterns::run(
                    &mut self.state,
                    crate::patterns::Cmd::FindNext,
                    (at.x, at.y),
                );
                return self.invalidate();
            }
            Some(Action::CpuPanel) => {
                self.cpu_menu(x, y);
                return self.invalidate();
            }
            Some(Action::Metronome) => {
                self.metronome_menu(x, y);
                return self.invalidate();
            }
            Some(Action::Record) => {
                self.record_menu(x, y);
                return self.invalidate();
            }
            Some(Action::RecOpt(o)) => {
                self.record_option_menu(*o, x, y);
                return self.invalidate();
            }
            // The Limit dialog's keys take the right button too (spec: ui/piano-limit.md §1).
            Some(Action::PianoDlg(crate::piano_dlg::Act::Keys)) => {
                return self.piano_dlg_act(crate::piano_dlg::Act::Keys);
            }
            // The event editor's right button draws a line (spec: ui/event-editor.md §3).
            Some(Action::Events(crate::events::EvAct::Graph)) => {
                return self.events_press(true, false);
            }
            Some(Action::PianoTarget) => {
                // spec: ui/piano-target-channel.md §4
                let row = self.state.selected_channel;
                if row < self.state.session.project.channels.len() {
                    self.state.playlist.popup = None;
                    self.toggle_channel_window(row);
                }
                return self.invalidate();
            }
            Some(Action::PianoScaleSnap) => {
                self.state.playlist.popup =
                    Some(crate::piano_tools::scale_snap_menu(&self.state, x, y));
                return self.invalidate();
            }
            Some(Action::PianoSnapMenu | Action::GlobalSnap) => {
                // spec: ui/piano-snap.md §7, ui/global-snap.md §4
                self.state.playlist.popup = Some(crate::piano_snap::lengths_menu(x, y));
                return self.invalidate();
            }
            Some(Action::AutoScroll) => {
                self.autoscroll_menu(x, y);
                return self.invalidate();
            }
            Some(Action::SongPos) => return self.song_pos_jump(),
            Some(Action::Clock) => {
                self.state.playlist.popup = Some(views::menus::clock_popup(&self.state, x, y));
                return self.invalidate();
            }
            // The Toolbars menu: on the hint panel and on bare toolbar background (spec: ui/toolbar-menu.md §1).
            Some(
                Action::DragWindow
                | Action::Bar(crate::toolbar::BarHit::Item(..) | crate::toolbar::BarHit::Grip(_)),
            ) => {
                self.state.bar.user = crate::toolbar::user_presets();
                self.state.playlist.popup = Some(views::menus::hint_popup(&self.state, x, y));
                return self.invalidate();
            }
            // Toolbar buttons with a right-click action: armed here, run on the release (spec: ui/toolbar-buttons.md §2).
            Some(a) if toolbar_right(a).is_some() => {
                self.state.playlist.popup = None;
                self.armed_right = toolbar_right(a).map(|run| (a.clone(), run));
                return self.invalidate();
            }
            Some(Action::BrowserRow(i))
                if (self.params_browser_right(*i, x, y) || self.browser_row_menu(*i, x, y)) =>
            {
                return;
            }
            _ => {}
        }
        if self.state.playlist.popup.is_some()
            && !matches!(action, Some(Action::PlPopup(_) | Action::PlPopupSub(_)))
        {
            self.state.playlist.popup = None;
            self.invalidate();
            if !matches!(action, Some(Action::PlaylistArea)) {
                return;
            }
        }
        if self.state.playlist.edit.is_some() {
            crate::playlist::commit_edit(&mut self.state);
        }
        self.raise_under_mouse();
        if let Some(Action::Scrollbar(t)) = action {
            return self.scrollbar_press(t, true);
        }
        if let Some(a) = action.as_ref()
            && (self.rack_right(a) || self.container_right(a))
        {
            return self.invalidate();
        }
        if let Some(Action::Mix(h)) = action
            && crate::mixer::right(self, h)
        {
            return self.invalidate();
        }
        // The tempo display (spec: ui/tempo-menu.md).
        if action == Some(Action::Tempo) {
            let auto = self.automation_target(&Action::Tempo);
            self.state.playlist.popup = Some(crate::tempo_menu::menu(&self.state, auto, x, y));
            return self.invalidate();
        }
        // Knobs and faders: "Create automation clip" (spec: ui/playlist.md §8) and "Enter value..." (spec:
        // ui/type-in-value.md §8).
        if let Some(a) = action.as_ref() {
            let typein = match *a {
                Action::Knob(k) => Some(crate::typein::Target::Knob(k)),
                Action::Fader(t) => Some(crate::typein::Target::Fader(t)),
                _ => None,
            };
            let auto = self.automation_target(a);
            if auto.is_some() || typein.is_some() {
                self.state.playlist.popup =
                    Some(crate::playlist::knob_menu(&self.state, auto, typein, x, y));
                return self.invalidate();
            }
            if self.playlist_act(a, true) {
                return;
            }
        }
        // Right-click the monitor: open the debug panel; on a debug slider: back to its default.
        // Monitor debug panel (views/mondebug.rs) parked 2026-10-09: its values are now the defaults. Uncomment to tune again.
        // if action == Some(Action::Monitor) {
        //     self.state.monitor.debug = !self.state.monitor.debug;
        //     return self.invalidate();
        // }
        if let Some(Action::MonParam(i)) = action {
            let d = crate::monitor::PARAMS[i].default;
            self.state.monitor.cfg.set(i, d);
            return self.damage_rect(views::mondebug::PANEL);
        }
        if let Some(Action::CableDebug(crate::cable::DebugAct::Param(i))) = action {
            self.state
                .cables
                .get_mut()
                .set(i, crate::cable::PARAMS[i].default);
            self.damage_rect(views::cabledebug::PANEL);
            return self.damage_win(Win::Mixer);
        }
        if action == Some(Action::PianoRuler) {
            if let Some(g) = self.piano_geom() {
                let t = crate::piano_snap::place(&self.state, &g, g.tick_at(x), self.alt);
                self.state.piano.clear_selection();
                self.drag = Some(Drag::TimeSel { t0: t });
                self.damage_piano();
            }
            return;
        }
        if action == Some(Action::PianoVelocity) && self.state.piano.lane.is_channel() {
            piano::snapshot(&mut self.state.session);
            self.drag = Some(Drag::ControlErase { last_x: x });
            self.erase_control_points(x, x);
            return;
        }
        if let Some(a @ (Action::PianoNote(_) | Action::PianoGrid)) = action {
            // Select: same as the left button; Zoom: toggle zoomed out / last zoom; the other
            // tools delete while the right button is held (spec: ui/piano-roll.md §9). In any tool, Ctrl zooms to a box and
            // Alt plays what is under the mouse, as the Playback tool does (§8).
            if self.ctrl {
                self.drag = Some(Drag::ZoomBox { x0: x, y0: y });
                return;
            }
            if self.alt {
                if let Some(g) = self.piano_geom() {
                    let t = g.tick_at(x).max(0.0);
                    self.drag = Some(Drag::Scrub { tick: t });
                    self.scrub(t, t);
                    self.state.piano.overlay = Some(Overlay::Scrub(t));
                    self.damage_piano();
                }
                return;
            }
            if a == Action::PianoGrid && self.ghost_double(x, y) {
                return;
            }
            match self.state.piano.tool {
                Tool::Select => self.piano_click(&a),
                Tool::Zoom => self.zoom_toggle(),
                _ => {
                    piano::snapshot_as(&mut self.state.session, "Piano roll delete note");
                    self.drag = Some(Drag::NoteErase);
                    self.erase_at(x, y);
                }
            }
        }
    }

    pub fn mouse_up(&mut self) {
        self.hold = None;
        self.shift_clone = false;
        self.release();
        // An undo step whose press changed nothing goes (spec: ui/settings-choices.md "Undo history").
        crate::history::settle(&mut self.state.session);
    }

    pub(in crate::app) fn release(&mut self) {
        self.scrub_release();
        // A held nudge ends with the button (spec: ui/tempo-tapper.md §6).
        if crate::transport::nudge_flag().swap(0, std::sync::atomic::Ordering::Relaxed) != 0 {
            self.damage_win(Win::Tapper);
        }
        // The pressed button's window comes to the front, before the button acts (it may close the window).
        if let Some((x, y)) = self.raise_at.take() {
            self.raise_at_point(x, y);
        }
        // An armed button acts if the release is over it (`acts_on_release`).
        if let Some(a) = self.armed.take() {
            let (x, y) = self.mouse;
            if self.top_hit(x, y).is_some_and(|h| h.action == a) {
                self.act(a);
                self.rack_pending();
                self.invalidate();
            }
        }
        if let Some((hit, run)) = self.armed_right.take() {
            let (x, y) = self.mouse;
            if self.top_hit(x, y).is_some_and(|h| h.action == hit) {
                self.act(run);
                self.invalidate();
            }
        }
        let pressed = self.pressed.take();
        // A click without a drag did its work on the press (painted then): its release only lifts the pressed look.
        if self.drag.is_none() {
            let rect = pressed
                .as_ref()
                .and_then(|a| self.hits.iter().rev().find(|h| &h.action == a))
                .map(|h| h.rect);
            match (pressed, rect) {
                (None, _) => {}
                (Some(_), Some(r)) => self.damage_rect(r.outset(3.0)),
                (Some(_), None) => self.invalidate(),
            }
            self.hold_key(None, false);
            if self.state.piano.overlay.take().is_some() {
                self.damage_piano();
            }
            return;
        }
        if pressed.is_some()
            && !matches!(
                self.drag,
                Some(Drag::Panel { .. } | Drag::DockDivider { .. })
            )
        {
            self.invalidate();
        }
        self.hold_key(None, false);
        if matches!(self.drag, Some(Drag::Velocity { .. })) {
            self.state.session.dirty = true;
        }
        if let Some(Drag::Transfer { item, started, .. }) = self.drag.clone() {
            self.drag = None;
            if started
                && let views::browser::Item::Sample(path) = &item
                && self.hosted_drop_file(std::path::Path::new(path))
            {
                crate::browser_pick::release(&mut self.state, true);
                let on = self.state.drag_on.filter(|&w| self.state.is_detached(w));
                let target = self
                    .state
                    .drop_on
                    .map(|(_, r)| (r.cx(), r.cy()))
                    .or(Some(self.mouse));
                if let Some(ghost) = self.state.browser_drag.take() {
                    self.state
                        .motion
                        .get_mut()
                        .begin_drag_release(ghost, target, on, false);
                } else {
                    self.state.motion.get_mut().end_drag();
                }
                self.state.drag_on = None;
                self.state.drop_on = None;
                self.state.drop_status = Default::default();
                self.state.drop_track = None;
                self.mark_detached(on);
                return self.invalidate();
            }
            return self.browser_drop(item, started);
        }
        if let Some(Drag::RackChannel { from, started, .. }) =
            self.drag.take_if(|d| matches!(d, Drag::RackChannel { .. }))
        {
            self.state.drop_on = None;
            self.state.drop_status = Default::default();
            self.state.drop_track = None;
            if started {
                let (x, y) = self.mouse;
                if self.top_hit(x, y).and_then(|h| h.win) == Some(Win::ChannelRack)
                    && let Some(views::rack::insertion::Drop::Insert(pos)) =
                        views::rack::insertion::at(&self.state, x, y, false)
                    && let Some(e) = crate::rack::move_to(&mut self.state, from, pos)
                {
                    self.state.message = Some(e);
                }
            } else if self
                .top_hit(self.mouse.0, self.mouse.1)
                .is_some_and(|h| h.action == Action::ChannelSelect(from))
            {
                self.toggle_channel_window(from);
            }
            return self.invalidate();
        }
        if let Some(Drag::SlotCopy { track, slot }) = self.drag.clone() {
            self.drag = None;
            self.hint = std::borrow::Cow::Borrowed("");
            self.state.message = crate::mixer::slot_drag::drop_slot(self, track, slot);
            return self.invalidate();
        }
        if let Some(Drag::Pl(d)) = self.drag.clone() {
            self.drag = None;
            self.stop_playlist_drag_scroll();
            if let Some(g) = self.pl_grid {
                crate::playlist::drag_end(self, d, g);
            }
            return self.invalidate();
        }
        if let Some(Drag::InlinePlugin { row, .. }) = self.drag.clone() {
            self.drag = None;
            self.inline_input(row, InlineInput::Up(haze_sampler::editor::Btn::Left));
            return self.invalidate();
        }
        if let Some(Drag::Panel {
            win,
            start,
            original,
        }) = self.drag.take_if(|d| matches!(d, Drag::Panel { .. }))
        {
            self.finish_panel_drag(win, start, original);
            return;
        }
        if self
            .drag
            .take_if(|d| matches!(d, Drag::DockDivider { .. }))
            .is_some()
        {
            self.damage_layout();
            return;
        }
        let had_overlay = self.state.piano.overlay.take().is_some();
        match self.drag.clone() {
            Some(Drag::Slice { y0 }) => {
                if let Some(g) = self.piano_geom() {
                    let t = crate::piano_snap::place(
                        &self.state,
                        &g,
                        g.tick_at(self.mouse.0),
                        self.alt,
                    );
                    let k0 = g.key_at(y0).clamp(0, crate::piano::TOP_KEY);
                    let k1 = g.key_at(self.mouse.1).clamp(0, crate::piano::TOP_KEY);
                    if piano::slice_range(&mut self.state, t, k0.min(k1), k0.max(k1)) > 0 {
                        self.state.session.dirty = true;
                    }
                }
            }
            Some(Drag::ZoomBox { x0, y0 }) => self.zoom_to(x0, y0),
            Some(Drag::SongPos { .. }) => self.song_pos_release(),
            Some(Drag::Bar(d)) => self.bar_drop(d),
            Some(Drag::PianoSplit { .. }) => crate::piano_split::save(self.state.piano.split),
            Some(Drag::BrowserSplit { .. }) => crate::browser::save_width(self.state.browser_w),
            Some(Drag::Marker)
                if self.state.session.transport.playing()
                    && !self.state.session.transport.song() =>
            {
                self.start_playback();
            }
            Some(Drag::SongRuler) => self.song_pos_release(),
            Some(Drag::Touch) => self.touch_hold(None),
            Some(Drag::Events(st)) => self.events_release(st),
            Some(Drag::BarEdge { .. }) => self.state.piano.bar_span = None,
            Some(Drag::PlTrackResize {
                row, moved: false, ..
            }) => {
                if self.state.playlist.track_scales.remove(&row).is_none() {
                    self.state.playlist.track_scales.insert(row, 2.0);
                }
                self.damage_win(Win::Playlist);
            }
            Some(
                Drag::ThemeKnob { .. } | Drag::PickSv(_) | Drag::PickHue(_) | Drag::WaveStop { .. },
            ) => self.theme_store(),
            _ => {}
        }
        if had_overlay {
            self.damage_piano();
        }
        if matches!(
            self.drag,
            Some(
                Drag::NoteMove { .. }
                    | Drag::NoteResize { .. }
                    | Drag::NoteErase
                    | Drag::NoteMute { .. }
                    | Drag::NotePaint { .. }
            )
        ) {
            self.stop_playlist_drag_scroll();
            piano::finish_edit(&mut self.state);
            self.state.session.dirty = true;
            self.damage_piano();
            self.drag = None;
            return;
        }
        self.invalidate();
        self.drag = None;
    }
}

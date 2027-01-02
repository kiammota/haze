// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl App {
    pub fn act(&mut self, a: Action) {
        if let Action::CloseWin(Win::Hosted(row)) = a {
            self.cancel_inline_editor(row);
        }
        if self.dock_action(&a) {
            return;
        }
        self.note_chosen_row(&a);
        if let Action::Settings(sa) = a {
            return self.settings_act(sa);
        }
        if let Action::Scrollbar(t) = a {
            return self.scrollbar_press(t, false);
        }
        if let Action::ScrollStep(t, dir) = a {
            let step = self
                .bar(t)
                .map_or(48.0, |b| (b.view / 8.0).max(18.0).round());
            return self.eased(|app| app.scroll_set(t, app.scroll_get(t) + dir as f32 * step));
        }
        self.note_host_tweak(&a);
        if self.playlist_act(&a, false) {
            return;
        }
        if self.browser_act(&a) {
            return;
        }
        if self.rack_act(&a) {
            return;
        }
        if a == Action::PianoSplitter {
            return self.piano_split_press();
        }
        if matches!(
            a,
            Action::PianoGrid | Action::PianoNote(_) | Action::PianoVelocity | Action::PianoKeys
        ) {
            self.piano_click(&a);
            return;
        }
        if a == Action::PianoRuler {
            if let Some(g) = self.piano_geom() {
                let t =
                    crate::piano_snap::place(&self.state, &g, g.tick_at(self.mouse.0), self.alt);
                if self.state.song_mode() && self.piano_song_seek(t, true) {
                    self.drag = Some(Drag::SongRuler);
                } else {
                    self.state.session.pat_pos = t;
                    self.state.piano.marker_placed = true;
                    self.drag = Some(Drag::Marker);
                }
            }
            return;
        }
        let s = &mut self.state;
        match a {
            Action::PianoGrid
            | Action::PianoNote(_)
            | Action::PianoVelocity
            | Action::PianoKeys
            | Action::PianoRuler
            | Action::PianoSplitter
            | Action::Scrollbar(_)
            | Action::ScrollStep(..) => {}
            Action::PianoTool(t) => {
                s.piano.tool = t;
                s.piano.overlay = None;
            }
            Action::PianoUndo => s.message = crate::history_ui::ctrl_z(s),
            Action::Typing => self.toggle_typing(),
            Action::Metronome => self.toggle_metronome(),
            Action::Record => self.toggle_record(),
            Action::RecOpt(o) => self.toggle_record_option(o),
            Action::AutoScroll => self.toggle_autoscroll(),
            Action::EnableGroups => self.toggle_groups(),
            Action::Multilink => self.toggle_multilink(),
            Action::Remote(r) => self.link_box_act(r),
            Action::StepEdit => self.toggle_step_edit(),
            // spec: ui/main-window.md §13: a double click opens the Plugin performance monitor; one click does nothing.
            Action::CpuPanel => {
                let now = crate::anim::now();
                let double = self
                    .cpu_click
                    .is_some_and(|t| now.duration_since(t).as_millis() < 400);
                self.cpu_click = if double { None } else { Some(now) };
                if double {
                    self.open_perf();
                }
            }
            Action::Perf(p) => self.perf_act(p),
            Action::Tapper(a) => self.tapper_act(a),
            Action::Touch(a) => self.touch_act(a),
            Action::Strum(a) => self.strum_act(a),
            Action::NoteProps(a) => self.note_props_act(a),
            Action::Container(a) => self.container_act(a),
            Action::Palette(a) => self.palette_act(a),
            Action::Arp(a) => self.arp_act(a),
            Action::PianoDlg(a) => self.piano_dlg_act(a),
            Action::Events(a) => self.events_act(a),
            Action::Placeholder(name) => s.message = Some(off_text(name)),
            Action::Monitor => {
                s.monitor.toggle();
                self.damage_band(MONITOR_RECT);
                // The hint (frequency read-out) follows the new mode.
                let (x, _) = self.panel_mouse(crate::toolbar::Panel::Monitor);
                self.hint = Cow::Owned(
                    self.state
                        .monitor
                        .hint((x - MONITOR_RECT.x - 1.0).max(0.0) as usize),
                );
                self.damage_band(HINT_RECT);
            }
            Action::Minimize => self.want_minimize = true,
            Action::Maximize => self.want_maximize = true,
            Action::Close => self.want_close = true,
            Action::DragWindow => self.want_drag_window = true,
            Action::Bar(h) => self.bar_hit(h),
            Action::Play => {
                self.perf_transport();
                match self.state.session.transport.state() {
                    // Play toggles pause (the position is held in place); Stop rewinds.
                    TransportState::Playing => self.state.session.transport.pause(),
                    TransportState::Paused => self.state.session.transport.resume(),
                    TransportState::Stopped => self.play_from_stop(),
                }
                self.release_transport_keys();
            }
            Action::Stop => {
                self.perf_transport();
                self.state.session.transport.stop();
                self.stop_browser_preview();
                self.release_transport_keys();
                self.midi_release_all();
                self.record_stopped();
                // Stop rewinds to where playback started: the song position (or the piano roll's play-start marker)
                // stays where it was put, so the next start plays from there again; with a time selection, its start.
                let s = &mut self.state;
                if s.song_mode() {
                    if let Some((a, _)) = s.playlist.range {
                        s.session.song_pos = a;
                    }
                    // A song position move: the initial values (spec: ui/settings-choices.md "Advanced: Initialize
                    // controls automatically").
                    crate::init::apply(&mut s.session);
                } else if let Some((a, _)) = s.piano.range.filter(|_| s.shown(Win::PianoRoll)) {
                    // spec: ui/recording.md §5: the piano roll's time selection, as in SONG mode.
                    s.session.pat_pos = a;
                }
                self.invalidate();
            }
            Action::PatSong(song) => {
                let changed = s.song_mode() != song;
                s.set_song_mode(song);
                // The running playback follows the switch: it restarts in the new mode (a paused one is stopped),
                // so the playheads always show what is heard.
                if changed && self.state.session.transport.playing() {
                    let was_playing = !self.state.session.transport.paused();
                    self.state.session.transport.stop();
                    self.release_transport_keys();
                    if was_playing {
                        self.start_playback();
                    }
                }
            }
            Action::MonParam(i) => {
                self.drag = Some(Drag::MonParam(i));
                let x = self.mouse.0;
                self.set_mon_param(i, x);
            }
            Action::MonReset => {
                s.monitor.cfg = Default::default();
                self.invalidate();
            }
            Action::MonSave => {
                s.message = Some(match save_monitor_cfg(&s.monitor.cfg) {
                    Ok(p) => format!("Monitor settings saved to {}", p.display()),
                    Err(e) => format!("Monitor settings not saved: {e}"),
                });
                self.invalidate();
            }
            Action::MonClose => {
                s.monitor.debug = false;
                self.invalidate();
            }
            Action::CableDebug(d) => self.cable_debug(d),
            Action::Tempo => {
                if !s.playlist.tempo_grid {
                    return;
                }
                // The digit under the press sets the step: the whole number, else the decimal place it is over.
                let x = self.mouse.0 / views::band_k(s); // the tempo box is laid out in band px
                let n = s.tempo_digits.get().iter().filter(|&&d| x >= d).count();
                let step = [1.0, 0.1, 0.01, 0.001][n];
                // One undo step for the drag (none when it doesn't change the tempo, or with Undo knob tweaks off: FL's
                // "Knob tweak (tempo)", spec: ui/undo-steps.md).
                if crate::prefs::check(&crate::prefs::UNDO_KNOB_TWEAKS) {
                    crate::control::edit_press(
                        &mut s.session,
                        crate::control::command::TEMPO,
                        crate::control::command::Region::Settings,
                    );
                }
                self.drag = Some(Drag::Tempo {
                    y0: self.mouse.1,
                    t0: s.tempo(),
                    step,
                });
            }
            Action::SongPos => self.song_pos_press(),
            Action::Clock => {
                s.clock.toggle();
                s.clock.save();
                self.invalidate();
            }
            Action::GlobalSnap => {
                // Its top-left at the combo's bottom-left (spec: ui/global-snap.md §2).
                let b = self
                    .hits
                    .iter()
                    .rev()
                    .find(|h| h.action == Action::GlobalSnap)
                    .map_or(Rect::new(self.mouse.0, self.mouse.1, 0.0, 0.0), |h| h.rect);
                s.playlist.popup = Some(crate::snap::menu(s, b.x, b.bottom()));
            }
            Action::PlaylistTempoGrid => {
                s.playlist.tempo_grid = !s.playlist.tempo_grid;
                crate::metronome::switch().set_available(s.playlist.tempo_grid);
                crate::playlist::store_view(s);
                s.session.dirty = true;
            }
            Action::GlobalSnapToggle => s.message = Some(crate::snap::toggle(s)),
            Action::Menu(i) => {
                crate::focus::blur_inline_text_inputs_except(self, None);
                let s = &mut self.state;
                s.pat_ui.menu_at = None;
                s.menu_open = if s.menu_open == Some(i) {
                    None
                } else {
                    Some(i)
                };
                s.menu_sub = None;
                s.menu_sel = None;
            }
            Action::MenuItem(m, i) => {
                s.menu_open = None;
                s.menu_sub = None;
                s.menu_sel = None;
                self.menu_item(m, i);
            }
            Action::MenuSub(m, i) => self.open_menu_sub(m, i),
            Action::OpenSettings => {
                crate::focus::blur_inline_text_inputs_except(self, None);
                if self.state.settings.open {
                    self.state.settings.open = false;
                    self.state.settings.finding = false;
                    self.state.plugdb.finding = false;
                } else {
                    self.open_settings(views::settings::GENERAL);
                }
            }
            Action::CommandPalette => self.toggle_command_palette(),
            Action::CmdPalette(p) => {
                self.command_palette_act(p);
            }
            // Show a hidden window, bring a covered one to the front, hide one already in front
            // (spec: ui/channel-rack.md §5).
            Action::ToggleWin(Win::Browser) => {
                s.show_browser = !s.show_browser;
                if s.show_browser {
                    s.dock.activate(Win::Browser);
                    s.dock_zoom = None;
                } else if s.dock_zoom == Some(Win::Browser) {
                    s.dock_zoom = None;
                }
                if !s.show_browser {
                    s.browser_search_focus = false;
                    s.browser_search_anchor = None;
                    self.stop_browser_preview();
                }
            }
            Action::ToggleWin(Win::Perf) => {
                self.toggle_perf();
                if !self.state.shown(Win::Perf) {
                    self.state.perf.finding = false;
                }
            }
            Action::ToggleWin(Win::Tapper) => self.toggle_tapper(),
            Action::ToggleWin(Win::Touch) => self.toggle_touch(),
            Action::ToggleWin(w) => {
                if s.shown(w) && s.in_front(w) {
                    s.hide(w);
                } else {
                    s.raise(w);
                }
                if w == Win::PianoRoll && s.shown(Win::PianoRoll) {
                    piano::center_keys(s, self.piano_grid.map_or(700.0, |g| g.h));
                }
            }
            // spec: ui/pattern-menu.md §1
            Action::PatternPrev => {
                let at = views::band_rect(s, Rect::new(837.0, 75.0, 0.0, 0.0));
                s.pat_ui.menu_at = Some((at.x, at.y));
                s.menu_open = Some(views::menus::PROJECT_MENU);
                s.menu_sub = None;
                s.menu_sel = None;
            }
            Action::PatternNext => {
                self.drag = Some(Drag::PatternBox {
                    y0: self.mouse.1,
                    p0: s.pattern().max(1),
                })
            }
            Action::PatternAdd => {
                let at = views::band_rect(
                    s,
                    Rect::new(
                        crate::patterns::PLUS_BOX_AT.0,
                        crate::patterns::PLUS_BOX_AT.1,
                        0.0,
                        0.0,
                    ),
                );
                crate::patterns::run(s, crate::patterns::Cmd::FindFirst, (at.x, at.y));
            }
            Action::Pat(h) => crate::patterns::hit(s, h),
            Action::Dlg(h) => self.dialog_click(h),
            Action::SongInfo => self.close_song_info(),
            Action::PlPickList => {
                self.state.playlist.pick_sel.clear();
                self.state.playlist.pick_anchor = None;
                self.state.playlist.pick_drag_pending_solo = None;
            }
            Action::PlPickAdd => {
                let at = crate::patterns::box_at_mouse(self.mouse);
                crate::patterns::run(s, crate::patterns::Cmd::FindFirst, at);
                s.playlist.source = None;
            }
            Action::Mix(crate::mixer::MHit::EqGraph) => {
                if let Some(g) = self.top_hit(self.mouse.0, self.mouse.1).map(|h| h.rect) {
                    let (track, band) = (
                        self.state.selected_mixer,
                        crate::mixer::eq_band_at(&self.state, g, self.mouse.0),
                    );
                    crate::control::edit_press(
                        &mut self.state.session,
                        "Mixer track equalizer",
                        crate::control::command::Region::Track(track),
                    );
                    self.drag = Some(Drag::EqGraph { track, band, g });
                    crate::mixer::eq_graph_drag(&mut self.state, track, band, g, self.mouse);
                    self.damage_eq();
                }
            }
            Action::Targets(h) => {
                if let Some(m) = crate::auto_targets::hit(self, h) {
                    self.state.message = Some(m);
                }
            }
            Action::Mix(h) => {
                let plain_strip =
                    matches!(h, crate::mixer::MHit::Strip(_)) && !self.ctrl && !self.shift;
                let sweep = match h {
                    crate::mixer::MHit::Strip(n) if self.shift => Some(n),
                    _ => None,
                };
                if let Some(m) = crate::mixer::hit(self, h) {
                    self.state.message = Some(m);
                }
                if plain_strip {
                    self.drag = Some(Drag::MixSelect);
                }
                if let Some(from) = sweep {
                    self.drag = Some(Drag::MixSweep { from });
                }
            }
            Action::MixerSearch => self.search_press(crate::line_edit::SearchField::Mixer, false),
            Action::MixerSearchClear => {
                crate::mixer::clear_find(&mut self.state);
                self.state.mixer.finding = true;
                self.invalidate();
            }
            // Alt+click: back to the default as one undo step, and no drag follows. A fader of a strip in a
            // multi-selection doesn't reset: the selection stays and that strip becomes current (spec: ui/mixer.md §4).
            Action::Fader(t) if self.alt => {
                let in_group = crate::mixer::in_group(s, t);
                crate::mixer::select(s, t, in_group);
                if !in_group {
                    self.reset_control(crate::knobs::Control::Fader(t));
                }
            }
            // A press on the fader of a track in a multi-selection keeps the selection and makes that track current, and
            // a drag moves them all (spec: ui/mixer.md §2, §4); Ctrl+press does not add a track. On selected faders Ctrl
            // drags at a quarter of the rate (measured there only) and Shift gives them the pressed one's value.
            Action::Fader(t) => {
                let in_group = crate::mixer::in_group(s, t);
                crate::mixer::select(s, t, in_group);
                crate::control_ui::settle_ids(s);
                let (rate, same) = (
                    if self.ctrl && in_group { 0.25 } else { 1.0 },
                    self.shift && in_group,
                );
                let v0 = crate::edit::mixer::volume(&s.session, t);
                let mut others = if in_group {
                    crate::mixer::group_levels(s)
                } else {
                    Vec::new()
                };
                let level = others.iter().find(|o| o.0 == t).map_or(v0, |o| o.1);
                others.retain(|o| o.0 != t);
                // One undo step for the drag, whatever it moves (none when it doesn't move a fader, nor with Undo knob
                // tweaks off: a fader is a knob here).
                if crate::prefs::check(&crate::prefs::UNDO_KNOB_TWEAKS) {
                    let tracks = std::iter::once(t).chain(others.iter().map(|o| o.0));
                    crate::control::edit_press_all(
                        &mut s.session,
                        crate::history::MIXER_VOLUME,
                        tracks.map(crate::control::command::Region::Track),
                    );
                }
                let detent =
                    (v0 - views::mixer::FADER_DETENT_POS).abs() <= views::mixer::FADER_DETENT_ENTER;
                self.drag = Some(Drag::Fader {
                    track: t,
                    y0: self.mouse.1,
                    v0,
                    level,
                    others,
                    rate,
                    same,
                    detent,
                });
            }
            Action::ChannelSelect(_) | Action::RackSelect(_) => {}
            Action::RackRollView => s.rack_roll_view = !s.rack_roll_view,
            Action::RackRoll(i) => {
                s.selected_channel = i;
                s.piano.clear_selection();
                s.raise(Win::PianoRoll);
                piano::center_keys(s, self.piano_grid.map_or(700.0, |g| g.h));
            }
            Action::RackMixer(_) => {}
            Action::SamplerRoute(_) => {}
            Action::SamplerPitch(_) => {}
            Action::RackAdd => {
                let at = self.mouse;
                self.open_plugin_palette(crate::plugin_menu::Target::Gen(None), at, None);
            }
            // Under the button (spec: ui/plugin-menu.md §1).
            Action::PickerOpen => {
                let (x, y) = self.mouse;
                let at = self
                    .top_hit(x, y)
                    .map_or((x, y), |h| (h.rect.x, h.rect.bottom() + 2.0));
                self.open_plugin_palette(crate::plugin_menu::Target::All, at, None);
            }
            // Under the button (spec: ui/project-picker.md §2).
            Action::ProjectPicker => {
                let (x, y) = self.mouse;
                let at = self
                    .top_hit(x, y)
                    .map_or((x, y), |h| (h.rect.x, h.rect.bottom() + 2.0));
                self.open_project_picker(at);
            }
            // An automation clip LFO's switch and mode: a click flips them, one undo step.
            Action::Knob(id @ crate::knobs::KnobId::AutoLfo(_, k)) if k.switch() => {
                crate::history::knob(&mut s.session, id, false);
                s.set_knob(id, if s.knob(id) >= 0.5 { 0.0 } else { 1.0 });
                self.hint = Cow::Owned(s.knob_text(id));
            }
            // A MIDI Out check: a click flips it, one undo step.
            Action::Knob(id @ crate::knobs::KnobId::MidiOut(_, k)) if k.switch() => {
                crate::history::knob(&mut s.session, id, false);
                s.set_knob(id, if s.knob(id) >= 0.5 { 0.0 } else { 1.0 });
                self.hint = Cow::Owned(s.knob_text(id));
            }
            // Alt+click on a mixer track's pan or stereo separation knob: back to the default as one undo step, and no drag
            // follows. Only that knob resets, whatever is selected, and the selection stays (spec: ui/mixer.md §4).
            Action::Knob(
                id @ (crate::knobs::KnobId::MixPan(_) | crate::knobs::KnobId::MixSep(_)),
            ) if self.alt => {
                self.reset_control(crate::knobs::Control::Knob(id));
            }
            Action::Knob(id) => {
                crate::history::knob(&mut s.session, id, false);
                let fine = self.ctrl && matches!(id, crate::knobs::KnobId::MixPan(_));
                self.drag = Some(Drag::Knob {
                    id,
                    y0: self.mouse.1,
                    v0: s.knob(id),
                    fine,
                });
                self.hint = Cow::Owned(s.knob_text(id));
            }
            Action::PianoLaneMenu => s.lane_menu = true,
            Action::PianoNewType(slide) => {
                let cmd = if slide {
                    crate::piano_tools::NCmd::NewSlide
                } else {
                    crate::piano_tools::NCmd::NewPorta
                };
                self.state.message = crate::piano_tools::run(self, cmd);
                self.invalidate();
            }
            Action::PianoScaleSnap => {
                self.state.message =
                    crate::piano_tools::run(self, crate::piano_tools::NCmd::ScaleSnapNotes);
                self.invalidate();
            }
            Action::PianoStampMenu => {
                let b = self
                    .hits
                    .iter()
                    .rev()
                    .find(|h| h.action == Action::PianoStampMenu)
                    .map_or(Rect::new(self.mouse.0, self.mouse.1, 0.0, 0.0), |h| h.rect);
                self.state.playlist.popup = Some(crate::piano_tools::stamp_menu(
                    &self.state,
                    b.cx() - 11.0,
                    b.cy() + 11.0,
                ));
                self.invalidate();
            }
            Action::PianoOptionsMenu => {
                let b = self
                    .hits
                    .iter()
                    .rev()
                    .find(|h| h.action == Action::PianoOptionsMenu)
                    .map_or(Rect::new(self.mouse.0, self.mouse.1, 0.0, 0.0), |h| h.rect);
                s.playlist.popup = Some(piano::menus::options_menu(s, b.x, b.bottom() + 2.0));
            }
            Action::PianoZoomFit => {
                let now = crate::anim::now();
                let double = self
                    .state
                    .piano
                    .zoom_click
                    .is_some_and(|t| now.saturating_duration_since(t).as_millis() < 400);
                if double {
                    self.state.piano.zoom_click = None;
                    self.drag = None;
                    self.state.message = Some(piano::menus::zoom_fit(self));
                } else {
                    self.state.piano.zoom_click = Some(now);
                    let anchor_y = self
                        .piano_grid
                        .unwrap_or_else(|| views::piano::grid_rect(&self.state))
                        .cy();
                    let row0 = self.row_zoom_target(crate::smooth::TimeZoom::Piano);
                    self.drag = Some(Drag::PianoRowZoom {
                        y0: self.mouse.1,
                        row0,
                        anchor_y,
                    });
                }
            }
            Action::PlTrackResize(row) => {
                let h0 = crate::playlist::Rows::new(&self.state).height(row);
                self.drag = Some(Drag::PlTrackResize {
                    row,
                    y0: self.mouse.1,
                    h0,
                    moved: false,
                });
            }
            Action::PlaylistZoomFit => {
                let now = crate::anim::now();
                let double = self
                    .state
                    .playlist
                    .zoom_click
                    .is_some_and(|t| now.saturating_duration_since(t).as_millis() < 400);
                let grid = self
                    .pl_grid
                    .or_else(|| views::playlist::grid_of(&self.state));
                let anchor_y = grid.map_or(self.mouse.1, |g| g.cy());
                if double {
                    self.state.playlist.zoom_click = None;
                    self.drag = None;
                    let cur = self.row_zoom_target(crate::smooth::TimeZoom::Playlist);
                    let target = if (cur - crate::playlist::ROW_H).abs() > 1.0 {
                        crate::playlist::ROW_H
                    } else if let Some(g) = grid {
                        let clips = crate::playlist::clips(&self.state.session);
                        let max_tr = clips.iter().map(|c| c.track).max().unwrap_or(0);
                        let n = f32::from(max_tr.saturating_add(1)).max(1.0);
                        let fit = crate::playlist::ROW_MIN
                            + ((g.h / n - crate::playlist::ROW_MIN) / 2.0).floor() * 2.0;
                        fit.clamp(crate::playlist::ROW_MIN, crate::playlist::ROW_MAX)
                    } else {
                        crate::playlist::ROW_H
                    };
                    self.smooth_row_zoom(crate::smooth::TimeZoom::Playlist, anchor_y, target);
                } else {
                    self.state.playlist.zoom_click = Some(now);
                    let row0 = self.row_zoom_target(crate::smooth::TimeZoom::Playlist);
                    self.drag = Some(Drag::PlaylistRowZoom {
                        y0: self.mouse.1,
                        row0,
                        anchor_y,
                    });
                }
            }
            Action::PianoToolsMenu => {
                let (x, y) = self.mouse;
                s.playlist.popup = Some(crate::piano_tools::tools_menu(s, x - 6.0, y + 10.0));
            }
            Action::PianoTarget => {
                // Top-left 4 px left of the name, 11 px below the title text's centre (spec: ui/piano-target-channel.md §2).
                let b = self
                    .hits
                    .iter()
                    .rev()
                    .find(|h| h.action == Action::PianoTarget)
                    .map_or(Rect::new(self.mouse.0, self.mouse.1, 0.0, 0.0), |h| h.rect);
                s.playlist.popup = Some(crate::piano_tools::target_menu(
                    s,
                    b.x + 2.0 - 4.0,
                    b.cy() + 11.0,
                ));
            }
            Action::PianoSnapMenu => {
                // Top-left 11 px left of and below the button's centre (spec: ui/piano-snap.md §1).
                let b = self
                    .hits
                    .iter()
                    .rev()
                    .find(|h| h.action == Action::PianoSnapMenu)
                    .map_or(Rect::new(self.mouse.0, self.mouse.1, 0.0, 0.0), |h| h.rect);
                s.playlist.popup = Some(crate::piano_snap::snap_menu(
                    s,
                    b.cx() - 11.0,
                    b.cy() + 11.0,
                ));
            }
            Action::PitchStep(dir) => {
                s.piano.pitch_center =
                    piano::clamp_pitch_center(s.piano.pitch_center + dir * piano::PITCH_STEP);
            }
            Action::PianoLanePick(i) => {
                s.piano.lane = piano::Lane::ALL[i.min(piano::Lane::ALL.len() - 1)];
                s.lane_menu = false;
            }
            Action::Settings(_) => {}
            Action::ChannelEnable(_)
            | Action::Step(..)
            | Action::RackOptions
            | Action::RackFilter
            | Action::RackDots
            | Action::RackSpeaker
            | Action::RackLen
            | Action::RackLoop
            | Action::RackGraph
            | Action::RackLoopBox(_)
            | Action::RackGraphArea
            | Action::RackGraphTab(_)
            | Action::RackFill(_) => {}
            Action::InlinePlugin(row) => self.inline_input(
                row,
                InlineInput::Down(haze_sampler::editor::Btn::Left, false),
            ),
            Action::BrowserFloatResize(edges) => {
                if let Some(original) = self.state.browser_float {
                    self.drag = Some(Drag::BrowserFloatResize {
                        start: self.mouse,
                        original,
                        edges,
                    });
                }
            }
            Action::WinDrag(win) => {
                // Double-click on the title bar toggles maximized / floating (like the max button).
                let now = crate::anim::now();
                let m = self.mouse;
                let double = matches!(self.title_click, Some((w, t, p)) if w == win
                    && now.duration_since(t).as_millis() < 500
                    && (p.0 - m.0).abs() < 4.0 && (p.1 - m.1).abs() < 4.0);
                if double && self.state.window_state(win).is_some() {
                    self.title_click = None;
                    self.act(Action::MaxWin(win));
                    return;
                }
                self.title_click = Some((win, now, m));
                // A detached window's own title bar moves its native window (the window system drags it).
                if self.state.is_detached(win) {
                    self.native.push((win, Native::Move));
                    return;
                }
                if self.state.can_dock(win) {
                    let original = if win == Win::Browser {
                        self.state.browser_rect()
                    } else {
                        self.state.win_rect(win)
                    };
                    self.drag = Some(Drag::Panel {
                        win,
                        start: m,
                        original,
                    });
                    return;
                }
                let s = &mut self.state;
                if s.is_max(win) {
                    return;
                }
                if win == Win::Plugin {
                    s.plugin_moved = true;
                }
                let pos = match crate::floating::placed(win) {
                    Some(p) => (p.pos)(s),
                    None => {
                        let w = win;
                        // Start from the rect as shown (kept on screen), then move it.
                        let r = s.float_rect(w);
                        s.update_window(w, |ws| ws.rect = r);
                        (r.x, r.y)
                    }
                };
                self.drag = Some(Drag::Window {
                    win,
                    dx: self.mouse.0 - pos.0,
                    dy: self.mouse.1 - pos.1,
                });
            }
            // A detached window's frame, buttons and edges work its native window.
            Action::WinResize(win, edges) if s.is_detached(win) => {
                self.native.push((win, Native::Resize(edges)))
            }
            Action::MinWin(w) if s.is_detached(w) => self.native.push((w, Native::Minimize)),
            Action::MaxWin(w) if s.is_detached(w) => self.native.push((w, Native::Maximize)),
            Action::WinResize(win, edges) => {
                if !s.window_can_resize(win) {
                    return;
                }
                let r0 = s.float_rect(win);
                self.drag = Some(Drag::WinResize {
                    win,
                    edges,
                    m0: self.mouse,
                    r0,
                });
            }
            Action::MinWin(w) if s.dock_manages(w) => s.hide(w),
            Action::MaxWin(w) if s.dock_manages(w) => {
                if s.dock_zoom == Some(w) {
                    s.dock_zoom = None;
                } else if s.window_can_maximize(w) {
                    s.dock_zoom = Some(w);
                }
            }
            Action::ShowMax(w) if s.dock_manages(w) => {
                s.raise(w);
                if s.window_can_maximize(w) {
                    s.dock_zoom = Some(w);
                }
            }
            Action::MinWin(w) => {
                s.update_window(w, |ws| ws.mini = !ws.mini);
            }
            Action::MaxWin(w) => {
                if !s.window_can_maximize(w) {
                    return;
                }
                if let Some(ws) = s.window_state(w) {
                    let restoring = ws.maxed;
                    let target = if restoring {
                        s.float_rect(w)
                    } else {
                        s.work_rect()
                    };
                    let target = s.constrain_window_size(w, (target.w, target.h), EDGE_R | EDGE_B);
                    let requested = (
                        (target.0 - 14.0).round().max(1.0) as u32,
                        (target.1 - 35.0).round().max(1.0) as u32,
                    );
                    let accepted = s.resize_hosted_editor(w, requested);
                    if !restoring && let Win::Hosted(row) = w {
                        let actual = accepted.unwrap_or_else(|| {
                            s.editor_host
                                .inline(row)
                                .map(|editor| editor.borrow().size())
                                .unwrap_or(requested)
                        });
                        if actual != requested {
                            s.update_window(w, |ws| {
                                ws.mini = false;
                                ws.maxed = false;
                                ws.rect.w = actual.0 as f32 + 14.0;
                                ws.rect.h = actual.1 as f32 + 35.0;
                            });
                            return;
                        }
                    }
                    if restoring && let Some((width, height)) = accepted {
                        s.update_window(w, |ws| {
                            ws.rect.w = width as f32 + 14.0;
                            ws.rect.h = height as f32 + 35.0;
                        });
                    }
                }
                s.update_window(w, |ws| {
                    ws.mini = false;
                    ws.maxed = !ws.maxed;
                });
            }
            // A second one leaves it maximized (spec: ui/toolbar-buttons.md §2).
            Action::ShowMax(w) => {
                s.raise(w);
                if let Some(i) = w.slot() {
                    s.wins[i].mini = false;
                    s.wins[i].maxed = true;
                }
                if w == Win::PianoRoll {
                    piano::center_keys(s, self.piano_grid.map_or(700.0, |g| g.h));
                }
            }
            Action::CloseWin(Win::Perf) => self.close_perf(),
            Action::CloseWin(Win::NoteProps) => {
                crate::note_props::close(s);
                s.hide(Win::NoteProps);
                self.damage_win(Win::PianoRoll);
            }
            Action::CloseWin(Win::Strum) => {
                crate::strum::cancel(s);
                s.hide(Win::Strum);
                self.damage_win(Win::PianoRoll);
            }
            Action::CloseWin(Win::Arp) => {
                crate::arpeggiate::cancel(s);
                s.hide(Win::Arp);
                self.damage_win(Win::PianoRoll);
            }
            Action::CloseWin(Win::PianoDlg) => {
                crate::piano_dlg::cancel(s);
                s.hide(Win::PianoDlg);
                self.damage_win(Win::PianoRoll);
            }
            Action::CloseWin(Win::Events) => {
                crate::events::close(s);
                self.invalidate();
            }
            Action::CloseWin(Win::Hosted(row)) => {
                s.editor_host.close_if_open(&mut s.session.plugins, row);
                s.hide(Win::Hosted(row));
            }
            Action::CloseWin(w) => s.hide(w),
            Action::BrowserRow(_)
            | Action::BrowserTab(_)
            | Action::BrowserList
            | Action::BrowserCollapse
            | Action::BrowserReread
            | Action::BrowserMenu
            | Action::BrowserSearch
            | Action::BrowserConfigure
            | Action::BrowserClear
            | Action::BrowserSplitter
            | Action::BrowserWave
            | Action::BrowserWavePlay => {}
            Action::TypeIn(t) => crate::typein_ui::click(s, t),
            Action::PluginInstall(act) => self.plugin_install_act(act),
            Action::NotifyDismiss(id) => {
                let prev = views::notifications::stack_bounds(s);
                if s.notifications.dismiss(id) {
                    let next = views::notifications::stack_bounds(s);
                    if let Some(r) = prev {
                        self.damage_rect(r);
                    }
                    if let Some(r) = next {
                        self.damage_rect(r);
                    }
                }
            }
            Action::NotifyOpenUpdate(id) => {
                if self.show_update_offer() {
                    self.state.notifications.dismiss(id);
                    self.invalidate();
                }
            }
            Action::NotifyToggleDetails(id) => {
                let prev = views::notifications::stack_bounds(s);
                if s.notifications.toggle_details(id) {
                    let next = views::notifications::stack_bounds(s);
                    if let Some(r) = prev {
                        self.damage_rect(r);
                    }
                    if let Some(r) = next {
                        self.damage_rect(r);
                    }
                }
            }
            Action::DockTab(_) | Action::DockDivider(_) => {}
            Action::PlaylistArea | Action::MixerArea | Action::Swallow => {}
            Action::PlToolMenu
            | Action::PlSnap
            | Action::PlOptions
            | Action::PlRuler
            | Action::PlMarkers
            | Action::PlHeader(_)
            | Action::PlLed(_)
            | Action::PlGroupArrow(_)
            | Action::PlArrangement
            | Action::PlStretch
            | Action::PlPickTab(_)
            | Action::PlPick(_)
            | Action::PlPopup(_)
            | Action::PlPopupSub(_) => {}
        }
    }
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl App {
    /// Make `i` the focused channel (piano roll, typing keyboard, plugin window follow it, spec: ui/channel-rack.md §8).
    pub fn focus_channel(&mut self, i: usize) {
        let s = &mut self.state;
        if s.selected_channel != i && s.shown(Win::PianoRoll) {
            s.selected_channel = i;
            s.piano.clear_selection();
            piano::center_keys(s, self.piano_grid.map_or(700.0, |g| g.h));
        }
        s.selected_channel = i;
    }

    /// Name button click (spec: ui/channel-rack.md §13): opens the channel's plugin window, or closes it when open.
    pub(in crate::app) fn toggle_channel_window(&mut self, i: usize) {
        // A channel's container: its window (spec: plugins/patcher/README.md §4.4).
        if self
            .state
            .session
            .project
            .channels
            .get(i)
            .is_some_and(crate::container::is_container_channel)
        {
            let place = (i as u16, crate::container::CHANNEL);
            if self.state.shown(Win::Container) && self.state.container.at == place {
                self.state.hide(Win::Container);
            } else {
                crate::container_ui::show(&mut self.state, place.0, place.1);
            }
            return;
        }
        if self.state.session.hosted_rows.contains(&i) {
            self.cancel_inline_editor(i);
            if !self
                .state
                .editor_host
                .close_if_open(&mut self.state.session.plugins, i)
            {
                self.state.session.pending_open = Some(i);
            }
            return;
        }
        let s = &mut self.state;
        let sampler = s
            .session
            .project
            .channels
            .get(i)
            .is_some_and(|c| c.kind.is_sampler());
        if !sampler && s.shown(Win::Plugin) && s.plugin_channel == i {
            s.hide(Win::Plugin);
        } else {
            self.open_channel_window(i);
        }
    }

    /// Open rack row `i`'s window (not hosted: Haze Sampler's for a sampler or audio clip, else the channel window).
    pub fn open_channel_window(&mut self, i: usize) {
        let s = &mut self.state;
        if s.session
            .project
            .channels
            .get(i)
            .is_some_and(crate::container::is_container_channel)
        {
            crate::container_ui::show(s, i as u16, crate::container::CHANNEL);
        } else if s
            .session
            .project
            .channels
            .get(i)
            .is_some_and(|c| c.kind.is_sampler())
        {
            // Not hosted yet (just added): Haze Sampler starts on the next tick and its window opens then.
            s.session.pending_open = Some(i);
            self.state
                .session
                .plugins
                .sampler_failed
                .retain(|&r| r != i);
        } else {
            if !s.shown(Win::Plugin) && !s.plugin_moved {
                s.plugin_pos = crate::arrange::channel_home(s);
            }
            s.plugin_channel = i;
            s.raise(Win::Plugin);
        }
    }

    /// ADD > Audio clip / Automation clip (spec: ui/add-clip-channels.md §3): the channel goes last in the rack (kept
    /// in view) and its window opens: an audio clip's settings (Haze Sampler's window), an automation clip's channel
    /// window.
    pub fn add_clip_channel(&mut self, kind: ChannelKind) {
        let row = crate::playlist::add_clip_channel(&mut self.state, kind);
        let s = &mut self.state;
        let view_h = views::rack::panel(views::rack::rect(s)).h;
        s.rack_scroll = (views::rack::content_h(s) - view_h).max(0.0);
        self.open_channel_window(row);
        self.invalidate();
    }

    /// Press on a step with the left button, or the `right` one (spec: ui/channel-rack.md §9): selects the row, sets
    /// the step and starts painting. "Right button clears steps" (spec: ui/settings-choices.md "Input:
    /// Click-and-hold and both mouse buttons (2026-10-16)"): off, either button toggles the step; on, the left one sets
    /// it and the right one clears it. Either way the drag that follows sets (left) or clears (right) each step it
    /// crosses.
    pub(in crate::app) fn rack_step(&mut self, i: usize, k: u32, right: bool) {
        self.state.rack.select_only(i);
        self.focus_channel(i);
        let s = &mut self.state;
        s.piano.clear_selection();
        // One undo step for the press and the painting that follows (`rack::set_step`).
        crate::rack::grow_for_step(s, k);
        if crate::prefs::check(&crate::prefs::BOTH_MOUSE_BUTTONS) {
            crate::rack::set_step(s, i, k, !right);
        } else {
            crate::rack::toggle_step(s, i, k);
        }
        self.drag = Some(Drag::RackPaint {
            row: i,
            on: !right,
            last: k,
        });
    }

    /// Speaker (spec: ui/channel-rack.md §7): plays the current pattern; while it plays, pauses / resumes.
    pub(in crate::app) fn rack_speaker(&mut self) {
        match self.state.session.transport.state() {
            TransportState::Playing if !self.state.song_mode() => {
                self.state.session.transport.pause()
            }
            TransportState::Paused if !self.state.song_mode() => {
                self.state.session.transport.resume()
            }
            _ => {
                if self.state.session.transport.playing() {
                    self.state.session.transport.stop();
                }
                self.state.set_song_mode(false);
                self.start_playback();
            }
        }
        self.release_transport_keys();
    }

    /// Graph editor click / drag at a screen point (spec: ui/channel-rack.md §14).
    pub(in crate::app) fn rack_graph_at(&mut self, (x, y): (f32, f32)) {
        let Some(b) = views::rack::graph_bars(&self.state) else {
            return;
        };
        let Some(k) = views::rack::step_at(&self.state, x) else {
            return;
        };
        let v = ((b.bottom() - y) / b.h).clamp(0.0, 1.0);
        if let Some(t) = crate::rack::graph_set(&mut self.state, k, v) {
            self.hint = Cow::Owned(t);
        }
        self.invalidate();
    }

    /// Channel rack left clicks (spec: ui/channel-rack.md §7-15, §22). Returns whether `a` was one.
    pub(in crate::app) fn rack_act(&mut self, a: &Action) -> bool {
        use crate::rack as rk;
        let (shift, ctrl, alt) = (self.shift, self.ctrl, self.alt);
        let now = crate::anim::now();
        let double = matches!(&self.rack_click, Some((p, t)) if p == a && now.duration_since(*t).as_millis() < 400);
        if matches!(
            a,
            Action::RackSelect(_)
                | Action::RackMixer(_)
                | Action::SamplerRoute(_)
                | Action::SamplerPitch(_)
        ) {
            self.rack_click = if double { None } else { Some((a.clone(), now)) };
        }
        let mouse = self.mouse;
        match *a {
            Action::SamplerRoute(i) => {
                if double {
                    crate::typein_ui::open(
                        &mut self.state,
                        crate::typein::Target::RackTrack(i),
                        mouse,
                    );
                } else {
                    let v0 = self
                        .state
                        .session
                        .project
                        .channels
                        .get(i)
                        .map_or(0, |c| c.mixer_track);
                    self.drag = Some(Drag::RackMixer {
                        ch: i,
                        y0: mouse.1,
                        v0,
                    });
                }
            }
            Action::SamplerPitch(row) => {
                if double {
                    crate::typein_ui::open(
                        &mut self.state,
                        crate::typein::Target::RackPitch(row),
                        mouse,
                    );
                } else if let Some(v0) = self
                    .state
                    .session
                    .project
                    .channels
                    .get(row)
                    .map(|c| c.pitch_cents)
                {
                    self.drag = Some(Drag::SamplerPitch {
                        row,
                        y0: mouse.1,
                        v0,
                    });
                }
            }
            Action::RackSelect(i) => {
                if double {
                    self.state.rack.sel = rk::shown(&self.state.session).into_iter().collect();
                } else if shift {
                    let sel = &mut self.state.rack.sel;
                    if !sel.remove(&i) {
                        sel.insert(i);
                    }
                } else {
                    self.state.rack.select_only(i);
                    self.focus_channel(i);
                    self.drag = Some(Drag::RackSel { from: i });
                }
            }
            Action::ChannelSelect(i) => {
                if shift {
                    let at = views::rack::name_rect(&self.state, i).map_or(mouse, |r| (r.x, r.y));
                    rk::open_box(&mut self.state, rk::RBox::Channel(i), at);
                } else if !ctrl {
                    self.state.rack.select_only(i);
                    self.focus_channel(i);
                    self.toggle_channel_window(i);
                }
            }
            Action::ChannelEnable(i) => {
                let s = &mut self.state;
                if ctrl || alt {
                    rk::solo(s, i);
                } else if shift {
                    s.message = rk::lock(s, i).or(s.message.take());
                } else {
                    rk::toggle_mute(s, i);
                }
            }
            Action::Step(i, k) => self.rack_step(i, k, false),
            Action::RackMixer(i) => {
                let s = &mut self.state;
                if double {
                    if let Some(t) = s.session.project.channels.get(i).map(|c| c.mixer_track) {
                        s.selected_mixer = t;
                        s.raise(Win::Mixer);
                    }
                } else {
                    let v0 = s
                        .session
                        .project
                        .channels
                        .get(i)
                        .map_or(0, |c| c.mixer_track);
                    self.drag = Some(Drag::RackMixer {
                        ch: i,
                        y0: mouse.1,
                        v0,
                    });
                }
            }
            Action::RackOptions => {
                let r = views::rack::rect(&self.state);
                let (title, _) = views::frame_rects(&self.state, Win::ChannelRack, r);
                let p = rk::options_menu(&self.state, title.x + 98.0, title.y + TITLE_H);
                self.state.playlist.popup = Some(p);
            }
            Action::RackFilter => {
                let p = rk::filter_menu(&self.state.session, mouse.0, mouse.1 + 8.0);
                self.state.playlist.popup = Some(p);
            }
            Action::RackDots => {
                self.drag = Some(Drag::RackDots {
                    x0: mouse.0,
                    p0: self.state.rack.name_pct,
                })
            }
            Action::RackSpeaker => self.rack_speaker(),
            Action::RackLen => {
                self.drag = Some(Drag::RackLen {
                    y0: mouse.1,
                    v0: rk::len_value(&self.state.session),
                })
            }
            Action::RackLoop => rk::toggle_loop_mode(&mut self.state),
            Action::RackGraph => self.state.rack.graph_open = !self.state.rack.graph_open,
            Action::RackLoopBox(i) => {
                self.state
                    .session
                    .history
                    .end_run_of(crate::history::Run::Loop(i));
                self.drag = Some(Drag::RackLoopLen {
                    row: i,
                    y0: mouse.1,
                    v0: rk::loop_box_value(&self.state.session, i),
                });
            }
            Action::RackGraphArea => {
                crate::rack::graph_step(&mut self.state);
                self.rack_graph_at(mouse);
                self.drag = Some(Drag::RackGraph);
            }
            Action::RackGraphTab(i) => {
                self.state.rack.graph_tab = rk::Tab::ALL[i.min(rk::Tab::ALL.len() - 1)]
            }
            Action::RackFill(h) => rk::fill_hit(&mut self.state, h),
            _ => return false,
        }
        self.invalidate();
        true
    }

    /// Channel rack right clicks (spec: ui/channel-rack.md §8-19). Returns whether `a` was one.
    pub(in crate::app) fn rack_right(&mut self, a: &Action) -> bool {
        use crate::knobs::KnobId;
        use crate::rack as rk;
        let (x, y) = self.mouse;
        if let Action::SamplerRoute(row) = *a {
            crate::typein_ui::open(
                &mut self.state,
                crate::typein::Target::RackTrack(row),
                (x, y),
            );
            self.invalidate();
            return true;
        }
        if let Action::SamplerPitch(row) = *a {
            crate::typein_ui::open(
                &mut self.state,
                crate::typein::Target::RackPitch(row),
                (x, y),
            );
            self.invalidate();
            return true;
        }
        let s = &self.state;
        let popup = match *a {
            Action::ChannelSelect(i) => rk::channel_menu(s, i, x, y),
            Action::ChannelEnable(i) => rk::led_menu(s, i, self.automation_target(a), x, y),
            Action::RackMixer(i) => rk::mixer_menu(s, i, self.automation_target(a), x, y),
            Action::Knob(k @ (KnobId::ChanVol(_) | KnobId::ChanPan(_) | KnobId::Swing)) => {
                rk::knob_menu(s, k, self.automation_target(a), x, y)
            }
            Action::RackFilter => rk::filter_edit_menu(&s.session, x, y),
            Action::RackLen => rk::length_menu(&s.session, x, y),
            Action::RackLoop => rk::loop_menu(s, x, y),
            Action::RackSelect(i) => {
                let sel = &mut self.state.rack.sel;
                if !sel.remove(&i) {
                    sel.insert(i);
                }
                return true;
            }
            Action::Step(i, k) => {
                self.rack_step(i, k, true);
                return true;
            }
            Action::RackGraphArea => {
                crate::rack::graph_step(&mut self.state);
                self.rack_graph_at((x, y));
                self.drag = Some(Drag::RackGraph);
                return true;
            }
            _ => return false,
        };
        self.state.playlist.popup = Some(popup);
        true
    }

    /// Channels whose deletion was confirmed go now (spec: ui/channel-rack.md §18).
    pub fn rack_pending(&mut self) {
        if let Some(rows) = self.state.rack.delete_now.take() {
            crate::rack::delete_step(self, &rows);
        }
    }

    /// Rack rows were renumbered (`m(old) = new`, `None` = deleted): hosted plugins, their windows and playback follow.
    pub fn remap_rows(&mut self, m: &dyn Fn(usize) -> Option<usize>) {
        self.release_transport_keys();
        self.midi_release_all();
        self.host(|s| remap_rows_in(s, m));
    }

    /// A row's hosted instrument for cloning: (available plugin index, saved state).
    pub fn plugin_copy(&self, r: usize) -> Option<(usize, Vec<u8>)> {
        let ch = self.state.session.project.channels.get(r)?;
        let name = match ch.kind {
            ChannelKind::Sampler | ChannelKind::AudioClip => {
                crate::plugins::HAZE_SAMPLER.to_string()
            }
            // A hosted plugin is found by its identity (a wrapped channel's plugin name is the wrapper's).
            ChannelKind::Plugin => {
                let d = self.state.session.plugins.descriptor(r)?;
                let index = self.state.session.plugins.index_of_uid(&d.uid())?;
                return Some((index, self.state.session.plugins.state(r)?));
            }
            _ => return None,
        };
        let index = self.state.session.plugins.index_of(&name)?;
        let blob = self.state.session.plugins.state(r)?;
        Some((index, blob))
    }

    /// Host a copy of an instrument (`plugin_copy`) on row `row`.
    pub fn plugin_paste(&mut self, row: usize, index: usize, blob: &[u8]) {
        self.host(|s| plugin_paste_in(s, row, index, blob));
    }
}

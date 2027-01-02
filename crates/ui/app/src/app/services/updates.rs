// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl App {
    /// `playback_damage` for a given state (tests and the paint benchmark play without a device).
    pub fn show_playback(&mut self, now: Shown) {
        let old = std::mem::replace(&mut self.shown, now.clone());
        let threshold = crate::activity::threshold_db();
        let channel_peaks = self.state.session.transport.take_channel_peaks();
        let channel_peaks = if now.playing && !now.paused {
            &channel_peaks[..]
        } else {
            &[]
        };
        if self
            .state
            .rack_activity
            .update(channel_peaks, crate::anim::now(), threshold)
        {
            self.damage_live(Live::ChannelMeter);
        }
        if (now.playing && !now.paused && now.song) || self.state.playlist.activity.fading() {
            let peaks = if now.playing && !now.paused && now.song {
                self.state.session.transport.take_playlist_peaks()
            } else {
                Vec::new()
            };
            if self
                .state
                .playlist
                .activity
                .update(&peaks, crate::anim::now(), threshold)
                && let Some(grid) = self.pl_grid
            {
                self.damage_rect(views::playlist::scroll_parts(&self.state, grid).heads);
            }
        }
        if (old.playing && old.song && !old.paused) && (!now.playing || !now.song || now.paused) {
            // Discard any peaks queued ahead of the device when playback stops or pauses.
            let _ = self.state.session.transport.take_playlist_peaks();
        }
        // The song looped back to its start: the initial values again (spec: ui/settings-choices.md "Advanced:
        // Initialize controls automatically"). The engine sets them itself there; the project follows, so the controls
        // show them.
        let looped = now.playing
            && old.playing
            && now.song
            && old.song
            && !now.paused
            && now.tick < old.tick;
        if looped && crate::init::apply(&mut self.state.session) {
            self.invalidate();
        }
        if now.playing != old.playing || now.paused != old.paused || now.song != old.song {
            self.auto_scroll();
            return self.invalidate();
        }
        if now.tempo != old.tempo {
            self.damage_band(TEMPO_RECT);
        }
        if !now.playing {
            return;
        }
        if !now.paused
            && self.state.shown(Win::PianoRoll)
            && let Some(g) = self.piano_geom()
        {
            let before = views::piano::active_notes(&self.state, old.tick, old.song, &old.sounding);
            let after = views::piano::active_notes(&self.state, now.tick, now.song, &now.sounding);
            let notes = piano::notes(&self.state.session);
            let damage: Vec<_> = before
                .iter()
                .filter(|i| !after.contains(i))
                .chain(after.iter().filter(|i| !before.contains(i)))
                .filter_map(|&i| g.note_rect(&notes[i]))
                .collect();
            for r in damage {
                self.damage_rect(r);
            }
        }
        if now.tick != old.tick {
            self.damage_live(Live::Clock);
            let (pl, piano, rack) = (
                self.state.shown(Win::Playlist),
                self.state.shown(Win::PianoRoll),
                self.state.shown(Win::ChannelRack),
            );
            if now.song
                && pl
                && let Some(g) = self.pl_grid
            {
                self.damage_rect(views::playlist::scroll_parts(&self.state, g).heads);
                if views::playlist::active_picker_sources(
                    &self.state,
                    old.playing,
                    old.song,
                    old.tick,
                ) != views::playlist::active_picker_sources(
                    &self.state,
                    now.playing,
                    now.song,
                    now.tick,
                ) && let Some(pick) = views::playlist::picker_rect(&self.state)
                {
                    self.damage_rect(pick);
                }
                let pg = crate::playlist::PGeom::new(&self.state, g);
                // The playhead line and the ruler's song-position triangle (and the marker lane between them).
                let top = g.y - 22.0 - crate::playlist::MARKER_H;
                for t in [old.tick, now.tick] {
                    // Cover the full canonical playhead head, directional glow trail, and beam.
                    let x = pg.x_of(t as f32);
                    self.damage_rect(Rect::new(
                        x - ui::kit::playhead::DAMAGE_LEFT,
                        top,
                        ui::kit::playhead::DAMAGE_WIDTH,
                        g.bottom() - top,
                    ));
                }
            }
            if piano && let Some(g) = self.piano_geom() {
                let grid = g.grid;
                // In song mode the piano roll's playhead is where its pattern plays, while a clip of it does.
                let at = |t: f64| {
                    if now.song {
                        piano::pattern_tick_in_song(&self.state.session, t)
                    } else {
                        Some(t)
                    }
                };
                let xs: Vec<f32> = [at(old.tick), at(now.tick)]
                    .into_iter()
                    .flatten()
                    .map(|t| g.x_of(t as f32))
                    .collect();
                let ruler_top = grid.y - 22.0;
                for &x in &xs {
                    self.damage_rect(Rect::new(
                        x - ui::kit::playhead::DAMAGE_LEFT,
                        ruler_top,
                        ui::kit::playhead::DAMAGE_WIDTH,
                        grid.bottom() - ruler_top,
                    ));
                }
                // A note held while recording grows from the old playhead to the new one (spec: ui/recording.md Â§2).
                if let [a, b] = xs[..]
                    && self.state.session.rec.holding()
                {
                    self.damage_rect(Rect::new(
                        a.min(b) - 2.0,
                        grid.y,
                        (a - b).abs() + 5.0,
                        grid.h,
                    ));
                }
            }
            if !now.song && rack {
                for r in views::rack::step_columns(&self.state, old.tick, now.tick) {
                    self.damage_rect(r);
                }
            }
            self.auto_scroll();
        }
        if now.sounding != old.sounding {
            self.damage_live(Live::Sounding);
            if self.state.shown(Win::PianoRoll)
                && let Some(channel) = piano::channel(&self.state)
            {
                let keys: Vec<i32> = old
                    .sounding
                    .iter()
                    .filter(|p| !now.sounding.contains(p))
                    .chain(now.sounding.iter().filter(|p| !old.sounding.contains(p)))
                    .filter(|&&(ch, _)| ch == channel)
                    .map(|&(_, key)| i32::from(key))
                    .collect();
                self.damage_piano_keys(keys);
            }
        }
    }

    /// General â–¸ Miscellaneous checks that follow a change, on every tick and before a frame: "Select first channel with
    /// notes when the pattern changes" (`App::pattern_tick`), "Auto zoom in piano roll" (`piano::open_tick`). Also the
    /// theme's rule for new clips' channel colours, which the code making them reads from the state.
    /// The output device opened (again, or another one: a fallback, a driver set to another rate): hosted plugins move
    /// to its rate.
    pub(in crate::app) fn follow_device(&mut self) {
        let opens = crate::device::opens();
        if opens == self.device_opens {
            return;
        }
        self.device_opens = opens;
        if let Some(rate) = crate::device::last().map(|i| i.rate) {
            self.state.session.plugins.set_rate(rate);
            self.state.settings.rate = Some(rate);
        }
    }

    pub(in crate::app) fn follow_settings(&mut self) {
        self.pattern_tick();
        if crate::piano::open_tick(&mut self.state) {
            self.invalidate();
        }
        let clips = self.clip_colors();
        if self.state.session.clip_colors != clips {
            self.state.session.clip_colors = clips;
        }
    }

    /// Periodic housekeeping; returns whether a repaint is needed.
    pub fn tick(&mut self) -> bool {
        session::play_trace::report_if_due();
        // Whatever the session reported has been followed by the views where it happened (`crate::follow::around`).
        debug_assert_eq!(
            self.state.session.touched,
            Default::default(),
            "views left to follow"
        );
        self.dialog_tick();
        self.sync_sampler_waveforms_tick();
        self.project_save_tick();
        self.recovery_tick();
        self.plugin_install_tick();
        let prev_notify_bounds = views::notifications::stack_bounds(&self.state);
        if self.state.notifications.tick(std::time::Instant::now()) {
            if let Some(r) = prev_notify_bounds {
                self.damage_rect(r);
            }
            if let Some(r) = views::notifications::stack_bounds(&self.state) {
                self.damage_rect(r);
            }
        }
        // Things the interface added get their ids before anything looks them up (`control::ids`).
        let events = crate::ui_events::take_ui_events();
        if events.contains(crate::ui_events::UiEvent::AsyncWork)
            && self.state.session.samples.take_display_updates()
        {
            for win in [Win::Playlist, Win::ChannelRack, Win::Browser] {
                if self.state.shown(win) {
                    self.damage_win(win);
                }
            }
            if let Some(ref mut ghost) = self.state.browser_drag
                && ghost.wave.is_none()
                && let Some(path) = ghost.wave_path.clone()
            {
                let wave = self
                    .state
                    .session
                    .samples
                    .display_wave(&self.state.session.settings, &path);
                ghost.attach_wave(wave.as_ref());
                if ghost.wave.is_some() {
                    let bounds = crate::views::drag_preview::ghost_bounds(ghost, self.state.screen);
                    self.damage_rect(bounds);
                }
            }
        }
        let mut completed = self.drop_imports.drain();
        if self.modal_open() {
            self.deferred_drop_results.extend(completed);
        } else {
            completed.append(&mut self.deferred_drop_results);
            for result in completed {
                self.complete_audio_drop(result);
            }
        }
        for preview in self.drop_imports.drain_previews() {
            self.complete_audio_preview(preview);
        }
        let edited = self.observe_project_save_revision();
        let s = &mut self.state;
        s.session
            .control
            .settle_tick(&mut s.session.project, edited);
        // Note properties close when the piano roll shows another pattern (spec: ui/piano-note-properties.md Â§1).
        if crate::note_props::follow(s) {
            self.invalidate();
        }
        self.control_tick();
        self.plugin_tick();
        // Playback loops over the time selection, as it is now (spec: ui/recording.md Â§5).
        self.sync_loop_range();
        #[cfg(all(plugin_windows, not(windows)))]
        self.lift_input();
        if events.contains(crate::ui_events::UiEvent::MasterMeter)
            || self.state.monitor.active()
            || self.state.session.transport.has_master_signal()
        {
            let (tp, rate) = (
                &self.state.session.transport,
                self.state.session.transport.sample_rate(),
            );
            let now = std::time::Instant::now();
            let mut dirty = self
                .state
                .monitor
                .update(now, rate, || tp.take_peaks(), |b| tp.tap(b));
            dirty |= self
                .state
                .monitor
                .note_true_peaks(now, tp.take_true_peaks());
            if dirty {
                self.monitor_dirty = true;
                self.damage_band(MONITOR_RECT);
            }
        }
        if let Some(e) = self.state.session.transport.take_error() {
            self.state.message = Some(format!("Audio: {e}"));
            self.invalidate();
        }
        self.follow_device();
        // Options â–¸ Focus selected channel on playback and Auto switch display filter (spec: ui/channel-rack.md Â§17).
        let playing = self.state.session.transport.playing();
        if crate::piano_tools::locate_tick(&mut self.state) {
            self.invalidate();
        }
        let rack_before = (!self.state.is_detached(Win::ChannelRack))
            .then(|| crate::views::rack::bounds(&self.state));
        let rack_focused = crate::rack::focus_tick(&mut self.state, playing);
        let rack_filtered = crate::rack::filter_tick(&mut self.state);
        if rack_filtered {
            if let Some(before) = rack_before {
                self.damage_rect(before);
            }
            self.damage_win(Win::ChannelRack);
        } else if rack_focused {
            self.damage_win(Win::ChannelRack);
        }
        self.record_tick();
        self.audio_log.tick(&self.state.session.settings);
        self.update_tick();
        // CPU panel (spec: ui/main-window.md Â§13) and the Plugin performance monitor: a reading at the panel's refresh
        // rate.
        let now = crate::anim::now();
        self.rack_drag_scroll_tick(now);
        self.playlist_drag_scroll_tick(now);
        self.recovery_capture_tick(now);
        self.song_pos_tick(now);
        self.hold_tick(now);
        self.ease_tick(now);
        self.cables_tick(now);
        self.motion_tick();
        self.marquee_tick(now);
        self.browser_play_tick(now);
        self.browser_index_tick();
        self.backup_tick(now);
        self.work_tick(now);
        self.song_info_tick(now);
        self.auto_close_tick(now);
        #[cfg(target_os = "linux")]
        self.audio_log_tick();
        // Audio â–¸ CPU â–¸ Auto-bypass when silent, for every slot whose own switch is on (spec: audio/auto-bypass.md).
        engine::engine::auto_bypass::set_enabled(crate::prefs::check(&crate::prefs::SMART_DISABLE));
        self.follow_settings();
        if self.state.cpu.due(now) {
            let tp = &self.state.session.transport;
            let load = tp.playing().then(|| tp.load()).filter(|_| !tp.paused());
            // Every stream's engine voices and every hosted instrument's (spec: audio/voices.md Â§5).
            let voices = tp.engine_voices() + self.state.session.plugins.voices();
            // Every dropout, and those heard (over sound), each of which turns the count red for a moment.
            let heard = tp.heard_dropouts();
            let dropouts = tp.underruns().max(heard);
            self.state.cpu.plugin_late = tp.plugin_late();
            if self.state.shown(Win::Perf) {
                let src = self.perf_sources();
                if self.state.perf.read(now, src) {
                    self.damage_win(Win::Perf);
                }
            }
            if self.state.cpu.update(now, load, voices, dropouts, heard) {
                self.damage_band(CPU_RECT);
                let (x, y) = self.mouse;
                if self
                    .top_hit(x, y)
                    .is_some_and(|h| h.action == Action::CpuPanel)
                {
                    self.hint = Cow::Owned(self.state.cpu.hint());
                    self.damage_band(HINT_RECT);
                }
                if self.state.settings.open
                    && self.state.settings.tab == views::settings::AUDIO
                    && self.audio_status()
                {
                    self.invalidate();
                }
            }
        }
        // View FPS: the panel is painted every frame, so it reads the rate the interface can keep up (the display's
        // refresh while nothing is slow), not just how often something else changed.
        if self.state.cpu.fps_view {
            self.damage_band(CPU_RECT);
        }
        // The tapper's pad fades back after a tap (spec: ui/tempo-tapper.md Â§4).
        if self.state.tapper.fade(now) && self.state.shown(Win::Tapper) {
            self.damage_rect(views::tapper::pad_rect(&self.state));
        }
        // Mixer meters (spec: ui/mixer.md Â§9): driven by Mixer/Playback events or active decay.
        if events.contains(crate::ui_events::UiEvent::Mixer)
            || self.state.session.transport.playing()
            || self.state.mixer.meters.iter().any(|m| m.active())
            || self.state.mixer.activity.fading()
            || !self.state.volume_automation.is_empty()
            || crate::mixer::waves_active(&self.state)
        {
            let peaks = self.state.session.transport.take_track_peaks();
            let volumes = if self.state.session.transport.playing() {
                self.state.session.transport.volume_automation()
            } else {
                Vec::new()
            };
            if self.state.volume_automation != volumes {
                self.state.volume_automation = volumes;
                for window in [Win::Mixer, Win::ChannelRack, Win::Plugin] {
                    if self.state.shown(window) {
                        self.damage_win(window);
                    }
                }
            }
            let meters = crate::mixer::feed_meters(&mut self.state, &peaks);
            let waves = if self.state.mixer.waveforms {
                let (cursor, rate, bins) = self.state.session.transport.take_waveforms();
                let playing = self.state.session.transport.playing();
                let changed = crate::mixer::feed_waveforms(
                    &mut self.state,
                    cursor,
                    rate,
                    &bins,
                    playing,
                    now,
                );
                self.state.session.transport.recycle_waveforms(bins);
                changed
            } else {
                false
            };
            if (meters || waves) && self.state.shown(Win::Mixer) {
                self.damage_live(Live::Meter);
            }
        }
        if crate::playlist::follow_audio(&mut self.state.session) {
            self.damage_win(Win::Playlist);
        }
        // Resumed from a Marker pause: playback counts as started on the marker, so Stop returns there (spec:
        // audio/transport.md "Time markers in SONG mode").
        if let Some(t) = self.state.session.transport.take_marker_resumed() {
            self.state.session.song_pos = t;
            self.damage_win(Win::Playlist);
        }
        let _ = crate::rack::sync_playback(&mut self.state.session);
        // Sample the playhead when the window actually paints, after the OS
        // dispatches the redraw. Until then, only request a frame.
        let transport = &self.state.session.transport;
        self.has_damage()
            || (transport.playing() && !transport.paused())
            || self.playback_state_changed()
            || self.activity_needs_frame()
    }

    /// Update playback damage immediately before taking the frame's damage.
    pub fn prepare_playback_frame(&mut self) {
        if self.state.session.transport.playing()
            || self.playback_state_changed()
            || self.activity_needs_frame()
        {
            self.playback_damage();
        }
    }

    fn activity_needs_frame(&self) -> bool {
        self.state.rack_activity.fading() || self.state.playlist.activity.fading()
    }

    fn playback_state_changed(&self) -> bool {
        let transport = &self.state.session.transport;
        self.shown.playing != transport.playing()
            || self.shown.paused != transport.paused()
            || self.shown.song != transport.song()
    }
}

#[cfg(test)]
mod playback_frame_tests {
    use super::*;

    #[test]
    fn playback_state_is_sampled_when_preparing_the_frame() {
        let mut app = App::new(None);
        app.prepare_playback_frame();
        let previous = app.state.session.transport.song();
        app.state
            .session
            .transport
            .set_preferred_song_mode(!previous);
        assert!(app.playback_state_changed());
        assert!(app.tick(), "a transport change requests a frame");
        assert_eq!(
            app.shown.song, previous,
            "the event-loop tick does not sample the frame"
        );
        app.prepare_playback_frame();
        assert_eq!(app.shown.song, !previous);
        assert!(!app.playback_state_changed());
    }

    #[test]
    fn delayed_redraw_uses_the_latest_transport_position() {
        let mut app = App::new(None);
        app.state.session.transport.pretend_at(96.0, true);
        app.prepare_playback_frame();
        assert_eq!(app.frame_info().tick, 96.0);

        // The event-loop tick requests a redraw, which may be dispatched later.
        assert!(app.tick());
        app.state.session.transport.pretend_at(192.0, true);
        app.state.playlist_bar_w *= 2.0;
        app.state.playlist_scroll.0 = 40.0;
        app.prepare_playback_frame();
        assert_eq!(app.frame_info().tick, 192.0);
        assert_eq!(app.shown.tick, 192.0);
    }
}

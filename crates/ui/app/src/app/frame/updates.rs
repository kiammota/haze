use crate::app::*;

impl App {
    /// True when short-interval scheduling is needed for playback/animations or pending UI work.
    /// One-shot CPU panel deadlines are separate; without either, the loop rests in `ControlFlow::Wait`.
    pub fn needs_schedule(&self) -> bool {
        self.animating() || crate::ui_events::has_pending_ui_events() || self.has_damage()
    }

    /// The next one-shot refresh needed to finish a time-based CPU panel update.
    pub fn next_cpu_panel_update(&self, now: std::time::Instant) -> Option<std::time::Instant> {
        self.state.cpu.next_panel_update(now)
    }

    /// Reasons the shell may need periodic scheduling. Kept for idle-wakeup diagnostics; callers
    /// should use this only for instrumentation, not to add timers or polling to the event loop.
    pub fn idle_wake_diagnostics(&self) -> (bool, bool, bool, bool, bool, bool) {
        (
            self.state.session.transport.playing(),
            self.state.session.transport.has_master_signal(),
            self.state.monitor.active() || self.state.mixer.meters.iter().any(|m| m.active()),
            self.loading(),
            !self.state.session.ext_pending.is_empty(),
            crate::ui_events::has_pending_ui_events() || self.has_damage(),
        )
    }

    /// `playback_damage` for a given state (tests and the paint benchmark play without a device).
    pub fn show_playback(&mut self, now: Shown) {
        let old = std::mem::replace(&mut self.shown, now.clone());
        if (now.playing && !now.paused && now.song) || self.state.playlist.lights_fading() {
            let peaks = if now.playing && !now.paused && now.song {
                self.state.session.transport.take_playlist_peaks()
            } else {
                Vec::new()
            };
            if self.state.playlist.update_lights(&peaks, crate::anim::now()) {
                if let Some(grid) = self.pl_grid {
                    self.damage_rect(views::playlist::scroll_parts(&self.state, grid).heads);
                }
            }
        }
        // The song looped back to its start: the initial values again (spec: ui/settings-choices.md "Advanced:
        // Initialize controls automatically"). The engine sets them itself there; the project follows, so the controls
        // show them.
        let looped = now.playing && old.playing && now.song && old.song && !now.paused && now.tick < old.tick;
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
        if now.tick != old.tick {
            self.damage_live(Live::Clock);
            let (pl, piano, rack) =
                (self.state.shown(Win::Playlist), self.state.shown(Win::PianoRoll), self.state.shown(Win::ChannelRack));
            if now.song && pl {
                if let Some(g) = self.pl_grid {
                    self.damage_rect(views::playlist::scroll_parts(&self.state, g).heads);
                    let pg = crate::playlist::PGeom::new(&self.state, g);
                    // The playhead line and the ruler's song-position triangle (and the marker lane between them).
                    let top = g.y - 22.0 - crate::playlist::MARKER_H;
                    for t in [old.tick, now.tick] {
                        // The flag's outline reaches x + 10.5 (views/playlist.rs ruler_paint).
                        let x = pg.x_of(t as f32);
                        self.damage_rect(Rect::new(x - 8.0, top, 20.0, g.bottom() - top));
                    }
                }
            }
            if piano {
                if let Some(g) = self.piano_geom() {
                    let grid = g.grid;
                    // In song mode the piano roll's playhead is where its pattern plays, while a clip of it does.
                    let at =
                        |t: f64| if now.song { piano::pattern_tick_in_song(&self.state.session, t) } else { Some(t) };
                    let xs: Vec<f32> =
                        [at(old.tick), at(now.tick)].into_iter().flatten().map(|t| g.x_of(t as f32)).collect();
                    for &x in &xs {
                        self.damage_rect(Rect::new(x - 2.0, grid.y, 5.0, grid.h));
                    }
                    // A note held while recording grows from the old playhead to the new one (spec: ui/recording.md Â§2).
                    if let [a, b] = xs[..]
                        && self.state.session.rec.holding()
                    {
                        self.damage_rect(Rect::new(a.min(b) - 2.0, grid.y, (a - b).abs() + 5.0, grid.h));
                    }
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
        }
    }

    /// The monitor is moving (a signal or a decay), or the tapper's pad fading, or the CPU panel counting frames (View
    /// FPS): the shell should tick at animation rate.
    pub fn animating(&self) -> bool {
        self.state.session.transport.playing()
            || self.state.session.transport.has_master_signal()
            || matches!(self.drag, Some(Drag::SongPosHold { .. }))
            || self.state.monitor.active()
            || self.state.mixer.meters.iter().any(|m| m.active())
            || crate::mixer::waves_active(&self.state)
            || self.state.playlist.lights_fading()
            || self.loading()
            || self.plugin_windows_busy()
            || self.state.tapper.flash_at.is_some()
            || self.song_info_fading()
            || self.state.cables.borrow().moving()
            || self.state.motion.borrow().moving()
            || self.hold.is_some()
            || self.smooth.running()
            || !self.state.session.ext_pending.is_empty()
            || self.remote.busy()
            || self.state.browser_marquee.borrow().is_some()
            || self.state.browser_play.is_some()
            || self.state.browser_fade.is_some()
            || self.state.cpu.fps_view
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

    /// The current theme's rule for the colours of new audio and automation clips' channels (read-only): the applied
    /// `.flstheme`'s `OverrideClips` ("Audio and automation clips use note colors", which the Theme page toggles; off
    /// for the stock Dark theme used without a file) and its note colours.
    /// Spec: ui/settings-choices.md "Light mode and clip note colours (2026-10-16)".
    pub fn clip_colors(&self) -> crate::clip_colors::ClipColors {
        crate::clip_colors_ui::of(&self.state.fl_theme())
    }

    /// The mixer's cables swing until still: step them and repaint where they were and are.
    /// The interface's motions (`crate::motion`): what last paint drew moving is painted again, the drag tag swings
    /// after the mouse, and closed menus open afresh next time.
    pub(in crate::app) fn motion_tick(&mut self) {
        let s = &mut self.state;
        let drag = s.browser_drag.as_ref().map(|(_, x, y)| (*x, *y));
        s.note_closed_menus();
        let m = s.motion.get_mut();
        let tag = m.tag_tick(drag);
        let live = m.damage().to_vec();
        for l in live {
            match l.win {
                None => self.damage_rect(l.r),
                w => self.mark_detached(w),
            }
        }
        if let Some(r) = tag {
            match self.state.drag_on.filter(|&w| self.state.is_detached(w)) {
                // The drag tag over a detached window swings there.
                Some(w) => self.mark_detached(Some(w)),
                None => self.damage_rect(r),
            }
        }
    }

    /// Periodic housekeeping; returns whether a repaint is needed.
    pub fn tick(&mut self) -> bool {
        // Whatever the session reported has been followed by the views where it happened (`crate::follow::around`).
        debug_assert_eq!(self.state.session.touched, Default::default(), "views left to follow");
        self.project_save_tick();
        // Things the interface added get their ids before anything looks them up (`control::ids`).
        let events = crate::ui_events::take_ui_events();
        let mut completed = self.drop_imports.drain();
        if self.modal_open() {
            self.deferred_drop_results.extend(completed);
        } else {
            completed.append(&mut self.deferred_drop_results);
            for result in completed {
                self.complete_audio_drop(result);
            }
        }
        let edited = self.observe_project_save_revision();
        let s = &mut self.state;
        s.session.control.settle_tick(&mut s.session.project, edited);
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
            let (tp, rate) = (&self.state.session.transport, self.state.session.transport.sample_rate());
            if self.state.monitor.update(std::time::Instant::now(), rate, || tp.take_peaks(), |b| tp.tap(b)) {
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
        if crate::piano_tools::locate_tick(&mut self.state)
            | crate::rack::focus_tick(&mut self.state, playing)
            | crate::rack::filter_tick(&mut self.state)
        {
            self.invalidate();
        }
        self.record_tick();
        self.audio_log.tick(&self.state.session.settings);
        self.update_tick();
        // CPU panel (spec: ui/main-window.md Â§13) and the Plugin performance monitor: a reading at the panel's refresh
        // rate.
        let now = crate::anim::now();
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
                if self.top_hit(x, y).is_some_and(|h| h.action == Action::CpuPanel) {
                    self.hint = Cow::Owned(self.state.cpu.hint());
                    self.damage_band(HINT_RECT);
                }
                if self.state.settings.open && self.state.settings.tab == views::settings::AUDIO && self.audio_status()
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
            || crate::mixer::waves_active(&self.state)
        {
            let peaks = self.state.session.transport.take_track_peaks();
            let meters = crate::mixer::feed_meters(&mut self.state, &peaks);
            let waves = if self.state.mixer.waveforms {
                let (cursor, rate, bins) = self.state.session.transport.take_waveforms();
                let playing = self.state.session.transport.playing();
                let changed = crate::mixer::feed_waveforms(&mut self.state, cursor, rate, &bins, playing, now);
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
        self.playback_damage();
        self.has_damage()
    }

    /// Paint the whole frame (None) or only the given rects, in one pass (see `Canvas::begin_region`).
    /// What a paint shows of playback and the drags in progress.
    pub(in crate::app) fn frame_info(&self) -> views::FrameInfo {
        views::FrameInfo {
            title: self.title(),
            hint: self.hint.clone(),
            external_drop_preview: self.external_drop_preview.clone(),
            playing: self.shown.playing,
            paused: self.shown.paused,
            tick: self.shown.tick,
            song: self.shown.song,
            tempo: self.shown.tempo.unwrap_or(self.state.tempo()),
            peaks: self.state.session.transport.peaks(),
            sounding: self.shown.sounding.clone(),
            song_pos_drag: matches!(self.drag, Some(Drag::SongPos { .. })),
            clip_gain_drag: match self.drag {
                Some(Drag::Pl(crate::playlist::PlDrag::Gain { clip, .. })) => Some(clip),
                _ => None,
            },
            bar_drag: match self.drag {
                Some(Drag::Bar(d)) => Some(d),
                _ => None,
            },
        }
    }
}

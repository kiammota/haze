// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl App {
    pub fn new(path: Option<PathBuf>) -> App {
        // Each test's app looks for missing samples only in its own project's folders, never another test's.
        #[cfg(test)]
        engine::sample::set_thread_search_folders(Vec::new());
        let transport = Transport::new(crate::factory_folder::dir(&crate::settings_file::store()));
        // Tests keep the old five-channel template; a new session starts with one Lemon Sampler channel.
        #[cfg(test)]
        let project = test_project();
        #[cfg(not(test))]
        let project = default_project(&crate::settings_file::store());
        let mut piano = PianoState::default();
        let playlist = crate::playlist::PlaylistState::default();
        crate::editor_settings::restore(&mut piano);
        crate::shortcuts::bindings::Bindings::migrate_legacy(&crate::settings_file::store());
        let bindings = crate::shortcuts::bindings::Bindings::load(&crate::settings_file::store());
        let binding_warning = bindings.warnings.first().cloned();
        let mut app = App {
            #[cfg(target_os = "linux")]
            audio_watch: Default::default(),
            #[cfg(target_os = "linux")]
            audio_playing: false,
            state: State {
                pointer_focus: None,
                keyboard_follows_pointer: false,
                activity_mode: crate::editor_settings::activity_mode(),
                rack_activity: Default::default(),
                session: crate::session::Session::new(
                    project,
                    transport,
                    crate::settings_file::store(),
                ),
                editor_host: Default::default(),
                tweaks: Vec::new(),
                rack_views: Default::default(),
                plugdb: Default::default(),
                plugin_install: None,
                notifications: Default::default(),
                dock: Default::default(),
                dock_zoom: None,
                z: vec![Win::Playlist, Win::ChannelRack],
                no_focus: false,
                show_browser: true,
                browser_float: None,
                chord_held: None,
                browser_tucked: false,
                rack_scroll_x: 0.0,
                rack: Default::default(),
                rack_roll_view: false,
                plugin_channel: 0,
                plugin_moved: false,
                plugin_pos: (560.0, 260.0),
                selected_channel: 0,
                selected_mixer: 1,
                mixer: Default::default(),
                volume_automation: Vec::new(),
                menu_open: None,
                menu_sub: None,
                menu_sel: None,
                cmd_palette: Default::default(),
                lane_menu: false,
                settings: crate::settings_window::SettingsUi {
                    native: session::native::settings_shown(),
                    bindings,
                    feedback: binding_warning,
                    ..Default::default()
                },
                fl_text: saved_fl_text(),
                theme_base: saved_fl_text(),
                playlist_scroll: (0.0, 0.0),
                playlist_bar_w: crate::playlist::BAR_W,
                mixer_scroll: 0.0,
                rack_scroll: 0.0,
                browser_tab: 0,
                browser_open: crate::browser::default_open(),
                browser_folders: crate::browser::load_folders(),
                browser_names: crate::browser::load_names(),
                value_clip: None,
                browser_dirs: Default::default(),
                browser_rows_cache: Default::default(),
                cables: std::cell::RefCell::new({
                    let mut c = crate::cable::Cables::with(load_cable_cfg());
                    // General settings ▸ Animations, kept from the last run (tests keep their own thread's level).
                    if !cfg!(test) {
                        crate::anim::set_level(crate::anim::load());
                    }
                    c.animate(crate::anim::cables_swing(crate::anim::level()));
                    c
                }),
                motion: Default::default(),
                browser_scroll: 0.0,
                browser_sel: None,
                browser_pick: Default::default(),
                browser_drag: None,
                browser_search: String::new(),
                browser_search_focus: false,
                browser_search_cursor: 0,
                browser_search_anchor: None,
                perf_find_cursor: 0,
                perf_find_anchor: None,
                plugdb_find_cursor: 0,
                plugdb_find_anchor: None,
                plugdb_find_view: Default::default(),
                browser_search_view: Default::default(),
                browser_opts: crate::browser::load_opts(),
                browser_hist: Vec::new(),
                browser_hist_pos: 0,
                browser_w: crate::browser::load_width(),
                browser_split_click: None,
                browser_marquee: Default::default(),
                browser_play: None,
                browser_fade: None,
                browser_wave_rect: Default::default(),
                browser_facts: Default::default(),
                browser_favs: crate::browser::load_favs(),
                browser_index: Default::default(),
                tempo_digits: std::cell::Cell::new([f32::INFINITY; 3]),
                message: None,
                monitor: crate::monitor::Monitor::with_cfg(load_monitor_cfg()),
                cpu: crate::cpu::Cpu::saved(),
                perf: crate::perf::Perf::default(),
                tapper: Default::default(),
                container: Default::default(),
                palette: Default::default(),
                touch: Default::default(),
                events: Default::default(),
                events_back: None,
                strum: Default::default(),
                note_props: Default::default(),
                arp: Default::default(),
                piano_dlg: Default::default(),
                toggles: vec!["typing"],
                clock: crate::clock::Clock::load(),
                toolbar: crate::toolbar::Opts::load(),
                bar: crate::toolbar::Bar::load(),
                midi: Default::default(),
                link_box: None,
                multilink: Default::default(),
                auto_links: Default::default(),
                maximized: true,
                piano,
                playlist,
                global_snap: Default::default(),
                pat_ui: Default::default(),
                wins: crate::arrange::default_wins(),
                viewport: crate::viewport::WindowMetrics::default(),
                screen: (1920.0, 1080.0),
                display_scale: 1.0,
                ui_scale: 1.0,
                dialogs: Vec::new(),
                credits: Default::default(),
                detached: Vec::new(),
                detached_frames: Vec::new(),
                surface: None,
                overlay_on: None,
                drag_on: None,
                drop_on: None,
                drop_status: Default::default(),
                drop_track: None,
            },
            theme: load_theme(),
            opening: None,
            recovery: Default::default(),
            plugin_reloads: Vec::new(),
            project_save: None,
            project_save_pending: None,
            project_save_revision: 0,
            project_save_observed_dirty: false,
            project_save_status: ProjectSaveStatus::Idle,
            project_save_status_until: None,
            project_save_next: None,
            restart_requested: false,
            #[cfg(all(target_os = "linux", not(any(test, feature = "test-util"))))]
            pending_native_dialog: None,
            hits: Vec::new(),
            keep: Keep::default(),
            live: Vec::new(),
            shown: Shown::default(),
            overlays: Vec::new(),
            screens: Vec::new(),
            native: Vec::new(),
            canvas_off: (0, 0),
            popup_lift: None,
            plugin_menu: None,
            bars: Vec::new(),
            hover: None,
            pressed: None,
            armed: None,
            raise_at: None,
            armed_right: None,
            hover_rect: None,
            damage: Damage::Full,
            typing_held: Vec::new(),
            typing_blocked: Vec::new(),
            perf_typed: Vec::new(),
            typing_octave: 0,
            mouse_note: None,
            scrub_notes: Vec::new(),
            cables_at: None,
            key_velocity: TYPING_VELOCITY,
            remote: Default::default(),
            step_chord: crate::step_edit::Chord::default(),
            title_click: None,
            rack_click: None,
            wheel_at: None,
            cpu_click: None,
            hint: Cow::Borrowed(""),
            mouse: (-1.0, -1.0),
            drag: None,
            hold: None,
            smooth: Default::default(),
            warp: None,
            audio_log: Default::default(),
            updates: Default::default(),
            menu_notch: 0.0,
            row_notch: 0.0,
            step_notch: (None, 0.0),
            shift_clone: false,
            auto_close: Default::default(),
            want_minimize: false,
            want_maximize: false,
            want_close: false,
            want_exit: false,
            quit_answer: None,
            #[cfg(all(plugin_windows, target_os = "linux"))]
            unpinned: None,
            want_drag_window: false,
            resize_cursor: false,
            ctrl: false,
            shift: false,
            alt: false,
            right_down: false,
            ghost_right: None,
            rshift: false,
            repeat: false,
            code: None,
            pl_grid: None,
            scrolled: None,
            shifts: Vec::new(),
            moved: Vec::new(),
            px_scale: 1.0,
            pl_covers: Vec::new(),
            layout_painted: Vec::new(),
            debug_damage_cleanup: Vec::new(),
            piano_win: None,
            piano_grid: None,
            piano_panel: None,
            sweep: None,
            scan_queued: None,
            plugin_install_worker: None,
            osc3_look: None,
            export_reveal: false,
            pattern_render: None,
            playlist_render: None,
            device_opens: 0,
            drop_imports: crate::file_drop::Imports::new(),
            external_file_hover: None,
            external_preview_generation: 0,
            external_preview_data: None,
            external_drop_preview: None,
            rack_drag_scroll_at: None,
            playlist_drag_scroll_at: None,
            drag_pointer_vel: (0.0, 0.0),
            drag_pointer_at: None,
            drop_generation: 0,
            deferred_drop_results: Vec::new(),
            monitor_dirty: false,
        };
        // The snap settings are program settings, kept in the user folder (spec: ui/global-snap.md §6).
        let snap = crate::snap::load();
        app.state.global_snap = snap.global;
        app.state.piano.snap = snap.piano;
        app.state.playlist.snap = snap.playlist;
        crate::project_info_ui::created(&mut app.state);
        app.mark_saved();
        if let Some(p) = path {
            app.open(p);
        }
        // Warm the output and playback graph before the first note or Play.
        app.state.session.sync_live();
        app.start_recovery_discovery();
        app
    }

    pub fn title(&self) -> String {
        let s = &self.state;
        let name = s
            .session
            .project
            .info
            .title
            .clone()
            .filter(|t| !t.is_empty())
            .or_else(|| {
                s.session
                    .path
                    .as_ref()
                    .and_then(|p| p.file_stem())
                    .map(|n| n.to_string_lossy().into_owned())
            });
        match name {
            Some(n) => format!("[{n}]"),
            None => "[untitled]".into(),
        }
    }

    /// Apply a native window event through the platform-neutral viewport contract. Returns whether the UI should be
    /// redrawn. A pure move updates the snapshot (for persistence / monitor context) without repainting pixels; a
    /// resize, scale change or state transition invalidates the layout.
    pub fn update_viewport(
        &mut self,
        change: crate::viewport::WindowChange,
        viewport: crate::viewport::WindowMetrics,
    ) -> bool {
        use crate::viewport::WindowChange::*;

        let previous = self.state.viewport;
        if previous == viewport && change != Initial {
            return false;
        }
        self.state.viewport = viewport;
        if viewport.logical_size.0.is_finite()
            && viewport.logical_size.1.is_finite()
            && viewport.logical_size.0 > 0.0
            && viewport.logical_size.1 > 0.0
        {
            self.state.screen = viewport.logical_size;
        }
        if viewport.system_scale.is_finite() && viewport.system_scale > 0.0 {
            self.state.display_scale = viewport.system_scale;
        }
        if previous.logical_size != viewport.logical_size
            || previous.ui_scale != viewport.ui_scale
            || previous.monitor_size != viewport.monitor_size
        {
            self.state.sync_maximized_hosted_editors();
            self.state.adapt_layout_to_viewport();
        }

        let environment_changed = previous.logical_size != viewport.logical_size
            || previous.ui_scale != viewport.ui_scale
            || previous.system_scale != viewport.system_scale
            || previous.maximized != viewport.maximized
            || previous.monitor_size != viewport.monitor_size;
        let redraw = match change {
            Initial | Resized | ScaleFactorChanged | StateChanged => true,
            Moved => environment_changed,
            FocusChanged => false,
        };
        if redraw {
            self.invalidate();
        }
        redraw
    }

    /// Continuous auto scrolling is moving the views with playback now (on every frame, `auto_scroll`).
    pub fn scrolls_with_playback(&self) -> bool {
        let set = crate::autoscroll::get();
        set.on && set.continuous && self.shown.playing && !self.shown.paused
    }

    /// Closing the monitor resets its measurements.
    pub(in crate::app) fn close_perf(&mut self) {
        self.state.hide(Win::Perf);
        self.state.perf.reset();
        self.state.perf.finding = false;
        self.invalidate();
    }

    /// A tap at `t` seconds on the tapper's clock: it counts (§2), lights the pad (§4), clicks (the metronome's Tick,
    /// accented on the taps the beat bar shows orange, §8) and, with Apply tempo on, a new tempo becomes the project
    /// tempo (§5).
    pub(in crate::app) fn tap(&mut self, t: f64) {
        let tp = &mut self.state.tapper;
        let bpm = tp.count.tap(t);
        tp.flash_at = Some(crate::anim::now());
        tp.flash = 1.0;
        let accent = tp.count.bar().is_some_and(|(_, accent)| accent);
        #[cfg(test)]
        tp.test_clicks.push(accent);
        #[cfg(not(test))]
        self.state.session.transport.tap_click(accent);
        // A count's taps make one undo step; a new count, a new one.
        if bpm.is_none() {
            self.state.session.history.end_run();
        }
        if let Some(bpm) = bpm.filter(|_| crate::tapper::get().apply) {
            self.tempo_edit(bpm, Some(crate::history::Run::Tap));
        }
        self.damage_win(Win::Tapper);
    }

    /// Update the native drag position without initiating normal UI hover/drag actions.
    pub fn external_drop_move(&mut self, x: f32, y: f32) {
        if self.external_file_hover.is_none() || self.mouse == (x, y) {
            return;
        }
        self.mouse = (x, y);
        self.refresh_external_drop_preview();
    }

    pub fn bar(&self, t: Scroll) -> Option<Bar> {
        self.bars.iter().find(|b| b.target == t).copied()
    }

    /// Set the key held with the mouse (lit on the keyboard). With `play` it sounds as a live note, like a typing-keyboard
    /// key, until another key is held or the button is released (§8).
    /// Notes clicked or dragged in the piano roll are auditioned, except while playback runs (it is heard already).
    pub(in crate::app) fn audition(&self) -> bool {
        !self.state.session.transport.playing() || self.state.session.transport.paused()
    }

    /// Where Ctrl+V pastes (§9): the playhead when it is in view, else the left edge of the view.
    /// Delete the channel lane's control points between two x positions.
    pub(in crate::app) fn erase_control_points(&mut self, last_x: f32, x: f32) {
        let (Some(g), Some(panel)) = (self.piano_geom(), self.piano_panel) else {
            return;
        };
        let lane = self.state.piano.lane;
        let (Some(ch), Some(param)) = (piano::channel(&self.state), lane.param()) else {
            return;
        };
        let (a, b) = (last_x.min(x), last_x.max(x));
        let from = crate::piano_snap::cell(&self.state, g.tick_at(a));
        let to = crate::piano_snap::cell(&self.state, g.tick_at(b));
        if piano::erase_controls(&mut self.state.session, ch, param, from, to) > 0 {
            self.damage_rect(panel);
        }
    }

    /// Enable groups switch (toolbar, OPTIONS menu, Shift+Alt+G): the playlist's clips are deselected, as in FL.
    pub fn toggle_groups(&mut self) {
        let on = crate::enable_groups::toggle();
        self.state.playlist.sel.clear();
        self.state.message = Some(
            if on {
                "Groups enabled"
            } else {
                "Groups disabled"
            }
            .into(),
        );
        self.invalidate();
    }
}

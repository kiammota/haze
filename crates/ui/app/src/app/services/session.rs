// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

pub(in crate::app) struct PluginReload {
    row: usize,
    plugin: host::SharedPlugin,
    result: std::sync::mpsc::Receiver<Result<host::RecoveryResult, String>>,
    prepared: Option<host::RecoveryResult>,
}

impl App {
    /// Offer recovery again when a stopped plugin is opened after dismissing the warning.
    pub(crate) fn offer_plugin_reload(&mut self, row: usize) -> bool {
        let recoverable = self
            .state
            .session
            .plugins
            .hosted
            .get(&row)
            .is_some_and(|hosted| {
                hosted
                    .plugin
                    .try_lock()
                    .is_ok_and(|plugin| plugin.can_recover() && plugin.stopped().is_some())
            });
        if recoverable {
            self.show_msg(
                crate::dialog::Msg::new(
                    crate::dialog::Kind::Warning,
                    "Plugin stopped",
                    crate::dialog::spans(&[
                        "The isolated plugin stopped. Reload its last captured state?",
                    ]),
                    &[crate::dialog::Answer::Yes, crate::dialog::Answer::No],
                    crate::dialog::Then::ReloadPlugin(row),
                )
                .labelled(&["Reload", "Later"]),
            );
        }
        recoverable
    }

    /// Reload only the failed instance. The worker can take time to initialize,
    /// so the UI and the rest of the audio graph remain free to run.
    pub(in crate::app) fn reload_plugin(&mut self, row: usize) {
        if self.plugin_reloads.iter().any(|reload| reload.row == row) {
            return;
        }
        let Some(hosted) = self.state.session.plugins.hosted.get(&row) else {
            return;
        };
        let plugin = hosted.plugin.clone();
        let task = match plugin.try_lock() {
            Ok(p) if p.can_recover() && p.stopped().is_some() => p.prepare_recovery(),
            _ => return,
        };
        let task = match task {
            Ok(task) => task,
            Err(error) => {
                self.state
                    .notifications
                    .error("Plugin reload failed", error);
                return;
            }
        };
        let (send, result) = std::sync::mpsc::sync_channel(1);
        match std::thread::Builder::new()
            .name("plugin-reload".into())
            .spawn(move || {
                let _ = send.send(task());
            }) {
            Ok(_) => self.plugin_reloads.push(PluginReload {
                row,
                plugin,
                result,
                prepared: None,
            }),
            Err(error) => {
                self.state
                    .notifications
                    .error("Plugin reload failed", error.to_string());
            }
        }
    }

    fn plugin_reload_tick(&mut self) {
        let mut index = 0;
        while index < self.plugin_reloads.len() {
            if self.plugin_reloads[index].prepared.is_none() {
                match self.plugin_reloads[index].result.try_recv() {
                    Ok(Ok(prepared)) => self.plugin_reloads[index].prepared = Some(prepared),
                    Err(std::sync::mpsc::TryRecvError::Empty) => {
                        index += 1;
                        continue;
                    }
                    result => {
                        self.plugin_reloads.swap_remove(index);
                        let error = match result {
                            Ok(Err(error)) => error,
                            _ => "Reload worker stopped".into(),
                        };
                        self.state
                            .notifications
                            .error("Plugin reload failed", error);
                        continue;
                    }
                }
            }
            let row = self.plugin_reloads[index].row;
            let plugin = self.plugin_reloads[index].plugin.clone();
            let Some(hosted) = self
                .state
                .session
                .plugins
                .hosted
                .get_mut(&row)
                .filter(|h| std::sync::Arc::ptr_eq(&h.plugin, &plugin))
            else {
                self.plugin_reloads.swap_remove(index);
                continue;
            };
            let Ok(mut plugin) = plugin.try_lock() else {
                index += 1;
                continue;
            };
            let mut reload = self.plugin_reloads.swap_remove(index);
            match plugin.finish_recovery(reload.prepared.take().unwrap()) {
                Ok(()) => {
                    hosted.mark_recovered();
                    self.state.message = Some("Plugin reloaded".into());
                }
                Err(error) => {
                    self.state
                        .notifications
                        .error("Plugin reload failed", error);
                }
            }
            self.invalidate();
        }
    }

    /// FILE > New project: the Default template (spec: ui/settings-choices.md "Miscellaneous: seven more checks,
    /// Default template and Startup project"); for Empty, or a template that does not load, the built-in project.
    pub(in crate::app) fn new_project(&mut self) {
        if self.new_from_template() {
            return;
        }
        self.empty_project();
    }

    /// What the interface remembers of the old project goes when another replaces it, so none of it points into the
    /// new one: the selection, the mixer's solo memory, the scrolls, and the windows showing the old project's things.
    pub(crate) fn forget_project_ui(&mut self) {
        self.detach_recovery();
        self.release_transport_keys();
        self.drop_generation = self.drop_generation.wrapping_add(1);
        if self.project_save.is_some() {
            self.cancel_project_save();
            self.project_save_pending = None;
            if let Some(next) = self.project_save_next.take() {
                self.held_back(next);
            }
        }
        let s = &mut self.state;
        // Hosted editor rows belong to the old project and may be reused by the new one.
        for win in s.dock.windows() {
            if matches!(win, Win::Hosted(_)) {
                s.dock.remove(win);
            }
        }
        s.selected_channel = 0;
        s.selected_mixer = 1;
        crate::mixer::set_waveforms(s, false);
        s.mixer = Default::default();
        s.playlist_scroll = (0.0, 0.0);
        s.rack_scroll = 0.0;
        s.rack_scroll_x = 0.0;
        s.mixer_scroll = 0.0;
        s.rack.reset();
        for w in [
            Win::Plugin,
            Win::Events,
            Win::Container,
            Win::PluginPalette,
            Win::NoteProps,
        ] {
            s.hide(w);
        }
        crate::note_props::close(s);
        s.events_back = None;
        s.piano.reset();
        s.playlist.reset();
        s.rack_activity = Default::default();
    }

    /// Another project replaces this one (New, a MIDI file opened as a project; opening goes through
    /// `project_io::open_in`): the session's memory of it and the interface's go (`project_io::leave_in`,
    /// `forget_project_ui`).
    pub(crate) fn leave_project(&mut self) {
        crate::project_io::leave_in(&mut self.state.session);
        self.forget_project_ui();
    }

    /// The built-in new project (FILE Ã¢â€“Â¸ New with Empty, New from template Ã¢â€“Â¸ Empty).
    pub fn empty_project(&mut self) {
        self.leave_project();
        let s = &mut self.state;
        s.session.project =
            crate::locked::Locked::new(default_project(&crate::settings_file::store()));
        crate::project_info_ui::created(s);
        s.session.file = None;
        s.session.path = None;
        s.set_tempo(130.0);
        s.set_pattern(1);
        // FL's default template is saved in pattern mode.
        s.set_song_mode(false);
        s.session.control.event(
            &crate::control::By::User,
            "opened",
            "New project",
            Vec::new(),
        );
        crate::playlist::load_view(s);
        s.session.dirty = true;
        s.message = Some("New project".into());
        s.session.sync_live();
        self.mark_saved();
    }

    /// Built-in recreations write settings into the model as the file's own plugin state: HazEQ as the parametric EQ,
    /// HazeWave as Edison, retained FL effect recreations into their slots, and Lemon Trio into its channels.
    pub fn store_builtin_states(&mut self) {
        crate::project_io::store_builtin_states(&mut self.state.session);
    }

    /// Drops every hosted instance (a new or opened project); `sync_samplers` hosts the new project's samplers.
    pub fn reset_hosted(&mut self) {
        crate::project_io::reset_hosted(&mut self.state.session);
    }

    /// `loading::sync_samplers` with the views following it (tests).
    #[cfg(test)]
    pub(in crate::app) fn sync_samplers(&mut self, deadline: Option<std::time::Instant>) -> bool {
        self.host(|s| crate::loading::sync_samplers(s, deadline))
    }

    /// `f`, the plugin host's part of a tick on the session, with the views following it and the
    /// window drawn again when it asks.
    pub fn host<R>(&mut self, f: impl FnOnce(&mut crate::session::Session) -> R) -> R {
        let b = crate::follow::before(&self.state);
        let r = f(&mut self.state.session);
        if crate::follow::after(&mut self.state, b)
            | std::mem::take(&mut self.state.session.touched.repaint)
        {
            self.invalidate();
        }
        r
    }

    /// Mixer slots that hold the project file's parametric EQ are played and edited by HazEQ, started
    /// from the slot's saved state (spec: plugins/lemon-parametric-eq-2.md Ã‚Â§8). Without the plugin the engine's own EQ
    /// plays them. Edison's slots are opened as HazeWave with their sample and recording settings, and the retained FL
    /// effects in `plugins::FL_RECREATIONS` are opened by their corresponding Haze effects.
    pub fn sync_effects(&mut self) {
        self.host(sync_effects);
    }

    /// Plugin host work on the UI thread: create / open requested plugins, apply plugin-window edits to the channel.
    pub fn plugin_tick(&mut self) {
        self.plugin_reload_tick();
        // Instances follow their channels by id (an undo, a command), before rows are looked at.
        self.follow_ids(true, false);
        if std::mem::take(&mut self.state.session.retimed) {
            self.state.session.transport.stop();
        }
        // Rows gone without the app (an undone drop that made a channel, `rack::remove_last`): their instruments go.
        let len = self.state.session.project.channels.len();
        if self
            .state
            .session
            .plugins
            .hosted
            .range(len..crate::plugins::FX_KEY)
            .next()
            .is_some()
        {
            self.remap_rows(&|r| (r < len).then_some(r));
        }
        self.scan_tick();
        self.opening_tick();
        self.loading_tick();
        self.export_tick();
        crate::missing_ui::tick(self);
        crate::zipped_ui::tick(self);
        self.midi_tick();
        self.sync_midi_outs();
        self.mixer_tick();
        self.follow_ids(false, true);
        self.host_commands();
        crate::presets_ui::pending_tick(self);
        self.params_tick();
        // While a project loads, `loading_tick` starts these a few per tick.
        if self.state.session.loading.is_none() {
            self.sync_effects();
            self.sync_wrapped();
            self.sync_osc3();
            self.follow_osc3_samples();
            self.sync_citrus();
            self.sync_smith();
            self.sync_slicer();
            self.sync_drums();
            self.sync_soundfont();
            self.sync_native();
        }
        self.host(crate::control::host::sample_loads);
        // A native generator waits for its first check in a child process (`Plugins::instrument_ready`).
        if let Some(index) = self.host(crate::control::host::pending_plugin) {
            let name = self
                .state
                .session
                .plugins
                .available
                .get(index)
                .map(|a| a.desc.name.clone())
                .unwrap_or_default();
            let msg = format!("Trying {name} before its first load...");
            if self.state.message.as_deref() != Some(msg.as_str()) {
                self.state.message = Some(msg);
                self.invalidate();
            }
        }
        // Without plugin windows opening one says so.
        #[cfg(not(plugin_windows))]
        if self
            .state
            .session
            .pending_open
            .as_ref()
            .is_some_and(|&r| self.state.session.hosted_rows.contains(&r))
        {
            self.state.session.pending_open = None;
            self.state.message = Some(plugin_windows_off());
            self.invalidate();
        }
        #[cfg(plugin_windows)]
        if let Some(row) = self
            .state
            .session
            .pending_open
            .as_ref()
            .copied()
            .filter(|&r| self.state.session.hosted_rows.contains(&r))
        {
            self.state.session.pending_open = None;
            if !self.offer_plugin_reload(row)
                && let Some(info) = channel_info(&self.state.session.project, row)
            {
                match self
                    .state
                    .editor_host
                    .open_window(&mut self.state.session.plugins, row, info)
                {
                    Ok(()) => {
                        self.state.raise(Win::Hosted(row));
                        self.select_window_track(row);
                    }
                    Err(e) => {
                        self.state.message = Some(format!("Plugin: {e}"));
                        self.invalidate();
                    }
                }
            }
        }
        // Plugin housekeeping on every platform (callbacks, parameter flushes, restarts, rate changes); the plugin
        // windows' requests come with it.
        #[cfg(plugin_windows)]
        let requests = {
            if self.state.playlist.popup.is_none() {
                self.state.editor_host.frame_menu(None);
            }
            let members = self.member_infos();
            let project = &self.state.session.project;
            self.state
                .editor_host
                .idle(&mut self.state.session.plugins, |row| {
                    // A container's member (`crate::container`): its name over its slot's title.
                    if row >= crate::plugins::MEMBER_KEY {
                        return members.get(&row).cloned();
                    }
                    let info = if row >= crate::plugins::FX_KEY {
                        crate::mixer::fx_info(project, row)
                    } else {
                        channel_info(project, row)
                    };
                    info.map(|i| crate::plugin_window::ChannelInfo {
                        icon: crate::playlist::window_icon(project, row),
                        ..i
                    })
                })
        };
        // No plugin windows here, so no requests.
        #[cfg(not(plugin_windows))]
        self.state
            .editor_host
            .idle(&mut self.state.session.plugins, |_| None);
        // What was hosted on this tick takes the id of its channel or slot now, before anything moves rows.
        self.follow_ids(false, false);
        // Open plugin editors are processed while nothing plays: notes from an instrument's own keyboard sound, and an
        // effect's own playback (Tesla) too. So is the mixer while a track monitors its input (spec:
        // audio/track-io.md Ã‚Â§1 "Signal": monitoring works while stopped).
        // The system's input device opens with the output only while a track with an input chosen hears it or is
        // armed, so the microphone is not held (and shown in use) the rest of the time.
        crate::device::want_inputs(
            self.state
                .session
                .project
                .mixer
                .iter()
                .any(|m| m.audio_in >= 0 && (m.monitored() || m.armed)),
        );
        let monitoring = self
            .state
            .session
            .project
            .mixer
            .iter()
            .any(|m| m.monitored())
            && crate::device::input_source().is_some();
        let listen = self.state.editor_host.editor_open() || monitoring;
        if listen {
            self.sync_live();
        }
        self.state.session.transport.listen(listen);
        // When the editor owns the keyboard, leave presses to the plugin. Forward
        // releases so notes started in the main window can still be released.
        #[cfg(all(plugin_windows, any(windows, target_os = "macos", target_os = "linux")))]
        for k in self.state.editor_host.frames.take_keys() {
            if k.pressed && crate::plugin_window::editor_keys() {
                continue;
            }
            let code = k.code;
            if code != KeyCode::Unidentified {
                if k.pressed && code == KeyCode::Escape {
                    self.state.editor_host.frames.focus_main();
                    self.state.no_focus = true;
                    continue;
                }
                // Leave Space to the editor when it owns the keyboard, including text fields.
                if !self.typing_key(code, k.pressed, k.ctrl || k.shift, k.alt)
                    && k.pressed
                    && code == crate::keys::KeyCode::Space
                    && !crate::plugin_window::editor_keys()
                {
                    self.key(
                        &crate::keys::Key::Named(crate::keys::NamedKey::Space),
                        k.ctrl,
                        k.alt,
                    );
                }
            }
        }
        // X11 gives a key let go of over a docked editor to the editor: its typed note ends once the key is up.
        #[cfg(all(plugin_windows, target_os = "linux"))]
        if (!self.typing_held.is_empty()
            || !self.perf_typed.is_empty()
            || !self.typing_blocked.is_empty())
            && let Some(map) = self.state.editor_host.frames.keys_down()
        {
            let frames = &self.state.editor_host.frames;
            let down: Vec<crate::keys::KeyCode> = self
                .typing_held
                .iter()
                .map(|h| h.0)
                .chain(self.perf_typed.iter().map(|h| h.0))
                .chain(self.typing_blocked.iter().copied())
                .filter(|&c| frames.in_keymap(&map, c))
                .collect();
            self.release_keys_up(|code| down.contains(&code));
        }
        // A plugin's menu closed without a pick since the last tick.
        self.plugin_menu_tick();
        #[cfg(plugin_windows)]
        {
            for r in requests {
                use crate::editor_host::Request;
                match r {
                    Request::Close(_) => continue,
                    Request::PointerEntered(row) => {
                        if !self.modal_open()
                            && !self.state.cmd_palette.open
                            && !self.state.plugin_install.as_ref().is_some_and(|p| p.open)
                        {
                            self.set_pointer_focus(crate::focus::PointerFocus::Window(
                                Win::Hosted(row),
                            ));
                        }
                        continue;
                    }
                    Request::PointerLeft(row) => {
                        if self.state.pointer_focus
                            == Some(crate::focus::PointerFocus::Window(Win::Hosted(row)))
                        {
                            self.state.pointer_focus = None;
                            self.state.keyboard_follows_pointer = false;
                            self.invalidate();
                        }
                        continue;
                    }
                    Request::Raise(row) => {
                        // A click in a plugin window closes an open app popup and the Song info box, as a click elsewhere
                        // does.
                        if self.state.playlist.popup.take().is_some() {
                            self.invalidate();
                        }
                        self.close_song_info();
                        self.state.raise(Win::Hosted(row));
                        self.select_window_track(row);
                        continue;
                    }
                    // A native Wayland main window (Linux): the popups cannot be lifted above a plugin window there.
                    #[cfg(not(windows))]
                    Request::Menu(..)
                    | Request::Presets(..)
                    | Request::MiscMenu(..)
                    | Request::KnobMenu(..)
                        if self.state.session.plugins.owner == 0 =>
                    {
                        self.state.message = Some(off_text(PLUGIN_POPUPS));
                        self.invalidate();
                        continue;
                    }
                    #[cfg(not(windows))]
                    Request::PluginMenu(row, m, _) if self.state.session.plugins.owner == 0 => {
                        self.state.session.plugins.menu_done(row, m.id, None);
                        self.state.message = Some(off_text(PLUGIN_POPUPS));
                        self.invalidate();
                        continue;
                    }
                    Request::PluginMenu(row, m, (x, y)) => {
                        // The plugin's own menu (VST 3 context menu) as the app's popup, over its window docked or
                        // detached (spec: plugins/vst3-hosting.md Ã‚Â§9).
                        let detached = self
                            .state
                            .editor_host
                            .window_of(row)
                            .is_some_and(|(_, d)| d);
                        let at = self.screen_to_canvas(x, y);
                        if self.show_plugin_menu(row, &m, at) {
                            self.popup_lift = detached.then_some(row);
                        }
                        self.invalidate();
                        continue;
                    }
                    Request::Menu(row, x, y) => {
                        let Some((_, detached)) = self.state.editor_host.window_of(row) else {
                            continue;
                        };
                        let (lx, ly) = self.screen_to_canvas(x, y);
                        let mut menu = crate::playlist::plugin_window_menu(row, detached, lx, ly);
                        // A container's member has its presets too (plugins/patcher/README.md Ã‚Â§4.2).
                        crate::presets_ui::fill_window_menu(self, row, &mut menu);
                        crate::playlist::fill_plugin_window_menu(&self.state, row, &mut menu);
                        // A channel's window: Replace Ã¢â€“Â¸ lists the generators (an effect slot's stays greyed here; the
                        // mixer's slot menu has its own Replace Ã¢â€“Â¸).
                        if row < self.state.session.project.channels.len() {
                            if let Some(i) = menu.items.iter_mut().find(|i| i.label == "Replace") {
                                *i = crate::playlist::PItem::new(
                                    "Replace",
                                    crate::playlist::Cmd::PluginPalette {
                                        target: crate::plugin_menu::Target::Replace(row),
                                        track: None,
                                        anchor: Some(crate::app::Win::Plugin),
                                        replacing: true,
                                    },
                                )
                                .mark(crate::playlist::Mark::Icon(crate::icons::Icon::Search));
                            }
                            // Outputs Ã¢â€“Â¸: where a multi-output plugin's extra outputs play (spec: audio/multi-output.md).
                            if let Some(outs) = crate::rack::outputs_menu(self, row) {
                                menu.items.push(outs);
                            }
                        }
                        self.state.playlist.popup = Some(menu);
                        self.state.editor_host.frame_menu(Some(row));
                        self.popup_lift = detached.then_some(row);
                        self.invalidate();
                        continue;
                    }
                    Request::Presets(row, x, y) => {
                        let Some((_, detached)) = self.state.editor_host.window_of(row) else {
                            continue;
                        };
                        let (lx, ly) = self.screen_to_canvas(x, y);
                        self.state.playlist.popup =
                            Some(crate::presets_ui::popup(self, row, lx, ly));
                        self.popup_lift = detached.then_some(row);
                        self.invalidate();
                        continue;
                    }
                    Request::PresetStep(row, d) => {
                        self.state.message =
                            crate::presets_ui::run(self, crate::presets::PCmd::Step(row, d));
                        continue;
                    }
                    Request::DropFile(row, path) => {
                        self.file_on_plugin_window(row, path);
                        continue;
                    }
                    Request::Misc(row, m, v) => {
                        crate::misc_ui::set(self, row, m, v);
                        continue;
                    }
                    Request::MiscMenu(row, m, x, y) => {
                        let Some((_, detached)) = self.state.editor_host.window_of(row) else {
                            continue;
                        };
                        let (lx, ly) = self.screen_to_canvas(x, y);
                        self.state.playlist.popup =
                            Some(crate::misc_ui::menu(self, row, m, lx, ly));
                        self.popup_lift = detached.then_some(row);
                        self.invalidate();
                        continue;
                    }
                    Request::KnobMenu(row, c, x, y) => {
                        let Some((_, detached)) = self.state.editor_host.window_of(row) else {
                            continue;
                        };
                        let (lx, ly) = self.screen_to_canvas(x, y);
                        self.state.playlist.popup = Some(match c {
                            // The channel's volume and pan: the rack's knob menu (spec: ui/channel-rack.md Ã‚Â§19).
                            crate::knobs::Control::Knob(k) => crate::rack::knob_menu(
                                &self.state,
                                k,
                                self.automation_target(&Action::Knob(k)),
                                lx,
                                ly,
                            ),
                            c => crate::knobs::reset_menu(c, lx, ly),
                        });
                        self.popup_lift = detached.then_some(row);
                        self.invalidate();
                        continue;
                    }
                    // The channel's controls in a plugin window's strip or card: undo steps, a drag or a run of wheel
                    // notches of one knob one step (`control::run_edit`).
                    Request::ToggleOn(row) => crate::rack::toggle_on(&mut self.state, row),
                    Request::Volume(row, v) => {
                        self.channel_control(row, ChannelControl::Volume, |c| c.volume = v)
                    }
                    Request::Pan(row, v) => {
                        self.channel_control(row, ChannelControl::Pan, |c| c.pan = v)
                    }
                    Request::PitchCents(row, v) => {
                        self.channel_control(row, ChannelControl::Pitch, |c| c.pitch_cents = v)
                    }
                    Request::PitchRange(row, r) => {
                        crate::mixer::track_ids(&mut self.state);
                        if let Some(id) =
                            self.state.session.project.channels.get(row).map(|c| c.id.0)
                        {
                            let mut c = crate::control::command::Command::set_channel(id);
                            if let crate::control::command::Command::SetChannel {
                                pitch_range,
                                ..
                            } = &mut c
                            {
                                *pitch_range = Some(r.clamp(1, 48) as u8);
                            }
                            if let Err(e) = crate::control_ui::command(
                                &mut self.state,
                                "Channel pitch range",
                                None,
                                vec![c],
                            ) {
                                self.state.message = Some(e);
                            }
                        }
                    }
                    Request::Track(row, t) => {
                        let max = crate::mixer::max_insert(&self.state.session.project);
                        self.channel_control(row, ChannelControl::Track, |c| {
                            c.mixer_track = t.min(max)
                        });
                    }
                    Request::RunEnd => self.state.session.history.end_gesture_run(),
                    Request::EditTrack(row, x, y) => {
                        let at = self.screen_to_canvas(x, y);
                        crate::typein_ui::open(
                            &mut self.state,
                            crate::typein::Target::RackTrack(row),
                            at,
                        );
                        self.popup_lift = self
                            .state
                            .editor_host
                            .window_of(row)
                            .and_then(|(_, detached)| detached.then_some(row));
                        self.invalidate();
                        continue;
                    }
                    Request::Repaint(row) => {
                        self.hosted_tick(row);
                        let w = Win::Hosted(row);
                        if self.state.window_state(w).is_some_and(|s| !s.mini)
                            && self.state.internal_windows().any(|(_, win)| win == w)
                        {
                            self.damage_rect(self.state.win_area(w));
                        }
                        continue;
                    }
                    Request::Note(row, key, vel, on) => {
                        // The plugin's own keyboard plays on the live stream, like the typing keyboard.
                        if on {
                            self.sync_live();
                            self.state.session.live(crate::session::Live::NoteOn {
                                row,
                                key: u16::from(key),
                                velocity: vel,
                                midi: 0,
                            });
                        } else {
                            self.state.session.live(crate::session::Live::NoteOff {
                                row,
                                key: u16::from(key),
                            });
                        }
                        continue;
                    }
                    Request::Automate(row, index) => {
                        self.state.message = self.params_automate(row, index);
                        self.invalidate();
                        continue;
                    }
                    Request::Audio(path, to) => {
                        self.sample_from_plugin(path, to);
                        continue;
                    }
                    Request::Notes(row, notes) => {
                        self.notes_from_plugin(row, &notes);
                        continue;
                    }
                    Request::Edited(row) => {
                        crate::presets_ui::window_edit(self, row);
                        self.invalidate();
                        continue;
                    }
                    Request::NotAvailable(name) => {
                        self.state.message = Some(off_text(name));
                        self.invalidate();
                        continue;
                    }
                    Request::Stopped(row, text) => {
                        self.state
                            .notifications
                            .error("Plugin stopped", text.clone());
                        self.state.message = Some(text);
                        self.offer_plugin_reload(row);
                        self.invalidate();
                        continue;
                    }
                }
                self.state.session.dirty = true;
                self.invalidate();
            }
            self.clip_docked();
            // What the linked editors' instances hold now, for their next edit's undo.
            #[cfg(plugin_windows)]
            self.state.editor_host.refresh_known(
                &self.state.session.plugins,
                self.state.session.history.changes(),
            );
        }
    }
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl App {
    /// Cancel buttons whose release would otherwise act after the window loses focus.
    pub(crate) fn cancel_focus_buttons(&mut self) {
        let changed = self.pressed.take().is_some()
            | self.armed.take().is_some()
            | self.armed_right.take().is_some()
            | self.raise_at.take().is_some();
        self.hold = None;
        self.shift_clone = false;
        if changed {
            self.invalidate();
        }
    }

    /// A key on a MIDI keyboard taps while the tapper is open (its pad's hint, §1), and so do a typing-keyboard note
    /// and a Touch controller press (§8); the keys of a chord tap once.
    pub fn key_tap(&mut self) {
        if !self.state.shown(Win::Tapper) {
            return;
        }
        let t = self.state.tapper.clock();
        if !self
            .state
            .tapper
            .count
            .last()
            .is_some_and(|l| t - l < crate::tapper::MIDI_CHORD)
        {
            self.tap(t);
        }
    }

    /// A key pressed while surface `on` has the keyboard focus (`None`: the main window, else that detached window's
    /// native window): it acts on that surface, and a popup or type-in box it opens is drawn there.
    pub fn key_on(&mut self, on: Option<Win>, key: &crate::keys::Key, ctrl: bool, alt: bool) {
        let on = self.keyboard_surface(on);
        let previous_window = self.state.z.last().copied();
        let previous_settings = self.state.settings.open;
        let previous_text = crate::focus::active_text_focus(self);
        let open = |a: &Self| a.state.playlist.popup.is_some() || a.state.playlist.edit.is_some();
        let before = open(self);
        self.on(on, |a| a.key(key, ctrl, alt));
        let next_text = crate::focus::active_text_focus(self);
        if self.state.z.last().copied() != previous_window
            || self.state.settings.open != previous_settings
            || (next_text.is_some() && next_text != previous_text)
        {
            self.state.keyboard_follows_pointer = false;
        }
        if !before && open(self) {
            self.state.overlay_on = on.filter(|&w| self.state.is_detached(w));
            self.invalidate();
        }
    }

    /// Commits OS IME text on the active surface into whichever text widget owns focus.
    pub fn ime_commit(&mut self, on: Option<Win>, text: &str) -> bool {
        let on = self.keyboard_surface(on);
        let mut handled = false;
        self.on(on, |a| {
            handled = crate::focus::commit_ime_text(a, text);
        });
        handled
    }

    /// Whether OS IME composition should be enabled for the focused widget.
    pub fn ime_allowed(&self) -> bool {
        crate::focus::allows_ime(self)
    }

    pub fn key(&mut self, key: &crate::keys::Key, ctrl: bool, alt: bool) {
        self.key_with_binding(key, ctrl, alt, None);
    }

    /// A reassigned command takes precedence over a typing-keyboard note.
    /// Releases still go through the typing keyboard so held notes can end.
    pub fn shortcut_before_typing(
        &self,
        key: &crate::keys::Key,
        ctrl: bool,
        alt: bool,
        code: crate::keys::KeyCode,
    ) -> bool {
        use crate::shortcuts::bindings::{Chord, Resolution};
        self.state.settings.bindings.recording.is_some()
            || self.state.settings.bindings.pending.is_some()
            || Chord::from_event(key, ctrl, alt, self.shift, Some(code)).is_some_and(|chord| {
                matches!(
                    self.state
                        .settings
                        .bindings
                        .resolve(&chord, self.shortcut_scopes()),
                    Resolution::Invoke(..)
                )
            })
    }

    fn shortcut_scopes(&self) -> [Option<crate::shortcuts::bindings::Scope>; 2] {
        use crate::shortcuts::bindings::Scope;
        if self.settings_has_keyboard() {
            return [None, None];
        }
        let editor = if self.piano_keys() {
            Some(Scope::Piano)
        } else {
            match self.keyboard_window() {
                Some(Win::Mixer) => Some(Scope::Mixer),
                Some(Win::ChannelRack) => Some(Scope::Rack),
                Some(Win::Events) => Some(Scope::Events),
                _ if self.pl_focus() => Some(Scope::Playlist),
                _ => None,
            }
        };
        [self.over_browser().then_some(Scope::Browser), editor]
    }

    fn capture_shortcut(&mut self, key: &crate::keys::Key, ctrl: bool, alt: bool) -> bool {
        use crate::keys::{Key, NamedKey};
        use crate::shortcuts::bindings::Chord;
        let bindings = &mut self.state.settings.bindings;
        if bindings.pending.is_some() {
            if matches!(key, Key::Named(NamedKey::Escape)) {
                bindings.pending = None;
            }
            self.invalidate();
            return true;
        }
        let Some(slot) = bindings.recording else {
            return false;
        };
        if matches!(key, Key::Named(NamedKey::Escape)) {
            bindings.recording = None;
        } else if matches!(key, Key::Named(NamedKey::Backspace)) {
            bindings.set(&crate::settings_file::store(), slot, None);
            bindings.recording = None;
        } else if let Some(chord) = Chord::from_event(key, ctrl, alt, self.shift, self.code) {
            if chord.reserved() {
                self.state.settings.feedback =
                    Some("This shortcut is reserved by the system".into());
            } else if let Some(other) = bindings.conflict(slot, &chord) {
                bindings.recording = None;
                bindings.pending = Some((slot, chord, other));
            } else {
                bindings.set(&crate::settings_file::store(), slot, Some(chord));
                bindings.recording = None;
            }
        }
        self.invalidate();
        true
    }

    fn invoke_shortcut(&mut self, index: usize, chord: crate::shortcuts::bindings::Chord) {
        use crate::shortcuts::bindings::{COMMANDS, Scope};
        let command = &COMMANDS[index];
        match command.id {
            "mixer_find" => return crate::mixer::open_find(self),
            "settings_find" => {
                let _ = self.settings_find_key(
                    &crate::keys::Key::Character("f".into()),
                    true,
                    false,
                    false,
                );
                return;
            }
            "global_browser" => return self.act(Action::ToggleWin(Win::Browser)),
            "global_plugin_picker" => return self.toggle_plugin_palette(),
            "global_project_picker" => return self.toggle_project_picker(),
            "global_plugin_database" => return self.show_plugin_database(),
            _ => {}
        }
        if command.id.contains("_tool_") {
            let letter = command.defaults[0];
            if command.scope == Scope::Playlist {
                if let Some(tool) = crate::playlist::PlTool::from_letter(letter) {
                    if let Some(message) =
                        crate::playlist::run(self, crate::playlist::Cmd::Tool(tool))
                    {
                        self.state.message = Some(message);
                    }
                    self.invalidate();
                    return;
                }
            } else if command.scope == Scope::Piano
                && let Some(tool) = piano::Tool::from_letter(letter)
            {
                return self.act(Action::PianoTool(tool));
            }
        }
        let (key, ctrl, alt, shift) = chord.event();
        let previous = (self.ctrl, self.alt, self.shift, self.code);
        (self.ctrl, self.alt, self.shift, self.code) = (ctrl, alt, shift, None);
        self.key_with_binding(&key, ctrl, alt, Some(command.scope));
        (self.ctrl, self.alt, self.shift, self.code) = previous;
    }

    fn key_with_binding(
        &mut self,
        key: &crate::keys::Key,
        ctrl: bool,
        alt: bool,
        target: Option<crate::shortcuts::bindings::Scope>,
    ) {
        use crate::keys::{Key, NamedKey};
        use crate::shortcuts::bindings::{Chord, Resolution, Scope};
        self.invalidate();
        if target.is_none() && self.capture_shortcut(key, ctrl, alt) {
            return;
        }
        // Tier 1: Modal dialogs & blocking modal boxes capture all keyboard input.
        if self.modal_open() {
            if (ctrl || alt || !matches!(key, Key::Character(_) | Key::Named(NamedKey::Space)))
                && let Some(chord) = Chord::from_event(key, ctrl, alt, self.shift, self.code)
                && self.state.settings.bindings.matches("global_save", &chord)
                && self.state.dialogs.last().is_some_and(|dialog| {
                    !matches!(
                        &dialog.body,
                        crate::dialog::Body::File(_) | crate::dialog::Body::Project(_)
                    )
                })
            {
                return self.save(false);
            }
            return self.dialog_key(key, ctrl, alt);
        }
        if self.state.plugin_install.as_ref().is_some_and(|st| st.open) {
            match key {
                Key::Named(NamedKey::Escape) => {
                    self.plugin_install_act(crate::plugin_install_ui::PluginInstallAct::Backdrop);
                }
                Key::Named(NamedKey::Enter) => {
                    self.plugin_install_act(
                        crate::plugin_install_ui::PluginInstallAct::ConfirmInstall,
                    );
                }
                _ => {}
            }
            return;
        }
        if crate::remote_ui::is_open(&self.state) {
            match key {
                Key::Named(NamedKey::Escape) => self.state.link_box = None,
                Key::Named(NamedKey::Enter) => self.link_accept(),
                _ => {}
            }
            return;
        }
        if self.state.pat_ui.confirm {
            if crate::patterns::key(&mut self.state, key, ctrl, alt, self.shift) {
                self.rack_pending();
            }
            return;
        }
        if self.state.rack.fill.is_some() {
            let _ = crate::rack::key(self, key, ctrl, alt);
            return;
        }

        let typing_in_field = !ctrl
            && !alt
            && matches!(key, Key::Character(_) | Key::Named(NamedKey::Space))
            && crate::focus::active_text_focus(self).is_some();
        // Global overlays remain available in text fields without intercepting typed text.
        if target.is_none()
            && !typing_in_field
            && let Some(chord) = Chord::from_event(key, ctrl, alt, self.shift, self.code)
        {
            if self
                .state
                .settings
                .bindings
                .matches("global_command_palette", &chord)
            {
                return self.act(Action::CommandPalette);
            }
            if self
                .state
                .settings
                .bindings
                .matches("global_settings", &chord)
            {
                return self.act(Action::OpenSettings);
            }
        }

        if target.is_none()
            && !typing_in_field
            && self.settings_has_keyboard()
            && let Some(chord) = Chord::from_event(key, ctrl, alt, self.shift, self.code)
        {
            match self
                .state
                .settings
                .bindings
                .resolve_local(&chord, Scope::Settings)
            {
                Resolution::Pass => {}
                Resolution::Suppress => return,
                Resolution::Invoke(index, canonical) => {
                    return self.invoke_shortcut(index, canonical);
                }
            }
        }

        if target.is_none()
            && !typing_in_field
            && crate::focus::active_text_focus(self) == Some(crate::focus::TextFocus::BrowserSearch)
            && let Some(chord) = Chord::from_event(key, ctrl, alt, self.shift, self.code)
        {
            match self
                .state
                .settings
                .bindings
                .resolve_local(&chord, Scope::Browser)
            {
                Resolution::Pass => {}
                Resolution::Suppress => return,
                Resolution::Invoke(index, canonical) => {
                    return self.invoke_shortcut(index, canonical);
                }
            }
        }
        if target.is_none()
            && !typing_in_field
            && crate::focus::active_text_focus(self) == Some(crate::focus::TextFocus::MixerSearch)
            && let Some(chord) = Chord::from_event(key, ctrl, alt, self.shift, self.code)
        {
            match self
                .state
                .settings
                .bindings
                .resolve_local(&chord, Scope::Mixer)
            {
                Resolution::Pass => {}
                Resolution::Suppress => return,
                Resolution::Invoke(index, canonical) => {
                    return self.invoke_shortcut(index, canonical);
                }
            }
        }

        // Settings search owns its local shortcut.
        if let Key::Character(c) = key
            && ctrl
            && !alt
            && !self.shift
            && c.eq_ignore_ascii_case("f")
            && self.settings_has_keyboard()
        {
            if self.shift && c.eq_ignore_ascii_case("p") {
                return self.act(Action::CommandPalette);
            }
            if !self.shift && c == "," {
                return self.act(Action::OpenSettings);
            }
            if !self.shift && c.eq_ignore_ascii_case("f") && self.settings_has_keyboard() {
                let _ = self.settings_find_key(key, ctrl, alt, self.shift);
                return;
            }
        }

        // Held-key repeat filter: allow repeats for active text inputs, piano roll motion, and browser navigation.
        if self.repeat
            && !crate::focus::text_repeat_allowed(self, key, ctrl, alt)
            && !(self.piano_keys() && crate::piano_tools::repeats(key, ctrl, alt, self.shift))
            && !self.browser_repeats(key, ctrl, alt)
        {
            return;
        }

        // Tier 2a: Focused text inputs own characters, arrows, Space, Backspace, Delete, and editing shortcuts.
        if crate::focus::dispatch_active_text_key(self, key, ctrl, alt, self.shift) {
            return;
        }

        // Tier 2b: Open dropdown menus and popups intercept navigation & Escape ahead of workspace windows.
        if self.menu_key(key, ctrl, alt) {
            return;
        }
        if matches!(key, Key::Named(NamedKey::Escape)) && self.cancel_timeline_selection() {
            return;
        }
        if matches!(key, Key::Named(NamedKey::Escape))
            && matches!(self.drag, Some(Drag::RackChannel { .. }))
        {
            self.drag = None;
            self.stop_playlist_drag_scroll();
            self.state.drop_on = None;
            self.state.drop_status = Default::default();
            self.state.drop_track = None;
            self.pressed = None;
            return;
        }
        if matches!(key, Key::Named(NamedKey::Escape))
            && matches!(
                self.drag,
                Some(
                    Drag::Panel { .. } | Drag::DockDivider { .. } | Drag::BrowserFloatResize { .. }
                )
            )
        {
            if let Some(Drag::BrowserFloatResize { original, .. }) = self.drag {
                self.state.browser_float = Some(original);
            }
            self.drag = None;
            self.pressed = None;
            self.invalidate();
            return;
        }
        // Esc cancels a browser drag (spec: ui/browser.md §3).
        if matches!(key, Key::Named(NamedKey::Escape)) && self.browser_cancel() {
            return;
        }
        if matches!(key, Key::Named(NamedKey::Escape))
            && !ctrl
            && !alt
            && self.drag.is_none()
            && self.state.menu_open.is_none()
            && self.state.playlist.popup.is_none()
            && self.cancel_project_save()
        {
            return;
        }

        // Tier 3: Focused hosted plugin editor (Escape returns keyboard focus to workspace).
        if matches!(key, Key::Named(NamedKey::Escape))
            && !ctrl
            && !alt
            && self.release_hosted_keyboard()
        {
            return;
        }
        if self.hosted_key(key, ctrl, alt) {
            return;
        }

        if target.is_none()
            && let Some(chord) = Chord::from_event(key, ctrl, alt, self.shift, self.code)
        {
            match self
                .state
                .settings
                .bindings
                .resolve(&chord, self.shortcut_scopes())
            {
                Resolution::Pass => {}
                Resolution::Suppress => return,
                Resolution::Invoke(index, canonical) => {
                    return self.invoke_shortcut(index, canonical);
                }
            }
        }

        // Explicitly permitted global overlay toggles (outside modals).
        if let Key::Character(c) = key
            && ctrl
            && !alt
        {
            if self.shift && c.eq_ignore_ascii_case("p") {
                return self.act(Action::CommandPalette);
            }
            if !self.shift && c == "," {
                return self.act(Action::OpenSettings);
            }
        }

        // Ctrl+J: Multilink to controllers (spec: ui/remote-control.md §4).
        if let Key::Character(c) = key
            && ctrl
            && !alt
            && !self.shift
            && c.eq_ignore_ascii_case("j")
        {
            return self.toggle_multilink();
        }
        // Shift+Alt+G: Enable groups (spec: ui/enable-groups.md §1), everywhere the main window has the keyboard.
        if let Key::Character(c) = key
            && alt
            && self.shift
            && !ctrl
            && c.eq_ignore_ascii_case("g")
        {
            return self.toggle_groups();
        }
        // Alt+1 .. Alt+9, Alt+0: FILE's recent projects (spec: ui/recent-projects.md §2).
        if let Key::Character(c) = key
            && alt
            && !ctrl
            && !self.shift
            && let Some(n) = crate::recent::alt_digit(c)
        {
            return self.act(Action::MenuItem(0, views::menus::RECENT_PICK + n));
        }

        // Tier 4: Hovered/unfocused browser type-to-filter & navigation, plus global/theme undo shortcuts.
        if self.browser_key(key, ctrl, alt) {
            return;
        }
        // While Settings > Theme is open, Ctrl+Z / Ctrl+Shift+Z / Ctrl+Y undo and redo theme changes
        // (`crate::theme_library`).
        if !alt && self.theme_undo_key(key, ctrl) {
            return self.invalidate();
        }
        // Ctrl+Z / Ctrl+Alt+Z: the project's undo history, whichever window is in front; Ctrl+Shift+Z redoes (spec:
        // ui/settings-choices.md "Undo history: the four checks (2026-10-16)").
        if let Key::Character(c) = key
            && ctrl
            && !alt
            && !self.shift
            && c.eq_ignore_ascii_case("y")
        {
            let m = crate::history_ui::ctrl_shift_z(&mut self.state);
            self.say(m);
            return self.invalidate();
        }
        if let Key::Character(c) = key
            && ctrl
            && c.eq_ignore_ascii_case("z")
        {
            if self.shift {
                let m = crate::history_ui::ctrl_shift_z(&mut self.state);
                self.say(m);
                return self.invalidate();
            }
            return self.undo_key(alt);
        }
        let keyboard_window = self.keyboard_window();
        let settings_focused = self.settings_has_keyboard();
        let detached_piano = self.state.surface == Some(Win::PianoRoll);
        // The event editor's keys while it is in front (spec: ui/event-editor.md §4).
        let s = &self.state;
        if target.is_none_or(|s| s == Scope::Events)
            && !detached_piano
            && keyboard_window == Some(Win::Events)
            && s.menu_open.is_none()
            && !settings_focused
            && s.playlist.edit.is_none()
            && s.playlist.popup.is_none()
            && self.events_key(key, ctrl, alt)
        {
            return self.invalidate();
        }
        // The channel rack's keys while it is in front (spec: ui/channel-rack.md §20).
        let s = &self.state;
        if target.is_none_or(|s| s == Scope::Rack)
            && !detached_piano
            && (keyboard_window == Some(Win::ChannelRack) || s.rack.fill.is_some())
            && s.menu_open.is_none()
            && !settings_focused
            && s.playlist.edit.is_none()
            && crate::rack::key_with_binding(self, key, ctrl, alt, target == Some(Scope::Rack))
        {
            self.rack_pending();
            return;
        }
        // The mixer's keys while it is in front (spec: ui/mixer.md §2).
        let s = &self.state;
        if target.is_none_or(|s| s == Scope::Mixer)
            && !detached_piano
            && keyboard_window == Some(Win::Mixer)
            && s.menu_open.is_none()
            && !settings_focused
            && s.playlist.edit.is_none()
            && s.playlist.popup.is_none()
            && crate::mixer::key(self, key, ctrl, alt)
        {
            return;
        }
        // The playlist's editing keys when it is in front (spec: ui/playlist.md §5).
        if target.is_none_or(|s| s == Scope::Playlist)
            && !detached_piano
            && !settings_focused
            && self.pl_focus()
            && crate::playlist::key_with_binding(
                self,
                key,
                ctrl,
                alt,
                target == Some(Scope::Playlist),
            )
        {
            return;
        }
        if target.is_none_or(|s| s == Scope::Global)
            && !settings_focused
            && let Some(cmd) = pattern_shortcut(key, ctrl, alt, self.shift)
        {
            if let Some(m) = self.pattern_cmd(cmd) {
                self.state.message = Some(m);
            }
            return;
        }
        // The piano roll's editing and tool keys (spec: ui/piano-roll.md §11, ui/piano-keys.md).
        let s = &self.state;
        if target.is_none_or(|s| s == Scope::Piano)
            && self.piano_keys()
            && s.menu_open.is_none()
            && !settings_focused
            && s.playlist.edit.is_none()
            && crate::piano_tools::key(self, key, ctrl, alt, target == Some(Scope::Piano))
        {
            return;
        }
        // Settings modal window blocks background transport/workspace shortcuts other than Escape & F-keys.
        if settings_focused
            && matches!(key, Key::Named(NamedKey::Space) | Key::Character(_))
            && !ctrl
        {
            return;
        }
        match key {
            Key::Named(NamedKey::Enter)
                if !ctrl
                    && !alt
                    && !self.shift
                    && self.state.shown(Win::PianoRoll)
                    && !self.pl_focus()
                    && !self.modal_open() =>
            {
                self.act(Action::Play)
            }
            // Space starts and stops (rewinding); Ctrl+Space starts and pauses, like the Play button (FL's manual,
            // keyboard shortcuts: "Start/Stop Playback", "Start/Pause Playback").
            Key::Named(NamedKey::Space) if ctrl => self.act(Action::Play),
            Key::Named(NamedKey::Space) => self.act(if self.state.session.transport.playing() {
                Action::Stop
            } else {
                Action::Play
            }),
            // L flips the PAT / SONG switch, as in FL (the typing keyboard, when on, takes L first).
            Key::Character(c) if !ctrl && !alt && !self.shift && c.eq_ignore_ascii_case("l") => {
                self.act(Action::PatSong(!self.state.song_mode()))
            }
            // spec: ui/tempo-tapper.md §1
            Key::Named(NamedKey::F5) if ctrl => self.act(Action::ToggleWin(Win::Tapper)),
            Key::Named(NamedKey::F7) if alt && !ctrl => self.act(Action::ToggleWin(Win::Touch)),
            Key::Named(NamedKey::F5) => self.act(Action::ToggleWin(Win::Playlist)),
            Key::Named(NamedKey::F6) => self.act(Action::ToggleWin(Win::ChannelRack)),
            Key::Named(NamedKey::F7) => self.act(Action::ToggleWin(Win::PianoRoll)),
            // The browser and the pickers: General ▸ Input ▸ Manage shortcuts (spec: ui/settings-choices.md).
            Key::Named(NamedKey::F8) => self.f8_key(ctrl, alt),
            Key::Named(NamedKey::F9) => self.act(Action::ToggleWin(Win::Mixer)),
            Key::Named(NamedKey::F10) => self.open_settings(views::settings::MIDI),
            // Toolbars > Hide (spec: ui/toolbar-menu.md §5).
            Key::Named(NamedKey::F11) if ctrl => self.toolbar_switch(views::toolbar::Switch::Hide),
            Key::Named(NamedKey::F11) => self.open_project_info(),
            // Monitor debug panel (views/mondebug.rs) parked 2026-10-09: its values are now the defaults. Uncomment to tune again.
            // Key::Named(NamedKey::F12) => self.state.monitor.debug = !self.state.monitor.debug,
            // spec: ui/close-windows.md; Shift+F12 is Align all channel editors (arrange.rs).
            Key::Named(NamedKey::F12) if self.shift => self.align_channel_editors(),
            Key::Named(NamedKey::F12) => self.close_windows(if ctrl {
                CloseAll::Unfocused
            } else if alt {
                CloseAll::Plugins
            } else {
                CloseAll::All
            }),
            Key::Named(NamedKey::Escape)
                if self.state.settings.open && self.state.settings.picker.is_some() =>
            {
                self.picker_close()
            }
            Key::Named(NamedKey::Escape) if self.state.settings.open => {
                self.state.settings.open = false
            }
            Key::Named(NamedKey::Escape) => {
                self.state.menu_open = None;
                self.state.menu_sub = None;
                self.state.menu_sel = None;
                self.state.playlist.popup = None;
                self.state.piano.clear_selection();
            }
            // Piano roll editing keys (spec: ui/piano-roll.md §8).
            // Ctrl+A also makes the whole pattern the time selection, as FL does (spec: ui/piano-keys.md §4 rule 4).
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("a") && self.piano_keys() => {
                let s = &mut self.state;
                if let Some(ch) = piano::channel(s) {
                    let all = piano::notes(&s.session)
                        .iter()
                        .enumerate()
                        .filter(|(_, n)| n.channel == ch)
                        .map(|(i, _)| i)
                        .collect();
                    s.piano.select(s.pattern(), ch, all);
                    s.piano.range = Some((0, piano::pattern_end(&s.session)));
                }
            }
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("t") => self.toggle_typing(),
            Key::Character(c) if ctrl && !alt && !self.shift && c.eq_ignore_ascii_case("m") => {
                self.toggle_metronome()
            }
            Key::Character(c) if ctrl && !alt && self.shift && c.eq_ignore_ascii_case("m") => {
                self.act(Action::MenuItem(0, views::menus::FILE_EXPORT_MIDI))
            }
            // The record options (spec: ui/recording.md §3); a focused playlist or the piano roll took Ctrl+B / Ctrl+P
            // before this.
            Key::Character(c) if ctrl && !alt && !self.shift && c.eq_ignore_ascii_case("i") => {
                self.toggle_record_option(crate::record::Opt::Wait)
            }
            Key::Character(c) if ctrl && !alt && !self.shift && c.eq_ignore_ascii_case("p") => {
                self.toggle_record_option(crate::record::Opt::Precount)
            }
            Key::Character(c) if ctrl && !alt && !self.shift && c.eq_ignore_ascii_case("b") => {
                self.toggle_record_option(crate::record::Opt::Blend)
            }
            Key::Character(c) if ctrl && !alt && c.eq_ignore_ascii_case("e") => {
                self.toggle_step_edit()
            }
            // Record (spec: ui/recording.md §2): R, when the typing keyboard has not taken it as a note.
            Key::Character(c) if !ctrl && !alt && !self.shift && c.eq_ignore_ascii_case("r") => {
                self.act(Action::Record)
            }
            // Piano-roll tools and selection editing (spec: ui/piano-roll.md §9). Letters switch tools; with Shift too,
            // which the typing keyboard leaves alone (Shift+C and Shift+D were taken above; spec: ui/piano-keys.md §4
            // rule 16).
            Key::Character(c)
                if !ctrl && !alt && self.piano_keys() && Tool::from_letter(c).is_some() =>
            {
                if let Some(t) = Tool::from_letter(c) {
                    self.act(Action::PianoTool(t));
                }
            }
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("c") && self.piano_keys() => {
                let s = &mut self.state;
                let sel = s.piano.selection(s.pattern(), piano::channel(s));
                let notes = piano::notes(&s.session);
                s.piano.clipboard = sel.iter().filter_map(|&i| notes.get(i).copied()).collect();
            }
            Key::Character(c) if ctrl && c.eq_ignore_ascii_case("v") && self.piano_keys() => {
                let clip = self.state.piano.clipboard.clone();
                let at = piano::paste_tick(&self.state, &clip);
                piano::paste(&mut self.state, &clip, at);
                self.state.session.dirty = true;
            }
            Key::Named(
                k @ (NamedKey::ArrowLeft
                | NamedKey::ArrowRight
                | NamedKey::ArrowUp
                | NamedKey::ArrowDown),
            ) if self.piano_keys() => {
                self.piano_arrow(*k, ctrl, alt);
            }
            // Delete: the selection, or with nothing selected every note of the channel (spec: ui/piano-keys.md §4
            // rule 3).
            Key::Named(NamedKey::Delete) if self.piano_keys() => {
                let s = &mut self.state;
                let idx = piano::targets(s);
                if !idx.is_empty() {
                    piano::snapshot_as(&mut s.session, "Piano roll delete note");
                    piano::delete(s, idx);
                }
            }
            // FILE shortcuts (views/menus.rs). Shift picks another command: Shift+Ctrl+S = Save as; the other Shift
            // variants have none, so they do nothing (not Open, Export or a new file).
            Key::Character(c) if ctrl && !self.shift && c.eq_ignore_ascii_case("o") => {
                self.act(Action::MenuItem(0, views::menus::FILE_OPEN))
            }
            Key::Character(c) if ctrl && !self.shift && c.eq_ignore_ascii_case("s") => {
                self.act(Action::MenuItem(0, views::menus::FILE_SAVE))
            }
            Key::Character(c) if ctrl && self.shift && c.eq_ignore_ascii_case("s") => {
                self.act(Action::MenuItem(0, views::menus::FILE_SAVE_AS))
            }
            // VIEW ▸ Arrange windows ▸ Realign (spec: ui/menu-submenus.md §2).
            Key::Character(c) if ctrl && self.shift && !alt && c.eq_ignore_ascii_case("h") => {
                self.arrange(crate::arrange::Layout::Realign)
            }
            // TOOLS > Stop sound (Ctrl+H, views/menus.rs).
            Key::Character(c) if ctrl && !self.shift && !alt && c.eq_ignore_ascii_case("h") => {
                self.stop_sound()
            }
            Key::Character(c) if ctrl && !self.shift && c.eq_ignore_ascii_case("r") => {
                self.act(Action::MenuItem(0, views::menus::FILE_EXPORT))
            }
            Key::Character(c) if ctrl && self.shift && !alt && c.eq_ignore_ascii_case("r") => {
                self.act(Action::MenuItem(0, views::menus::FILE_EXPORT_MP3))
            }
            Key::Character(c) if ctrl && !self.shift && c.eq_ignore_ascii_case("n") => {
                self.act(Action::MenuItem(0, views::menus::FILE_SAVE_VERSION))
            }
            // TOOLS > Browser find... (spec: ui/browser-commands.md §3).
            Key::Character(c) if ctrl && !alt && !self.shift && c.eq_ignore_ascii_case("f") => {
                self.browser_jump(crate::browser::Jump::Find)
            }
            _ => {}
        }
    }

    /// Forget the keyboard's notes after the transport has cancelled their voices.
    pub(crate) fn release_transport_keys(&mut self) {
        self.typing_blocked
            .extend(self.typing_held.iter().map(|h| h.0));
        self.typing_blocked
            .extend(self.perf_typed.iter().map(|h| h.0));
        self.typing_release_all();
        self.touch_hold(None);
        if self.state.piano.held.take().is_some() {
            self.damage_piano();
        }
        if matches!(
            self.drag,
            Some(Drag::Touch | Drag::PianoKeys { .. } | Drag::Scrub { .. })
        ) {
            self.drag = None;
            self.stop_playlist_drag_scroll();
        }
        self.cancel_inline_previews();
    }

    /// Ends the typed notes (and Performance mode keys) whose key `down` says is no longer down, as their release would
    /// have: on Linux the release of a key let go of over a docked plugin editor goes to the editor (issue #274).
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn release_keys_up(&mut self, down: impl Fn(KeyCode) -> bool) {
        let up: Vec<KeyCode> = self
            .typing_held
            .iter()
            .map(|h| h.0)
            .chain(self.perf_typed.iter().map(|h| h.0))
            .chain(self.typing_blocked.iter().copied())
            .filter(|&c| !down(c))
            .collect();
        for code in up {
            self.typing_key(code, false, false, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_loss_cancels_armed_buttons_without_activating_them() {
        let mut app = App::new(None);
        app.pressed = Some(Action::Play);
        app.armed = Some(Action::Play);
        app.armed_right = Some((Action::Stop, Action::Play));
        app.raise_at = Some((10.0, 20.0));
        app.focus_lost();
        assert!(
            app.pressed.is_none()
                && app.armed.is_none()
                && app.armed_right.is_none()
                && app.raise_at.is_none()
        );
        app.mouse_up();
        assert!(!app.state.session.transport.playing());
    }
}

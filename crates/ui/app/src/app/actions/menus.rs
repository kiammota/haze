// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl App {
    /// Ctrl+Z (`alt` = Ctrl+Alt+Z) and EDIT's entries: a move in the project's undo history (`crate::history`; spec:
    /// ui/settings-choices.md "Undo history: the four checks (2026-10-16)").
    pub fn undo_key(&mut self, alt: bool) {
        let s = &mut self.state;
        if let Some(m) = if alt {
            crate::history_ui::ctrl_alt_z(s)
        } else {
            crate::history_ui::ctrl_z(s)
        } {
            self.say(m);
        }
        self.invalidate();
    }

    /// A PATTERNS command from the menu bar, the pattern menu or its key: the ones that open dialogs here, the others
    /// in `patterns::run` with a name box at the mouse. Returns a status message.
    pub fn pattern_cmd(&mut self, cmd: crate::patterns::Cmd) -> Option<String> {
        match cmd {
            crate::patterns::Cmd::TimeSignature => {
                self.ask_time_signature();
                None
            }
            crate::patterns::Cmd::OpenInBrowser => {
                self.browser_jump(crate::browser::Jump::Patterns);
                None
            }
            crate::patterns::Cmd::QuickRender | crate::patterns::Cmd::RenderReplace => {
                self.render_pattern(cmd == crate::patterns::Cmd::RenderReplace);
                None
            }
            crate::patterns::Cmd::RenderAsClip => {
                self.open_render_form();
                None
            }
            _ => {
                let at = crate::patterns::box_at_mouse(self.mouse);
                crate::patterns::run(&mut self.state, cmd, at)
            }
        }
    }

    pub fn menu_item(&mut self, menu: usize, item: usize) {
        use views::menus::*;
        // FILE's first entries go by their place; every other entry by its command (`MenuCmd`), never its label.
        match (menu, item) {
            (0, FILE_NEW) => {
                return self.ask_discard("starting a new project", crate::dialog::Next::NewProject);
            }
            (0, FILE_OPEN) => {
                return self
                    .ask_discard("opening another project", crate::dialog::Next::OpenDialog);
            }
            (0, FILE_SAVE) => return self.save(false),
            (0, FILE_SAVE_AS) => return self.save(true),
            (0, FILE_SAVE_VERSION) => return self.save_new_version(),
            (0, FILE_EXPORT) => return self.open_export(false),
            (0, FILE_EXPORT_MP3) => return self.open_export(true),
            (0, FILE_EXPORT_MIDI) => return self.export_midi_dialog(false),
            (0, FILE_EXIT) => {
                self.want_close = true;
                return;
            }
            (PROJECT_MENU, PROJECT_INFO) => return self.open_project_info(),
            (PROJECT_MENU, i) if i >= PATTERN_PICK => {
                return crate::patterns::select(&mut self.state, (i - PATTERN_PICK) as u16);
            }
            (0, i) if i >= RECENT_PICK => return self.open_recent(i - RECENT_PICK),
            _ => {}
        }
        let Some(entry) = item_at(menu, item) else {
            return;
        };
        match entry.cmd {
            // Theme import (spec: ui/flstheme.md): pick a .flstheme, starting in FL's theme folder when installed.
            MenuCmd::Settings(tab) => self.open_settings(tab),
            MenuCmd::ExportZip => crate::zipped_ui::export_dialog(self),
            MenuCmd::ExportGroups => crate::group_export::ask_folder(self),
            // ADD > Sampler: a new Haze Sampler channel at the bottom of the rack (spec: ui/plugin-menu.md §1).
            MenuCmd::Sampler => {
                if let Some(index) = self
                    .state
                    .session
                    .plugins
                    .index_of(crate::plugins::HAZE_SAMPLER)
                {
                    self.state.message = crate::plugin_menu::add_generator(self, index, None);
                }
            }
            // ADD > Audio clip / Automation clip (spec: ui/add-clip-channels.md §3).
            MenuCmd::AudioClip => self.add_clip_channel(ChannelKind::AudioClip),
            MenuCmd::AutomationClip => self.add_clip_channel(ChannelKind::Automation),
            // ADD > Layer (spec: ui/add-clip-channels.md §4): the rack keeps the new row in view.
            MenuCmd::Layer => {
                crate::playlist::add_layer_channel(&mut self.state);
                let s = &mut self.state;
                let view_h = views::rack::panel(views::rack::rect(s)).h;
                s.rack_scroll = (views::rack::content_h(s) - view_h).max(0.0);
                self.invalidate();
            }
            MenuCmd::MorePlugins => {
                let at = self.mouse;
                self.open_plugin_palette(crate::plugin_menu::Target::Gen(None), at, None);
            }
            MenuCmd::Rescan => self.start_scan(crate::plugin_db::Mode::Changed),
            MenuCmd::RescanAll => self.start_scan(crate::plugin_db::Mode::All),
            MenuCmd::InstallPlugin => self.install_plugin_dialog(),
            MenuCmd::CommandPalette => self.act(Action::CommandPalette),
            MenuCmd::OpenShortcuts => self.open_settings(crate::views::settings::SHORTCUTS),
            // The plugin menus' display mode, as their own radios set it (spec: ui/plugin-menu.md §2-3).
            MenuCmd::View(v) => {
                self.state.message =
                    crate::plugin_menu::run(self, crate::plugin_menu::PlugCmd::View(v))
            }
            MenuCmd::Web(url) => self.open_web(url),
            MenuCmd::SaveMidiClip => self.save_midi_clipboard(),
            MenuCmd::SaveAudioClip => self.save_audio_clipboard(),
            MenuCmd::Diagnostics => self.save_diagnostics(),
            MenuCmd::CheckUpdates => self.check_updates_now(),
            MenuCmd::NewPattern => {
                let at = crate::patterns::box_at_mouse(self.mouse);
                if let Some(m) =
                    crate::patterns::run(&mut self.state, crate::patterns::Cmd::FindFirst, at)
                {
                    self.state.message = Some(m);
                }
            }
            // spec: ui/cancel-recording.md
            MenuCmd::CancelRecording => self.state.message = Some(self.cancel_recording()),
            MenuCmd::StopSound => self.stop_sound(),
            // spec: ui/unused-channels.md
            MenuCmd::SelectUnused => {
                self.state.message = crate::rack::run(self, crate::rack::RCmd::SelectUnused)
            }
            MenuCmd::PurgeClips => {
                self.state.message = crate::rack::run(self, crate::rack::RCmd::Purge)
            }
            MenuCmd::AutoBypassAll => {
                self.state.message = crate::mixer::run(self, crate::mixer::MCmd::AutoBypassAll)
            }
            MenuCmd::RemoveTeslas => {
                if let Some(m) = self.ask_remove_teslas() {
                    self.state.message = Some(m);
                }
            }
            MenuCmd::MidiOut => self.state.message = self.add_midi_out(),
            MenuCmd::PrepMidiExport => self.ask_midi_export(),
            MenuCmd::PrepPerformance => {
                if let Some(m) = crate::playlist::run(self, crate::playlist::Cmd::PerfPrepare) {
                    self.state.message = Some(m);
                }
            }
            // spec: ui/piano-tools.md §4 "Haze"
            MenuCmd::Chords => {
                let at = self.mouse;
                crate::playlist::start_edit(
                    &mut self.state,
                    crate::playlist::EditTarget::Chords,
                    at,
                );
                if let Some(e) = self.state.playlist.edit.as_mut() {
                    e.sel = true;
                }
            }
            // spec: ui/playlist.md "Locking tracks to their clips"
            MenuCmd::LockClips(on) => {
                if let Some(m) = crate::playlist::run(self, crate::playlist::Cmd::LockClips(on)) {
                    self.state.message = Some(m);
                }
            }
            MenuCmd::ResetEmptyTracks => {
                if let Some(m) = crate::playlist::run(self, crate::playlist::Cmd::ResetEmptyTracks)
                {
                    self.state.message = Some(m);
                }
            }
            // spec: ui/project-templates.md
            MenuCmd::RestoreBackup => self.revert_to_backup(),
            MenuCmd::SaveAsTemplate => self.save_template_dialog(),
            MenuCmd::SaveSelfContained => self.save_self_contained_dialog(),
            MenuCmd::SaveToNewFolder => self.new_folder_dialog(),
            MenuCmd::DeleteUnused => self.delete_unused_ask(),
            MenuCmd::ClipPalette => {
                let at = self.mouse;
                self.open_project_picker(at);
            }
            MenuCmd::PluginPalette => {
                let at = self.mouse;
                self.open_plugin_palette(crate::plugin_menu::Target::All, at, None);
            }
            MenuCmd::Pattern(cmd) => {
                if let Some(m) = self.pattern_cmd(cmd) {
                    self.state.message = Some(m);
                }
            }
            MenuCmd::CloseAll(what) => self.close_windows(what),
            MenuCmd::IntoWorkspace => self.move_into_workspace(),
            MenuCmd::AlignEditors => self.align_channel_editors(),
            MenuCmd::Typing => self.toggle_typing(),
            MenuCmd::Metronome => self.toggle_metronome(),
            MenuCmd::AudioLog => self.toggle_audio_log(),
            MenuCmd::DumpAudioLog => {
                let m = self.dump_audio_log();
                self.state.message = Some(m);
            }
            MenuCmd::ClearLog => {
                if let Some(m) = self.rec_cmd(crate::record::RecCmd::ClearLog) {
                    self.state.message = Some(m);
                }
            }
            MenuCmd::Record(o) => self.toggle_record_option(o),
            MenuCmd::Autoscroll => self.toggle_autoscroll(),
            MenuCmd::Groups => self.toggle_groups(),
            MenuCmd::StepEdit => self.toggle_step_edit(),
            MenuCmd::Multilink => self.toggle_multilink(),
            MenuCmd::Midi(sw) => self.toggle_midi_switch(sw),
            MenuCmd::Params(entry) => {
                if let Some(msg) = self.params_menu(entry) {
                    self.state.message = Some(msg);
                }
            }
            // EDIT > Undo = Ctrl+Z, Redo = Ctrl+Alt+Z: the project's undo history (`undo_key`).
            MenuCmd::Undo => self.undo_key(false),
            MenuCmd::Redo => self.undo_key(true),
            // spec: ui/browser-commands.md
            MenuCmd::Jump(j) if j.available() => self.browser_jump(j),
            // VIEW's window entries are window toggles (`Action::ToggleWin`); ▸ entries open their submenu.
            MenuCmd::Jump(_) | MenuCmd::Window(_) | MenuCmd::Sub(_) | MenuCmd::None => {
                self.state.message = Some(format!("{}: not available yet", entry.label));
            }
        }
    }

    /// A ▸ entry of the open dropdown (spec: ui/menus.md "Look"): its submenu, the app's own popup, opens to the right
    /// of the row as the popups' submenus do (kept on screen); the dropdown stays open under it.
    pub(in crate::app) fn open_menu_sub(&mut self, menu: usize, i: usize) {
        let Some(fill) = views::menus::sub_at(menu, i) else {
            return;
        };
        let at = self
            .hits
            .iter()
            .rev()
            .find(|h| h.action == Action::MenuSub(menu, i))
            .map_or(Rect::new(self.mouse.0, self.mouse.1, 0.0, 0.0), |h| h.rect);
        let items = fill(&self.state);
        self.state.playlist.popup = Some(crate::playlist::Popup {
            x: at.right(),
            y: at.y - 2.0,
            items,
            sub: None,
            scroll: [0; 2],
        });
        self.state.menu_sub = Some(i);
    }

    /// Keyboard navigation while a main menu dropdown is open (`Up`/`Down`/`Left`/`Right`/`Enter`/`Escape`).
    pub(in crate::app) fn menu_key(
        &mut self,
        key: &crate::keys::Key,
        ctrl: bool,
        alt: bool,
    ) -> bool {
        use crate::keys::{Key, NamedKey};
        let Some(menu) = self.state.menu_open else {
            return false;
        };
        if self.state.playlist.popup.is_some() {
            return false;
        }
        if ctrl || alt {
            return false;
        }
        let Key::Named(nk) = key else { return false };
        match nk {
            NamedKey::Escape => {
                self.state.menu_open = None;
                self.state.menu_sub = None;
                self.state.menu_sel = None;
                true
            }
            NamedKey::ArrowDown | NamedKey::ArrowUp => {
                let dir = if *nk == NamedKey::ArrowDown { 1 } else { -1 };
                self.state.menu_sel =
                    views::menus::next_selectable(&self.state, menu, self.state.menu_sel, dir);
                true
            }
            NamedKey::ArrowRight => {
                if let Some(sel) = self.state.menu_sel
                    && views::menus::item_opens_sub(menu, sel)
                {
                    self.open_menu_sub(menu, sel);
                    return true;
                }
                let next = (menu + 1) % views::menus::MENUS.len();
                self.state.pat_ui.menu_at = None;
                self.state.menu_open = Some(next);
                self.state.menu_sub = None;
                self.state.menu_sel = views::menus::next_selectable(&self.state, next, None, 1);
                true
            }
            NamedKey::ArrowLeft => {
                let len = views::menus::MENUS.len();
                let prev = (menu + len - 1) % len;
                self.state.pat_ui.menu_at = None;
                self.state.menu_open = Some(prev);
                self.state.menu_sub = None;
                self.state.menu_sel = views::menus::next_selectable(&self.state, prev, None, 1);
                true
            }
            NamedKey::Enter => {
                if let Some(sel) = self.state.menu_sel {
                    if let Some(it) = views::menus::item_at(menu, sel)
                        && let views::menus::MenuCmd::Window(w) = it.cmd
                    {
                        self.state.menu_open = None;
                        self.state.menu_sub = None;
                        self.state.menu_sel = None;
                        self.act(Action::ToggleWin(w));
                    } else if views::menus::item_opens_sub(menu, sel) {
                        self.open_menu_sub(menu, sel);
                    } else {
                        self.act(Action::MenuItem(menu, sel));
                    }
                    return true;
                }
                false
            }
            _ => false,
        }
    }
}

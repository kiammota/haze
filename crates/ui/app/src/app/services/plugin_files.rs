// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl App {
    /// A sample a Lemon plugin sent (Tesla's "Send to arranger as audio clip" / "Send to selected channel" / "Send to
    /// new Lemon Slicer channel", host link `Audio`; spec: plugins/tesla/README.md "Version 1", "Sending slices to
    /// Lemon Slicer"): an audio clip at the song position on the first track free over it (one "Arranger edit" step),
    /// the selected channel's sample (a new sampler channel when the selected one isn't a sampler), as a drop on the
    /// rack does, or a new Lemon Slicer channel.
    pub fn sample_from_plugin(&mut self, path: String, to: hostlink::AudioTo) {
        match to {
            hostlink::AudioTo::Channel => {
                let s = &self.state;
                let row = Some(s.selected_channel).filter(|&r| {
                    s.session
                        .project
                        .channels
                        .get(r)
                        .is_some_and(|c| c.kind.is_sampler())
                });
                return self.sample_to_channel(path, row);
            }
            hostlink::AudioTo::Slicer => return self.sample_to_slicer(path),
            hostlink::AudioTo::Playlist => {}
        }
        let s = &mut self.state;
        let start = s.session.song_pos;
        let secs = s
            .session
            .samples
            .wave(&crate::settings_file::store(), &path)
            .map_or(0.0, |w| w.secs());
        let p = &s.session.project;
        let tempo = p.tick_tempo(s.tempo().max(1.0));
        let len = (secs * tempo / 60.0 * f64::from(p.ppq.max(1))).ceil() as u32;
        let track = crate::edit::playlist::free_track(&s.session, 0, start, start + len.max(1));
        let name = std::path::Path::new(&path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        s.message = Some(
            match crate::playlist::add_audio_clip(s, &path, track, start) {
                Some(_) => format!("Added audio clip {name}"),
                None => format!("Could not read {name} as audio"),
            },
        );
        s.session.dirty = true;
        self.invalidate();
    }

    /// The mouse pointer's screen position (physical px).
    #[cfg(any(windows, target_os = "macos"))]
    pub(in crate::app) fn pointer_on_screen(&self) -> Option<(i32, i32)> {
        #[cfg(windows)]
        {
            use windows_sys::Win32::Foundation::POINT;
            let mut pt = POINT { x: 0, y: 0 };
            (unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt) } != 0)
                .then_some((pt.x, pt.y))
        }
        #[cfg(all(target_os = "macos", plugin_windows))]
        return self.state.editor_host.frames.pointer();
        #[cfg(all(target_os = "macos", not(plugin_windows)))]
        None
    }

    /// The hosted key whose plugin window is under the mouse pointer (docked or detached).
    #[cfg(any(windows, target_os = "macos"))]
    pub fn plugin_window_under_cursor(&self) -> Option<usize> {
        #[cfg(test)]
        if let Some(row) = crate::plugin_drop_tests::PLUGIN_UNDER_CURSOR.with(std::cell::Cell::get)
        {
            return Some(row);
        }
        let (x, y) = self.pointer_on_screen()?;
        self.state.editor_host.row_at_screen(x, y)
    }

    /// A browser sample released over a hosted plugin window (it sits above the main window, which keeps the mouse
    /// capture during the drag): the plugin gets the file as if it came from Explorer (on macOS only Lemon Sampler takes
    /// it, through its state). Returns whether it was one.
    #[cfg(any(windows, target_os = "macos"))]
    pub fn sample_to_plugin_window(&mut self, path: &str) -> bool {
        let Some(row) = self.plugin_window_under_cursor() else {
            return false;
        };
        let (x, y) = self.pointer_on_screen().unwrap_or_default();
        if self.loop_to_slicer(row, path) {
            return true;
        }
        let sampler = self
            .state
            .session
            .project
            .channels
            .get(row)
            .is_some_and(|c| c.kind.is_sampler());
        let taken = self.state.editor_host.drop_file(
            &mut self.state.session.plugins,
            row,
            x,
            y,
            path,
            sampler,
        );
        self.sample_taken(row, path, sampler, taken);
        true
    }

    /// Sample `path` went into row `row`'s plugin (`taken`) or not: a sampler channel takes its name, tags and path.
    pub(in crate::app) fn sample_taken(
        &mut self,
        row: usize,
        path: &str,
        sampler: bool,
        taken: bool,
    ) {
        let name = std::path::Path::new(path)
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned());
        if taken {
            if sampler && row < self.state.session.project.channels.len() {
                crate::control_ui::settle_ids(&mut self.state);
                let channel = self.state.session.project.channels[row].id.0;
                let c = crate::control::command::Command::LoadSample {
                    channel,
                    path: path.to_string(),
                    preserve_tuning: false,
                };
                match crate::control_ui::command(
                    &mut self.state,
                    crate::history::LOAD_SAMPLE,
                    None,
                    vec![c],
                ) {
                    Ok(_) => {
                        // The plugin loaded the file itself: it takes what the load read alongside, not the file again.
                        self.state
                            .session
                            .sample_loads
                            .retain(|(r, p)| !(*r == row && p == path));
                        let set =
                            crate::plugins::tag_params(&self.state.session.project.channels[row]);
                        self.state.session.plugins.set_sampler(row, None, &set);
                    }
                    Err(e) => self.state.message = Some(e),
                }
            }
            self.state.message = Some(format!("{} loaded in the plugin", name.unwrap_or_default()));
        } else {
            self.state.message = Some("This plugin does not take dropped files".into());
        }
        self.invalidate();
    }

    /// A file dropped on a plugin window's frame (its title bar or strip, or an editor that takes no files; spec:
    /// plugins/presets.md "Drag and drop"), or anywhere on a plugin window on macOS: a preset loads into the plugin, a
    /// sample into Lemon Slicer or a sampler channel's Lemon Sampler; another plugin leaves it, with a message.
    #[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
    pub fn file_on_plugin_window(&mut self, row: usize, path: PathBuf) {
        if crate::presets::is_preset_file(&path) {
            self.state.message = crate::presets_ui::load_into(self, row, &path);
            return self.invalidate();
        }
        if crate::file_drop::classify(&path) == crate::file_drop::Kind::Audio {
            return self.queue_plugin_audio_drop(path, row);
        }
        // Non-audio files are left to the hosted plug-in, which may use its own preset or data format.
        self.file_on_plugin_window_unchecked(row, path);
    }

    pub(in crate::app) fn file_on_plugin_window_audio(&mut self, channel: u32, path: PathBuf) {
        let Some(row) = self
            .state
            .session
            .project
            .channels
            .iter()
            .position(|c| c.id.0 == channel)
        else {
            self.state.message = Some(
                "The plug-in receiving this file was removed before the import finished".into(),
            );
            self.invalidate();
            return;
        };
        let p = path.to_string_lossy().into_owned();
        if self.loop_to_slicer(row, &p) {
            return;
        }
        self.file_on_plugin_window_unchecked(row, path);
    }

    pub(in crate::app) fn file_on_plugin_window_unchecked(&mut self, row: usize, path: PathBuf) {
        let p = path.to_string_lossy().into_owned();
        let sampler = self
            .state
            .session
            .project
            .channels
            .get(row)
            .is_some_and(|c| c.kind.is_sampler());
        let taken = sampler && self.state.session.plugins.load_sample(row, &p);
        self.sample_taken(row, &p, sampler, taken);
    }
}

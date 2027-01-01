// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl App {
    /// The Export form's job starts (spec: audio/export.md Ã‚Â§4): what plays (`song`, else the current pattern) renders on
    /// the audio thread at the output device's rate; playback stops and a progress panel shows until the files are
    /// written.
    // spec: audio/export.md
    pub fn start_export(&mut self, job: crate::export::Job, song: bool) {
        if self.state.session.export.is_some() {
            return;
        }
        if crate::init::apply(&mut self.state.session) {
            self.state.session.touched.repaint = true;
        }
        if song {
            crate::perform::starting(&mut self.state.session);
        }
        let p = crate::rack::play_project(&self.state);
        self.start_export_of(job, p, song);
    }

    /// `start_export` for the project `p` (a playlist render's own clips) rather than the one being edited.
    pub(crate) fn start_export_of(
        &mut self,
        job: crate::export::Job,
        p: model::Project,
        song: bool,
    ) {
        let rate = Transport::device_rate().unwrap_or(44100);
        let first = job.options.ticked().next().unwrap_or(0);
        let name = job
            .file(first)
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let mode = if song {
            PlayMode::Song
        } else {
            PlayMode::Pattern(self.state.pattern())
        };
        self.export_reveal = job.options.reveal;
        // MIDI output stays muted for the entire export, independently of plugin quality.
        crate::lemon_midi_out::set_offline(true);
        // Haze Sampler voices playing from disk wait for their frames in every export, high quality or not.
        haze_sampler::stream::export_started();
        self.state.session.transport.export(&p, mode, rate, job);
        self.state.session.export = Some((name, 0.0));
        self.invalidate();
    }

    /// Follows a running export: moves the progress bar, then reports the result (a pattern render's goes to
    /// `pattern_render_done`).
    pub fn export_tick(&mut self) {
        match crate::export::poll(&mut self.state.session) {
            crate::export::Polled::Idle => {}
            crate::export::Polled::Running => {
                self.damage_rect(crate::loading_ui::panel_rect(self.state.screen).outset(4.0))
            }
            crate::export::Polled::Done(name, r) => {
                if let Some(p) = self.state.session.pattern_render.take() {
                    return self.pattern_render_done(p, r);
                }
                if let Some(p) = self.playlist_render.take() {
                    return self.playlist_render_done(p, r);
                }
                self.state.message = Some(match r {
                    Ok((secs, files)) => {
                        if self.export_reveal
                            && let Some(f) = files.first()
                        {
                            crate::theme_library::show_in_folder(f);
                        }
                        let more = if files.len() > 1 {
                            format!(" + {} more", files.len() - 1)
                        } else {
                            String::new()
                        };
                        format!(
                            "Exported {}:{:02} to {name}{more}",
                            (secs / 60.0) as u32,
                            (secs % 60.0) as u32
                        )
                    }
                    // spec: audio/export.md Ã‚Â§1d
                    Err(e) if e.starts_with(crate::export::ABORTED) => e,
                    Err(e) => format!("Export failed: {e}"),
                });
                self.invalidate();
            }
        }
    }

    /// The system asks the window to close (its close shortcut, a taskbar or dock). The dialog-like windows drawn
    /// inside the main window close first, one per request, as windows of their own would under that shortcut: the
    /// settings window, the Remote control settings box, then the tool window in front (Tempo tapper, Touch controller,
    /// Plugin performance monitor, the piano roll's tool dialogs; as with their Ãƒâ€”). Otherwise the app closes, once
    /// unsaved changes are answered. While a dialog is open the window stays (the dialog is answered first).
    pub fn close_requested(&mut self) {
        if self.modal_open() {
            return;
        }
        if self.state.settings.open {
            self.state.settings.open = false;
            self.invalidate();
            return;
        }
        if self.state.link_box.take().is_some() {
            self.invalidate();
            return;
        }
        let tool = |w: &Win| crate::floating::is_tool(*w);
        if let Some(&w) = self
            .state
            .z
            .last()
            .filter(|w| !self.state.no_focus && tool(w))
        {
            self.act(Action::CloseWin(w));
            self.invalidate();
            return;
        }
        self.ask_discard("closing", crate::dialog::Next::Close);
    }

    /// Before the project is replaced or the app closes (`doing`: "closing", ...): with unsaved changes, asks to save
    /// them (spec: ui/dialogs.md Ã‚Â§1f), and `next` follows once they are saved or not wanted; otherwise right away.
    pub fn ask_discard(&mut self, doing: &str, next: crate::dialog::Next) {
        use crate::dialog::{spans, Answer, Kind, Msg, Then};
        #[cfg(any(test, feature = "test-util"))]
        let quiet = !crate::dialog::fake::is_live();
        #[cfg(not(any(test, feature = "test-util")))]
        let quiet = false;
        if !self.unsaved() || quiet {
            return self.go_on(next);
        }
        let name = self
            .state
            .session
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned());
        let text = match &name {
            Some(n) => spans(&["Save the changes to ", n, &format!(" before {doing}?")]),
            None => spans(&[&format!(
                "Save the changes to the new project before {doing}?"
            )]),
        };
        self.show_msg(Msg::new(
            Kind::Question,
            "Confirm",
            text,
            &[Answer::Yes, Answer::No, Answer::Cancel],
            Then::Discard(next),
        ));
    }

    /// The work that waited for unsaved changes goes on.
    pub(in crate::app) fn go_on(&mut self, n: crate::dialog::Next) {
        use crate::dialog::Next;
        match n {
            Next::Close => {
                self.recovery_saved();
                self.want_exit = true;
            }
            Next::Quit => {
                self.recovery_saved();
                self.quit_answer = Some(true);
            }
            Next::NewProject => {
                self.new_project();
                self.offer_new_form();
            }
            Next::OpenDialog => self.open_dialog(),
            Next::RecoverProject => self.open_recovery(),
            Next::Open(p) => self.open(p),
            Next::ImportMidi(p) => self.import_pending(p),
            Next::Revert(b) => self.revert_from(b),
            Next::Template(f) => self.new_from_pick(f),
        }
        self.invalidate();
    }

    /// The work that waited for unsaved changes is called off (cancelled, or the save did not happen).
    pub(in crate::app) fn held_back(&mut self, n: crate::dialog::Next) {
        if n == crate::dialog::Next::RecoverProject {
            self.defer_recovery();
        }
        if n == crate::dialog::Next::Quit {
            self.quit_answer = Some(false);
        }
        if matches!(n, crate::dialog::Next::Quit | crate::dialog::Next::Close) {
            self.update_put_off();
        }
    }

    /// A dialog was answered: what waited for it (spec: ui/dialogs.md Ã‚Â§5).
    pub fn dialog_done(&mut self, then: crate::dialog::Then, reply: crate::dialog::Reply) {
        use crate::dialog::{Answer, Reply, Then};
        let file = match &reply {
            Reply::File(p) => p.clone(),
            Reply::Button(_) => None,
        };
        match then {
            Then::Nothing | Then::Replace(_) => {}
            Then::RecoverProject => self.recovery_answer(reply),
            Then::ReloadPlugin(row) => {
                if reply == Reply::Button(Answer::Yes) {
                    self.reload_plugin(row);
                }
            }
            Then::OpenProjectBackup(path) => {
                if reply == Reply::Button(Answer::Yes) {
                    self.open(path);
                }
            }
            Then::RestartGraphics => {
                if matches!(reply, Reply::Button(Answer::Yes)) {
                    self.restart_requested = true;
                }
            }
            Then::Discard(next) => match reply {
                Reply::Button(Answer::Yes) => self.save_then(Some(next)),
                Reply::Button(Answer::No) => self.go_on(next),
                _ => self.held_back(next),
            },
            Then::SaveProject(next) => match (file, next) {
                (Some(p), next) => {
                    let p = crate::project_files::as_hz(&p);
                    hazelog::info!("Project Save dialog returned path={}", p.display());
                    self.save_as_to(p);
                    if let Some(n) = next {
                        if self.project_save.is_some() {
                            self.project_save_next = Some(n);
                        } else {
                            self.go_on_if_saved(n);
                        }
                    }
                }
                (None, Some(n)) => self.held_back(n),
                (None, None) => {}
            },
            Then::SaveSelfContained => {
                if let Some(path) = file {
                    self.save_to_with_mode(
                        crate::project_files::as_hz(&path),
                        crate::project_io::SaveMode::SelfContained,
                    );
                }
            }
            Then::ExportFolder => {
                if let Some(p) = file {
                    self.export_folder_chosen(p);
                }
            }
            Then::OpenProject => {
                if let Some(p) = file {
                    self.open(p);
                }
            }
            Then::LoadTheme => {
                if let Some(p) = file {
                    self.load_theme_file(&p);
                }
            }
            Then::Wallpaper => {
                if let Some(p) = file {
                    self.set_wallpaper(&p);
                }
            }
            Then::ArpPattern => {
                if let Some(p) = file {
                    self.arp_command(crate::arpeggiate::ACmd::Pattern(Some(p)));
                }
            }
            Then::QuantTemplate => {
                if let Some(p) = file {
                    self.quant_command(crate::quantize::QCmd::Template(Some(p)));
                }
            }
            Then::ChopPattern => {
                if let Some(p) = file {
                    self.chop_command(Some(p));
                }
            }
            Then::PluginFolder => {
                if let Some(p) = file {
                    self.plugin_folder_chosen(p);
                }
            }
            Then::InstallPlugin => {
                if let Some(p) = file {
                    self.install_plugin_path(&p);
                }
            }
            Then::BrowserFolder(row) => {
                if let Some(p) = file {
                    self.search_folder_chosen(row, p);
                }
            }
            Then::MissingFiles => {
                if reply == Reply::Button(Answer::Yes) {
                    crate::missing_ui::pick_folder(self);
                }
            }
            Then::SampleFolder => {
                if let Some(p) = file {
                    crate::missing_ui::search(self, p);
                }
            }
            Then::ExportZip => {
                if let Some(p) = file {
                    crate::zipped_ui::export(self, p);
                }
            }
            Then::ExportReplace => self
                .export_replace(reply == crate::dialog::Reply::Button(crate::dialog::Answer::Yes)),
            Then::GroupExport => {
                if let Some(p) = file {
                    self.state.message = Some(crate::group_export::export(self, p));
                }
            }
            Then::GroupReplace(dir) => {
                if reply == crate::dialog::Reply::Button(crate::dialog::Answer::Yes) {
                    self.state.message = Some(crate::group_export::export_over(self, dir));
                }
            }
            Then::FactoryFolder => {
                if let Some(p) = file {
                    self.set_factory_folder(Some(p));
                }
            }
            Then::SaveTemplate => {
                if let Some(p) = file {
                    self.template_chosen(p);
                }
            }
            Then::NewProjectFolder => {
                if let Some(p) = file {
                    self.new_folder_chosen(p);
                }
            }
            Then::DeleteUnused(files) => self.delete_unused_done(files, &reply),
            Then::ExtInput(t) => {
                if reply == Reply::Button(Answer::Yes) {
                    crate::mixer::external_only(&mut self.state, t);
                }
            }
            Then::MergeAutomation(idx) => {
                if let Some(m) = crate::playlist_merge::links_chosen(&mut self.state, &idx, &reply)
                {
                    self.state.message = Some(m);
                }
            }
            Then::SavePreset(key) => {
                if let Some(p) = file {
                    self.state.message = crate::presets_ui::save_chosen(self, key, p);
                }
            }
            Then::SaveChannelState(row) => {
                if let Some(p) = file {
                    self.state.message = crate::channel_states::save_chosen(self, row, p);
                }
            }
            Then::ImportPreset(key) => {
                if let Some(p) = file {
                    self.state.message = crate::presets_ui::import_chosen(self, key, p);
                }
            }
            Then::RenamePreset(key, old) => {
                if let Some(p) = file {
                    self.state.message = crate::presets_ui::rename_chosen(self, key, old, p);
                }
            }
            Then::DeletePreset(key, path) => {
                if reply == Reply::Button(Answer::Yes) {
                    self.state.message = crate::presets_ui::delete_chosen(self, key, path);
                }
            }
            Then::SaveToolbarPreset => {
                if let Some(p) = file {
                    self.toolbar_saved(p);
                }
            }
            Then::DeleteToolbarPreset(path) => {
                if reply == Reply::Button(Answer::Yes) {
                    self.toolbar_deleted(path);
                }
            }
            Then::RackSample(row) => {
                if let Some(p) = file {
                    crate::rack::sample_chosen(self, row, p);
                }
            }
            Then::InlineSampleSave(row) => {
                if let Some(p) = file {
                    self.inline_save(row, p);
                }
            }
            Then::InlinePluginFile(row, id) => {
                if let Some(p) = file {
                    self.hosted_file(row, id, p);
                }
            }
            // Cancel and the caption's Ãƒâ€” change nothing.
            Then::StretchClips(rows, method) => {
                if reply == Reply::Button(Answer::Ok) {
                    crate::rack::set_stretch(self, &rows, method);
                }
            }
            // spec: ui/pattern-time-signature.md Ã‚Â§2-3: No leaves the pattern alone; closing the dialog without Accept
            // leaves it without a start marker.
            Then::ReplaceSignature(n) => {
                if reply == Reply::Button(Answer::Yes) {
                    self.replace_signature(n);
                }
            }
            Then::Signature(n, num, den) => {
                if reply == Reply::Button(Answer::Ok) {
                    crate::timesig::set_start(&mut self.state, n, num, den);
                }
            }
            Then::SongSignature(at, num, den) => {
                if reply == Reply::Button(Answer::Ok) {
                    crate::timesig::set_song(&mut self.state, at, num, den);
                }
            }
            Then::PerfConfirm => {
                if reply == Reply::Button(Answer::Ok) {
                    self.open_marker_settings();
                }
            }
            Then::Update(found) => {
                if let Reply::Button(a) = reply {
                    self.update_answer(found, a);
                }
            }
            Then::MidiExportConfirm => {
                if reply == Reply::Button(Answer::Ok) {
                    self.state.message = Some(self.prepare_midi_export());
                }
            }
            Then::PerfMarkers(count, spacing) => {
                if reply == Reply::Button(Answer::Ok) {
                    let m = crate::perform_ui::prepare_with(
                        &mut self.state,
                        crate::perform::MarkerForm { count, spacing },
                    );
                    self.state.message = Some(m);
                }
            }
            Then::DataFolder(d) => self.data_folder_done(d, reply),
            Then::ClientSave(p) => {
                if reply == Reply::Button(Answer::Yes) {
                    self.save_to(p);
                }
            }
            Then::Proposal(n) => {
                let s = &mut self.state;
                let r = if reply == Reply::Button(Answer::Yes) {
                    crate::control_ui::accept(s, n).map(|_| ())
                } else {
                    crate::control::discard(&mut s.session, n)
                };
                if let Err(e) = r {
                    s.message = Some(e);
                }
            }
            Then::MidiImport(piano) => {
                if let Some(p) = file {
                    self.midi_file_chosen(p, piano);
                }
            }
            Then::AudioImport => {
                if let Some(p) = file {
                    self.audio_file_chosen(p);
                }
            }
            Then::SettingsImport => {
                if let Some(p) = file {
                    self.import_settings_toml(p);
                }
            }
            Then::SettingsExport => {
                if let Some(p) = file {
                    self.export_settings_toml(p);
                }
            }
            Then::ShortcutsImport => {
                if let Some(p) = file {
                    self.import_shortcuts_toml(p);
                }
            }
            Then::ShortcutsExport => {
                if let Some(p) = file {
                    self.export_shortcuts_toml(p);
                }
            }
            Then::MidiExport(piano) => {
                if let Some(p) = file {
                    self.midi_export_chosen(p, piano);
                }
            }
            Then::RecordTo(t) => {
                if let Some(p) = file {
                    self.rec_file_chosen(t, p);
                }
            }
            Then::MidiFont => self.midi_font_chosen(file),
        }
        self.invalidate();
    }

    /// A dialog opened or closed: Linux's detached plugin windows step back while one is open.
    pub fn modal_changed(&mut self) {
        #[cfg(all(plugin_windows, target_os = "linux"))]
        {
            let open = self.modal_open();
            if open != self.unpinned.is_some() {
                self.unpinned = open.then(|| self.state.editor_host.frames.unpinned());
            }
        }
        self.invalidate();
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProjectSaveStatus {
    #[default]
    Idle,
    Preparing,
    Serializing,
    ReadingAssets,
    Compressing,
    Writing,
    Verifying,
    Cancelling,
    Cancelled,
    Completed,
    Outdated,
    Failed,
}

pub(in crate::app) type ProjectSaveResult = Result<(u64, crate::project_io::SavedProject), String>;

pub(in crate::app) struct ProjectSave {
    pub(in crate::app) target: PathBuf,
    pub(in crate::app) source_flp: Option<PathBuf>,
    pub(in crate::app) identity: Option<crate::project_io::ProjectIdentity>,
    pub(in crate::app) result: std::sync::mpsc::Receiver<ProjectSaveResult>,
    pub(in crate::app) progress: std::sync::Arc<std::sync::Mutex<ProjectSaveStatus>>,
    pub(in crate::app) cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub(in crate::app) baseline: ProjectSaveBaseline,
}

pub(in crate::app) struct ProjectSaveBaseline {
    pub(in crate::app) project: model::Project,
    pub(in crate::app) tempo: f64,
    pub(in crate::app) form: Vec<u8>,
    pub(in crate::app) plugin_revision: u64,
    pub(in crate::app) generation: u64,
}

pub(in crate::app) struct WakeUiWhenSaveWorkerExits;

impl Drop for WakeUiWhenSaveWorkerExits {
    fn drop(&mut self) {
        crate::ui_events::emit_ui_event(crate::ui_events::UiEvent::AsyncWork);
    }
}

pub(in crate::app) struct RevertTarget {
    pub(in crate::app) path: PathBuf,
    pub(in crate::app) identity: Option<crate::project_io::TargetIdentity>,
}

pub(in crate::app) struct ProjectOpening {
    pub(in crate::app) path: PathBuf,
    pub(in crate::app) revert_to: Option<RevertTarget>,
    pub(in crate::app) result: std::sync::mpsc::Receiver<ProjectOpenResult>,
    pub(in crate::app) progress: std::sync::Arc<std::sync::Mutex<(String, f32)>>,
    pub(in crate::app) cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

/// Opening errors may include the version of an unsupported FLP and a validated HZ backup.
pub(in crate::app) type ProjectOpenResult =
    Result<crate::project_io::OpenedProject, (String, Option<String>, Option<PathBuf>)>;

impl Drop for ProjectOpening {
    fn drop(&mut self) {
        self.cancelled
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The timebase goes from `from` to `to` ticks per quarter (`App::set_timebase`, an undone or redone change): every tick
/// count follows, the project's, the views', the history's and the clipboards'.
pub fn retime(s: &mut State, from: u16, to: u16) {
    crate::follow::around(s, |s| retime_in(&mut s.session, from, to));
}

/// `retime`'s part in the views: their ticks and the step clipboard.
pub fn retime_views(s: &mut State, from: u16, to: u16) {
    crate::piano::rescale(s, from, to);
    crate::playlist::rescale(s, from, to);
    if let Some(rows) = &mut s.rack.clipboard {
        rows.iter_mut().flatten().for_each(|n| n.rescale(from, to));
    }
}

impl App {
    /// FILE ▸ Import ▸ Audio file...: open dialog for all supported audio formats.
    pub fn import_audio_dialog(&mut self) {
        use crate::filedlg::{FileDlg, Mode};
        let dlg = FileDlg::new(
            Mode::Open,
            "Import audio file",
            "audio",
            crate::dialog::Then::AudioImport,
        )
        .filter(
            "Audio files",
            &[
                "wav", "wave", "mp3", "ogg", "oga", "flac", "aif", "aiff", "aifc", "m4a", "mp4",
                "aac", "opus", "wv",
            ],
        )
        .filter("WAV", &["wav", "wave"])
        .filter("MP3", &["mp3"])
        .filter("OGG / Opus", &["ogg", "oga", "opus"])
        .filter("FLAC", &["flac"])
        .filter("AIFF", &["aif", "aiff", "aifc"])
        .filter("M4A / AAC", &["m4a", "mp4", "aac"]);
        self.file_dialog(dlg);
    }

    /// An audio file chosen via FILE ▸ Import ▸ Audio file...: adds it as an audio clip at the
    /// current song position on the first free playlist track.
    pub fn audio_file_chosen(&mut self, path: PathBuf) {
        let path_str = path.to_string_lossy().into_owned();
        self.sample_from_plugin(path_str, hostlink::AudioTo::Playlist);
    }
}

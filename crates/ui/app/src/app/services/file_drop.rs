use crate::app::*;

impl App {
    /// A file entered the native window. File identification and waveform extraction run on the preview worker; the
    /// release path still validates through the shared importer before committing anything to the project.
    pub fn hover_file(&mut self, path: PathBuf) {
        if self.modal_open() {
            self.cancel_hovered_file();
            return;
        }
        if self.external_file_hover.as_ref() != Some(&path) {
            self.external_preview_generation = self.external_preview_generation.wrapping_add(1).max(1);
            self.external_preview_data = None;
            self.external_file_hover = Some(path.clone());
            let _ = self.drop_imports.preview(path, self.external_preview_generation);
        }
        self.refresh_external_drop_preview();
    }

    pub(crate) fn complete_audio_preview(&mut self, ready: crate::file_drop::PreviewReady) {
        if ready.generation != self.external_preview_generation
            || self.external_file_hover.as_ref() != Some(&ready.path)
        {
            return;
        }
        let Ok((sample, wave)) = ready.result else { return };
        let ms_per_tick = crate::playlist::fade_ms_per_tick(&self.state.session);
        if !ms_per_tick.is_finite() || ms_per_tick <= 0.0 {
            return;
        }
        let ticks = (sample.frames() as f64 / f64::from(sample.rate.max(1)) * 1000.0 / ms_per_tick)
            .round()
            .clamp(1.0, f64::from(u32::MAX)) as u32;
        self.external_preview_data = Some(crate::file_drop::PreviewData {
            path: ready.path,
            generation: ready.generation,
            len_ticks: ticks,
            wave: std::rc::Rc::new(wave),
        });
        self.refresh_external_drop_preview();
    }

    pub fn has_external_file_hover(&self) -> bool {
        self.external_file_hover.is_some()
    }

    /// Remove the ghost when the OS drag leaves the window or is released.
    pub fn cancel_hovered_file(&mut self) {
        let had_preview = self.external_drop_preview.take().is_some();
        self.external_file_hover = None;
        self.external_preview_generation = self.external_preview_generation.wrapping_add(1).max(1);
        self.external_preview_data = None;
        if had_preview {
            self.damage_win(Win::Playlist);
        }
    }

    /// Resolve exactly the same snapped row and tick as `file_drop_target`, but without settling IDs or mutating the
    /// project. The preview width is a visual placeholder until the decoder supplies the real sample duration.
    pub(in crate::app) fn refresh_external_drop_preview(&mut self) {
        let Some(path) = self.external_file_hover.as_ref() else { return };
        let details = self.external_preview_data.as_ref().filter(|details| {
            details.path == *path && details.generation == self.external_preview_generation
        });
        if !crate::file_drop::has_audio_extension(path) && details.is_none() {
            if self.external_drop_preview.take().is_some() {
                self.damage_win(Win::Playlist);
            }
            return;
        }
        let over_rack = self.top_hit(self.mouse.0, self.mouse.1).and_then(|hit| hit.win) == Some(Win::ChannelRack);
        let next = if over_rack {
            None
        } else {
            self.pl_grid.filter(|grid| grid.contains(self.mouse.0, self.mouse.1)).and_then(|grid| {
                let g = crate::playlist::PGeom::new(&self.state, grid);
                let track = g.track_at(self.mouse.1);
                if track >= crate::playlist::TRACKS {
                    return None;
                }
                let tick = crate::playlist::snap_place(&self.state, &g, g.tick_at(self.mouse.0), self.alt);
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| path.to_string_lossy().into_owned());
                Some(crate::file_drop::Preview {
                    path: path.clone(),
                    name,
                    track,
                    tick,
                    len_ticks: details.map(|details| details.len_ticks),
                    wave: details.map(|details| details.wave.clone()),
                })
            })
        };
        if self.external_drop_preview != next {
            self.external_drop_preview = next;
            self.damage_win(Win::Playlist);
        }
    }

    /// A file received from a native window backend. The shell supplies the path and this method routes it through the
    /// same application-level import paths used by internal file drags. File contents are checked before import.
    pub fn drop_file(&mut self, path: PathBuf) {
        self.cancel_hovered_file();
        if self.modal_open() {
            return self.dialog_drop(path);
        }
        // A drop accepts an Info box or a browser folder cell being edited, as a click does.
        crate::project_info_ui::accept_info(&mut self.state);
        crate::search_folders::commit(&mut self.state);

        let kind = crate::file_drop::classify(&path);
        match kind {
            crate::file_drop::Kind::Directory => self.add_browser_folder(path),
            crate::file_drop::Kind::Project | crate::file_drop::Kind::Archive => {
                self.ask_discard("opening another project", crate::dialog::Next::Open(path));
            }
            crate::file_drop::Kind::Midi => self.midi_file_chosen(path, false),
            crate::file_drop::Kind::ChannelState => {
                self.state.message = crate::channel_states::add(self, &path);
                self.invalidate();
            }
            crate::file_drop::Kind::Preset => {
                self.state.message = crate::presets_ui::dropped(self, &path);
                self.invalidate();
            }
            crate::file_drop::Kind::Theme => self.load_theme_file(&path),
            crate::file_drop::Kind::Audio | crate::file_drop::Kind::Unsupported => {
                if self.hosted_drop_file(&path) {
                    return;
                }
                // Plug-in editors can accept proprietary files. On platforms where detached editors receive OS drops,
                // let their native path handle unknown formats before treating them as audio candidates.
                #[cfg(any(windows, target_os = "macos"))]
                if let Some(row) = self.plugin_window_under_cursor() {
                    if kind == crate::file_drop::Kind::Audio {
                        return self.queue_plugin_audio_drop(path, row);
                    }
                    if kind == crate::file_drop::Kind::Unsupported {
                        return self.file_on_plugin_window(row, path);
                    }
                }

                // An unknown extension is not trusted or rejected by name alone: try the engine's real decoder on the
                // worker. A text/document file therefore never becomes a clip just because it was dropped on the grid.
                let Some(target) = self.file_drop_target() else {
                    self.state.message = Some(if kind == crate::file_drop::Kind::Audio {
                        "Drop audio on the Playlist, Channel Rack, or a compatible plugin window".into()
                    } else {
                        format!("Unsupported file type: {}", path.display())
                    });
                    self.invalidate();
                    return;
                };
                self.queue_audio_drop(path, target);
            }
        }
    }

    /// Route one native batch through the shared importer at its release position. Wayland reports a whole URI list
    /// in one drop; X11 and Windows may deliver one path per event, but use the same entry point.
    pub fn drop_files_at(&mut self, paths: impl IntoIterator<Item = PathBuf>, position: Option<(f32, f32)>) {
        if let Some((x, y)) = position {
            self.mouse_move(x, y);
        }
        let paths = paths.into_iter().collect::<Vec<_>>();
        let (x, y) = self.mouse;
        self.cancel_hovered_file();
        if !self.modal_open()
            && paths.len() > 1
            && paths.iter().all(|path| crate::file_drop::has_audio_extension(path))
        {
            if self.top_hit(x, y).and_then(|hit| hit.win) == Some(Win::ChannelRack) {
                // A multi-file drop creates one Sampler Channel per file, even when the pointer is over an existing
                // sampler row. A single-file drop retains the usual replace-sample behavior.
                for path in paths {
                    self.queue_audio_drop(path, crate::file_drop::Target::Rack { channel: None });
                }
                return;
            }

            if self.top_hit(x, y).and_then(|hit| hit.win) == Some(Win::Playlist)
                && let Some(crate::file_drop::Target::Playlist { fallback_track, ppq, tick, .. }) = self.file_drop_target()
            {
                if usize::from(fallback_track) + paths.len() > usize::from(crate::playlist::TRACKS) {
                    self.state.message = Some("There are not enough Playlist tracks for all dropped audio files".into());
                    self.invalidate();
                    return;
                }
                let end_track = fallback_track + paths.len() as u16;
                let needs_ids = self
                    .state
                    .session
                    .project
                    .arrangement()
                    .is_some_and(|arrangement| {
                        (fallback_track..end_track).any(|track| {
                            arrangement.tracks.get(usize::from(track)).is_some_and(|entry| entry.id.is_none())
                        })
                    });
                if needs_ids {
                    crate::control_ui::settle_ids(&mut self.state);
                }
                for (offset, path) in paths.into_iter().enumerate() {
                    let track = fallback_track + offset as u16;
                    let track_id = self
                        .state
                        .session
                        .project
                        .arrangement()
                        .and_then(|arrangement| arrangement.tracks.get(usize::from(track)))
                        .map(|entry| entry.id.0);
                    self.queue_audio_drop(
                        path,
                        crate::file_drop::Target::Playlist {
                            track_id,
                            fallback_track: track,
                            ppq,
                            tick,
                        },
                    );
                }
                return;
            }
        }
        for path in paths {
            self.drop_file(path);
        }
    }

    /// Captures the destination under the release point. The result does not depend on where the pointer moves while a
    /// large file is being decoded.
    pub(crate) fn file_drop_target(&mut self) -> Option<crate::file_drop::Target> {
        let (x, y) = self.mouse;
        if self.top_hit(x, y).and_then(|h| h.win) == Some(Win::ChannelRack) {
            let channel = views::rack::row_at(&self.state, y)
                .filter(|&r| self.state.session.project.channels.get(r).is_some_and(|c| c.kind.is_sampler()))
                .and_then(|r| self.state.session.project.channels.get(r).map(|c| c.id.0));
            Some(crate::file_drop::Target::Rack { channel })
        } else if let Some(grid) = self.pl_grid.filter(|g| g.contains(x, y)) {
            let g = crate::playlist::PGeom::new(&self.state, grid);
            let fallback_track = g.track_at(y);
            // Playlist tracks have stable project IDs. Assign one before decoding so reordering tracks while a large
            // file loads cannot redirect the clip to a different row.
            let needs_ids = self
                .state
                .session
                .project
                .arrangement()
                .and_then(|a| a.tracks.get(usize::from(fallback_track)))
                .is_some_and(|t| t.id.is_none());
            if needs_ids {
                crate::control_ui::settle_ids(&mut self.state);
            }
            let track_id = self
                .state
                .session
                .project
                .arrangement()
                .and_then(|a| a.tracks.get(usize::from(fallback_track)))
                .map(|t| t.id.0);
            let tick = crate::playlist::snap_place(&self.state, &g, g.tick_at(x), self.alt);
            Some(crate::file_drop::Target::Playlist {
                track_id,
                fallback_track,
                ppq: self.state.session.project.ppq.max(4),
                tick,
            })
        } else {
            None
        }
    }

    /// Converts a transient plug-in editor row into the channel's stable ID before an asynchronous import starts.
    pub(in crate::app) fn queue_plugin_audio_drop(&mut self, path: PathBuf, row: usize) {
        let Some(channel) = self.state.session.project.channels.get(row).map(|c| c.id.0) else {
            self.state.message = Some("The plug-in receiving this file no longer exists".into());
            self.invalidate();
            return;
        };
        self.queue_audio_drop(path, crate::file_drop::Target::Plugin { channel });
    }

    /// Enqueues audio validation without blocking the UI. Tests use the same decoder synchronously so unit tests do
    /// not create a background thread for every App instance.
    pub(crate) fn queue_audio_drop(&mut self, path: PathBuf, target: crate::file_drop::Target) {
        #[cfg(test)]
        {
            let result = crate::file_drop::validate_audio(&path);
            let wave = match (&result, target) {
                (Ok(sample), crate::file_drop::Target::Playlist { .. }) => Some(crate::file_drop::waveform(sample)),
                _ => None,
            };
            let completed = crate::file_drop::Completed {
                key: crate::file_drop::import_key(&path, target, self.drop_generation),
                path,
                target,
                generation: self.drop_generation,
                result,
                wave,
            };
            return self.complete_audio_drop(completed);
        }
        #[cfg(not(test))]
        {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            self.state.message = match self.drop_imports.submit(path, target, self.drop_generation) {
                Ok(()) => Some(format!("Checking audio file {name}â€¦")),
                Err(e) => Some(format!("Could not queue audio import: {e}")),
            };
            self.invalidate();
        }
    }

    /// Commits an audio file only after the engine decoder has verified it. The decoded Arc stays alive while the
    /// session creates its waveform, allowing `SampleLibrary` and the project waveform cache to reuse that decode.
    pub(in crate::app) fn complete_audio_drop(&mut self, completed: crate::file_drop::Completed) {
        self.drop_imports.finish(&completed.key);
        if completed.generation != self.drop_generation {
            return;
        }
        let sample = match completed.result {
            Ok(sample) => sample,
            Err(error) => {
                let detail: String = error.chars().take(220).collect();
                self.state.message = Some(format!("Could not import {} as audio: {detail}", completed.path.display()));
                self.invalidate();
                return;
            }
        };
        let path = completed.path.to_string_lossy().into_owned();
        let name = completed.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        match completed.target {
            crate::file_drop::Target::Playlist { track_id, fallback_track, ppq, tick } => {
                let track = match track_id {
                    Some(id) => self
                        .state
                        .session
                        .project
                        .arrangement()
                        .and_then(|a| a.tracks.iter().position(|t| t.id.0 == id))
                        .and_then(|i| u16::try_from(i).ok()),
                    None => Some(fallback_track),
                };
                let Some(track) = track else {
                    self.state.message =
                        Some("The Playlist track receiving this file was removed before the import finished".into());
                    self.invalidate();
                    return;
                };
                if let Some(wave) = completed.wave {
                    self.state.session.samples.waves.borrow_mut().insert(path.clone(), Some(std::rc::Rc::new(wave)));
                }
                let tick = model::rescale_tick(tick, ppq, self.state.session.project.ppq.max(4));
                let added = crate::playlist::add_audio_clip(&mut self.state, &path, track, tick).is_some();
                self.state.message = Some(if added {
                    format!("Added audio clip {name}")
                } else {
                    format!("Could not create an audio clip from {name}; the file may have changed")
                });
                self.invalidate();
            }
            crate::file_drop::Target::Rack { channel } => {
                let row = channel.and_then(|id| {
                    self.state.session.project.channels.iter().position(|c| c.id.0 == id && c.kind.is_sampler())
                });
                if channel.is_some() && row.is_none() {
                    self.state.message =
                        Some("The target sampler was removed or changed before the audio import finished".into());
                    self.invalidate();
                } else {
                    self.sample_to_channel(path, row);
                }
            }
            crate::file_drop::Target::Plugin { channel } => self.file_on_plugin_window_audio(channel, completed.path),
        }
        drop(sample);
    }

    /// A sample dropped on the channel rack at window y `y` (spec: ui/channel-rack.md, New project / drops): onto a
    /// sampler row it replaces that channel's sample (Lemon Sampler loads it) and renames the channel after the file
    /// while "Name channels after their sample or plugin" is on (`rack::auto_name`); elsewhere it adds a Lemon Sampler channel named after the
    /// file. Either channel reads the file's root note and beats (`rack::read_tags`). One history step, "Load channel
    /// sample(s)" (`Command::LoadSample`).
    pub fn sample_to_rack(&mut self, path: String, y: f32) {
        let s = &self.state;
        let row = views::rack::row_at(s, y).filter(|&r| s.session.project.channels[r].kind.is_sampler());
        self.sample_to_channel(path, row);
    }

    /// Sample `path` into sampler row `row`, or into a new Lemon Sampler channel at the bottom of the rack (`None`), named
    /// after the file; that channel is selected.
    pub fn sample_to_channel(&mut self, path: String, row: Option<usize>) {
        let s = &mut self.state;
        let stem = std::path::Path::new(&path).file_stem().map(|n| n.to_string_lossy().into_owned());
        // With Copy used samples to the project folder: the sample's copy in the data folder (`data_folder::adopt`).
        let path = crate::data_folder_ui::adopt(s, &path);
        crate::mixer::track_ids(s);
        use crate::control::command::Command;
        let r = match row.and_then(|r| s.session.project.channels.get(r).map(|c| (r, c.id.0))) {
            Some((r, channel)) => crate::control_ui::command(
                s,
                crate::history::LOAD_SAMPLE,
                None,
                vec![Command::LoadSample { channel, path }],
            )
            .map(|_| r),
            // A new channel named after the file; undone, it goes.
            None => {
                let c = Command::AddChannel {
                    name: stem.clone(),
                    plugin: None,
                    sample: Some(path),
                    track: None,
                    kind: None,
                    color: None,
                    target: None,
                    points: Vec::new(),
                    children: Vec::new(),
                    state: None,
                };
                crate::control_ui::command(s, crate::history::LOAD_SAMPLE, None, vec![c]).map(|r| {
                    let id = r.first().and_then(|v| v["channel"].as_u64()).unwrap_or(0) as u32;
                    s.session.project.channels.iter().position(|c| c.id.0 == id).unwrap_or(0)
                })
            }
        };
        let row = match r {
            Ok(r) => r,
            Err(e) => {
                s.message = Some(e);
                return self.invalidate();
            }
        };
        s.selected_channel = row;
        s.rack.select_only(row);
        s.session.dirty = true;
        s.message = Some(format!("{} loaded in Lemon Sampler", stem.unwrap_or_default()));
        self.invalidate();
    }

    /// Sample `path` in a new Lemon Slicer channel at the bottom of the rack (the file's Fruity Slicer), named after the
    /// file and selected: sliced at the file's cue points (Tesla's regions), else auto-sliced, as Lemon Slicer's own
    /// Load does (spec: plugins/tesla/README.md "Sending slices to Lemon Slicer"). One undo step, "Add channel", as the
    /// plugin picker's.
    pub fn sample_to_slicer(&mut self, path: String) {
        #[cfg(feature = "stock-slicer")]
        {
            let stem =
                std::path::Path::new(&path).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let path = crate::data_folder_ui::adopt(&mut self.state, &path);
            let st = match lemon_slicer::file_state(&path, lemon_slicer::state::State::default()) {
                Ok((st, _)) => st,
                Err(e) => {
                    self.state.message = Some(format!("{}: {e}", crate::slicer::LEMON_SLICER));
                    return self.invalidate();
                }
            };
            let n = st.slices.len();
            crate::control_ui::edit_app(
                self,
                crate::history::ADD_CHANNEL,
                crate::control::command::Region::Project,
                |app| {
                    let s = &mut app.state;
                    let row = crate::projects::add_plugin_channel_in(
                        &mut s.session,
                        crate::slicer::LEMON_SLICER,
                        stem.clone(),
                        st.to_bytes(),
                    );
                    s.selected_channel = row;
                    s.rack.select_only(row);
                    crate::rack::autosize(s);
                    s.session.dirty = true;
                },
            );
            self.state.message = Some(format!("{stem} loaded in {} ({n} slices)", crate::slicer::LEMON_SLICER));
            self.sync_slicer();
            self.invalidate();
        }
        #[cfg(not(feature = "stock-slicer"))]
        {
            let _ = path;
            self.state.message = Some(format!("{} is not in this build", crate::slicer::LEMON_SLICER));
            self.invalidate()
        }
    }

    /// A file dropped on Lemon Slicer's window, from the system or the browser (spec: plugins/lemon-slicer.md Â§6): it
    /// replaces the loop and is sliced, as the window's own Load does. False when row `row` hosts no Lemon Slicer.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn loop_to_slicer(&mut self, row: usize, path: &str) -> bool {
        if self.state.session.plugins.slicer_file_state(row).is_none() {
            return false;
        }
        let stem = std::path::Path::new(path).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        // With Copy used samples to the project folder: the sample's copy in the data folder (`data_folder::adopt`).
        let path = crate::data_folder_ui::adopt(&mut self.state, path);
        self.state.message = Some(match self.state.session.plugins.slicer_loop_state(row, &path) {
            // One undo step, the state the plugin had before as its undo.
            Some(Ok((state, n))) => {
                crate::control_ui::settle_ids(&mut self.state);
                let owner = self.state.session.project.channels[row].id.0;
                let c = crate::control::command::Command::SetPluginState { owner, state };
                match crate::control_ui::command(&mut self.state, crate::control::command::PLUGIN_STATE, None, vec![c])
                {
                    Ok(_) => {
                        self.state.session.plugin_edited = true;
                        format!("{stem} loaded in {} ({n} slices)", crate::slicer::LEMON_SLICER)
                    }
                    Err(e) => e,
                }
            }
            Some(Err(e)) => format!("{}: {e}", crate::slicer::LEMON_SLICER),
            None => return false,
        });
        self.invalidate();
        true
    }
}

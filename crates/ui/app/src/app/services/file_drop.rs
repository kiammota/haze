// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl App {
    /// Updates real pointer velocity `(vx, vy)` in logical px/s from consecutive drag motion events.
    pub(crate) fn record_playlist_drag_motion(&mut self) {
        let now = crate::anim::now();
        let (x, y) = self.mouse;
        if let Some((px, py, prev)) = self.drag_pointer_at.replace((x, y, now)) {
            let dt = now.saturating_duration_since(prev).as_secs_f32();
            if dt > 1e-4 && dt < 0.25 {
                let (ivx, ivy) = ((x - px) / dt, (y - py) / dt);
                let alpha = 1.0 - (-dt / 0.025).exp();
                self.drag_pointer_vel.0 += (ivx - self.drag_pointer_vel.0) * alpha;
                self.drag_pointer_vel.1 += (ivy - self.drag_pointer_vel.1) * alpha;
            } else if dt >= 0.25 {
                self.drag_pointer_vel = (0.0, 0.0);
            }
        }
    }

    /// Scroll velocity `(dx, dy)` in logical px/s combining edge proximity and real pointer drag velocity.
    fn drag_scroll_velocity(&self) -> (f32, f32) {
        let piano = matches!(
            self.drag,
            Some(Drag::NoteMove { .. } | Drag::NoteResize { .. })
        );
        let (ax_x, ax_y, allow_outside) = if piano {
            (true, true, true)
        } else if let Some(Drag::Pl(ref d)) = self.drag {
            let (x, y) = d.auto_scroll_axes();
            if !x && !y {
                return (0.0, 0.0);
            }
            (x, y, true)
        } else {
            let transferring = matches!(self.drag, Some(Drag::Transfer { started: true, .. }))
                && self
                    .state
                    .drop_on
                    .is_some_and(|(win, _)| win == Win::Playlist);
            if !transferring && self.external_drop_preview.is_none() {
                return (0.0, 0.0);
            }
            (true, true, false)
        };
        let grid = if piano { self.piano_grid } else { self.pl_grid };
        let Some(grid) =
            grid.filter(|grid| allow_outside || grid.contains(self.mouse.0, self.mouse.1))
        else {
            return (0.0, 0.0);
        };
        let axis_speed = |p: f32, start: f32, end: f32, base_speed: f32, vel: f32| {
            let edge = 36.0_f32.min((end - start) / 3.0);
            if edge <= 0.0 {
                return 0.0;
            }
            let (dir, intensity) = if p < start + edge {
                (-1.0, ((start + edge - p) / edge).clamp(0.0, 2.5))
            } else if p > end - edge {
                (1.0, ((p - (end - edge)) / edge).clamp(0.0, 2.5))
            } else {
                return 0.0;
            };
            let activation = intensity.min(1.0);
            let boost = if vel * dir > 0.0 {
                vel.abs() * 1.5 * activation
            } else {
                0.0
            };
            dir * (base_speed * intensity + boost)
        };
        let mut dx = if ax_x {
            axis_speed(
                self.mouse.0,
                grid.x,
                grid.right(),
                640.0,
                self.drag_pointer_vel.0,
            )
        } else {
            0.0
        };
        let mut dy = if ax_y {
            axis_speed(
                self.mouse.1,
                grid.y,
                grid.bottom(),
                480.0,
                self.drag_pointer_vel.1,
            )
        } else {
            0.0
        };
        let axes = if piano {
            [Scroll::PianoX, Scroll::PianoY]
        } else {
            [Scroll::PlaylistX, Scroll::PlaylistY]
        };
        for (v, axis) in [(&mut dx, axes[0]), (&mut dy, axes[1])] {
            let position = self.scroll_get(axis);
            let max = self.bar(axis).map_or(0.0, |bar| bar.max);
            if (*v < 0.0 && position <= 0.0) || (*v > 0.0 && position >= max) {
                *v = 0.0;
            }
        }
        (dx, dy)
    }

    /// Wake the event loop only while an edge scroll can advance.
    pub(crate) fn update_playlist_drag_scroll(&mut self) {
        if self.drag_scroll_velocity() == (0.0, 0.0) {
            self.playlist_drag_scroll_at = None;
            self.drag_pointer_vel = (0.0, 0.0);
        } else {
            self.playlist_drag_scroll_at
                .get_or_insert_with(crate::anim::now);
        }
    }

    pub(crate) fn stop_playlist_drag_scroll(&mut self) {
        self.playlist_drag_scroll_at = None;
        self.drag_pointer_vel = (0.0, 0.0);
        self.drag_pointer_at = None;
    }

    fn is_multi_sample_transfer(&self) -> bool {
        matches!(
            self.drag,
            Some(Drag::Transfer { item: views::browser::Item::Sample(ref path), started: true, .. })
                if !crate::browser_pick::other_samples(&self.state, path).is_empty()
        )
    }

    /// Returns `(clip_index, channel_id)` when the pointer is over an existing Playlist audio clip
    /// eligible for global sample replacement.
    pub(crate) fn playlist_replace_clip_target(&self) -> Option<(usize, u32)> {
        if self.is_multi_sample_transfer() {
            return None;
        }
        let (x, y) = self.mouse;
        if self.top_hit(x, y).and_then(|hit| hit.win) != Some(Win::Playlist) {
            return None;
        }
        let grid = self.pl_grid().filter(|grid| grid.contains(x, y))?;
        let geom = crate::playlist::PGeom::new(&self.state, grid);
        let clip_idx = crate::playlist::clip_at(&self.state.session, &geom, x, y)?;
        let clip = crate::playlist::clips(&self.state.session).get(clip_idx)?;
        let row = crate::playlist::audio_clip_row(&self.state.session, clip)?;
        let channel = self.state.session.project.channels.get(row)?.id.0;
        Some((clip_idx, channel))
    }

    /// Prepare a Browser sample's duration and waveform on the existing preview worker as soon as a sample drag begins.
    pub(crate) fn transfer_sample_preview(&mut self, path: &str) {
        if self.external_file_hover.is_none() {
            let resolved = PathBuf::from(crate::plugins::resolve_sample(
                &self.state.session.settings,
                path,
            ));
            self.hover_file(resolved);
        }
    }

    pub(in crate::app) fn playlist_drag_scroll_tick(&mut self, now: std::time::Instant) {
        let Some(last) = self.playlist_drag_scroll_at.replace(now) else {
            self.playlist_drag_scroll_at = None;
            return;
        };
        let elapsed = now.saturating_duration_since(last).as_secs_f32().min(0.05);
        let scroll = |app: &mut Self| {
            let (dx, dy) = app.drag_scroll_velocity();
            if dx == 0.0 && dy == 0.0 {
                app.playlist_drag_scroll_at = None;
                return;
            }
            if elapsed > 0.0 {
                let decay = (-elapsed / 0.12).exp();
                app.drag_pointer_vel.0 *= decay;
                app.drag_pointer_vel.1 *= decay;
                if matches!(
                    app.drag,
                    Some(Drag::NoteMove { .. } | Drag::NoteResize { .. })
                ) {
                    let before = (
                        app.scroll_get(Scroll::PianoX),
                        app.scroll_get(Scroll::PianoY),
                    );
                    app.scroll_set(Scroll::PianoX, before.0 + dx * elapsed);
                    app.scroll_set(Scroll::PianoY, before.1 + dy * elapsed);
                    let delta = (
                        app.scroll_get(Scroll::PianoX) - before.0,
                        app.scroll_get(Scroll::PianoY) - before.1,
                    );
                    if delta != (0.0, 0.0) {
                        match &mut app.drag {
                            Some(Drag::NoteMove { x0, y0, .. }) => {
                                *x0 -= delta.0;
                                *y0 -= delta.1;
                            }
                            Some(Drag::NoteResize { x0, .. }) => *x0 -= delta.0,
                            _ => {}
                        }
                        match app.drag.clone() {
                            Some(Drag::NoteMove { x0, y0, orig }) => {
                                app.drag_notes(x0, y0, &orig, None)
                            }
                            Some(Drag::NoteResize { x0, left, orig }) => {
                                let edge = if left {
                                    piano::NoteEdge::Left
                                } else {
                                    piano::NoteEdge::Right
                                };
                                app.drag_notes(x0, 0.0, &orig, Some(edge));
                            }
                            _ => {}
                        }
                        app.damage_piano();
                    }
                    app.update_playlist_drag_scroll();
                    return;
                }
                let before = app.state.playlist_scroll;
                app.scroll_set(Scroll::PlaylistX, before.0 + dx * elapsed);
                app.scroll_set(Scroll::PlaylistY, before.1 + dy * elapsed);
                if app.state.playlist_scroll != before {
                    let ds_x = app.state.playlist_scroll.0 - before.0;
                    let ds_y = app.state.playlist_scroll.1 - before.1;
                    app.damage_win(Win::Playlist);
                    app.refresh_external_drop_preview();
                    if let Some(Drag::Transfer {
                        item,
                        label,
                        m0,
                        started: true,
                    }) = app.drag.clone()
                    {
                        app.browser_drag_move(label, m0, true, item);
                    } else if let Some(Drag::Pl(d)) = &mut app.drag {
                        d.offset_scroll(ds_x, ds_y);
                        let d_moved = d.clone();
                        if let Some(g) = app.pl_grid {
                            crate::playlist::drag_move(app, d_moved, g);
                        }
                    }
                }
            }
            app.update_playlist_drag_scroll();
        };
        let window = if matches!(
            self.drag,
            Some(Drag::NoteMove { .. } | Drag::NoteResize { .. })
        ) {
            Win::PianoRoll
        } else {
            Win::Playlist
        };
        if self.state.is_detached(window) && self.state.surface.is_none() {
            self.on_surface(window, scroll);
        } else {
            scroll(self);
        }
    }

    /// Continue scrolling when a held drag rests near the edge of the Rack.
    pub(in crate::app) fn rack_drag_scroll_tick(&mut self, now: std::time::Instant) {
        if !self
            .state
            .drop_on
            .is_some_and(|(w, _)| w == Win::ChannelRack)
        {
            self.rack_drag_scroll_at = None;
            return;
        }
        let last = self.rack_drag_scroll_at.replace(now).unwrap_or(now);
        let elapsed = now.saturating_duration_since(last).as_secs_f32().min(0.05);
        if elapsed == 0.0 {
            return;
        }
        let scroll = |app: &mut Self| {
            let (x, y) = app.mouse;
            let d = views::rack::insertion::scroll_delta(&app.state, x, y) * elapsed * 60.0;
            if d == 0.0 {
                app.rack_drag_scroll_at = None;
                return;
            }
            let old = app.scroll_get(Scroll::RackY);
            app.scroll_set(Scroll::RackY, old + d);
            if app.scroll_get(Scroll::RackY) != old {
                let replace = app.external_file_hover.is_some()
                    || matches!(
                        app.drag,
                        Some(Drag::Transfer {
                            item: views::browser::Item::Sample(_),
                            ..
                        })
                    );
                app.state.drop_on = views::rack::insertion::at(&app.state, x, y, replace)
                    .and_then(|t| views::rack::insertion::indicator(&app.state, t))
                    .map(|r| (Win::ChannelRack, r));
                app.damage_win(Win::ChannelRack);
            } else {
                app.rack_drag_scroll_at = None;
            }
        };
        if self.state.is_detached(Win::ChannelRack) && self.state.surface.is_none() {
            self.on_surface(Win::ChannelRack, scroll);
        } else {
            scroll(self);
        }
    }

    /// A file entered the native window. File identification and waveform extraction run on the preview worker; the
    /// release path still validates through the shared importer before committing anything to the project.
    pub fn hover_file(&mut self, path: PathBuf) {
        if self.modal_open() {
            self.cancel_hovered_file();
            return;
        }
        if self.external_file_hover.as_ref() != Some(&path) {
            self.external_preview_generation =
                self.external_preview_generation.wrapping_add(1).max(1);
            self.external_preview_data = None;
            self.external_file_hover = Some(path.clone());
            let _ = self
                .drop_imports
                .preview(path, self.external_preview_generation);
        }
        self.refresh_external_drop_preview();
    }

    pub(crate) fn complete_audio_preview(&mut self, ready: crate::file_drop::PreviewReady) {
        if ready.generation != self.external_preview_generation
            || self.external_file_hover.as_ref() != Some(&ready.path)
        {
            return;
        }
        let Ok((sample, wave)) = ready.result else {
            return;
        };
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
            _sample: sample,
        });
        self.refresh_external_drop_preview();
        if let Some(Drag::Transfer {
            item: item @ views::browser::Item::Sample(_),
            label,
            m0,
            started: true,
        }) = self.drag.clone()
        {
            self.browser_drag_move(label, m0, true, item);
        }
    }

    pub fn has_external_file_hover(&self) -> bool {
        self.external_file_hover.is_some()
    }

    /// Remove the ghost when the OS drag leaves the window or is released.
    pub fn cancel_hovered_file(&mut self) {
        self.playlist_drag_scroll_at = None;
        let had_preview = self.external_drop_preview.take().is_some();
        self.external_file_hover = None;
        self.external_preview_generation = self.external_preview_generation.wrapping_add(1).max(1);
        self.external_preview_data = None;
        if had_preview || self.state.drop_track.is_some() {
            self.state.drop_track = None;
            self.damage_win(Win::Playlist);
        }
        if self
            .state
            .drop_on
            .is_some_and(|(w, _)| w == Win::ChannelRack)
        {
            self.state.drop_on = None;
            self.damage_win(Win::ChannelRack);
        }
        if self.drag.is_none() {
            self.state.drop_status = Default::default();
        }
    }

    /// Resolve exactly the same snapped row and tick as `file_drop_target`, but without settling IDs or mutating the
    /// project. When the sample waveform is already cached in `Samples` or decoded by `preview_data`, uses its real duration.
    pub(in crate::app) fn refresh_external_drop_preview(&mut self) {
        use crate::views::drag_preview::DropStatus;
        let Some(path) = self.external_file_hover.clone() else {
            return;
        };
        let path_str = path.to_string_lossy();
        let details = self.external_preview_data.as_ref().filter(|details| {
            details.path == path && details.generation == self.external_preview_generation
        });
        let cached_wave = if details.is_none() {
            self.state
                .session
                .samples
                .display_wave(&self.state.session.settings, &path_str)
        } else {
            None
        };
        if !crate::file_drop::has_audio_extension(&path)
            && details.is_none()
            && cached_wave.is_none()
        {
            self.playlist_drag_scroll_at = None;
            if self.external_drop_preview.take().is_some() || self.state.drop_track.is_some() {
                self.state.drop_track = None;
                self.damage_win(Win::Playlist);
            }
            if self
                .state
                .drop_on
                .is_some_and(|(w, _)| w == Win::ChannelRack)
            {
                self.state.drop_on = None;
                self.damage_win(Win::ChannelRack);
            }
            return;
        }
        let cached_len_ticks = details.map(|d| d.len_ticks).or_else(|| {
            let w = cached_wave.as_ref()?;
            let ms_per_tick = crate::playlist::fade_ms_per_tick(&self.state.session);
            if w.frames == 0 || w.rate == 0 || !ms_per_tick.is_finite() || ms_per_tick <= 0.0 {
                return None;
            }
            Some(
                (w.frames as f64 / f64::from(w.rate.max(1)) * 1000.0 / ms_per_tick)
                    .round()
                    .clamp(1.0, f64::from(u32::MAX)) as u32,
            )
        });
        let preview_wave = details.map(|d| d.wave.clone()).or(cached_wave);
        let hit_win = self
            .top_hit(self.mouse.0, self.mouse.1)
            .and_then(|hit| hit.win);
        let over_rack = hit_win == Some(Win::ChannelRack);
        let rack_drop = over_rack
            .then(|| views::rack::insertion::at(&self.state, self.mouse.0, self.mouse.1, true))
            .flatten();
        let rack = rack_drop
            .and_then(|target| views::rack::insertion::indicator(&self.state, target))
            .map(|r| (Win::ChannelRack, r));
        let mut next_status = DropStatus::Neutral;
        let mut next_track = None;
        let next = if over_rack {
            next_status = match rack_drop {
                Some(views::rack::insertion::Drop::Replace(_)) => DropStatus::Replace,
                Some(views::rack::insertion::Drop::Insert(_)) => DropStatus::Valid,
                None => DropStatus::Invalid,
            };
            None
        } else if let Some((clip_idx, _)) = self.playlist_replace_clip_target() {
            let clip = &crate::playlist::clips(&self.state.session)[clip_idx];
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string_lossy().into_owned());
            next_status = DropStatus::Replace;
            next_track = Some(clip.track);
            Some(crate::file_drop::Preview {
                path: path.clone(),
                name,
                track: clip.track,
                tick: clip.position,
                precise_tick: f64::from(clip.position),
                len_ticks: None,
                wave: None,
                replace_clip: Some(clip_idx),
            })
        } else if let Some(spot) = self.audio_playlist_spot() {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string_lossy().into_owned());
            next_status = DropStatus::Valid;
            next_track = Some(spot.track);
            Some(crate::file_drop::Preview {
                path: path.clone(),
                name,
                track: spot.track,
                tick: spot.tick,
                precise_tick: spot.precise_tick,
                len_ticks: cached_len_ticks,
                wave: preview_wave,
                replace_clip: None,
            })
        } else {
            if hit_win == Some(Win::Playlist)
                && let Some(grid) = self
                    .pl_grid()
                    .filter(|g| g.contains(self.mouse.0, self.mouse.1))
            {
                let tr = crate::playlist::PGeom::new(&self.state, grid).track_at(self.mouse.1);
                if tr < crate::playlist::TRACKS {
                    next_track = Some(tr);
                    next_status = DropStatus::Invalid;
                }
            }
            None
        };
        let old_rack = self.state.drop_on.filter(|(w, _)| *w == Win::ChannelRack);
        if old_rack != rack {
            self.state.drop_on = rack;
            self.damage_win(Win::ChannelRack);
        }
        if self.drag.is_none() {
            self.state.drop_status = next_status;
            if self.state.drop_track != next_track {
                self.state.drop_track = next_track;
                self.damage_win(Win::Playlist);
            }
        }
        if self.external_drop_preview != next {
            self.external_drop_preview = next;
            self.damage_win(Win::Playlist);
        }
        self.update_playlist_drag_scroll();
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
            crate::file_drop::Kind::Archive
                if self.state.settings.open
                    && self.state.settings.tab == views::settings::PLUGINS =>
            {
                self.install_plugin_path(&path);
            }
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
            crate::file_drop::Kind::PluginPackage => {
                self.open_settings(views::settings::PLUGINS);
                self.install_plugin_path(&path);
            }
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
                        "Drop audio on the Playlist, Channel Rack, or a compatible plugin window"
                            .into()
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
    pub fn drop_files_at(
        &mut self,
        paths: impl IntoIterator<Item = PathBuf>,
        position: Option<(f32, f32)>,
    ) {
        if let Some((x, y)) = position {
            self.mouse_move(x, y);
        }
        let paths = paths.into_iter().collect::<Vec<_>>();
        let (x, y) = self.mouse;
        self.cancel_hovered_file();
        if !self.modal_open()
            && paths.len() > 1
            && paths
                .iter()
                .all(|path| crate::file_drop::has_audio_extension(path))
        {
            if self.top_hit(x, y).and_then(|hit| hit.win) == Some(Win::ChannelRack) {
                // A highlighted sampler receives the first file. Remaining files go immediately after it.
                let (first, before) = match self.file_drop_target() {
                    Some(target @ crate::file_drop::Target::Rack { channel, before }) => {
                        let next = channel.and_then(|id| {
                            let channels = &self.state.session.project.channels;
                            channels
                                .iter()
                                .position(|c| c.id.0 == id)
                                .and_then(|i| channels.get(i + 1))
                                .map(|c| c.id.0)
                        });
                        (target, if channel.is_some() { next } else { before })
                    }
                    _ => return,
                };
                let mut paths = paths.into_iter();
                if let Some(path) = paths.next() {
                    self.queue_audio_drop(path, first);
                }
                for path in paths {
                    self.queue_audio_drop(
                        path,
                        crate::file_drop::Target::Rack {
                            channel: None,
                            before,
                        },
                    );
                }
                return;
            }

            if self.top_hit(x, y).and_then(|hit| hit.win) == Some(Win::Playlist)
                && let Some(crate::file_drop::Target::Playlist {
                    fallback_track,
                    ppq,
                    tick,
                    ..
                }) = self.playlist_insert_target()
            {
                if usize::from(fallback_track) + paths.len() > usize::from(crate::playlist::TRACKS)
                {
                    self.state.message = Some(
                        "There are not enough Playlist tracks for all dropped audio files".into(),
                    );
                    self.invalidate();
                    return;
                }
                let end_track = fallback_track + paths.len() as u16;
                let needs_ids =
                    self.state
                        .session
                        .project
                        .arrangement()
                        .is_some_and(|arrangement| {
                            (fallback_track..end_track).any(|track| {
                                arrangement
                                    .tracks
                                    .get(usize::from(track))
                                    .is_some_and(|entry| entry.id.is_none())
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

    fn playlist_insert_target(&mut self) -> Option<crate::file_drop::Target> {
        let spot = self.audio_playlist_spot()?;
        let fallback_track = spot.track;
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
        Some(crate::file_drop::Target::Playlist {
            track_id,
            fallback_track,
            ppq: self.state.session.project.ppq.max(4),
            tick: spot.tick,
        })
    }

    /// Captures the destination under the release point. The result does not depend on where the pointer moves while a
    /// large file is being decoded.
    pub(crate) fn file_drop_target(&mut self) -> Option<crate::file_drop::Target> {
        let (x, y) = self.mouse;
        if self.top_hit(x, y).and_then(|h| h.win) == Some(Win::ChannelRack) {
            use views::rack::insertion::Drop;
            let target = views::rack::insertion::at(&self.state, x, y, true)?;
            crate::control_ui::settle_ids(&mut self.state);
            let channels = &self.state.session.project.channels;
            let (channel, before) = match target {
                Drop::Replace(row) => (Some(channels.get(row)?.id.0), None),
                Drop::Insert(row) => (None, channels.get(row).map(|c| c.id.0)),
            };
            Some(crate::file_drop::Target::Rack { channel, before })
        } else if self.playlist_replace_clip_target().is_some() {
            crate::control_ui::settle_ids(&mut self.state);
            let (_, channel) = self.playlist_replace_clip_target()?;
            Some(crate::file_drop::Target::PlaylistReplace { channel })
        } else {
            self.playlist_insert_target()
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
                (
                    Ok(sample),
                    crate::file_drop::Target::Playlist { .. }
                    | crate::file_drop::Target::PlaylistReplace { .. },
                ) => Some(crate::file_drop::waveform_shared(sample)),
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
            self.complete_audio_drop(completed)
        }
        #[cfg(not(test))]
        {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            self.state.message = match self.drop_imports.submit(path, target, self.drop_generation)
            {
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
                self.state.message = Some(format!(
                    "Could not import {} as audio: {detail}",
                    completed.path.display()
                ));
                self.invalidate();
                return;
            }
        };
        let path = completed.path.to_string_lossy().into_owned();
        let name = completed
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        match completed.target {
            crate::file_drop::Target::Playlist {
                track_id,
                fallback_track,
                ppq,
                tick,
            } => {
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
                    let stored = session::haze_kits::reference(&path);
                    self.state
                        .session
                        .samples
                        .install_wave(&[&path, &stored], std::rc::Rc::new(wave));
                }
                let tick = model::rescale_tick(tick, ppq, self.state.session.project.ppq.max(4));
                let added =
                    crate::playlist::add_audio_clip(&mut self.state, &path, track, tick).is_some();
                self.state.message = Some(if added {
                    format!("Added audio clip {name}")
                } else {
                    format!("Could not create an audio clip from {name}; the file may have changed")
                });
                self.invalidate();
            }
            crate::file_drop::Target::PlaylistReplace { channel } => {
                self.replace_playlist_clip_sample(channel, path, &name, &sample, completed.wave);
            }
            crate::file_drop::Target::Rack { channel, before } => {
                let row = channel.and_then(|id| {
                    self.state
                        .session
                        .project
                        .channels
                        .iter()
                        .position(|c| c.id.0 == id && c.kind.is_sampler())
                });
                let insertion = before.and_then(|id| {
                    self.state
                        .session
                        .project
                        .channels
                        .iter()
                        .position(|c| c.id.0 == id)
                });
                if (channel.is_some() && row.is_none()) || (before.is_some() && insertion.is_none())
                {
                    self.state.message =
                        Some("The target channel was removed or changed before the audio import finished".into());
                    self.invalidate();
                } else {
                    self.sample_to_channel_at(path, row, insertion);
                }
            }
            crate::file_drop::Target::Plugin { channel } => {
                self.file_on_plugin_window_audio(channel, completed.path)
            }
        }
        drop(sample);
    }

    /// Replaces the source sample of `channel` (an audio clip or sampler channel) across all linked
    /// Playlist clips, Piano Roll notes, Channel Rack patterns, and project references in one Undo/Redo step,
    /// preserving channel identity, mixer routing, pitch/stretch, fades, gains, and valid crop windows.
    fn replace_playlist_clip_sample(
        &mut self,
        channel: u32,
        path: String,
        name: &str,
        sample: &engine::Sample,
        wave: Option<crate::playlist::Wave>,
    ) {
        let Some(row) = self
            .state
            .session
            .project
            .channels
            .iter()
            .position(|c| c.id.0 == channel && c.kind.is_sampler())
        else {
            self.state.message = Some(
                "The target clip's channel was removed or changed before the audio import finished"
                    .into(),
            );
            self.invalidate();
            return;
        };
        let adopted = crate::data_folder_ui::adopt(&self.state, &path);
        let stored = session::haze_kits::reference(&adopted);
        if let Some(wave) = wave {
            self.state
                .session
                .samples
                .install_wave(&[&path, &adopted, &stored], std::rc::Rc::new(wave));
        } else {
            self.state
                .session
                .samples
                .invalidate_paths(&[&path, &adopted, &stored]);
        }
        crate::mixer::track_ids(&mut self.state);

        let new_ms = sample.frames() as f64 / f64::from(sample.rate.max(1)) * 1000.0;
        let (ch_index, new_ticks) = {
            let s = &self.state.session;
            let ch = &s.project.channels[row];
            (
                ch.index,
                crate::playlist::audio_ticks_for_secs(s, ch, new_ms / 1000.0),
            )
        };
        let needs_window_clamp = crate::playlist::clips(&self.state.session).iter().any(|c| {
            c.source == model::ClipSource::Channel(ch_index)
                && c.window
                    .is_some_and(|w| crate::playlist::clamp_window_to_duration(w, new_ms).is_some())
        });

        use crate::control::command::{ClipIn, Command};
        let mut cmds = vec![Command::LoadSample {
            channel,
            path: adopted,
            preserve_tuning: true,
        }];
        if needs_window_clamp {
            crate::control_ui::settle_ids(&mut self.state);
            let p = &self.state.session.project;
            if let Some(arr) = p.arrangement() {
                let clips: Vec<ClipIn> = arr
                    .clips
                    .iter()
                    .map(|c| {
                        let mut updated = *c;
                        if updated.source == model::ClipSource::Channel(ch_index)
                            && let Some(w) = updated.window
                            && let Some(clamped) =
                                crate::playlist::clamp_window_to_duration(w, new_ms)
                        {
                            updated.window = Some(clamped);
                            if updated.subticks == [0; 2]
                                && new_ms > 0.0
                                && new_ticks > 0.0
                                && new_ticks.is_finite()
                            {
                                let tick = |v: f64| (v * new_ticks / new_ms).round();
                                updated.length =
                                    (tick(clamped.1) - tick(clamped.0)).max(1.0) as u32;
                            }
                        }
                        ClipIn::of(&updated, p)
                    })
                    .collect();
                cmds.push(Command::SetClips { clips });
            }
        }

        match crate::control_ui::command(&mut self.state, crate::history::LOAD_SAMPLE, None, cmds) {
            Ok(_) => {
                crate::playlist::follow_audio(&mut self.state.session);
                self.host(crate::control::host::sample_loads);
                let _ = crate::rack::sync_playback(&mut self.state.session);
                self.state.message = Some(format!("Replaced sample with {name}"));
            }
            Err(err) => {
                self.state.message = Some(err);
            }
        }
        self.invalidate();
    }

    /// A sample dropped on the channel rack at window y `y` (spec: ui/channel-rack.md, New project / drops): onto a
    /// sampler row it replaces that channel's sample (Lemon Sampler loads it) and renames the channel after the file
    /// while "Name channels after their sample or plugin" is on (`rack::auto_name`); elsewhere it adds a Lemon Sampler channel named after the
    /// file. Either channel reads the file's root note and beats (`rack::read_tags`). One history step, "Load channel
    /// sample(s)" (`Command::LoadSample`).
    pub fn sample_to_rack(&mut self, path: String, y: f32) {
        let s = &self.state;
        let row =
            views::rack::row_at(s, y).filter(|&r| s.session.project.channels[r].kind.is_sampler());
        self.sample_to_channel(path, row);
    }

    /// Sample `path` into sampler row `row`, or into a new Lemon Sampler channel at the bottom of the rack (`None`), named
    /// after the file; that channel is selected.
    pub fn sample_to_channel(&mut self, path: String, row: Option<usize>) {
        self.sample_to_channel_at(path, row, None);
    }

    /// Insert a new sampler before `before`, or replace `row` when it is a sampler.
    pub(crate) fn sample_to_channel_at(
        &mut self,
        path: String,
        row: Option<usize>,
        before: Option<usize>,
    ) {
        let s = &mut self.state;
        let stem = std::path::Path::new(&path)
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned());
        // With Copy used samples to the project folder: the sample's copy in the data folder (`data_folder::adopt`).
        let path = crate::data_folder_ui::adopt(s, &path);
        crate::mixer::track_ids(s);
        use crate::control::command::Command;
        let r = match row.and_then(|r| s.session.project.channels.get(r).map(|c| (r, c.id.0))) {
            Some((r, channel)) => crate::control_ui::command(
                s,
                crate::history::LOAD_SAMPLE,
                None,
                vec![Command::LoadSample {
                    channel,
                    path,
                    preserve_tuning: false,
                }],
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
                crate::control_ui::command_then(
                    s,
                    crate::history::LOAD_SAMPLE,
                    vec![c],
                    |_, results| {
                        let id = results
                            .first()
                            .and_then(|v| v["channel"].as_u64())
                            .map(|id| id as u32);
                        match (id, before) {
                            (Some(channel), Some(row)) => {
                                vec![Command::MoveChannel { channel, row }]
                            }
                            _ => Vec::new(),
                        }
                    },
                )
                .map(|r| {
                    let id = r.first().and_then(|v| v["channel"].as_u64()).unwrap_or(0) as u32;
                    s.session
                        .project
                        .channels
                        .iter()
                        .position(|c| c.id.0 == id)
                        .unwrap_or(0)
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
        s.message = Some(format!(
            "{} loaded in Haze Sampler",
            stem.unwrap_or_default()
        ));
        self.invalidate();
    }

    /// Sample `path` in a new Lemon Slicer channel at the bottom of the rack (the file's Fruity Slicer), named after the
    /// file and selected: sliced at the file's cue points (Tesla's regions), else auto-sliced, as Lemon Slicer's own
    /// Load does (spec: plugins/tesla/README.md "Sending slices to Lemon Slicer"). One undo step, "Add channel", as the
    /// plugin picker's.
    pub fn sample_to_slicer(&mut self, path: String) {
        #[cfg(feature = "stock-slicer")]
        {
            let stem = std::path::Path::new(&path)
                .file_stem()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let path = crate::data_folder_ui::adopt(&self.state, &path);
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
            self.state.message = Some(format!(
                "{stem} loaded in {} ({n} slices)",
                crate::slicer::LEMON_SLICER
            ));
            self.sync_slicer();
            self.invalidate();
        }
        #[cfg(not(feature = "stock-slicer"))]
        {
            let _ = path;
            self.state.message = Some(format!(
                "{} is not in this build",
                crate::slicer::LEMON_SLICER
            ));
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
        let stem = std::path::Path::new(path)
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        // With Copy used samples to the project folder: the sample's copy in the data folder (`data_folder::adopt`).
        let path = crate::data_folder_ui::adopt(&self.state, path);
        self.state.message = Some(
            match self.state.session.plugins.slicer_loop_state(row, &path) {
                // One undo step, the state the plugin had before as its undo.
                Some(Ok((state, n))) => {
                    crate::control_ui::settle_ids(&mut self.state);
                    let owner = self.state.session.project.channels[row].id.0;
                    let c = crate::control::command::Command::SetPluginState { owner, state };
                    match crate::control_ui::command(
                        &mut self.state,
                        crate::control::command::PLUGIN_STATE,
                        None,
                        vec![c],
                    ) {
                        Ok(_) => {
                            self.state.session.mark_plugin_edited();
                            format!(
                                "{stem} loaded in {} ({n} slices)",
                                crate::slicer::LEMON_SLICER
                            )
                        }
                        Err(e) => e,
                    }
                }
                Some(Err(e)) => format!("{}: {e}", crate::slicer::LEMON_SLICER),
                None => return false,
            },
        );
        self.invalidate();
        true
    }
}

#[cfg(test)]
mod playlist_drag_scroll_tests;

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

mod global;

// ---------------------------------------------------------------------------------------------------------
// Commands

/// Run a menu / shortcut command. Returns a status message, if any.
pub fn run(app: &mut App, cmd: Cmd) -> Option<String> {
    let grid = app.pl_grid();
    let was = app.state.playlist.popup.take();
    if matches!(cmd, Cmd::Tool(_)) && was.as_ref().is_some_and(Popup::is_tool_menu) {
        app.set_pointer_focus(crate::focus::PointerFocus::Window(
            crate::app::Win::Playlist,
        ));
    }
    if let Cmd::InlinePlugin(row, index) = cmd {
        app.inline_pick(row, index);
        return None;
    }
    // Commands that need the whole app.
    let cmd = match global::run_global(app, cmd, grid, was) {
        std::ops::ControlFlow::Break(msg) => return msg,
        std::ops::ControlFlow::Continue(cmd) => cmd,
    };

    let s = &mut app.state;
    let grid_w = grid.map_or(1400.0, |g| g.w);
    let grid_wh = grid.map_or((1400.0, 800.0), |g| (g.w, g.h));
    let msg = match cmd {
        Cmd::Nothing
        | Cmd::SettingsGroup(..)
        | Cmd::InlinePlugin(..)
        | Cmd::Pick(..)
        | Cmd::Browser(_)
        | Cmd::Plugin(_)
        | Cmd::PluginPalette { .. }
        | Cmd::Project(_)
        | Cmd::Rack(_)
        | Cmd::Tempo(_)
        | Cmd::Mixer(_)
        | Cmd::SlotWin(..)
        | Cmd::Param(_)
        | Cmd::EditEvents(..)
        | Cmd::EditEventsWindow(..)
        | Cmd::Events(_)
        | Cmd::Preset(_)
        | Cmd::Misc(..)
        | Cmd::PluginMenu(..)
        | Cmd::PluginDetach(..)
        | Cmd::Detach(..)
        | Cmd::PluginCpu(..)
        | Cmd::ChannelState(_)
        | Cmd::SetIcon(..)
        | Cmd::Piano(_)
        | Cmd::Audio(_)
        | Cmd::Cpu(_)
        | Cmd::MetronomeSound(_)
        | Cmd::MetronomeVolume(_)
        | Cmd::Record(_)
        | Cmd::RecPrecountBars(_)
        | Cmd::OneClick(..)
        | Cmd::OneClickEditor
        | Cmd::Rec(_)
        | Cmd::ContinuousScrolling
        | Cmd::Pattern(_)
        | Cmd::ClockMode(_)
        | Cmd::ClockBeat(_)
        | Cmd::Toolbar(_)
        | Cmd::ToolbarPreset(_)
        | Cmd::ToolbarSave
        | Cmd::ToolbarDelete
        | Cmd::Arrange(_)
        | Cmd::Wallpaper
        | Cmd::BackColor(_)
        | Cmd::TimeSig(..)
        | Cmd::AddSignature
        | Cmd::MarkerSigAt(_)
        | Cmd::MarkerEveryMenu
        | Cmd::Bar(..)
        | Cmd::PanningLaw(_)
        | Cmd::TimeMode(_)
        | Cmd::Timebase(_)
        | Cmd::KeyMarkerMenu
        | Cmd::KeyRoot(_)
        | Cmd::PerfPrepare
        | Cmd::PerfMarkerPick(..) => None,
        Cmd::NotYet(name) => Some(format!("{name}: not available yet")),
        Cmd::Tool(t) => {
            s.playlist.tool = t;
            s.playlist.overlay = None;
            None
        }
        Cmd::Snap(p) => {
            s.playlist.snap = p;
            crate::snap::save(s);
            Some(format!("Snap: {}", p.label()))
        }
        Cmd::GlobalSnap(sn) => Some(crate::snap::set(s, sn)),
        Cmd::Undo => crate::history_ui::ctrl_z(s),
        Cmd::Copy => {
            copy(s);
            None
        }
        Cmd::Cut => {
            copy(s);
            let sel = s.playlist.sel.clone();
            arr_edit(s, ARRANGER_EDIT, |s| delete(s, sel));
            None
        }
        Cmd::Paste => {
            arr_edit(s, ARRANGER_EDIT, paste);
            None
        }
        Cmd::Duplicate => {
            arr_edit(s, ARRANGER_EDIT, duplicate);
            None
        }
        Cmd::Delete => {
            let sel = s.playlist.sel.clone();
            arr_edit(s, ARRANGER_EDIT, |s| delete(s, sel));
            None
        }
        Cmd::ShiftTime(d) => {
            let u = grid.map_or(ppq(&s.session), |g| snap_unit(s, PGeom::new(s, g).bar_w)) as i64;
            arr_edit(s, ARRANGER_EDIT, |s| {
                let idx = targets(s);
                let arr = arr_mut(&mut s.session);
                let min = idx
                    .iter()
                    .filter_map(|&i| arr.clips.get(i))
                    .map(|c| i64::from(c.position))
                    .min()
                    .unwrap_or(0);
                let dt = (i64::from(d) * u).max(-min);
                for &i in &idx {
                    if let Some(c) = arr.clips.get_mut(i) {
                        c.position = (i64::from(c.position) + dt) as u32;
                    }
                }
            });
            None
        }
        Cmd::ShiftTracks(d) => {
            shift_tracks(s, d);
            None
        }
        Cmd::Mute(on) => {
            arr_edit(s, ARRANGER_EDIT, |s| {
                let idx = targets(s);
                let arr = arr_mut(&mut s.session);
                for i in idx {
                    if let Some(c) = arr.clips.get_mut(i) {
                        c.muted = on;
                    }
                }
            });
            None
        }
        Cmd::MakeUnique => {
            let sel = s.playlist.sel.clone();
            let made = make_unique(s, &sel);
            if made.is_empty() {
                Some("Make unique: select a pattern clip".into())
            } else {
                None
            }
        }
        Cmd::InsertSpace => {
            arr_edit(s, ARRANGER_EDIT, insert_space);
            None
        }
        // Nothing to group: no step.
        Cmd::GroupClips => match arr_edit(s, ARRANGER_EDIT, group_clips) {
            0 => {
                crate::history::unrecord(&mut s.session);
                Some("Group: select two or more clips first".into())
            }
            n => Some(format!("Grouped {n} clips")),
        },
        Cmd::UngroupClips => match arr_edit(s, ARRANGER_EDIT, ungroup_clips) {
            0 => {
                crate::history::unrecord(&mut s.session);
                Some("Ungroup: no grouped clip is selected".into())
            }
            n => Some(format!("Ungrouped {n} clips")),
        },
        Cmd::CycleSnap => {
            s.playlist.snap = next_snap(s.playlist.snap);
            crate::snap::save(s);
            Some(format!("Snap: {}", s.playlist.snap.label()))
        }
        Cmd::DeleteSpace => (!arr_edit(s, ARRANGER_EDIT, delete_space))
            .then(|| "Delete space: make a time selection first (right-drag the ruler)".into()),
        Cmd::SliceAtCursor
        | Cmd::GoStart
        | Cmd::Consolidate
        | Cmd::ConsolidateFromStart
        | Cmd::ExportTracks
        | Cmd::QuantizeStarts
        | Cmd::PointValue(..)
        | Cmd::ClipPreview(_)
        | Cmd::TypeIn(_)
        | Cmd::Reset(_)
        | Cmd::Remote(_)
        | Cmd::MidiExt(_) => None,
        Cmd::StretchMode => {
            s.playlist.stretch = !s.playlist.stretch;
            Some(if s.playlist.stretch {
                "Stretch mode on: resizing an audio clip stretches it".into()
            } else {
                "Stretch mode off".into()
            })
        }
        Cmd::SelectAll => {
            s.playlist.sel = (0..clips(&s.session).len()).collect();
            None
        }
        Cmd::Deselect => {
            s.playlist.sel.clear();
            s.playlist.range = None;
            None
        }
        Cmd::InvertSelection => {
            let sel = s.playlist.sel.clone();
            s.playlist.sel = (0..clips(&s.session).len())
                .filter(|i| !sel.contains(i))
                .collect();
            None
        }
        Cmd::SelectMuted => {
            s.playlist.sel = clips(&s.session)
                .iter()
                .enumerate()
                .filter(|(_, c)| c.muted)
                .map(|(i, _)| i)
                .collect();
            None
        }
        Cmd::SelectSource => {
            let mut sources: Vec<_> = s
                .playlist
                .sel
                .iter()
                .filter_map(|&i| clips(&s.session).get(i).map(|c| c.source))
                .collect();
            if sources.is_empty() {
                sources.push(source(s));
            }
            s.playlist.sel = clips(&s.session)
                .iter()
                .enumerate()
                .filter(|(_, c)| sources.contains(&c.source))
                .map(|(i, _)| i)
                .collect();
            None
        }
        Cmd::SelectTime => {
            let idx = targets(s);
            let a = idx
                .iter()
                .filter_map(|&i| clips(&s.session).get(i))
                .map(|c| c.position)
                .min();
            let b = idx
                .iter()
                .filter_map(|&i| clips(&s.session).get(i))
                .map(Clip::end)
                .max();
            s.playlist.range = a.zip(b);
            None
        }
        Cmd::ZoomIn | Cmd::ZoomOut => {
            let k = if cmd == Cmd::ZoomIn { 1.25 } else { 0.8 };
            let center = (s.playlist_scroll.0 + grid_w / 2.0) / s.playlist_bar_w;
            s.playlist_bar_w = (s.playlist_bar_w * k).clamp(super::MIN_BAR_W, super::MAX_BAR_W);
            s.playlist_scroll.0 = (center * s.playlist_bar_w - grid_w / 2.0).max(0.0);
            None
        }
        Cmd::ZoomAll => {
            let idx: Vec<usize> = (0..clips(&s.session).len()).collect();
            zoom_on(s, grid_wh, &idx);
            None
        }
        Cmd::ZoomSelection => {
            let idx = targets(s);
            zoom_on(s, grid_wh, &idx);
            None
        }
        Cmd::AddMarker | Cmd::MarkerAddAt(_) => {
            let pos = if let Cmd::MarkerAddAt(t) = cmd {
                t
            } else {
                s.session.song_pos
            };
            let at = grid.map_or((600.0, 200.0), |g| (PGeom::new(s, g).x_of(pos as f32), g.y));
            start_edit(s, EditTarget::NewMarker(pos), at);
            None
        }
        Cmd::AddAutoMarker => {
            let pos = s.session.song_pos;
            add_markers(s, vec![TimeMarker::new(pos, "Auto")]);
            None
        }
        Cmd::AddJumpMarker => {
            // A Marker skip at the song position and its goal one bar later, both named with one space (§7a).
            let (pos, bar) = (s.session.song_pos, bar(&s.session));
            add_markers(
                s,
                vec![
                    TimeMarker {
                        kind: TimeMarker::SKIP,
                        ..TimeMarker::new(pos, " ")
                    },
                    TimeMarker::new(pos + bar, " "),
                ],
            );
            None
        }
        Cmd::MarkerEvery(n) => {
            let at = grid.map_or((600.0, 200.0), |g| (g.x + 40.0, g.y));
            start_edit(s, EditTarget::MarkerBase(n), at);
            None
        }
        Cmd::AddTwoMarkers => {
            let (a, b) = s.playlist.range?;
            let at = grid.map_or((600.0, 200.0), |g| (PGeom::new(s, g).x_of(a as f32), g.y));
            start_edit(s, EditTarget::MarkerTwo(a, b), at);
            None
        }
        Cmd::AddKeyMarker(k) => {
            // At the song position (measured: with it at bar 5, and at a time selection's start, which the song
            // position follows), named after the root and scale; one undo step.
            s.playlist.key_scale = k;
            let pos = s.session.song_pos;
            add_markers(s, vec![TimeMarker::key(pos, s.playlist.key_root, k)]);
            None
        }
        Cmd::PlaceLoop | Cmd::PlaceLoopAt(_) => {
            let pos = if let Cmd::PlaceLoopAt(t) = cmd {
                t
            } else {
                s.playlist.range.map_or(0, |(a, _)| a)
            };
            // A loop marker there goes; else one comes (`place_loop`).
            match markers(&s.session)
                .iter()
                .position(|m| m.kind == TimeMarker::LOOP && m.position == pos)
            {
                Some(i) => {
                    let c = marker_id(s, i).map(|marker| Command::DeleteMarker { marker });
                    arr_apply(s, ARRANGER_EDIT, c.into_iter().collect())
                }
                None => {
                    add_markers(
                        s,
                        vec![TimeMarker {
                            kind: TimeMarker::LOOP,
                            ..TimeMarker::new(pos, " ")
                        }],
                    );
                    None
                }
            }
        }
        Cmd::DeleteMarkers | Cmd::ToMarkerLoop => {
            // The markers in the time selection (its start included, its end not); all of them without one.
            let range = s.playlist.range;
            let inside =
                |m: &TimeMarker| range.is_none_or(|(a, b)| m.position >= a && m.position < b);
            if !markers(&s.session).iter().any(inside) {
                return None;
            }
            let rows: Vec<usize> = markers(&s.session)
                .iter()
                .enumerate()
                .filter(|(_, m)| inside(m))
                .map(|(i, _)| i)
                .collect();
            let commands = rows
                .into_iter()
                .filter_map(|i| {
                    let marker = marker_id(s, i)?;
                    Some(if cmd == Cmd::DeleteMarkers {
                        Command::DeleteMarker { marker }
                    } else {
                        Command::SetMarker {
                            marker,
                            position: None,
                            name: None,
                            kind: Some(TimeMarker::MARKER_LOOP),
                            numerator: None,
                            denominator: None,
                        }
                    })
                })
                .collect();
            arr_apply(s, ARRANGER_EDIT, commands)
        }
        // Nothing to trade places with: no step.
        Cmd::MoveContent(i, right) => {
            let c = marker_id(s, i).map(|marker| Command::MoveContent { marker, right });
            let _ = arr_apply(s, ARRANGER_EDIT, c.into_iter().collect());
            None
        }
        Cmd::MarkerAction(i, kind)
            if markers(&s.session).get(i).is_some_and(|m| m.kind != kind) =>
        {
            let c = marker_cmd(s, i).map(|mut c| {
                if let Command::SetMarker { kind: k, .. } = &mut c {
                    *k = Some(kind);
                }
                c
            });
            arr_apply(s, ARRANGER_EDIT, c.into_iter().collect())
        }
        Cmd::MarkerAction(..) => None,
        Cmd::DeleteMarker(i) => {
            let c = marker_id(s, i).map(|marker| Command::DeleteMarker { marker });
            arr_apply(s, ARRANGER_EDIT, c.into_iter().collect())
        }
        Cmd::RenameMarker(i) => {
            let at = grid
                .zip(markers(&s.session).get(i))
                .map_or((600.0, 200.0), |(g, m)| {
                    (PGeom::new(s, g).x_of(m.position as f32), g.y - MARKER_H)
                });
            start_edit(s, EditTarget::MarkerName(i), at);
            None
        }
        Cmd::ClipMute(i) => {
            arr_edit(s, ARRANGER_EDIT, |s| {
                if let Some(c) = arr_mut(&mut s.session).clips.get_mut(i) {
                    c.muted = !c.muted;
                }
            });
            None
        }
        Cmd::ClipDelete(i) => {
            arr_edit(s, ARRANGER_EDIT, |s| delete(s, vec![i]));
            None
        }
        Cmd::PitchSelected(d) => {
            let idx = crate::clip_props::selected_audio(s);
            crate::clip_props::pitch(s, &idx, d);
            None
        }
        Cmd::ReverseSelected => {
            let idx = crate::clip_props::selected_audio(s);
            crate::clip_props::reverse(s, &idx);
            None
        }
        Cmd::ClipPitch(i, d) => {
            let idx = crate::clip_props::menu_targets(s, i);
            crate::clip_props::pitch(s, &idx, d);
            None
        }
        Cmd::ClipReverse(i) => {
            let idx = crate::clip_props::menu_targets(s, i);
            crate::clip_props::reverse(s, &idx);
            None
        }
        Cmd::PitchSelectedCents(d) => {
            let idx = crate::clip_props::selected_audio(s);
            crate::clip_props::pitch_cents(s, &idx, d);
            None
        }
        Cmd::ClipResetPitch(i) => {
            let idx = crate::clip_props::menu_targets(s, i);
            crate::clip_props::reset_pitch(s, &idx);
            None
        }
        Cmd::Handle(i, c) => crate::clip_handles::run(s, i, c),
        Cmd::AutoCrossfades => {
            let on = !s.session.project.auto_crossfades.unwrap_or(false);
            match crate::control_ui::command(
                s,
                "Automatic crossfades",
                None,
                vec![Command::SetAutoCrossfades { on }],
            ) {
                Ok(_) => Some(format!(
                    "Automatic crossfades: {}",
                    if on { "on" } else { "off" }
                )),
                Err(e) => Some(e),
            }
        }
        Cmd::Chop(i, unit) => {
            let idx = crate::clip_chop::targets(s, i);
            let seed = s.session.song_pos as u64 ^ 0x9e37_79b9;
            crate::clip_chop::chop(s, &idx, unit, seed);
            None
        }

        Cmd::MergeClips(everywhere) => crate::playlist_merge::merge_selected(s, everywhere),
        Cmd::MergeTrack(t) => crate::playlist_merge::merge_track(s, t),
        // Run with the app above (it may ask a question).
        Cmd::MergeAutomation => None,
        Cmd::CloneTracks => {
            let tracks = crate::playlist_merge::selected_tracks(s);
            crate::playlist_merge::clone_tracks(s, &tracks)
        }
        Cmd::CloneTrack(t) => crate::playlist_merge::clone_tracks(s, &[t]),
        Cmd::CollapseAll(on) => {
            crate::playlist_merge::collapse_all(s, on);
            None
        }
        Cmd::ClipUnique(i)
            if clips(&s.session)
                .get(i)
                .is_some_and(|c| source_kind(&s.session, c.source) == PickKind::Audio) =>
        {
            make_unique_audio(s, i)
        }
        Cmd::ClipUnique(i) => make_unique(s, &[i])
            .first()
            .map(|n| format!("Made unique: pattern {n}")),
        Cmd::ClipUniqueSample(i) => Some(make_unique_sample(s, i)),
        Cmd::ClipAutomate(i, pan) => crate::auto_targets::automate_clip(s, i, pan),
        Cmd::ClipEditSource(i) => {
            if let Some(ClipSource::Pattern(n)) = clips(&s.session).get(i).map(|c| c.source) {
                s.set_pattern(n);
                // The piano roll shows the pattern's first channel with notes in it (in the rack's order), not the one
                // shown last.
                let notes = crate::piano::notes(&s.session);
                let first = s
                    .session
                    .project
                    .channels
                    .iter()
                    .position(|c| notes.iter().any(|nt| nt.channel == c.index));
                if let Some(row) = first {
                    crate::piano_tools::target(s, row);
                }
                s.raise(crate::app::Win::PianoRoll);
            }
            None
        }
        Cmd::ClipSelectSimilar(i) => {
            if let Some(src) = clips(&s.session).get(i).map(|c| c.source) {
                s.playlist.sel = clips(&s.session)
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| c.source == src)
                    .map(|(i, _)| i)
                    .collect();
            }
            None
        }
        command @ (Cmd::ClipRename(i) | Cmd::ClipChangeColor(i)) => {
            let change_color = matches!(command, Cmd::ClipChangeColor(_));
            let src = clips(&s.session).get(i).map(|c| c.source);
            let at = grid
                .zip(clips(&s.session).get(i))
                .map_or((600.0, 200.0), |(g, c)| {
                    let r = PGeom::new(s, g).clip_rect(c);
                    (r.x, r.y)
                });
            match src {
                Some(ClipSource::Pattern(n)) if change_color => {
                    crate::patterns::open_name_box(s, crate::patterns::BoxTarget::Name(n), at);
                }
                Some(ClipSource::Pattern(n)) => start_edit(s, EditTarget::PatternName(n), at),
                // An audio or automation clip is named after its channel: the rack's Rename, color and icon... box
                // (spec: ui/playlist.md §10a, the picker's clip entries open their channel's menu).
                Some(ClipSource::Channel(ch)) => match s
                    .session
                    .project
                    .channels
                    .iter()
                    .position(|c| c.index == ch)
                {
                    Some(r) => crate::rack::open_box(s, crate::rack::RBox::Channel(r), at),
                    None => return Some("Rename: the clip's channel is not in the rack".into()),
                },
                None => {}
            }
            if change_color && let Some(b) = s.pat_ui.name_box.as_mut() {
                b.palette = true;
            }
            None
        }
        Cmd::ClipRandomColor(i) => {
            let src = clips(&s.session).get(i).map(|c| c.source)?;
            let seed = (clips(&s.session).len() as u32)
                .wrapping_mul(2654435761)
                .wrapping_add(i as u32 * 40503);
            let rgb = hsl_rgb((seed % 360) as f32, 0.45, 0.45);
            let color = crate::control::command::color_text(Some(rgb));
            crate::mixer::track_ids(s);
            if s.session.project.patterns.iter().any(|p| p.id.is_none()) {
                crate::control_ui::settle_ids(s);
            }
            let r = match src {
                // A pattern number the project holds no pattern for gets one.
                ClipSource::Pattern(n) => match s.session.project.pattern(n).map(|p| p.id.0) {
                    Some(pattern) => crate::control_ui::command(
                        s,
                        "Clip color",
                        None,
                        vec![Command::SetPattern {
                            pattern,
                            name: None,
                            color,
                            length: None,
                        }],
                    ),
                    None => crate::control_ui::command(
                        s,
                        "Clip color",
                        None,
                        vec![Command::AddPattern {
                            name: None,
                            color,
                            number: Some(n),
                        }],
                    ),
                },
                ClipSource::Channel(ch) => {
                    match s
                        .session
                        .project
                        .channels
                        .iter()
                        .find(|c| c.index == ch)
                        .map(|c| c.id.0)
                    {
                        Some(channel) => {
                            let mut c = Command::set_channel(channel);
                            if let Command::SetChannel { color: col, .. } = &mut c {
                                *col = color;
                            }
                            crate::control_ui::command(s, "Clip color", None, vec![c])
                        }
                        None => Ok(Vec::new()),
                    }
                }
            };
            r.err()
        }
        Cmd::PointDelete(ch, i) => {
            auto_edit(s, ch, |s| delete_point(&mut s.session, ch, i));
            None
        }
        Cmd::PointCopy(ch, i) => {
            s.value_clip = s
                .session
                .project
                .automation(ch)
                .and_then(|a| a.points.get(i))
                .map(|p| p.value);
            None
        }
        Cmd::PointPaste(ch, i) => {
            let (Some(v), Some(beat)) = (
                s.value_clip,
                s.session
                    .project
                    .automation(ch)
                    .and_then(|a| a.points.get(i))
                    .map(|p| p.beat),
            ) else {
                return None;
            };
            auto_edit(s, ch, |s| move_point(&mut s.session, ch, i, beat, v));
            None
        }
        Cmd::PointMode(ch, i, m) => {
            auto_edit(s, ch, |s| {
                crate::edit::playlist::set_point_mode(&mut s.session, ch, i, m)
            });
            None
        }
        Cmd::TrackRename(t) => {
            let at = grid.map_or((380.0, 160.0), |g| (g.x - 108.0, PGeom::new(s, g).y_of(t)));
            start_edit(s, EditTarget::TrackName(t), at);
            None
        }
        Cmd::TrackMute(t) => {
            toggle_track(s, t);
            None
        }
        Cmd::TrackSolo(t) => {
            toggle_solo(s, t);
            None
        }
        Cmd::TrackGroup(t) if t > 0 => {
            let on = !track_info(&s.session, t).is_some_and(|x| x.grouped);
            let mut c = track_cmd(t);
            if let Command::SetPlaylistTrack { grouped, .. } = &mut c {
                *grouped = Some(on);
            }
            arr_apply(s, ARRANGER_EDIT, vec![c])
        }
        Cmd::TrackGroup(_) => None,
        Cmd::TrackMode(t, m) => crate::track_links_ui::set_mode(s, t, m),
        Cmd::GroupCollapse(t) => {
            toggle_collapse(&mut s.session, t);
            None
        }
        Cmd::ArrSelect(n) => {
            show_arrangement(s, n);
            None
        }
        Cmd::ArrAdd | Cmd::ArrClone => {
            let copy = if cmd_is_clone(&cmd) {
                if s.session
                    .project
                    .arrangement()
                    .is_some_and(|a| a.id.is_none())
                {
                    crate::control_ui::settle_ids(s);
                }
                s.session.project.arrangement().map(|a| a.id.0)
            } else {
                None
            };
            let name = cmd_is_clone(&cmd).then(|| format!("{} #2", arrangement_name(&s.session)));
            match crate::control_ui::command(
                s,
                "Add arrangement",
                None,
                vec![Command::AddArrangement { name, copy }],
            ) {
                Ok(_) => {
                    // Shown (no step of its own: an undo of the add shows the one before), then FL's "Add one..." /
                    // "Clone..." ask for the name.
                    if let Some(n) = s.session.project.arrangements.last().map(|a| a.number) {
                        show_arrangement(s, n);
                    }
                    start_edit(s, EditTarget::ArrangementName, s.playlist.arr_anchor);
                    s.playlist.arr_added = s.session.history.newest_id();
                    None
                }
                Err(e) => Some(e),
            }
        }
        Cmd::ArrRename => {
            s.playlist.arr_added = None;
            start_edit(s, EditTarget::ArrangementName, s.playlist.arr_anchor);
            None
        }
        Cmd::ArrDelete if s.session.project.arrangements.len() > 1 => {
            if s.session
                .project
                .arrangement()
                .is_some_and(|a| a.id.is_none())
            {
                crate::control_ui::settle_ids(s);
            }
            let arrangement = s.session.project.arrangement()?.id.0;
            let r = crate::control_ui::command(
                s,
                "Delete arrangement",
                None,
                vec![Command::DeleteArrangement { arrangement }],
            )
            .err();
            if let Some(n) = s.session.project.arrangement().map(|a| a.number) {
                show_arrangement(s, n);
            }
            r
        }
        Cmd::ArrDelete => Some("The only arrangement cannot be deleted".into()),
        Cmd::ArrMerge(n) => {
            let other = s
                .session
                .project
                .arrangements
                .iter()
                .find(|a| a.number == n)
                .cloned()?;
            arr_edit(s, ARRANGER_EDIT, |s| {
                let a = arr_mut(&mut s.session);
                // Copies: the other arrangement keeps its clips.
                a.clips.extend(other.clips.iter().map(|c| Clip {
                    id: model::Id::NONE,
                    ..*c
                }));
                a.clips.sort_by_key(|c| c.position);
            });
            Some(format!(
                "Merged the clips of {}",
                other.name.unwrap_or_else(|| "Arrangement".into())
            ))
        }
        Cmd::TrackUp(t) => {
            if is_track_selected(s, t) && selected_tracks(s).len() > 1 {
                shift_tracks(s, -1);
                None
            } else if t > 0 {
                select_track_only(s, t - 1);
                arr_apply(
                    s,
                    ARRANGER_EDIT,
                    vec![Command::SwapPlaylistTracks {
                        track: t + 1,
                        with: t,
                    }],
                )
            } else {
                None
            }
        }
        Cmd::TrackDown(t) => {
            if is_track_selected(s, t) && selected_tracks(s).len() > 1 {
                shift_tracks(s, 1);
                None
            } else if t + 1 < TRACKS {
                select_track_only(s, t + 1);
                arr_apply(
                    s,
                    ARRANGER_EDIT,
                    vec![Command::SwapPlaylistTracks {
                        track: t + 1,
                        with: t + 2,
                    }],
                )
            } else {
                None
            }
        }
        Cmd::TrackInsert(t) => {
            s.playlist.track_sel.clear();
            arr_apply(
                s,
                ARRANGER_EDIT,
                vec![Command::InsertPlaylistTrack { at: t + 1 }],
            )
        }
        Cmd::TrackDelete(t) => {
            s.playlist.hover_clip = None;
            s.playlist.track_sel.clear();
            arr_apply(
                s,
                ARRANGER_EDIT,
                vec![Command::DeletePlaylistTrack { track: t + 1 }],
            )
        }
        Cmd::TrackReset(t) => {
            let targets = if is_track_selected(s, t) {
                selected_tracks(s)
            } else {
                vec![t]
            };
            reset_tracks(s, &targets)
        }
        Cmd::TrackColor(t, c) => {
            let mut cmd = track_cmd(t);
            if let Command::SetPlaylistTrack { color, name, .. } = &mut cmd {
                *color = Some(crate::control::command::color_text(c).unwrap_or_default());
                // FL writes the default name when a track is recoloured (flp playlist.md).
                if c.is_some() && track_info(&s.session, t).is_some_and(|x| x.name.is_none()) {
                    *name = Some(format!("Track {}", t + 1));
                }
            }
            arr_apply(s, ARRANGER_EDIT, vec![cmd])
        }
        Cmd::TrackOpacity(t, opacity) => {
            let mut cmd = track_cmd(t);
            if let Command::SetPlaylistTrack { opacity: value, .. } = &mut cmd {
                *value = Some(opacity);
            }
            arr_apply(s, ARRANGER_EDIT, vec![cmd])
        }
        Cmd::TrackMuteClips(t, on) => {
            clip_ids(s);
            let commands = clips(&s.session)
                .iter()
                .filter(|c| c.track == t && c.muted != on)
                .map(|c| Command::SetClip {
                    clip: c.id.0,
                    position: None,
                    track: None,
                    length: None,
                    muted: Some(on),
                })
                .collect();
            arr_apply(s, ARRANGER_EDIT, commands)
        }
        Cmd::CreateAutomation(tgt, name, v) => {
            create_automation(s, tgt, &name, v);
            s.raise(crate::app::Win::Playlist);
            Some(format!("Created automation clip \"{name}\""))
        }
        // "Set as song start value": one undo step; "Remove start value": none (FL makes none). Nothing for a control
        // whose stored units aren't known (a plugin parameter).
        Cmd::InitControl(tgt, v) if model::InitControl::from_unit(tgt, v).is_some() => {
            let c = Command::SetStartValue {
                target: tgt,
                value: Some(v.clamp(0.0, 1.0)),
            };
            crate::control_ui::command(s, crate::init::INITIALIZED, None, vec![c]).err()
        }
        Cmd::InitControl(..) => None,
        Cmd::DeleteInit(tgt) => crate::control_ui::run(
            s,
            vec![Command::SetStartValue {
                target: tgt,
                value: None,
            }],
        )
        .err(),
        Cmd::JumpQuantize(q) => {
            if s.playlist.jump_quantize != q {
                s.session.dirty = true;
            }
            s.playlist.jump_quantize = q;
            None
        }
        Cmd::ActivityMode(mode) => {
            s.activity_mode = mode;
            crate::editor_settings::remember_meter(mode);
            Some(match mode {
                crate::activity::ActivityMode::PeakMeter => {
                    "Activity indicators: Peak meter".to_string()
                }
                crate::activity::ActivityMode::ActivityLight => {
                    "Activity indicators: Activity light".to_string()
                }
            })
        }
        Cmd::PerfClipProgress
        | Cmd::PerfTrackProgress
        | Cmd::PerfPlusScene
        | Cmd::PerfVelocitySubclips => {
            let (flag, name) = match cmd {
                Cmd::PerfClipProgress => (
                    &mut s.playlist.perf_clip_progress,
                    "Performance clip progress",
                ),
                Cmd::PerfTrackProgress => (
                    &mut s.playlist.perf_track_progress,
                    "Performance track progress",
                ),
                Cmd::PerfVelocitySubclips => (
                    &mut s.playlist.perf_velocity_subclips,
                    "Velocity picks sub-clips",
                ),
                _ => (
                    &mut s.playlist.perf_plus_scene,
                    "Ctrl+click triggers +Scene",
                ),
            };
            *flag = !*flag;
            Some(format!("{name}: {}", if *flag { "on" } else { "off" }))
        }
        // No undo step, as in FL (spec: ui/undo-steps.md).
        Cmd::PerfToggle => Some(crate::perform_ui::toggle(s)),
        Cmd::PerfSet(t, which, v) => {
            let mut c = track_cmd(t);
            if let Command::SetPlaylistTrack {
                press,
                motion,
                trigger_sync,
                position_sync,
                queue,
                tolerant,
                ..
            } = &mut c
            {
                match which {
                    0 => *press = Some(v),
                    1 => *motion = Some(v),
                    2 => *trigger_sync = Some(v),
                    3 => *position_sync = Some(v),
                    4 => *queue = Some(v != 0),
                    _ => *tolerant = Some(v != 0),
                }
            }
            arr_apply(s, "Performance settings", vec![c])
        }
        Cmd::ResetEmptyTracks => {
            let used: Vec<u16> = clips(&s.session).iter().map(|c| c.track).collect();
            let n = s
                .session
                .project
                .arrangement()
                .map_or(0, |a| a.tracks.len()) as u16;
            let empty: Vec<u16> = (0..n).filter(|t| !used.contains(t)).collect();
            reset_tracks(s, &empty)
        }
        Cmd::LockClips(on) => {
            // What the locks become, worked out on the tracks as they are, applied by `set_playlist_track`.
            let now: Vec<Option<ClipSource>> = s
                .session
                .project
                .arrangement()
                .map(|a| a.tracks.iter().map(|t| t.clip_lock).collect())
                .unwrap_or_default();
            let (want, m) = if on {
                let mut one: std::collections::BTreeMap<u16, Option<ClipSource>> =
                    std::collections::BTreeMap::new();
                for c in clips(&s.session) {
                    one.entry(c.track)
                        .and_modify(|e| {
                            if *e != Some(c.source) {
                                *e = None
                            }
                        })
                        .or_insert(Some(c.source));
                }
                let mut want = now.clone();
                let (mut n, mut k) = (0, 0);
                for (t, src) in one {
                    match (src, want.get_mut(usize::from(t))) {
                        (Some(src), Some(w)) => {
                            *w = Some(src);
                            n += 1;
                        }
                        (None, Some(_)) => k += 1,
                        _ => {}
                    }
                }
                let m = match (n, k) {
                    (0, 0) => "No track has clips to lock to".to_string(),
                    (n, 0) => format!("Locked {n} track(s) to their clips"),
                    (n, k) => {
                        format!(
                            "Locked {n} track(s) to their clips; {k} with clips of several sources left unlocked"
                        )
                    }
                };
                (want, m)
            } else {
                let n = now.iter().filter(|l| l.is_some()).count();
                (
                    vec![None; now.len()],
                    if n == 0 {
                        "No track is locked to a clip".to_string()
                    } else {
                        format!("Unlocked {n} track(s)")
                    },
                )
            };
            let p = &s.session.project;
            let commands = want
                .iter()
                .enumerate()
                .filter(|&(t, w)| now.get(t) != Some(w))
                .map(|(t, w)| {
                    let mut c = track_cmd(t as u16);
                    if let Command::SetPlaylistTrack { clip_lock, .. } = &mut c {
                        *clip_lock = Some(match w {
                            Some(ClipSource::Pattern(n)) => crate::control::command::LockIn {
                                pattern: Some(*n),
                                channel: None,
                            },
                            Some(ClipSource::Channel(i)) => crate::control::command::LockIn {
                                pattern: None,
                                channel: p.channels.iter().find(|c| c.index == *i).map(|c| c.id.0),
                            },
                            None => crate::control::command::LockIn {
                                pattern: None,
                                channel: None,
                            },
                        });
                    }
                    c
                })
                .collect();
            if let Some(e) = arr_apply(
                s,
                if on {
                    "Lock tracks to clips"
                } else {
                    "Unlock tracks from clips"
                },
                commands,
            ) {
                return Some(e);
            }
            Some(m)
        }
        // Run above.
        Cmd::Pref(..) | Cmd::ShortcutPick(..) => None,
        Cmd::Genre(_) => None,
        Cmd::Theme(_) => None,
        Cmd::Template(_) | Cmd::NewTemplate(_) => None,
        Cmd::Arp(_)
        | Cmd::MidiImport(_)
        | Cmd::AudioImport
        | Cmd::MidiExport(_)
        | Cmd::OpenRecent(_)
        | Cmd::Web(_) => None,
        Cmd::FlamPreset(_) => None,
        Cmd::Limit(_) => None,
        Cmd::Claw(_) => None,
        Cmd::LfoShape(_) => None,
        Cmd::Quant(_) => None,
        Cmd::ChopPattern(_) => None,
        Cmd::Messages(_) => None,
        Cmd::DataFolder(_) => None,
    };
    app.invalidate();
    msg
}

/// An RGB colour from hue (degrees), saturation and lightness (0..1).
pub fn hsl_rgb(h: f32, s: f32, l: f32) -> Rgb {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = (h.rem_euclid(360.0)) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let k = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    Rgb::new(k(r), k(g), k(b))
}

/// Reset every track in `tracks` that differs from its default `PlaylistTrack` state in one undo step,
/// preserving all clips on those tracks.
fn reset_tracks(s: &mut State, tracks: &[u16]) -> Option<String> {
    let mut unique: Vec<u16> = tracks.iter().copied().filter(|&t| t < TRACKS).collect();
    unique.sort_unstable();
    unique.dedup();
    if s.playlist
        .solo
        .as_ref()
        .is_some_and(|x| unique.contains(&x.0))
    {
        s.playlist.solo = None;
    }
    let commands: Vec<Command> = unique
        .into_iter()
        .filter(|&t| track_info(&s.session, t).is_some_and(|x| *x != PlaylistTrack::new(x.number)))
        .map(|t| Command::ResetPlaylistTrack { track: t + 1 })
        .collect();
    if commands.is_empty() {
        return None;
    }
    arr_apply(s, ARRANGER_EDIT, commands)
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Delete clips by index (selection indices are remapped). They ripple away (spec: ui/animations.md §4.10).
pub fn delete(s: &mut State, mut idx: Vec<usize>) {
    idx.sort_unstable();
    idx.dedup();
    let arrangement = s.session.project.current_arrangement;
    let mut deleted_auto_chans: Vec<u16> = Vec::new();
    for &i in &idx {
        if let Some(c) = clips(&s.session).get(i).copied() {
            let selected = s.playlist.sel.contains(&i);
            s.motion.borrow_mut().ripple(c, selected, arrangement);
            if let ClipSource::Channel(ch) = c.source
                && s.session
                    .project
                    .automations
                    .iter()
                    .any(|a| a.channel == ch)
                && !deleted_auto_chans.contains(&ch)
            {
                deleted_auto_chans.push(ch);
            }
        }
    }
    remove(s, idx);
    if !deleted_auto_chans.is_empty() {
        let orphaned_targets: Vec<u32> = {
            let p = &s.session.project;
            let has_clip = |ch: u16| {
                p.arrangements.iter().any(|arr| {
                    arr.clips
                        .iter()
                        .any(|c| c.source == ClipSource::Channel(ch))
                })
            };
            let mut out = Vec::new();
            for ch in deleted_auto_chans {
                if has_clip(ch) {
                    continue;
                }
                for a in p.automations.iter().filter(|a| a.channel == ch) {
                    for &t in &a.targets {
                        let still_automated = p.automations.iter().any(|o| {
                            o.channel != ch && o.targets.contains(&t) && has_clip(o.channel)
                        });
                        if !still_automated && !out.contains(&t) {
                            out.push(t);
                        }
                    }
                }
            }
            out
        };
        for t in orphaned_targets {
            crate::init::put(&mut s.session, t, None);
        }
    }
}

/// Delete clips by index with no ripple, for edits that move what is around them too. `idx` is sorted, without
/// duplicates.
pub(super) fn remove(s: &mut State, idx: Vec<usize>) {
    let a = arr_mut(&mut s.session);
    for &i in idx.iter().rev() {
        if i < a.clips.len() {
            a.clips.remove(i);
        }
    }
    let sel = std::mem::take(&mut s.playlist.sel);
    s.playlist.sel = sel
        .into_iter()
        .filter(|i| !idx.contains(i))
        .map(|i| i - idx.iter().filter(|&&d| d < i).count())
        .collect();
    s.playlist.hover_clip = None;
    s.session.dirty = true;
}

/// Clips an edit applies to: the selection, else all.
pub fn targets(s: &State) -> Vec<usize> {
    if s.playlist.sel.is_empty() {
        (0..clips(&s.session).len()).collect()
    } else {
        s.playlist.sel.clone()
    }
}

/// Shift+G: put the selected clips (and the groups they belong to) into one new group. Returns how many.
pub fn group_clips(s: &mut State) -> usize {
    let idx = with_groups(&s.session, s.playlist.sel.clone());
    if idx.len() < 2 {
        return 0;
    }
    // The selected clips' own groups count as used (FL: group 1 + loose clips regrouped became group 2).
    let used: Vec<u16> = clips(&s.session).iter().map(Clip::group).collect();
    let g = free_group(&used);
    let arr = arr_mut(&mut s.session);
    for &i in &idx {
        if let Some(c) = arr.clips.get_mut(i) {
            c.set_group(g);
        }
    }
    s.playlist.sel = idx.clone();
    s.session.dirty = true;
    idx.len()
}

/// Alt+G / Alt+U: take the selected clips' groups apart and deselect them, as FL does. Returns how many clips
/// left a group.
pub fn ungroup_clips(s: &mut State) -> usize {
    let idx = with_groups(&s.session, s.playlist.sel.clone());
    let arr = arr_mut(&mut s.session);
    let mut n = 0;
    for &i in &idx {
        if let Some(c) = arr.clips.get_mut(i).filter(|c| c.group() != 0) {
            c.set_group(0);
            n += 1;
        }
    }
    if n > 0 {
        s.playlist.sel.retain(|i| !idx.contains(i));
        s.session.dirty = true;
    }
    n
}

/// Alt+wheel: change the track height by FL's 6 px steps around the track under the mouse (§6).
pub fn zoom_rows(s: &mut State, grid: Rect, y: f32, notches: f32) {
    let row = s.playlist.row_h + ROW_STEP * notches.round();
    set_row_h(s, grid, y, row);
}

/// Set the track height (clamped to [`ROW_MIN`]..[`ROW_MAX`], whole 2 px steps like the saved view's 16 + 2h),
/// keeping the track at window y `y` in place.
pub fn set_row_h(s: &mut State, grid: Rect, y: f32, row: f32) {
    let rows = Rows::new(s);
    let cy = s.playlist_scroll.1 + (y - grid.y);
    let t = rows.at(cy.max(0.0));
    let frac = ((cy - rows.top(t)) / rows.height(t).max(1.0)).clamp(0.0, 1.0);
    s.playlist.row_h = ((row / 2.0).round() * 2.0).clamp(ROW_MIN, ROW_MAX);
    let rows = Rows::new(s);
    s.playlist_scroll.1 = (rows.top(t) + frac * rows.height(t) - (y - grid.y)).max(0.0);
}

/// Set the shown picker list's item pitch (clamped to [`PICK_ROW`]..[`PICK_ROW_MAX`], whole pixels), keeping the item at
/// the middle of the list's `view` (its height) in place.
pub fn set_pick_row(s: &mut State, view: f32, row: f32) {
    // The list's content: 3 px down, the items, 1 px under them (`views::playlist::picker`).
    let n = crate::views::playlist::pick_items(s).len() as f32;
    let max = |pitch: f32| (n * pitch + 4.0 - view).max(0.0);
    let old = s.playlist.pick_row();
    let scroll = s.playlist.pick_scroll.min(max(old));
    let mid = ((scroll + view / 2.0 - 3.0) / old).clamp(0.0, n);
    let new = row.round().clamp(PICK_ROW, PICK_ROW_MAX);
    s.playlist.pick_rows[s.playlist.picker as usize] = new;
    s.playlist.pick_scroll = (3.0 + mid * new - view / 2.0).clamp(0.0, max(new));
}

/// Take the project's stored playlist view (event 242): track height, time zoom and scroll (spec:
/// flp/events/playlist.md "Arranger view"). A project without one gets the default height. The song position starts
/// at the Start marker (§7a).
pub fn load_view(s: &mut State) {
    s.session.song_pos = start_marker(&s.session).unwrap_or(0);
    s.playlist.row_h = ROW_H;
    s.playlist.tempo_grid = s
        .session
        .project
        .playlist_view
        .and_then(|view| view.tempo_grid)
        .unwrap_or(true);
    crate::metronome::switch().set_available(s.playlist.tempo_grid);
    let Some(v) = s.session.project.playlist_view else {
        return;
    };
    s.playlist.row_h = (v.row_px() as f32).clamp(ROW_MIN, ROW_MAX);
    let tpp = v.ticks_per_px();
    if tpp.is_finite() && tpp > 0.0 {
        s.playlist_bar_w = (f64::from(ref_bar(&s.session)) / tpp)
            .clamp(f64::from(super::MIN_BAR_W), f64::from(super::MAX_BAR_W))
            as f32;
        let left = v.left();
        let tpp = f64::from(ref_bar(&s.session)) / f64::from(s.playlist_bar_w);
        s.playlist_scroll.0 = if left.is_finite() {
            (left / tpp).max(0.0) as f32
        } else {
            0.0
        };
    }
    s.playlist_scroll.1 = v.scroll_y() as f32;
}

/// Write the playlist's track height, time zoom and scroll into the project for saving (event 242).
pub fn saved_view(s: &State) -> model::PlaylistView {
    let mut v = s
        .session
        .project
        .playlist_view
        .unwrap_or_else(|| model::PlaylistView::new(s.session.project.ppq));
    let tpp = f64::from(ref_bar(&s.session)) / f64::from(s.playlist_bar_w.max(1.0));
    v.tempo_grid = Some(s.playlist.tempo_grid);
    v.set_ticks_per_px(tpp);
    v.set_left(f64::from(s.playlist_scroll.0) * tpp);
    v.set_scroll_y(s.playlist_scroll.1.max(0.0).round() as u32);
    v.set_height(((s.playlist.row_h.clamp(ROW_MIN, ROW_MAX) - ROW_MIN) / 2.0).round() as u32);
    v
}

pub fn store_view(s: &mut State) {
    let v = saved_view(s);
    crate::edit::playlist::put_view(&mut s.session, v);
}

/// Shift+Tab: the next of the common snap settings (Line, Cell, Beat, Bar, none); from any other setting, Line.
pub fn next_snap(p: EditorSnap) -> EditorSnap {
    const CYCLE: [Snap; 5] = [Snap::Line, Snap::Cell, Snap::Beat, Snap::Bar, Snap::None];
    let at = match p {
        EditorSnap::Grid(sn) => CYCLE.iter().position(|&x| x == sn),
        _ => None,
    };
    EditorSnap::Grid(at.map_or(Snap::Line, |i| CYCLE[(i + 1) % CYCLE.len()]))
}

/// Give each selected clip its own channel before changing shared stretch settings.
/// The clone and clip reassignment form one undoable command.
pub fn prepare_stretch_variants(s: &mut State, originals: &[(usize, Clip)]) -> bool {
    if s.playlist.stretch_prepared {
        return true;
    }
    let audio: Vec<_> = originals
        .iter()
        .filter_map(|&(index, clip)| {
            let ClipSource::Channel(channel) = clip.source else {
                return None;
            };
            s.playlist
                .stretch_base
                .iter()
                .any(|&(ch, _)| ch == channel)
                .then_some((index, channel))
        })
        .collect();
    let shared = audio.iter().any(|&(_, channel)| {
        s.session
            .project
            .arrangements
            .iter()
            .flat_map(|arrangement| &arrangement.clips)
            .filter(|clip| clip.source == ClipSource::Channel(channel))
            .take(2)
            .count()
            > 1
    });
    if !shared {
        s.playlist.stretch_prepared = true;
        return true;
    }

    crate::mixer::track_ids(s);
    clip_ids(s);
    let mut commands = Vec::new();
    for &(_, channel) in &audio {
        let Some(id) = s
            .session
            .project
            .channels
            .iter()
            .find(|c| c.index == channel)
            .map(|c| c.id.0)
        else {
            return false;
        };
        commands.push(Command::CloneChannel {
            channel: id,
            at_end: true,
        });
    }
    // The initial playlist snapshot is replaced by the clone command's undo step.
    crate::history::unrecord(&mut s.session);
    let result =
        crate::control_ui::command_then(s, "Stretch audio clips", commands, |s, results| {
            let project = &s.session.project;
            let list = clips(&s.session)
                .iter()
                .enumerate()
                .map(|(index, clip)| {
                    let mut entry = crate::control::command::ClipIn::of(clip, project);
                    if let Some(at) = audio.iter().position(|&(i, _)| i == index) {
                        let id = results[at]["channel"].as_u64().expect("cloned channel id") as u32;
                        (entry.pattern, entry.channel) = (None, Some(id));
                    }
                    entry
                })
                .collect();
            vec![Command::SetClips { clips: list }]
        });
    if let Err(error) = result {
        snapshot(&mut s.session);
        s.message = Some(error);
        return false;
    }
    s.playlist.stretch_prepared = true;
    true
}

/// Stretch mode (§9b): an audio clip resized to `len` ticks at `pos` keeps showing the same part of its sample: its
/// channel's stretch time becomes the whole sample's stretched length times the new / old clip length, the multiplier
/// back at 1, the method and pitch kept (FL does this). False when not stretching.
pub fn stretch_clip(s: &mut State, i: usize, orig: &Clip, pos: u32, len: u32) -> bool {
    let ClipSource::Channel(original_channel) = orig.source else {
        return false;
    };
    let Some(&(_, base)) = s
        .playlist
        .stretch_base
        .iter()
        .find(|b| b.0 == original_channel)
    else {
        return false;
    };
    let Some(ClipSource::Channel(ch)) = clips(&s.session).get(i).map(|c| c.source) else {
        return false;
    };
    // Up to Lemon Sampler's longest TIME.
    let beats = (base * f64::from(len) / f64::from(orig.length.max(1))).clamp(1.0 / 192.0, 4096.0);
    crate::edit::playlist::set_stretch_time(&mut s.session, ch, beats);
    // The length that time allows (clamped), the window unchanged.
    let len = (f64::from(orig.length) * beats / base).round().max(1.0) as u32;
    let end = orig.position + orig.length;
    if let Some(c) = arr_mut(&mut s.session).clips.get_mut(i) {
        c.length = len;
        c.position = if pos != orig.position {
            end.saturating_sub(len)
        } else {
            pos
        };
    }
    s.session.dirty = true;
    true
}

/// What clip `i` of `count` is known by as it glides (`Motion::clip_glide`). Clips deleted or added change the count,
/// so a glide doesn't pass to the clip that takes the index.
pub fn glide_key(i: usize, count: usize) -> u64 {
    crate::motion::key(("clip glide", i, count))
}

/// Ctrl+B: duplicate the selection (or all clips) right after its effective edited bounds snapped to the playlist grid,
/// or shifted by the time selection's length.
pub fn duplicate(s: &mut State) {
    let idx = targets(s);
    let cs: Vec<Clip> = idx
        .iter()
        .filter_map(|&i| clips(&s.session).get(i).copied())
        .collect();
    if cs.is_empty() {
        return;
    }
    let a = cs
        .iter()
        .map(|c| c.precise_range().0)
        .fold(f64::INFINITY, f64::min);
    let b = cs
        .iter()
        .map(|c| c.precise_range().1)
        .fold(f64::NEG_INFINITY, f64::max);
    let span = match s.playlist.range {
        Some((r0, r1)) if r1 > r0 => f64::from(r1 - r0),
        _ => {
            let effective = (b - a).max(1.0);
            let sn = grid_snap(s);
            if sn == Snap::None {
                effective
            } else {
                let unit =
                    f64::from(snap_ticks_at(s, sn, s.playlist_bar_w, b.round() as u32).max(1));
                const EPS: f64 = 1e-4;
                ((effective - EPS).max(0.0) / unit).ceil().max(1.0) * unit
            }
        }
    };
    let arr = arr_mut(&mut s.session);
    let first = arr.clips.len();
    for c in cs {
        let (ca, _) = c.precise_range();
        let n = crate::edit::playlist::shift_clip_to(
            crate::edit::playlist::clone_clip_instance(c),
            ca + span,
        );
        arr.clips.push(n);
    }
    let n = arr.clips.len();
    regroup_copies(&mut s.session, first);
    s.playlist.sel = (first..n).collect();
    if let Some((r0, r1)) = s.playlist.range {
        let step = span.round() as u32;
        s.playlist.range = Some((r0 + step, r1 + step));
    }
    s.session.dirty = true;
}

pub fn copy(s: &mut State) {
    let idx = if s.playlist.sel.is_empty() {
        Vec::new()
    } else {
        s.playlist.sel.clone()
    };
    s.playlist.clipboard = idx
        .iter()
        .filter_map(|&i| clips(&s.session).get(i).copied())
        .collect();
}

/// Paste at the song position, keeping the clips' tracks and spacing.
pub fn paste(s: &mut State) {
    let cb = s.playlist.clipboard.clone();
    let Some(first) = cb.iter().map(|c| c.position).min() else {
        return;
    };
    let at = s.session.song_pos;
    let arr = arr_mut(&mut s.session);
    let start = arr.clips.len();
    for c in cb {
        let mut n = c;
        n.position = at + (c.position - first);
        n.set_id(0);
        arr.clips.push(n);
    }
    let n = arr.clips.len();
    regroup_copies(&mut s.session, start);
    s.playlist.sel = (start..n).collect();
    s.session.dirty = true;
}

/// Ctrl+Insert, and Ctrl+Alt+Insert (Slice and insert space, spec: ui/playlist-chop.md §2): insert the time
/// selection's length of empty space at its start (all tracks), slicing the clips that cross it; without a time
/// selection, one bar at the song position (§5, OS).
pub fn insert_space(s: &mut State) -> (u32, u32) {
    let (r0, r1) = s
        .playlist
        .range
        .filter(|r| r.1 > r.0)
        .unwrap_or_else(|| (s.session.song_pos, s.session.song_pos + bar(&s.session)));
    let len = r1 - r0;
    let ids: Vec<usize> = clips(&s.session)
        .iter()
        .enumerate()
        .filter(|(_, c)| c.position < r0 && c.end() > r0)
        .map(|(i, _)| i)
        .collect();
    for i in ids {
        split(&mut s.session, i, r0);
    }
    let arr = arr_mut(&mut s.session);
    for c in &mut arr.clips {
        if c.position >= r0 {
            c.position += len;
        }
    }
    for m in &mut arr.markers {
        if m.position >= r0 {
            m.position += len;
        }
    }
    s.session.dirty = true;
    (r0, r1)
}

/// Ctrl+Delete: remove the time selection and pull later clips left.
pub fn delete_space(s: &mut State) -> bool {
    let Some((r0, r1)) = s.playlist.range.filter(|r| r.1 > r.0) else {
        return false;
    };
    let len = r1 - r0;
    // Cut clips at both edges, drop what lies inside, move the rest.
    for t in [r0, r1] {
        let ids: Vec<usize> = clips(&s.session)
            .iter()
            .enumerate()
            .filter(|(_, c)| c.position < t && c.end() > t)
            .map(|(i, _)| i)
            .collect();
        for i in ids {
            split(&mut s.session, i, t);
        }
    }
    let inside: Vec<usize> = clips(&s.session)
        .iter()
        .enumerate()
        .filter(|(_, c)| c.position >= r0 && c.end() <= r1)
        .map(|(i, _)| i)
        .collect();
    remove(s, inside);
    let arr = arr_mut(&mut s.session);
    for c in &mut arr.clips {
        if c.position >= r1 {
            c.position -= len;
        }
    }
    arr.markers.retain(|m| m.position < r0 || m.position >= r1);
    for m in &mut arr.markers {
        if m.position >= r1 {
            m.position -= len;
        }
    }
    s.playlist.sel.clear();
    s.session.dirty = true;
    true
}

/// Shift+Up / Down: move the selected clips' tracks (or the selected track(s)) and their clips by `d`, swapping
/// with the neighbours (track names, colours, clips and states go along).
pub fn shift_tracks(s: &mut State, d: i32) {
    if d == 0 {
        return;
    }
    let sel = s.playlist.sel.clone();
    if !sel.is_empty() {
        clip_ids(s);
        let all = clips(&s.session);
        let lo = sel
            .iter()
            .filter_map(|&i| all.get(i))
            .map(|c| i32::from(c.track))
            .min()
            .unwrap_or(0);
        let hi = sel
            .iter()
            .filter_map(|&i| all.get(i))
            .map(|c| i32::from(c.track))
            .max()
            .unwrap_or(0);
        if lo + d < 0 || hi + d >= i32::from(TRACKS) {
            return;
        }
        // The playlist's tracks are 1-based in commands.
        let commands = sel
            .iter()
            .filter_map(|&i| all.get(i))
            .map(|c| Command::SetClip {
                clip: c.id.0,
                position: None,
                track: Some((i32::from(c.track) + d) as u16 + 1),
                length: None,
                muted: None,
            })
            .collect();
        if let Some(e) = arr_apply(s, ARRANGER_EDIT, commands) {
            s.message = Some(e);
        }
        return;
    }
    let tracks = selected_tracks(s);
    let lo = i32::from(*tracks.first().unwrap_or(&0));
    let hi = i32::from(*tracks.last().unwrap_or(&0));
    if lo + d < 0 || hi + d >= i32::from(TRACKS) {
        return;
    }
    let step = d.signum();
    let steps = d.abs();
    let mut commands = Vec::with_capacity(tracks.len() * steps as usize);
    for s_idx in 0..steps {
        let offset = s_idx * step;
        if step < 0 {
            for &t in &tracks {
                let cur = (i32::from(t) + offset) as u16;
                commands.push(Command::SwapPlaylistTracks {
                    track: cur + 1,
                    with: cur,
                });
            }
        } else {
            for &t in tracks.iter().rev() {
                let cur = (i32::from(t) + offset) as u16;
                commands.push(Command::SwapPlaylistTracks {
                    track: cur + 1,
                    with: cur + 2,
                });
            }
        }
    }
    if let Some(e) = arr_apply(s, ARRANGER_EDIT, commands) {
        s.message = Some(e);
        return;
    }
    s.playlist.track = (i32::from(s.playlist.track) + d) as u16;
    if !s.playlist.track_sel.is_empty() {
        s.playlist.track_sel = tracks
            .into_iter()
            .map(|t| (i32::from(t) + d) as u16)
            .collect();
    }
}

/// Delete track `t` with its clips (the rest move up).
pub fn delete_track(s: &mut State, t: u16) {
    let gone: Vec<usize> = clips(&s.session)
        .iter()
        .enumerate()
        .filter(|(_, c)| c.track == t)
        .map(|(i, _)| i)
        .collect();
    remove(s, gone);
    let arr = arr_mut(&mut s.session);
    for c in &mut arr.clips {
        if c.track > t {
            c.track -= 1;
        }
    }
    let n = arr.tracks.len();
    for k in usize::from(t)..n - 1 {
        let next = arr.tracks[k + 1].clone();
        arr.tracks[k] = PlaylistTrack {
            number: arr.tracks[k].number,
            ..next
        };
    }
    arr.tracks[n - 1] = PlaylistTrack::new(n as u32);
    s.session.dirty = true;
}

/// Track LED: mute / unmute only this track. During a solo the other tracks stay as they are and the solo is over (its
/// saved states are forgotten), with "Restore previous state after solo" on or off, as in the channel rack and the
/// mixer: unmuting a second track after a solo leaves both on.
pub fn toggle_track(s: &mut State, t: u16) {
    s.playlist.solo = None;
    let mut on = tracks_on(s);
    if let Some(v) = on.get_mut(usize::from(t)) {
        *v = !*v;
    }
    put_tracks_on(s, on);
}

/// Ctrl+click / right-click on the LED: solo the track (others muted); again ends the solo (see [`end_solo`]). A solo
/// moved to another track keeps the states from before the first one.
pub fn toggle_solo(s: &mut State, t: u16) {
    // A solo no longer in effect (another arrangement shown, tracks moved or an undo since) is over: its saved states
    // belong to the tracks as they were, as in the channel rack and the mixer.
    if !solo_in_effect(s) {
        s.playlist.solo = None;
    }
    let mut states = tracks_on(s);
    if let Some((was, _)) = s.playlist.solo {
        states = end_solo(s);
        if was == t {
            return put_tracks_on(s, states);
        }
    }
    let on = (0..states.len()).map(|k| k == usize::from(t)).collect();
    s.playlist.solo = Some((t, states));
    put_tracks_on(s, on);
}

/// Whether the last solo still holds: its track alone on, in a playlist of as many tracks as when it started.
pub(super) fn solo_in_effect(s: &mut State) -> bool {
    let Some((t, states)) = s.playlist.solo.clone() else {
        return false;
    };
    let on = tracks_on(s);
    on.len() == states.len()
        && on
            .iter()
            .enumerate()
            .all(|(k, &v)| v == (k == usize::from(t)))
}

/// Unsolo: every track on, or, with "Restore previous state after solo" on, the states from before the solo (spec:
/// ui/settings-choices.md "Miscellaneous").
/// The states the solo ends with (the solo is over); the states now without one.
pub(super) fn end_solo(s: &mut State) -> Vec<bool> {
    let now = tracks_on(s);
    match s.playlist.solo.take() {
        Some((_, states)) => {
            let back = crate::prefs::check(&crate::prefs::RESTORE_AFTER_SOLO);
            now.iter()
                .enumerate()
                .map(|(k, &v)| !back || states.get(k).copied().unwrap_or(v))
                .collect()
        }
        None => now,
    }
}

/// Make unique: a pattern clip gets its own copy of the pattern (§5).
pub fn make_unique(s: &mut State, idx: &[usize]) -> Vec<u16> {
    // Each pattern clip gets a copy of its pattern, numbered after the last; one step.
    arr_begin(s, ARRANGER_EDIT);
    let mut top = s
        .session
        .project
        .patterns
        .iter()
        .map(|p| p.number)
        .max()
        .unwrap_or(0);
    let (mut made, mut copies) = (Vec::new(), Vec::new());
    for &i in idx {
        let Some(c) = clips(&s.session).get(i).copied() else {
            continue;
        };
        let ClipSource::Pattern(n) = c.source else {
            continue;
        };
        let next = top.max(n) + 1;
        top = next;
        let base = s
            .session
            .project
            .pattern(n)
            .and_then(|p| p.name.clone())
            .unwrap_or_else(|| format!("Pattern {n}"));
        copies.push(Command::CopyPattern {
            from: n,
            to: next,
            name: Some(format!("{base} #2")),
        });
        if let Some(cl) = arr_mut(&mut s.session).clips.get_mut(i) {
            cl.source = ClipSource::Pattern(next);
        }
        made.push(next);
    }
    // The copies first, so the clips name patterns the project holds.
    if !arr_commit_first(s, copies) {
        return Vec::new();
    }
    if let Some(&next) = made.last() {
        s.playlist.source = Some(ClipSource::Pattern(next));
        s.set_pattern(next);
    }
    made
}

/// Make unique on an audio clip: the clip gets a copy of its channel (sample and settings), named as a clone, so a
/// change to one channel no longer reaches the other's clips. One undo step.
pub fn make_unique_audio(s: &mut State, i: usize) -> Option<String> {
    let ClipSource::Channel(ch) = clips(&s.session).get(i)?.source else {
        return None;
    };
    crate::mixer::track_ids(s);
    clip_ids(s);
    let channel = s
        .session
        .project
        .channels
        .iter()
        .find(|c| c.index == ch)?
        .id
        .0;
    let clip = clips(&s.session).get(i)?.id.0;
    // The copy, last in the rack, then the clip on it: one step.
    let then = move |s: &State, r: &[serde_json::Value]| -> Vec<Command> {
        let id = r.first().and_then(|v| v["channel"].as_u64()).unwrap_or(0) as u32;
        let p = &s.session.project;
        let list = clips(&s.session)
            .iter()
            .map(|x| {
                let mut c = crate::control::command::ClipIn::of(x, p);
                if x.id.0 == clip {
                    (c.pattern, c.channel) = (None, Some(id));
                }
                c
            })
            .collect();
        vec![Command::SetClips { clips: list }]
    };
    let r = crate::control_ui::command_then(
        s,
        "Make unique",
        vec![Command::CloneChannel {
            channel,
            at_end: true,
        }],
        then,
    );
    if let Err(e) = r {
        return Some(e);
    }
    let made = s.session.project.channels.last()?;
    let (index, name) = (made.index, made.name.clone().unwrap_or_default());
    s.playlist.source = Some(ClipSource::Channel(index));
    Some(format!("Made unique: {name}"))
}

/// Make unique as sample on an audio clip: the clip as it sounds alone (its part of the sample, fades, gain and the
/// channel's settings) is rendered to a new WAV file beside the project (`Rendered/`, as Consolidate), with a channel of
/// its own; the clip plays all of it from then on, with no trims, fades or gain of its own. One undo step.
pub fn make_unique_sample(s: &mut State, i: usize) -> String {
    let Some(c) = clips(&s.session).get(i).copied() else {
        return "Make unique as sample: no clip".into();
    };
    let ClipSource::Channel(ch) = c.source else {
        return "Make unique as sample: not an audio clip".into();
    };
    let Some(row) = s
        .session
        .project
        .channels
        .iter()
        .position(|x| x.index == ch)
    else {
        return "Make unique as sample: the clip's channel is gone".into();
    };
    // The clip alone, at the start of a playing track; a fade the automatic crossfades derived from its neighbours
    // (no handle bit) is theirs, not the clip's.
    let mut p = s.session.project.clone();
    p.tempo = Some(s.tempo());
    let mut alone = c;
    let (start, end) = c.precise_range();
    alone.set_precise_range(0.0, end - start);
    alone.track = 0;
    alone.muted = false;
    if !alone.fade_in_set() {
        alone.set_fade_in_length(0.0);
    }
    if !alone.fade_out_set() {
        alone.set_fade_out_length(0.0);
    }
    if let Some(arr) = p.arrangement_mut() {
        arr.clips = vec![alone];
        for t in &mut arr.tracks {
            t.enabled = true;
        }
    }
    let rate = 44100;
    let mut lib = engine::SampleLibrary::new(crate::factory_folder::dir(&s.session.settings));
    let mut e = engine::Engine::new(&p, &mut lib, rate, engine::PlayMode::Song);
    let mut audio = e.render_all(512);
    let want = (engine::laws::tick_to_frame(end - start, p.ppq, p.tick_tempo(s.tempo()), rate)
        as usize)
        * 2;
    audio.resize(want.max(2), 0.0);
    let dir = render_dir(s);
    if let Err(e) = std::fs::create_dir_all(&dir) {
        return format!("Make unique as sample: {e}");
    }
    let base: String = crate::edit::rack::channel_name(&s.session, row)
        .chars()
        .map(|c| if r#"<>:"/\|?*"#.contains(c) { '_' } else { c })
        .collect();
    let file = (1..)
        .map(|k| {
            dir.join(if k == 1 {
                format!("{base} (unique).wav")
            } else {
                format!("{base} (unique {k}).wav")
            })
        })
        .find(|f| !f.exists())
        .expect("unbounded");
    let written = std::fs::File::create(&file).and_then(|f| {
        let mut w = std::io::BufWriter::new(f);
        engine::wav::write_f32_stereo(&mut w, rate, &audio)
    });
    if let Err(e) = written {
        return format!("Make unique as sample: {e}");
    }
    let path = file.to_string_lossy().into_owned();
    if s.session.samples.wave(&s.session.settings, &path).is_none() {
        return format!(
            "Make unique as sample: could not read back {}",
            file.display()
        );
    }
    // A plain audio clip channel for the new sample, on the old one's mixer track and in its colour, and the clip
    // playing all of it: one step.
    crate::mixer::track_ids(s);
    clip_ids(s);
    let old = &s.session.project.channels[row];
    let add = Command::AddChannel {
        name: std::path::Path::new(&path)
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned()),
        plugin: None,
        sample: Some(path.clone()),
        track: crate::edit::mixer::track(&s.session, old.mixer_track).map(|m| m.id.0),
        kind: Some("audio_clip".into()),
        color: crate::control::command::color_text(old.color),
        target: None,
        points: Vec::new(),
        children: Vec::new(),
        state: None,
    };
    let clip = clips(&s.session)[i].id.0;
    let then = move |s: &State, r: &[serde_json::Value]| -> Vec<Command> {
        let id = r.first().and_then(|v| v["channel"].as_u64()).unwrap_or(0) as u32;
        let p = &s.session.project;
        let list = clips(&s.session)
            .iter()
            .map(|x| {
                if x.id.0 != clip {
                    return crate::control::command::ClipIn::of(x, p);
                }
                let mut cl = *x;
                cl.window = None;
                cl.set_gain(1.0);
                cl.set_fade_in(None);
                cl.set_fade_out(None);
                cl.set_fade_in_tension(0.0);
                cl.set_fade_out_tension(0.0);
                // Its pitch, pan and reverse are in the new sample too.
                cl.props = Default::default();
                let mut c = crate::control::command::ClipIn::of(&cl, p);
                (c.pattern, c.channel) = (None, Some(id));
                c
            })
            .collect();
        vec![Command::SetClips { clips: list }]
    };
    if let Err(e) = crate::control_ui::command_then(s, "Make unique as sample", vec![add], then) {
        return format!("Make unique as sample: {e}");
    }
    if let Some(index) = s.session.project.channels.last().map(|c| c.index) {
        s.playlist.source = Some(ClipSource::Channel(index));
    }
    format!("Made unique as sample: {}", file.display())
}

/// First track at or below `from` with no clips overlapping `[a, b)`.
pub fn free_track(s: &State, from: u16, a: u32, b: u32) -> u16 {
    (from..TRACKS)
        .find(|&t| {
            !clips(&s.session)
                .iter()
                .any(|c| c.track == t && c.position < b && c.end() > a)
        })
        .unwrap_or(from)
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Ruler press: left moves the song position (playback follows), right starts a time selection (§7).
pub fn press_ruler(app: &mut App, grid: Rect, right: bool) {
    let x = app.mouse.0;
    let alt = app.alt;
    let s = &mut app.state;
    s.playlist.popup = None;
    let g = PGeom::new(s, grid);
    let t = snap_round(s, &g, g.tick_at(x), alt);
    if right {
        s.playlist.range = None;
        s.playlist.last_ruler = None;
        app.drag = Some(Drag::Pl(PlDrag::TimeSel { t0: t }));
    } else {
        // A double click clears the time selection (a Haze choice, besides FL's right click).
        let now = crate::anim::now();
        let double = s
            .playlist
            .last_ruler
            .is_some_and(|t| now.duration_since(t).as_millis() < 450);
        s.playlist.last_ruler = (!double).then_some(now);
        if double {
            s.playlist.range = None;
        }
        s.session.song_pos = song_position_at(s, &g, x, alt);
        // Moving the song position switches to SONG mode; a time selection does not (§7). The initial values follow
        // (spec: ui/settings-choices.md "Advanced: Initialize controls automatically").
        s.set_song_mode(true);
        crate::init::apply(&mut s.session);
        app.drag = Some(Drag::Pl(PlDrag::SongPos));
    }
    app.invalidate();
}

/// The marker under x in the marker lane.
pub fn marker_at(s: &State, g: &PGeom, x: f32) -> Option<usize> {
    markers(&s.session)
        .iter()
        .enumerate()
        .rev()
        .find(|(_, m)| {
            let mx = g.x_of(m.position as f32);
            x >= mx - marker_icon(m.kind).1.max(2.0) && x <= mx + marker_w(s, m)
        })
        .map(|(i, _)| i)
}

/// Width of a marker tab: its action's icon and its label.
pub fn marker_w(s: &State, m: &TimeMarker) -> f32 {
    let n = crate::perform_ui::pad_name(s, m)
        .map_or_else(|| m.name.chars().count(), |p| p.chars().count());
    (n as f32 * 7.0 + 18.0 + marker_icon(m.kind).0).max(24.0)
}

/// How far a marker's name sits right of where it would without an action icon, and how far the icon reaches left of
/// the marker's tick, in pixels (§7a "Look"): the Start bracket moves the name 8 px; the Loop arrow's tip and the
/// Marker loop arrow stand on the tick, half of them left of it.
pub fn marker_icon(kind: u8) -> (f32, f32) {
    match kind {
        TimeMarker::START => (8.0, 0.0),
        TimeMarker::LOOP => (3.0, 5.0),
        TimeMarker::MARKER_LOOP => (4.0, 5.0),
        TimeMarker::SKIP => (9.0, 0.0),
        TimeMarker::PAUSE => (8.0, 0.0),
        TimeMarker::PUNCH_IN | TimeMarker::PUNCH_OUT => (14.0, 0.0),
        TimeMarker::SIGNATURE => (14.0, 0.0),
        TimeMarker::KEY => (10.0, 0.0),
        _ => (0.0, 0.0),
    }
}

/// Marker row press (§7a): left on a marker moves the song position to it and drags it; right opens its menu, or
/// away from the markers the row's menu, whose items act at the clicked tick (snapped).
pub fn press_markers(app: &mut App, grid: Rect, right: bool) {
    let (x, y) = app.mouse;
    let alt = app.alt;
    let s = &mut app.state;
    s.playlist.popup = None;
    let g = PGeom::new(s, grid);
    let hit = marker_at(s, &g, x);
    if right {
        let tick = snap_round(s, &g, g.tick_at(x), alt);
        s.playlist.popup = Some(match hit {
            Some(i) => marker_menu(&s.session, i, tick, x, y),
            None => lane_menu(tick, x, y),
        });
    } else if let Some(i) = hit {
        // The drag's step is made at the release (`drag_end`), none for a click.
        arr_begin(s, ARRANGER_EDIT);
        let t0 = markers(&s.session)[i].position;
        // As a click on the ruler: SONG mode, the initial values follow (§7).
        s.session.song_pos = t0;
        s.set_song_mode(true);
        crate::init::apply(&mut s.session);
        app.drag = Some(Drag::Pl(PlDrag::Marker { i, dt: 0, t0 }));
    }
    app.invalidate();
}

/// Track header press (§6): name area selects (Shift+click selects a range, double-click renames); right-click
/// opens the track menu.
pub fn press_header(app: &mut App, t: u16, right: bool, at: (f32, f32)) {
    let shift = app.shift;
    let s = &mut app.state;
    s.playlist.popup = None;
    if right {
        if !is_track_selected(s, t) {
            select_track_only(s, t);
        }
        s.playlist.popup = Some(track_menu(s, t, app.mouse.0, app.mouse.1));
        return app.invalidate();
    }
    // Performance mode: a click on a playing track's header stops it at the next sync point, with Alt at once (spec:
    // ui/performance-mode.md §3).
    if crate::perform_ui::zone(s).is_some() && s.session.perform.live.contains_key(&t) {
        let playing = app
            .state
            .session
            .transport
            .playing()
            .then(|| app.state.session.transport.tick().max(0.0) as u32);
        crate::perform_ui::stop(&mut app.state, t, playing, app.alt);
    }
    let s = &mut app.state;
    let now = crate::anim::now();
    let double = !shift
        && s.playlist
            .last_header
            .is_some_and(|(lt, when)| lt == t && now.duration_since(when).as_millis() < 450);
    if shift {
        select_track_range(s, t);
    } else {
        select_track_only(s, t);
    }
    s.playlist.last_header = (!shift).then_some((t, now));
    if double {
        start_edit(s, EditTarget::TrackName(t), at);
    }
    app.invalidate();
}

/// Track LED: click mutes, Ctrl+click or right-click solos (§6).
pub fn press_led(app: &mut App, t: u16, right: bool) {
    // Alt: the whole group the track is in (its group track and the tracks grouped under it).
    let group = if app.alt {
        group_span(&app.state, t)
    } else {
        None
    };
    match group {
        Some(g) if right || app.ctrl => toggle_group_solo(&mut app.state, g),
        Some(g) => {
            let on = !track_on(&app.state.session, t);
            set_tracks_on(&mut app.state, g, on);
        }
        None if right || app.ctrl => toggle_solo(&mut app.state, t),
        None => toggle_track(&mut app.state, t),
    }
    app.invalidate();
}

/// The tracks of the group track `t` is in or leads (§6a): its group track to its last grouped track.
pub fn group_span(s: &State, t: u16) -> Option<(u16, u16)> {
    let lead = group_track(&s.session, t).or_else(|| is_group_track(&s.session, t).then_some(t))?;
    let mut last = lead;
    while track_info(&s.session, last + 1).is_some_and(|x| x.grouped) {
        last += 1;
    }
    Some((lead, last))
}

/// Alt+click on a group's LED: every track of the group on or off.
pub(super) fn set_tracks_on(s: &mut State, (a, b): (u16, u16), on: bool) {
    s.playlist.solo = None;
    let mut v = tracks_on(s);
    for x in v.iter_mut().take(usize::from(b) + 1).skip(usize::from(a)) {
        *x = on;
    }
    put_tracks_on(s, v);
}

/// Alt+right-click on a group's LED: solo the group (its tracks on, the others muted); again ends the solo, as
/// [`toggle_solo`] does for one track.
pub(super) fn toggle_group_solo(s: &mut State, (a, b): (u16, u16)) {
    let mut states = tracks_on(s);
    if let Some((was, _)) = s.playlist.solo {
        states = end_solo(s);
        if was == a {
            return put_tracks_on(s, states);
        }
    }
    let on = (0..states.len())
        .map(|k| (usize::from(a)..=usize::from(b)).contains(&k))
        .collect();
    s.playlist.solo = Some((a, states));
    put_tracks_on(s, on);
}

pub fn start_edit(s: &mut State, target: EditTarget, at: (f32, f32)) {
    let text = match target {
        EditTarget::TrackName(t) => track_name(&s.session, t),
        EditTarget::ArrangementName => arrangement_name(&s.session),
        EditTarget::MarkerName(i) => markers(&s.session)
            .get(i)
            .map(|m| m.name.clone())
            .unwrap_or_default(),
        EditTarget::NewMarker(_) | EditTarget::MarkerBase(_) | EditTarget::MarkerTwo(..) => {
            String::new()
        }
        EditTarget::PointValue(ch, i) => {
            let v = s
                .session
                .project
                .automation(ch)
                .and_then(|a| a.points.get(i))
                .map_or(0.0, |p| p.value);
            match s
                .session
                .project
                .automation(ch)
                .and_then(|a| a.target())
                .map(target::decode)
            {
                Some(target::Target::Tempo) => format!("{:.3}", auto_tempo(v)),
                _ => format!("{:.1}%", v * 100.0),
            }
        }
        EditTarget::PatternName(n) => source_name(&s.session, ClipSource::Pattern(n)),
        EditTarget::MixerName(n) => crate::edit::mixer::track(&s.session, n)
            .and_then(|m| m.name.clone())
            .unwrap_or_default(),
        EditTarget::SlotName(t, k) => {
            crate::edit::mixer::slot_name(&s.session, t, k).unwrap_or_default()
        }
        EditTarget::MemberName(t, k, id) => crate::edit::container::member(&s.session, t, k, id)
            .map(|m| m.shown().to_string())
            .unwrap_or_default(),
        EditTarget::MixerInsert(_) => "2".into(),
        EditTarget::MixerGroup(_) | EditTarget::MixerSubmix(_) => String::new(),
        EditTarget::Chords => crate::chord_tool::last(),
        EditTarget::TypeIn(t, norm) => crate::typein_ui::text(s, t, norm),
        EditTarget::InlineText(_) => String::new(),
        EditTarget::Handle(i, h) => clips(&s.session)
            .get(i)
            .map(|c| crate::clip_handles::text(c, h))
            .unwrap_or_default(),
    };
    let sel = matches!(
        target,
        EditTarget::Handle(..) | EditTarget::MixerName(_) | EditTarget::TrackName(_)
    );
    let len = crate::line_edit::char_len(&text);
    s.playlist.edit = Some(TextEdit {
        target,
        text,
        at,
        sel,
        cursor: len,
        anchor: (sel && len > 0).then_some(0),
    });
}

/// Enter in the text box.
pub fn commit_edit(s: &mut State) {
    let Some(e) = s.playlist.edit.take() else {
        return;
    };
    if let EditTarget::InlineText(row) = e.target {
        crate::app::InlineEditor::commit_text(s, row, &e.text);
        return;
    }
    // The name of an arrangement just added or cloned joins that step (`PlaylistState::arr_added`).
    let added = s.playlist.arr_added.take();
    if e.target == EditTarget::ArrangementName {
        let h = &s.session.history;
        if added.is_some() && added == h.newest_id() && h.done() == h.steps.len() {
            // Inside the add's step: its undo takes the arrangement away whatever its name.
            let text = e.text.trim().to_string();
            if let (false, Some(arrangement)) = (
                text.is_empty(),
                s.session.project.arrangement().map(|a| a.id.0),
            ) {
                if let Err(err) = crate::control_ui::run(
                    s,
                    vec![Command::SetArrangement {
                        arrangement,
                        name: text,
                    }],
                ) {
                    s.message = Some(err);
                }
                s.session.dirty = true;
            }
            return;
        }
    }
    // Create submix...'s names join its routing step (spec: ui/mixer-selection.md §1.1): no playlist step first.
    if let EditTarget::MixerSubmix(n) = e.target {
        crate::mixer::name_submix(s, n, &e.text);
        return;
    }
    snapshot(&mut s.session);
    let text = e.text.trim().to_string();
    match e.target {
        // Names aren't in the playlist's step (`capture`): their own steps, which drop the empty one above.
        EditTarget::ArrangementName => {
            if let (false, Some(arrangement)) = (
                text.trim().is_empty(),
                s.session.project.arrangement().map(|a| a.id.0),
            ) && let Err(err) = crate::control_ui::command(
                s,
                "Arrangement name",
                None,
                vec![Command::SetArrangement {
                    arrangement,
                    name: text.trim().to_string(),
                }],
            ) {
                s.message = Some(err);
            }
        }
        EditTarget::TrackName(t) => {
            let def = format!("Track {}", t + 1);
            let mut c = track_cmd(t);
            if let Command::SetPlaylistTrack { name, .. } = &mut c {
                *name = Some(if text == def { String::new() } else { text });
            }
            if let Some(e) = arr_apply(s, ARRANGER_EDIT, vec![c]) {
                s.message = Some(e);
            }
        }
        EditTarget::MarkerName(i) => {
            if let Some(mut c) = marker_cmd(s, i) {
                if let Command::SetMarker { name, .. } = &mut c {
                    *name = Some(text);
                }
                if let Some(e) = arr_apply(s, ARRANGER_EDIT, vec![c]) {
                    s.message = Some(e);
                }
            }
        }
        EditTarget::NewMarker(pos) => {
            let name = if text.is_empty() {
                format!("Marker {}", markers(&s.session).len() + 1)
            } else {
                text
            };
            add_markers(s, vec![TimeMarker::new(pos, &name)]);
        }
        EditTarget::MarkerBase(n) => {
            let base = if text.is_empty() {
                "Marker".to_string()
            } else {
                text
            };
            add_every(s, n, &base);
        }
        EditTarget::MarkerTwo(a, b) => {
            // FL's names, two spaces included: "Sec -  start", "Sec -  end" (measured).
            let base = if text.is_empty() {
                "Marker".to_string()
            } else {
                text
            };
            add_markers(
                s,
                vec![
                    TimeMarker::new(a, &format!("{base} -  start")),
                    TimeMarker::new(b, &format!("{base} -  end")),
                ],
            );
        }
        EditTarget::Handle(i, h) => crate::clip_handles::commit(s, i, h, &text),
        EditTarget::PointValue(ch, i) => {
            if let Some(v) = parse_value(&s.session, ch, &text) {
                let beat = s
                    .session
                    .project
                    .automation(ch)
                    .and_then(|a| a.points.get(i))
                    .map_or(0.0, |p| p.beat);
                auto_edit(s, ch, |s| move_point(&mut s.session, ch, i, beat, v));
            }
        }
        EditTarget::MixerName(n) => {
            crate::mixer::track_ids(s);
            if let Some(m) = s.session.project.mixer.iter().find(|m| m.index == n) {
                let mut c = crate::control::command::Command::set_track(m.id.0);
                if let crate::control::command::Command::SetTrack { name, .. } = &mut c {
                    *name = Some(text);
                }
                let _ = crate::control_ui::command(s, "Mixer track name", None, vec![c]);
            }
        }
        EditTarget::SlotName(t, k) => {
            crate::mixer::track_ids(s);
            if let Some(m) = s.session.project.mixer.iter().find(|m| m.index == t) {
                let c = crate::control::command::Command::SetSlot {
                    track: m.id.0,
                    slot: k,
                    enabled: None,
                    mix: None,
                    name: Some(text),
                    color: None,
                    sidechain: None,
                    auto_bypass: None,
                    threaded: None,
                };
                let _ = crate::control_ui::command(s, "Slot name", None, vec![c]);
            }
        }
        EditTarget::MemberName(t, k, id) => crate::container_ui::rename(s, t, k, id, &text),
        EditTarget::TypeIn(t, norm) => crate::typein_ui::accept(s, t, norm, &text),
        EditTarget::InlineText(_) => unreachable!(),
        // Their own steps too. Settled first: they renumber mixer tracks, which moves channels' mixer tracks, part of
        // the playlist's step since audio tracks (`capture`), so the step above would no longer be empty.
        EditTarget::MixerInsert(n) => {
            crate::history::settle(&mut s.session);
            s.message = crate::mixer::insert_many(s, n, &text);
        }
        EditTarget::MixerGroup(n) => {
            crate::history::settle(&mut s.session);
            crate::mixer::create_group(s, n, &text);
        }
        // Above, before the playlist step.
        EditTarget::MixerSubmix(_) => {}
        EditTarget::Chords => s.message = Some(crate::chord_tool::write(s, &text)),
        // A pattern number the project holds no pattern for gets one, named.
        EditTarget::PatternName(n) => {
            if s.session.project.patterns.iter().any(|p| p.id.is_none()) {
                crate::control_ui::settle_ids(s);
            }
            let c = match s.session.project.pattern(n).map(|p| p.id.0) {
                Some(pattern) => Some(Command::SetPattern {
                    pattern,
                    name: Some(text),
                    color: None,
                    length: None,
                }),
                None => (!text.is_empty()).then_some(Command::AddPattern {
                    name: Some(text),
                    color: None,
                    number: Some(n),
                }),
            };
            if let Some(Err(e)) =
                c.map(|c| crate::control_ui::command(s, "Pattern name", None, vec![c]))
            {
                s.message = Some(e);
            }
        }
    }
    s.session.dirty = true;
}

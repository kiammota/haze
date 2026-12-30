// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;
use std::collections::{HashMap, HashSet};

/// Walk each direction independently so other sources of a shared destination stay muted.
fn solo_routes(project: &model::Project, tracks: &[u16], include_sources: bool) -> Vec<u32> {
    let positions: HashMap<_, _> = project
        .mixer
        .iter()
        .enumerate()
        .map(|(i, m)| (m.index, i))
        .collect();
    let mut outputs = vec![Vec::new(); project.mixer.len()];
    let mut inputs = vec![Vec::new(); project.mixer.len()];
    for (i, track) in project.mixer.iter().enumerate() {
        for dest in &track.routes {
            if let Some(&j) = positions.get(dest) {
                outputs[i].push(j);
                inputs[j].push(i);
            }
        }
    }
    let roots: Vec<_> = tracks
        .iter()
        .filter_map(|t| positions.get(t).copied())
        .collect();
    let mut keep = vec![false; project.mixer.len()];
    for edges in [&outputs, &inputs]
        .into_iter()
        .take(if include_sources { 2 } else { 1 })
    {
        let mut visited = vec![false; project.mixer.len()];
        let mut pending = roots.clone();
        while let Some(i) = pending.pop() {
            if std::mem::replace(&mut visited[i], true) {
                continue;
            }
            keep[i] = true;
            pending.extend(edges[i].iter().copied());
        }
    }
    if let Some(&master) = positions.get(&0) {
        keep[master] = true;
    }
    let mut ids: Vec<_> = project
        .mixer
        .iter()
        .zip(keep)
        .filter(|(_, on)| *on)
        .map(|(m, _)| m.id.0)
        .collect();
    ids.sort_unstable();
    ids
}

/// Apply mute changes without creating undo steps or rebuilding the routing graph in the audio thread.
fn set_solo_lights(
    s: &mut State,
    include_locked: bool,
    enabled: impl Fn(&model::MixerTrack) -> bool,
) {
    let lights: Vec<_> = s
        .session
        .project
        .mixer
        .iter()
        .map(|m| {
            (
                m.id.0,
                if m.mute_lock && !include_locked {
                    m.enabled
                } else {
                    enabled(m)
                },
            )
        })
        .collect();
    if s.session
        .project
        .mixer
        .iter()
        .zip(&lights)
        .any(|(m, &(_, on))| m.enabled != on)
    {
        let lights = crate::control::command::Taken::TracksOn(lights);
        apply_quietly(s, vec![Command::Put(Box::new(lights))]);
        changed(&mut s.session);
    }
}

/// Re-evaluate a live solo after a routing or preference change, preserving its original mute snapshot.
pub fn refresh_solo(s: &mut State, preference_changed: bool) {
    let routing = crate::prefs::check(&crate::prefs::SOLO_KEEPS_ROUTING);
    if !routing && !preference_changed {
        return;
    }
    refresh_solo_with_routing(s, routing);
}

pub(super) fn refresh_solo_with_routing(s: &mut State, routing: bool) {
    let Some((old_keep, before)) = &s.mixer.solo else {
        return;
    };
    let known: HashSet<_> = before.iter().map(|&(id, _)| id).collect();
    if !s.mixer.solo_routing
        && s.session.project.mixer.iter().any(|m| {
            m.index != 0
                && !m.mute_lock
                && known.contains(&m.id.0)
                && old_keep.binary_search(&m.id.0).is_ok() != m.enabled
        })
    {
        return;
    }
    let targets: HashSet<_> = s.mixer.solo_targets.iter().copied().collect();
    let tracks: Vec<_> = s
        .session
        .project
        .mixer
        .iter()
        .filter(|m| targets.contains(&m.id.0))
        .map(|m| m.index)
        .collect();
    let keep = solo_routes(&s.session.project, &tracks, routing || s.mixer.solo_alt);
    if tracks.is_empty() {
        let (_, before) = s.mixer.solo.take().unwrap();
        let previous: HashMap<_, _> = before.into_iter().collect();
        s.mixer.solo_targets.clear();
        let include_locked = s.mixer.solo_routing;
        s.mixer.solo_routing = false;
        set_solo_lights(s, include_locked, |m| {
            previous.get(&m.id.0).copied().unwrap_or(m.enabled)
        });
        return;
    }
    let previous: HashMap<_, _> = before.iter().copied().collect();
    if let Some((_, before)) = &mut s.mixer.solo {
        before.extend(
            s.session
                .project
                .mixer
                .iter()
                .filter(|m| !known.contains(&m.id.0))
                .map(|m| (m.id.0, m.enabled)),
        );
    }
    set_solo_lights(s, routing || s.mixer.solo_routing, |m| {
        if m.mute_lock && !routing {
            previous.get(&m.id.0).copied().unwrap_or(m.enabled)
        } else {
            keep.binary_search(&m.id.0).is_ok()
        }
    });
    if let Some((current, _)) = &mut s.mixer.solo {
        *current = keep;
    }
    s.mixer.solo_routing = routing;
}

/// Solo `n`, following the routing according to the solo preferences.
pub fn solo_with(s: &mut State, n: u16, alt: bool) {
    solo_set(s, &[n], alt, true);
}

/// Solo `tracks` together. Routing-aware solo restores the original mute states, including locked tracks.
/// Legacy solo respects mute locks and the restore-after-solo preference.
pub fn solo_set(s: &mut State, tracks: &[u16], alt: bool, toggle: bool) {
    let routing = crate::prefs::check(&crate::prefs::SOLO_KEEPS_ROUTING);
    solo_set_with_routing(s, tracks, alt, toggle, routing);
}

pub(super) fn solo_set_with_routing(
    s: &mut State,
    tracks: &[u16],
    alt: bool,
    toggle: bool,
    routing: bool,
) {
    // By track id: the solo's memory stays with its tracks when they move.
    track_ids(s);
    let keep = solo_routes(&s.session.project, tracks, routing || alt);
    let targets: Vec<_> = tracks.iter().filter_map(|&n| id_of(s, n)).collect();
    // A solo still in effect (the last solo's set, untouched since) keeps the states saved when it started.
    let in_solo = s
        .mixer
        .solo
        .as_ref()
        .is_some_and(|(k, _)| solo_is_active(s, k));
    let same_targets = targets.len() == s.mixer.solo_targets.len()
        && targets.iter().all(|t| s.mixer.solo_targets.contains(t));
    let soloed = toggle
        && if routing {
            in_solo && same_targets
        } else {
            audible_ids(&s.session, &keep)
        };
    let before = match s.mixer.solo.take() {
        Some((_, b)) if in_solo => b,
        _ => s
            .session
            .project
            .mixer
            .iter()
            .map(|m| (m.id.0, m.enabled))
            .collect(),
    };
    let back =
        soloed && in_solo && (routing || crate::prefs::check(&crate::prefs::RESTORE_AFTER_SOLO));
    let previous: HashMap<_, _> = before.iter().copied().collect();
    let include_locked = routing || s.mixer.solo_routing;
    set_solo_lights(s, include_locked, |m| {
        if m.mute_lock && !routing && include_locked {
            return previous.get(&m.id.0).copied().unwrap_or(m.enabled);
        }
        if back {
            previous.get(&m.id.0).copied().unwrap_or(true)
        } else {
            soloed || keep.binary_search(&m.id.0).is_ok()
        }
    });
    if !soloed {
        s.mixer.solo = Some((keep, before));
        s.mixer.solo_targets = targets;
        s.mixer.solo_alt = alt;
        s.mixer.solo_routing = routing;
    } else {
        s.mixer.solo_targets.clear();
        s.mixer.solo_routing = false;
    }
    changed(&mut s.session);
}

/// Whether this track was explicitly soloed and the solo is still in effect.
pub fn solo_active(s: &State, n: u16) -> bool {
    s.mixer
        .solo_targets
        .contains(&id_of(s, n).unwrap_or(u32::MAX))
        && s.mixer
            .solo
            .as_ref()
            .is_some_and(|(keep, _)| solo_is_active(s, keep))
}

fn solo_is_active(s: &State, keep: &[u32]) -> bool {
    // A routing-aware solo retains its original mute snapshot even if a light is edited during solo.
    s.mixer.solo_routing || audible_ids(&s.session, keep)
}

/// Whether exactly the tracks `keep` (by id) are on, the master and the mute-locked tracks aside.
pub(super) fn audible_ids(s: &crate::session::Session, keep: &[u32]) -> bool {
    s.project
        .mixer
        .iter()
        .all(|m| m.index == 0 || m.mute_lock || keep.binary_search(&m.id.0).is_ok() == m.enabled)
}

/// The rack's selected channels (the piano roll's channel when none is selected), in rack order.
pub(super) fn selected_channels(s: &State) -> Vec<usize> {
    let n = s.session.project.channels.len();
    let rows: Vec<usize> = s.rack.sel.iter().copied().filter(|&r| r < n).collect();
    if rows.is_empty() && s.selected_channel < n {
        vec![s.selected_channel]
    } else {
        rows
    }
}

/// Channel routing ▸ (spec: ui/mixer-track-commands.md §2): the selected channels go to `dst` (named after the first),
/// or one per track from `dst` on (`spread`; channels past the last insert stay). `dst` becomes the current track.
pub fn route_channels(s: &mut State, dst: u16, spread: bool) -> Option<String> {
    let rows = selected_channels(s);
    let first = *rows.first()?;
    let max = inserts(&s.session);
    let plan: Vec<(usize, u16, bool)> = rows
        .iter()
        .enumerate()
        .map(|(k, &r)| {
            (
                r,
                if spread { dst + k as u16 } else { dst },
                spread || k == 0,
            )
        })
        .take_while(|&(_, t, _)| t <= max)
        .collect();
    let moved = plan.len();
    route_plan(s, ROUTING, plan, 0)?;
    s.mixer.sel.clear();
    s.selected_mixer = dst;
    Some(if moved == 1 {
        format!(
            "Routed {} to {}",
            crate::edit::rack::channel_name(&s.session, first),
            name(&s.session, dst)
        )
    } else {
        format!("Routed {moved} channels")
    })
}

/// Route to free mixer track (spec: ui/mixer-track-commands.md §1): a channel alone on its insert keeps it, the others
/// move to the lowest insert no channel uses (a new track when none is free); the track is named after the channel
/// and becomes the current one.
pub fn route_free(s: &mut State, rows: &[usize]) -> Option<String> {
    // Where each channel goes, worked out before: a channel routed takes its track for the next ones.
    let mut on: Vec<u16> = s
        .session
        .project
        .channels
        .iter()
        .map(|c| c.mixer_track)
        .collect();
    let mut last = inserts(&s.session);
    let mut adds = 0;
    let mut plan = Vec::new();
    for &r in rows {
        let Some(&cur) = on.get(r) else { continue };
        let alone =
            cur != 0 && cur <= last && !on.iter().enumerate().any(|(i, &c)| i != r && c == cur);
        let t = if alone {
            cur
        } else if let Some(t) = (1..=last).find(|t| !on.contains(t)) {
            t
        } else {
            // A new track after the last one in use.
            last += 1;
            adds += 1;
            last
        };
        on[r] = t;
        plan.push((r, t, true));
    }
    let &(r, t, _) = plan.last()?;
    route_plan(s, crate::rack::MIXER_TRACK, plan, adds)?;
    s.mixer.sel.clear();
    s.selected_mixer = t;
    Some(if rows.len() == 1 {
        format!(
            "Routed {} to {}",
            crate::edit::rack::channel_name(&s.session, r),
            name(&s.session, t)
        )
    } else {
        format!("Routed {} channels to free tracks", rows.len())
    })
}

/// Channel rows routed to mixer tracks (`plan`: row, track, whether the track is named after the channel), after `adds`
/// new tracks at the end, as one undo step named `step`. `None` (with the message set) when it can't be applied.
pub(super) fn route_plan(
    s: &mut State,
    step: &'static str,
    plan: Vec<(usize, u16, bool)>,
    adds: u16,
) -> Option<()> {
    track_ids(s);
    let commands = move |s: &State, _: &[serde_json::Value]| -> Vec<Command> {
        let mut c = Vec::new();
        for &(r, t, named) in &plan {
            let (Some(ch), Some(track)) = (s.session.project.channels.get(r), id_of(s, t)) else {
                continue;
            };
            let mut set = Command::set_channel(ch.id.0);
            if let Command::SetChannel { track: t, .. } = &mut set {
                *t = Some(track);
            }
            c.push(set);
            // Named after the channel, and coloured when it has a colour (`edit::mixer::name_after`).
            if named && t != 0 {
                let nm = crate::edit::rack::channel_name(&s.session, r);
                c.extend(match ch.color {
                    Some(col) => {
                        set_track!(s, t, name: nm, color: color_text(Some(col)).unwrap_or_default())
                    }
                    None => set_track!(s, t, name: nm),
                });
            }
        }
        c
    };
    let r = if adds == 0 {
        let c = commands(s, &[]);
        crate::control_ui::command(s, step, None, c)
    } else {
        crate::control_ui::command_then(
            s,
            step,
            vec![Command::AddTrack { at: None }; usize::from(adds)],
            commands,
        )
    };
    match r {
        Ok(_) => Some(()),
        Err(e) => {
            s.message = Some(e);
            None
        }
    }
}

/// Select ▸ Tracks this one is routed to / Tracks routed to this one (spec: ui/mixer-track-commands.md §3), for every
/// track the command acts on. The first found becomes the current track.
pub(super) fn select_linked(s: &mut State, n: u16, down: bool) -> Option<String> {
    let tg = targets(s, n);
    let mut found: Vec<u16> = Vec::new();
    for m in &s.session.project.mixer {
        let hit = if down {
            tg.iter()
                .any(|&t| track(&s.session, t).is_some_and(|x| x.routes.contains(&m.index)))
        } else {
            m.routes.iter().any(|r| tg.contains(r))
        };
        if hit && !tg.contains(&m.index) {
            found.push(m.index);
        }
    }
    let Some(&first) = found.first() else {
        return Some("No tracks to select".into());
    };
    s.selected_mixer = first;
    s.mixer.sel = found;
    None
}

/// Deletes the tracks in `gone`: the others close up in order, channels and sends follow them, the mixer gets
/// shorter (spec: ui/mixer-track-commands.md §4).
pub(super) fn remove_tracks(s: &mut State, gone: &[u16]) -> Option<String> {
    if gone.is_empty() {
        return Some("No unused mixer tracks".into());
    }
    track_ids(s);
    let tracks = gone.iter().filter_map(|&t| id_of(s, t)).collect();
    // The selection follows the tracks (`View::Places`).
    if let Some(e) = apply(
        s,
        "Delete mixer track",
        vec![Command::RemoveTracks { tracks }],
    ) {
        return Some(e);
    }
    Some(format!("Removed {} unused mixer track(s)", gone.len()))
}

/// Routes the selected tracks to `dst` (§5): a normal route at unity, a sidechain at level 0, `only` drops their
/// other routes.
pub fn route(s: &mut State, dst: u16, only: bool, side: bool) -> Option<String> {
    track_ids(s);
    let mut msg = None;
    let mut c = Vec::new();
    for src in selected(s) {
        if src == dst || src == 0 {
            continue;
        }
        if makes_loop(&s.session, src, dst) {
            msg = Some(format!(
                "Can't route {} to {}: it would make a loop",
                name(&s.session, src),
                name(&s.session, dst)
            ));
            continue;
        }
        if only {
            c.extend(unroute_all(s, src, Some(dst)));
        }
        c.push(Command::SetSend {
            from: id_of(s, src)?,
            to: id_of(s, dst)?,
            level: Some(if side { 0.0 } else { 0.8 }),
        });
    }
    apply(s, ROUTING, c).or(msg)
}

/// Appends a track (`at` = None) or inserts one before `at`, shifting the later ones; selects it. Returns its number.
pub fn add_track(s: &mut State, at: Option<u16>) -> u16 {
    crate::follow::around(s, |s| add_track_in(&mut s.session, at))
}

/// The most tracks one Insert multiple... adds (Haze's choice).
pub const INSERT_MAX: u16 = 100;

/// Insert multiple... (the track menu): `text` read as a count (1 to `INSERT_MAX`) of new tracks inserted in front of
/// track `n`, as Insert one inserts one, in one undo step; the first new one becomes current. Spec: the original's
/// manual says its insert entry asks how many tracks to insert in front of the selected one; the box is Lemon
/// Studio's (ui/mixer-track-commands.md §6).
pub fn insert_many(s: &mut State, n: u16, text: &str) -> Option<String> {
    let Ok(k) = text.trim().parse::<u16>() else {
        return Some(format!(
            "Insert multiple: \"{}\" is not a number",
            text.trim()
        ));
    };
    let k = k.clamp(1, INSERT_MAX);
    if let Err(e) = insert_tracks(s, Some(n), k) {
        return Some(e);
    }
    Some(format!(
        "Inserted {k} mixer track{}",
        if k == 1 { "" } else { "s" }
    ))
}

/// Swaps the selected track(s) with their neighbour (`d` = -1 left, +1 right), §6.1 Move left / right, preserving
/// relative order, effects, routing and selection in one undo step.
pub(super) fn move_track(s: &mut State, n: u16, d: i32) -> Option<String> {
    if d == 0 {
        return None;
    }
    let mut tracks: Vec<u16> = targets(s, n).into_iter().filter(|&t| t > 0).collect();
    tracks.sort_unstable();
    tracks.dedup();
    if tracks.is_empty() {
        return None;
    }
    let last = inserts(&s.session);
    if i32::from(tracks[0]) + d < 1 || i32::from(*tracks.last().unwrap()) + d > i32::from(last) {
        return None;
    }
    track_ids(s);
    let mut cmds = Vec::with_capacity(tracks.len());
    if d < 0 {
        for &t in &tracks {
            cmds.push(Command::MoveTrack {
                track: id_of(s, t)?,
                to: (i32::from(t) + d) as u16,
            });
        }
    } else {
        for &t in tracks.iter().rev() {
            cmds.push(Command::MoveTrack {
                track: id_of(s, t)?,
                to: (i32::from(t) + d) as u16,
            });
        }
    }
    apply(s, "Move mixer track", cmds)
}

/// `k` new tracks inserted before track `at` (else after the last one in use), as one undo step. Returns the last new
/// track's number.
pub(super) fn insert_tracks(s: &mut State, at: Option<u16>, k: u16) -> Result<u16, String> {
    let at = at.map(|n| n.clamp(1, inserts(&s.session) + 1));
    let r = crate::control_ui::command(
        s,
        INSERT,
        None,
        vec![Command::AddTrack { at }; usize::from(k)],
    )?;
    Ok(number_of(s, r.last()))
}

/// The number of the track a command's result names (`{"track": id}`); the master when none.
pub(super) fn number_of(s: &State, result: Option<&serde_json::Value>) -> u16 {
    let id = result.and_then(|v| v["track"].as_u64());
    s.session
        .project
        .mixer
        .iter()
        .find(|m| Some(u64::from(m.id.0)) == id)
        .map_or(0, |m| m.index)
}

/// Open mixer track state: the saved state in `path` onto track `n`, its old effects going, or onto every selected
/// track when `n` is part of a multi-selection (spec: ui/mixer-selection.md §2); one undo step.
pub(super) fn load_state(s: &mut State, n: u16, path: &std::path::Path) -> Option<String> {
    if crate::mixer_state::load(path).is_none() {
        return Some(unreadable(path));
    }
    track_ids(s);
    let tracks = if in_group(s, n) { selected(s) } else { vec![n] };
    let p = path.to_string_lossy().into_owned();
    let mut cmds = Vec::new();
    for t in tracks {
        cmds.push(Command::LoadTrackState {
            track: id_of(s, t)?,
            path: p.clone(),
            named: false,
        });
    }
    apply(s, "Open mixer track state", cmds).or_else(|| Some(state_taken(s, n, path)))
}

/// Insert mixer track state: a new track before track `n` takes the saved state in `path` with its name and colour;
/// one undo step.
pub(super) fn insert_state(s: &mut State, n: u16, path: &std::path::Path) -> Option<String> {
    if crate::mixer_state::load(path).is_none() {
        return Some(unreadable(path));
    }
    let p = path.to_string_lossy().into_owned();
    let then = |_: &State, r: &[serde_json::Value]| -> Vec<Command> {
        let Some(track) = r.first().and_then(|v| v["track"].as_u64()) else {
            return Vec::new();
        };
        vec![Command::LoadTrackState {
            track: track as u32,
            path: p,
            named: true,
        }]
    };
    match crate::control_ui::command_then(
        s,
        INSERT,
        vec![Command::AddTrack { at: Some(n.max(1)) }],
        then,
    ) {
        Ok(r) => {
            let t = number_of(s, r.first());
            Some(state_taken(s, t, path))
        }
        Err(e) => Some(e),
    }
}

pub(super) fn unreadable(path: &std::path::Path) -> String {
    format!("Couldn't read the mixer track state {}", path.display())
}

/// What a track taking a saved state says.
pub(super) fn state_taken(s: &State, n: u16, path: &std::path::Path) -> String {
    let file = path
        .file_stem()
        .map(|f| f.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!(
        "{} takes the mixer track state \"{file}\"",
        name(&s.session, n)
    )
}

/// Shift+wheel over track `n`'s strip: it becomes the only selected track and moves one place per notch, left for
/// `notches` > 0, as Move left / right do. While the mouse stays still, more notches move the same track, which has left
/// the cursor.
pub fn wheel_move(app: &mut App, n: u16, notches: i32) {
    let at = app.mouse;
    let n = match app.state.mixer.move_grab {
        Some((g, m)) if m == at => g,
        _ => n,
    };
    if n == 0 {
        return;
    }
    select(&mut app.state, n, false);
    for _ in 0..notches.unsigned_abs() {
        let now = app.state.selected_mixer;
        app.state.message = run(
            app,
            if notches > 0 {
                MCmd::MoveLeft(now)
            } else {
                MCmd::MoveRight(now)
            },
        );
    }
    app.state.mixer.move_grab = Some((app.state.selected_mixer, at));
}

/// Deletes track `n`: later tracks move one left, a default track is added at the end (§6.1 Delete).
/// Delete track `n` (or all non-master selected tracks when `n` is in the selection) in one undo step, removing
/// the tracks, cleaning up effects and routing, and preserving surviving channels and references.
pub fn delete_track(s: &mut State, n: u16) -> Option<String> {
    let last = inserts(&s.session);
    let mut gone: Vec<u16> = targets(s, n)
        .into_iter()
        .filter(|&t| t > 0 && t <= last)
        .collect();
    gone.sort_unstable();
    gone.dedup();
    if gone.is_empty() {
        return Some("The master track can't be deleted".into());
    }
    track_ids(s);
    let label = if gone.len() == 1 {
        name(&s.session, gone[0])
    } else {
        format!("{} mixer tracks", gone.len())
    };
    let tracks: Vec<u32> = gone.iter().filter_map(|&t| id_of(s, t)).collect();
    if tracks.is_empty() {
        return None;
    }
    apply(
        s,
        "Delete mixer track",
        vec![Command::RemoveTracks { tracks }],
    )
    .or_else(|| Some(format!("Deleted {label}")))
}

// ---------------------------------------------------------------------------------------------------------
// Menus

pub(super) const COLORS: [(&str, u32); 8] = [
    ("Red", 0xc8504a),
    ("Orange", 0xd0803c),
    ("Yellow", 0xc8b44a),
    ("Green", 0x5a9c4a),
    ("Teal", 0x3c8c88),
    ("Blue", 0x4a78b4),
    ("Purple", 0x8a5aa0),
    ("Grey", 0x7a8288),
];

/// Change color... ▸: Default, then the palette.
pub fn color_items(cmd: impl Fn(Option<Rgb>) -> Cmd) -> Vec<PItem> {
    let mut items = vec![PItem::new("Default", cmd(None))];
    items.extend(COLORS.iter().map(|&(l, c)| {
        PItem::new(
            l,
            cmd(Some(Rgb::new((c >> 16) as u8, (c >> 8) as u8, c as u8))),
        )
    }));
    items
}

/// Track menu (right click on a strip), §6.1.
pub fn track_menu(s: &State, n: u16, x: f32, y: f32) -> Popup {
    let mut items = vec![PItem::head(format!(
        "Mixer track ({})",
        name(&s.session, n)
    ))];
    items.extend(track_items(s, n));
    Popup {
        x,
        y,
        items,
        sub: None,
        scroll: [0; 2],
    }
}

pub(super) fn track_items(s: &State, n: u16) -> Vec<PItem> {
    let mx = |c: MCmd| Cmd::Mixer(c);
    let colors = color_items(|c| mx(MCmd::Color(n, c)));
    let t = track(&s.session, n);
    let dock = t.map_or(model::DOCK_MIDDLE, |m| m.dock);
    let dock_items = [
        (model::DOCK_LEFT, "Left"),
        (model::DOCK_MIDDLE, "Middle"),
        (model::DOCK_RIGHT, "Right"),
    ]
    .into_iter()
    .map(|(d, label)| PItem::new(label, mx(MCmd::Dock(n, d))).mark(Mark::Radio(dock == d)))
    .collect();
    // Greyed outside a group, as the original's Auto color group.
    let grouped = group(&s.session, n).is_some();
    let in_group = |it: PItem| if grouped { it } else { it.off() };
    vec![
        PItem::new("Rename, color and icon...", mx(MCmd::Rename(n))).key("F2"),
        PItem::sub("Change color...", colors),
        PItem::new("Random color", mx(MCmd::RandomColor(n))),
        // Greyed with one track selected, as in the original's menu (§6.1); with several it is Haze's version of
        // the channel rack's gradient (no dialog).
        if is_selected(s, n) && selected(s).len() > 1 {
            PItem::new("Gradient color...", mx(MCmd::GradientColor))
        } else {
            PItem::not_yet("Gradient color...")
        },
        // Haze's design (session only, as the rack's): drawn under the track's name.
        PItem::sub(
            "Change icon...",
            crate::playlist::icon_items(
                &s.session,
                crate::playlist::TRACK_ICON_KEY + usize::from(n),
            ),
        ),
        // Greyed on tracks that have an audio track already (Assign) or none (Unassign), as in the original.
        {
            let tg = targets(s, n);
            let it = PItem::new("Assign to new Audio track(s)", mx(MCmd::AssignAudio(n)));
            if crate::track_links::can_assign_audio(&s.session, &tg) {
                it
            } else {
                it.off()
            }
        },
        {
            let tg = targets(s, n);
            let it = PItem::new("Unassign from Audio track(s)", mx(MCmd::UnassignAudio(n)));
            if crate::track_links::can_unassign_audio(&s.session, &tg) {
                it
            } else {
                it.off()
            }
        },
        PItem::sep(),
        PItem::sub(
            "File",
            vec![
                PItem::sub(
                    "Open mixer track state",
                    state_items(|p| mx(MCmd::OpenState(n, p))),
                ),
                PItem::new("Save mixer track state", mx(MCmd::SaveState(n))),
                PItem::sep(),
                PItem::new("Render to wave file...", mx(MCmd::RenderWave(n))),
            ],
        ),
        PItem::new("Open audio editor", mx(MCmd::AudioEditor(n))).key("Ctrl+E"),
        PItem::new(
            "Open audio editor and record",
            mx(MCmd::AudioEditorRecord(n)),
        )
        .key("Shift+E"),
        PItem::sep(),
        PItem::new("Reset selected track(s) to default", mx(MCmd::Reset(n))),
        if s.mixer.extra {
            PItem::sub(
                "Stereo properties",
                vec![
                    PItem::new("Reverse polarity", mx(MCmd::Polarity(n)))
                        .mark(Mark::Check(t.is_some_and(|m| m.polarity))),
                    PItem::new("Swap left and right", mx(MCmd::Swap(n)))
                        .mark(Mark::Check(t.is_some_and(|m| m.swap))),
                    PItem::new(
                        "Stereo separation...",
                        Cmd::TypeIn(crate::typein::Target::Knob(crate::knobs::KnobId::MixSep(n))),
                    ),
                ],
            )
        } else {
            PItem::sep()
        },
        PItem::head("Routing"),
        PItem::sub(
            "Channel routing",
            vec![
                PItem::new(
                    "Route selected channels to this track",
                    mx(MCmd::RouteChannels {
                        dst: n,
                        spread: false,
                    }),
                )
                .key("Ctrl+L"),
                PItem::new(
                    "Route selected channels starting from this track",
                    mx(MCmd::RouteChannels {
                        dst: n,
                        spread: true,
                    }),
                )
                .key("Shift+Ctrl+L"),
                PItem::new(
                    "Route selected channels to free tracks",
                    mx(MCmd::RouteChannelsFree),
                ),
            ],
        ),
        selection::track_routing(s, n),
        PItem::sub(
            "Select",
            vec![
                PItem::new("Channels routed to this track", mx(MCmd::SelectChannels(n)))
                    .key("Alt+L"),
                PItem::new(
                    "Channels and playlist tracks routed to this track",
                    mx(MCmd::SelectChannelsTracks(n)),
                ),
                PItem::sep(),
                PItem::new("Tracks this one is routed to", mx(MCmd::SelectDest(n))),
                PItem::new("Tracks routed to this one", mx(MCmd::SelectSources(n)))
                    .key("Ctrl+Alt+L"),
                PItem::sep(),
                in_group(PItem::new("Group", mx(MCmd::SelectGroup(n)))),
                PItem::new("All", mx(MCmd::SelectAll)).key("Ctrl+A"),
            ],
        ),
        PItem::new("Reset selected track(s) routing", mx(MCmd::ResetRouting(n))),
        PItem::new(
            "Unroute tracks routed to the selected track(s)",
            mx(MCmd::UnrouteTo(n)),
        ),
        PItem::sep(),
        PItem::new("Solo selected track(s)", mx(MCmd::Solo(n))).key("S"),
        PItem::new("Alt solo selected track(s)", mx(MCmd::AltSolo(n))).key("Alt+S"),
        PItem::new("Arm selected track(s)", mx(MCmd::Arm(n, true))),
        PItem::new("Disarm selected track(s)", mx(MCmd::Arm(n, false))),
        PItem::sep(),
        // Greyed in every capture of the original's menu (a track without an external output), and off.
        PItem::not_yet("Compensate for master latency").mark(Mark::Check(false)),
        PItem::head("Group"),
        insert_only(
            n,
            PItem::new("Separator", mx(MCmd::Separator(n)))
                .mark(Mark::Check(t.is_some_and(|m| m.separator))),
        ),
        insert_only(n, PItem::new("Create group...", mx(MCmd::CreateGroup(n)))),
        in_group(PItem::new("Auto color group", mx(MCmd::AutoColorGroup(n)))),
        PItem::head("Layout"),
        insert_only(n, PItem::sub("Dock to", dock_items)),
        PItem::new("Move left", mx(MCmd::MoveLeft(n))).key("Alt+Left"),
        PItem::new("Move right", mx(MCmd::MoveRight(n))).key("Alt+Right"),
        PItem::sep(),
        PItem::new("Delete", mx(MCmd::Delete(n))).key("Del"),
        PItem::new("Insert one", mx(MCmd::InsertOne(n))),
        PItem::new("Insert multiple...", mx(MCmd::InsertMultiple(n))),
        PItem::sub(
            "Insert from state",
            state_items(|p| mx(MCmd::InsertState(n, p))),
        ),
        PItem::head("CPU"),
        PItem::new("Allow threaded processing", mx(MCmd::Threaded(n)))
            .mark(Mark::Check(t.is_none_or(|m| m.threaded))),
    ]
}

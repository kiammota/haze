// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// The shown arrangement's clips and tracks have their ids, for commands (a clip just made gets its own on the next
/// tick); only then, as a settle numbers everything new.
pub(crate) fn clip_ids(s: &mut State) {
    if clips(&s.session).iter().any(|c| c.id.is_none()) {
        crate::control_ui::settle_ids(s);
    }
}

/// A playlist edit made of `commands`: one undo step named `name` (none when nothing changed); the error as the
/// message.
pub(super) fn arr_apply(
    s: &mut State,
    name: &'static str,
    commands: Vec<Command>,
) -> Option<String> {
    if commands.is_empty() {
        return None;
    }
    crate::control_ui::command(s, name, None, commands).err()
}

/// A playlist edit `f` of the interface's own (it works on the shown arrangement's clips and markers) applied as
/// commands: what it made of them goes in by `set_clips` and `set_markers`, as one undo step named `name` (when nothing
/// changed, the empty step the edit's snapshot made before). `f` works on the arrangement, which is put back before the commands apply its result, so the step
/// holds their undo and a client could have made the same edit. The selection `f` leaves is kept: the commands give
/// the clips their order.
pub fn arr_edit<R>(s: &mut State, name: &'static str, f: impl FnOnce(&mut State) -> R) -> R {
    arr_begin(s, name);
    let begun = s.playlist.arr_before.is_some();
    let r = f(s);
    // Nothing changed: the step a snapshot made before the edit, as before (a button's release drops it, a key's
    // keeps it).
    if begun && !arr_commit(s, Vec::new()) {
        snapshot_as(&mut s.session, name);
    }
    r
}

/// The shown arrangement's clips and markers as an edit or a drag starts (`arr_commit` turns what it makes of them
/// into commands), with the step's name. A project without an arrangement yet: the first edit makes one, the whole
/// arrangement's step.
pub fn arr_begin(s: &mut State, name: &'static str) {
    if s.session.project.arrangement().is_none() {
        snapshot_as(&mut s.session, name);
        s.playlist.arr_before = None;
        return;
    }
    clip_ids(s);
    if markers(&s.session).iter().any(|m| m.id.is_none()) {
        crate::control_ui::settle_ids(s);
    }
    s.playlist.arr_before = Some((
        name,
        clips(&s.session).to_vec(),
        markers(&s.session).to_vec(),
    ));
}

/// `arr_commit` with `first` applied before the clips' and markers' commands.
pub(super) fn arr_commit_first(s: &mut State, first: Vec<Command>) -> bool {
    s.playlist.arr_first = first;
    arr_commit(s, Vec::new())
}

/// The edit begun by `arr_begin` applied as commands: what it made of the clips and markers goes in by `set_clips` and
/// `set_markers`, with `extra` (what else the edit changes, as commands), as one undo step; the arrangement is put
/// back first, so the step holds the commands' undo. The selection the edit left is kept (the commands give the clips
/// their order). False when nothing changed (no step, none of `extra` applied).
pub fn arr_commit(s: &mut State, extra: Vec<Command>) -> bool {
    let Some((name, clips0, markers0)) = s.playlist.arr_before.take() else {
        s.playlist.arr_first.clear();
        return false;
    };
    let (clips1, markers1) = (clips(&s.session).to_vec(), markers(&s.session).to_vec());
    let same = |a: &[Clip], b: &[Clip]| {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x == y && x.id.0 == y.id.0)
    };
    let clips_changed = !same(&clips0, &clips1);
    let markers_changed = markers0 != markers1;
    if !clips_changed && !markers_changed {
        s.playlist.arr_first.clear();
        return false;
    }
    let sel = s.playlist.sel.clone();
    let p = &s.session.project;
    let mut commands = std::mem::take(&mut s.playlist.arr_first);
    if clips_changed {
        commands.push(Command::SetClips {
            clips: clips1
                .iter()
                .map(|c| crate::control::command::ClipIn::of(c, p))
                .collect(),
        });
    }
    if markers_changed {
        commands.push(Command::SetMarkers {
            markers: markers1
                .iter()
                .map(crate::control::command::MarkerIn::of)
                .collect(),
        });
    }
    commands.extend(extra);
    {
        let a = arr_mut(&mut s.session);
        (a.clips, a.markers) = (clips0, markers0);
    }
    if let Err(e) = crate::control_ui::command(s, name, None, commands) {
        s.message = Some(e);
    }
    s.playlist.sel = sel;
    true
}

/// The points of automation channel `ch` (its index) as an edit or a drag of them starts (`auto_commit`).
pub fn auto_begin(s: &mut State, ch: u16, name: &'static str) {
    if s.session
        .project
        .automation(ch)
        .is_some_and(|a| a.points.iter().any(|p| p.id.is_none()))
        || s.session.project.channels.iter().any(|c| c.id.is_none())
    {
        crate::control_ui::settle_ids(s);
    }
    s.playlist.auto_before = s
        .session
        .project
        .automation(ch)
        .map(|a| (name, ch, a.points.clone()));
}

/// The edit begun by `auto_begin` applied as `set_points`, one undo step (the points put back first, so the step holds
/// its undo). False when nothing changed (no step).
pub fn auto_commit(s: &mut State) -> bool {
    let Some((name, ch, before)) = s.playlist.auto_before.take() else {
        return false;
    };
    let Some(after) = s.session.project.automation(ch).map(|a| a.points.clone()) else {
        return false;
    };
    let same = before.len() == after.len()
        && before
            .iter()
            .zip(&after)
            .all(|(a, b)| a == b && a.id.0 == b.id.0);
    let Some(channel) = s
        .session
        .project
        .channels
        .iter()
        .find(|c| c.index == ch)
        .map(|c| c.id.0)
    else {
        return false;
    };
    if same {
        return false;
    }
    crate::edit::playlist::put_points(&mut s.session, ch, before);
    let c = Command::SetPoints {
        channel,
        points: after
            .iter()
            .map(crate::control::command::PointIn::of)
            .collect(),
    };
    if let Err(e) = crate::control_ui::command(s, name, None, vec![c]) {
        s.message = Some(e);
    }
    true
}

/// `auto_begin`, `f`, `auto_commit`: an edit of automation channel `ch`'s points as one step.
pub(super) fn auto_edit(s: &mut State, ch: u16, f: impl FnOnce(&mut State)) {
    auto_begin(s, ch, ARRANGER_EDIT);
    f(s);
    auto_commit(s);
}

/// `Command::SetPlaylistTrack` on track `t` (0-based) setting nothing yet.
pub fn track_cmd(t: u16) -> Command {
    Command::set_playlist_track(t + 1)
}

/// Every track's mute state now (a project without an arrangement yet: a new one's, every track on).
pub(super) fn tracks_on(s: &State) -> Vec<bool> {
    s.session.project.arrangement().map_or_else(
        || vec![true; usize::from(TRACKS)],
        |a| a.tracks.iter().map(|t| t.enabled).collect(),
    )
}

/// The tracks on or off as `on` says, one step (the tracks whose state changes).
pub(super) fn put_tracks_on(s: &mut State, on: Vec<bool>) {
    let now = tracks_on(s);
    // A new arrangement's tracks are on (`arr_mut`): those to change are the ones `on` switches off.
    let commands: Vec<Command> = on
        .iter()
        .enumerate()
        .filter(|&(k, v)| now.get(k).is_some_and(|n| n != v))
        .map(|(k, &v)| {
            let mut c = track_cmd(k as u16);
            if let Command::SetPlaylistTrack { enabled, .. } = &mut c {
                *enabled = Some(v);
            }
            c
        })
        .collect();
    if let Some(e) = arr_apply(s, ARRANGER_EDIT, commands) {
        s.message = Some(e);
    }
}

/// Track row pitch at the default size (spec: ui/main-window.md §6); a clip fills its row less the 3 px gap.
pub const ROW_H: f32 = 48.0;
/// Picker item pitch: FL's measured 30 px rows (§1), the smallest; a right-drag on the picker's scroll bar makes the
/// items up to [`PICK_ROW_MAX`] tall, previews of their contents (spec: ui/scroll-bars.md §3).
pub const PICK_ROW: f32 = 31.0;
pub const PICK_ROW_MAX: f32 = 200.0;
/// Track heights Alt+wheel can reach, and the step per wheel notch (§6; FL's `16 + 2 × h`, h = 0..=132, 3 per notch).
pub const ROW_MIN: f32 = 16.0;
/// Minimum interactive track height so header name, LED, and `...` grip never overlap.
pub const TRACK_MIN_H: f32 = 30.0;
pub const ROW_MAX: f32 = 280.0;
pub const ROW_STEP: f32 = 6.0;
/// Title strip of a clip incl. its top border (spec: ui/playlist.md §2).
pub const TITLE_H: f32 = 15.0;
/// Marker lane under the ruler, when the arrangement has time markers (§1).
pub const MARKER_H: f32 = 17.0;
/// Edge grab zone for resizing (OS choice, §3).
pub const EDGE: f32 = 9.0;

/// Ticks between the drawn grid lines: steps when a beat is wide, beats normally, bars when zoomed far out.
/// Adaptive vertical subdivision spacing (in ticks) inspired by FL Studio:
/// keeps lines spaced far enough apart to stay readable across every zoom level.
pub fn grid_ticks(ppq: u32, bar_w: f32) -> u32 {
    let beat_px = bar_w / 4.0;
    if beat_px >= 96.0 {
        let mut ticks = (ppq / 4).max(1);
        while ticks > 1 && beat_px * ticks as f32 / ppq.max(1) as f32 >= 48.0 {
            ticks = (ticks / 2).max(1);
        }
        ticks
    } else if beat_px >= 40.0 {
        (ppq / 2).max(1)
    } else if beat_px >= 16.0 {
        ppq.max(1)
    } else {
        ppq.saturating_mul(4).max(1)
    }
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Icon keys from here up to `plugins::FX_KEY` are mixer tracks: `TRACK_ICON_KEY + track` (no rack has that many rows).
pub const TRACK_ICON_KEY: usize = 1 << 23;

/// The owner of an icon `key`: a rack row, a mixer track (`TRACK_ICON_KEY + track`) or an `fx_key`.
pub(super) fn icon_owner(p: &model::Project, key: usize) -> Option<IconOwner> {
    match crate::plugins::fx_of(key) {
        Some((t, k)) => Some(IconOwner::Slot(t, k)),
        None if key >= TRACK_ICON_KEY => Some(IconOwner::Track((key - TRACK_ICON_KEY) as u16)),
        None => p.channels.get(key).map(|c| IconOwner::Channel(c.id.0)),
    }
}

/// The icon chosen for `key` (a rack row, a mixer track's `TRACK_ICON_KEY + track` or an `fx_key`), if any.
pub fn window_icon(p: &model::Project, key: usize) -> Option<crate::icons::Icon> {
    icon_of(p, icon_owner(p, key)?)
}

/// Every icon chosen, by owner.
#[cfg(test)]
pub fn icons(p: &model::Project) -> HashMap<IconOwner, crate::icons::Icon> {
    let mut v = HashMap::new();
    for c in &p.channels {
        if let Some(i) = icon_of(p, IconOwner::Channel(c.id.0)) {
            v.insert(IconOwner::Channel(c.id.0), i);
        }
    }
    for m in &p.mixer {
        if let Some(i) = icon_of(p, IconOwner::Track(m.index)) {
            v.insert(IconOwner::Track(m.index), i);
        }
        for k in 0..m.slots.len() as u8 {
            if let Some(i) = icon_of(p, IconOwner::Slot(m.index, k)) {
                v.insert(IconOwner::Slot(m.index, k), i);
            }
        }
    }
    v
}

/// Sets (or with `None` clears) the icon of `key`. A container member's icon is part of its container's state: one undo
/// step.
pub(super) fn set_icon(s: &mut State, key: usize, icon: Option<usize>) {
    if let Some((t, k, id)) = crate::edit::container::of_key(&s.session, key) {
        let icon = icon.and_then(|i| ICONS.get(i)).map(|&(_, i)| i);
        crate::container_ui::edit_own(s, t, k, id, crate::container::ICON, |m| m.icon = icon);
        return;
    }
    let Some(owner) = icon_owner(&s.session.project, key) else {
        return;
    };
    put_icon(
        &mut s.session,
        owner,
        icon.and_then(|i| ICONS.get(i)).map(|&(_, i)| i),
    );
}

/// The clip drawn during a drag, or its committed value.
pub fn display_clip<'a>(s: &'a State, index: usize, clip: &'a Clip) -> &'a Clip {
    s.playlist.move_preview.get(&index).unwrap_or(clip)
}

// ---------------------------------------------------------------------------------------------------------
// Geometry

/// Height of a member row of a collapsed group: a thin strip showing its clips as bars (§6a).
pub const STRIP_H: f32 = 6.0;

/// Horizontal scroll extent in project bars, with room beyond both the song and the viewport.
pub fn scroll_extent(last_bar: f32, scroll: f32, view: f32, bar_px: f32) -> f32 {
    let visible_end = (scroll + view) / bar_px.max(f32::MIN_POSITIVE);
    (last_bar.max(visible_end).ceil() + 16.0).max(100.0)
}

/// `v` on the grid of 1/256 px that scrolled positions are drawn at (`PGeom::xs`).
pub fn snap64(v: f64) -> f64 {
    (v * 256.0 + 0.5).floor() / 256.0
}

/// [`snap64`] as a drawing coordinate.
pub fn snap(v: f64) -> f32 {
    snap64(v) as f32
}

// ---------------------------------------------------------------------------------------------------------
// Time markers (§7a)

/// Add one every `n` bars (§7a): "<base> #1", "<base> #2" … every `n` bars from the time selection's start until its
/// end, over the whole song without one (OS).
pub(super) fn add_every(s: &mut State, n: u32, base: &str) {
    let end = clips(&s.session).iter().map(|c| c.end()).max().unwrap_or(0);
    let (a, b) = s.playlist.range.unwrap_or((0, end));
    let step = (bar(&s.session) * n).max(1);
    let all = (a..b)
        .step_by(step as usize)
        .enumerate()
        .map(|(k, t)| TimeMarker::new(t, &format!("{base} #{}", k + 1)))
        .collect();
    add_markers(s, all);
}

/// Markers `all` added, one step.
pub(super) fn add_markers(s: &mut State, all: Vec<TimeMarker>) {
    let commands = all
        .iter()
        .map(|m| Command::AddMarker {
            marker: crate::control::command::MarkerIn::of(m),
        })
        .collect();
    if let Some(e) = arr_apply(s, ARRANGER_EDIT, commands) {
        s.message = Some(e);
    }
}

/// Marker `i`'s id, for a command.
pub(super) fn marker_id(s: &mut State, i: usize) -> Option<u32> {
    if markers(&s.session).iter().any(|m| m.id.is_none()) {
        crate::control_ui::settle_ids(s);
    }
    markers(&s.session).get(i).map(|m| m.id.0)
}

/// `Command::SetMarker` on marker `i` setting nothing yet.
pub(super) fn marker_cmd(s: &mut State, i: usize) -> Option<Command> {
    Some(Command::SetMarker {
        marker: marker_id(s, i)?,
        position: None,
        name: None,
        kind: None,
        numerator: None,
        denominator: None,
    })
}

/// Selected playlist tracks, sorted ascending and deduplicated (always at least `[s.playlist.track]`).
pub fn selected_tracks(s: &State) -> Vec<u16> {
    if s.playlist.track_sel.is_empty() {
        return vec![s.playlist.track.min(TRACKS - 1)];
    }
    let mut tracks: Vec<u16> = s
        .playlist
        .track_sel
        .iter()
        .copied()
        .filter(|&t| t < TRACKS)
        .collect();
    tracks.sort_unstable();
    tracks.dedup();
    if tracks.is_empty() {
        tracks.push(s.playlist.track.min(TRACKS - 1));
    }
    tracks
}

/// Whether playlist track `t` is currently selected.
pub fn is_track_selected(s: &State, t: u16) -> bool {
    if s.playlist.track_sel.is_empty() {
        s.playlist.track == t
    } else {
        s.playlist.track_sel.contains(&t)
    }
}

/// Select a single playlist track `t`, clearing any multi-track selection.
pub fn select_track_only(s: &mut State, t: u16) {
    s.playlist.track = t.min(TRACKS - 1);
    s.playlist.track_sel.clear();
}

/// Select the inclusive range of playlist tracks from the anchor `s.playlist.track` to `to`.
pub fn select_track_range(s: &mut State, to: u16) {
    let to = to.min(TRACKS - 1);
    let anchor = s.playlist.track.min(TRACKS - 1);
    let (lo, hi) = (anchor.min(to), anchor.max(to));
    s.playlist.track_sel = (lo..=hi).collect();
}

/// The current clip source (the current pattern unless another was picked).
pub fn source(s: &State) -> ClipSource {
    s.playlist
        .source
        .unwrap_or(ClipSource::Pattern(s.pattern().max(1)))
}

/// The source Draw and Paint place on `track`: the one it is locked to, else the current one (`source`).
pub fn source_for(s: &State, track: u16) -> ClipSource {
    track_info(&s.session, track)
        .and_then(|t| t.clip_lock)
        .unwrap_or_else(|| source(s))
}

/// Unique animation key for an individual playlist clip instance, keyed by the clip's own identifier
/// rather than its shared channel or pattern source.
pub fn clip_flash_key(arrangement: Option<u16>, clip: &Clip) -> Option<u64> {
    (!clip.id.is_none()).then(|| crate::motion::key((3u8, arrangement, clip.id.0)))
}

/// The playlist's snap setting with Main read as the global snap (§4); Events and Markers have no unit, as (none).
pub fn grid_snap(s: &State) -> Snap {
    if !s.playlist.tempo_grid {
        return Snap::None;
    }
    s.playlist
        .snap
        .grid(s.global_snap.now)
        .unwrap_or(Snap::None)
}

/// The interval shared by the visual grid and placement. `ppt` is logical pixels per tick.
pub fn grid_unit(sn: Snap, beat: u32, bar: u32, ppt: f64) -> u32 {
    let beat = beat.max(1);
    let step = (beat / 4).max(1);
    match sn {
        Snap::None => 1,
        Snap::Line | Snap::Cell => {
            // Refine as space permits, down to the motor's smallest schedulable tick.
            let beat_px = f64::from(beat) * ppt;
            let mut unit = if beat_px < 16.0 {
                bar
            } else if beat_px < 40.0 {
                beat
            } else if beat_px < 96.0 {
                (beat / 2).max(1)
            } else {
                step
            };
            while unit > 1 && f64::from(unit) * ppt >= 24.0 {
                unit = (unit / 2).max(1);
            }
            unit
        }
        Snap::SixthStep => step / 6,
        Snap::QuarterStep => step / 4,
        Snap::ThirdStep => step / 3,
        Snap::HalfStep => step / 2,
        Snap::Step => step,
        Snap::SixthBeat => beat / 6,
        Snap::QuarterBeat => beat / 4,
        Snap::ThirdBeat => beat / 3,
        Snap::HalfBeat => beat / 2,
        Snap::Beat => beat,
        Snap::Bar => bar,
    }
    .max(1)
}

/// The interval in ticks, including fractions at high zoom in the adaptive modes.
/// Explicit musical divisions retain their configured interval.
pub fn grid_interval(sn: Snap, beat: u32, bar: u32, ppt: f64) -> f64 {
    let beat_f = f64::from(beat.max(1));
    let fixed = match sn {
        Snap::SixthStep => Some(beat_f / 24.0),
        Snap::QuarterStep => Some(beat_f / 16.0),
        Snap::ThirdStep => Some(beat_f / 12.0),
        Snap::HalfStep => Some(beat_f / 8.0),
        Snap::Step => Some(beat_f / 4.0),
        Snap::SixthBeat => Some(beat_f / 6.0),
        Snap::QuarterBeat => Some(beat_f / 4.0),
        Snap::ThirdBeat => Some(beat_f / 3.0),
        Snap::HalfBeat => Some(beat_f / 2.0),
        Snap::Beat => Some(beat_f),
        Snap::Bar => Some(f64::from(bar.max(1))),
        _ => None,
    };
    if let Some(unit) = fixed {
        return unit;
    }
    let mut unit = f64::from(grid_unit(sn, beat, bar, ppt));
    if matches!(sn, Snap::Line | Snap::Cell) && unit == 1.0 {
        while unit * ppt > 1.0 && unit > 1.0 / 65536.0 {
            unit *= 0.5;
        }
    }
    unit
}

/// Audio clips use fractional ticks when the adaptive grid has been zoomed in.
pub fn snap_place_precise(s: &State, g: &PGeom, tick: f64, alt: bool) -> f64 {
    let t = tick.max(0.0);
    let sn = grid_snap(s);
    if alt {
        return t;
    }
    if let Some(c) = catch_precise(s, g, t, &[]) {
        return c;
    }
    if sn == Snap::None {
        return t;
    }
    let bars = Bars::new(&s.session);
    let origin = bars.floor(t as u32);
    let len = bars
        .lines(origin, origin.saturating_add(1))
        .first()
        .map_or(1, |&(_, _, len)| len);
    if sn == Snap::Bar {
        return if t - f64::from(origin) >= f64::from(len) / 2.0 {
            f64::from(origin.saturating_add(len))
        } else {
            f64::from(origin)
        };
    }
    let unit = grid_interval(sn, bars.beat_ticks(origin), len, f64::from(g.ppt));
    let n = (t - f64::from(origin)).max(0.0) / unit;
    let n = if sn == Snap::Cell {
        n.floor()
    } else {
        n.round()
    };
    (f64::from(origin) + n * unit).min(f64::from(origin.saturating_add(len)))
}

/// The movement of a fractional audio edge, respecting event targets and the current snap.
pub(super) fn snap_edge_precise(
    s: &State,
    g: &PGeom,
    from: f64,
    dt: f64,
    alt: bool,
    skip: &[usize],
) -> f64 {
    if dt.abs() < f64::EPSILON {
        return 0.0;
    }
    let target = (from + dt).max(0.0);
    if alt {
        return target - from;
    }
    if let Some(c) = catch_precise(s, g, target, skip) {
        return c - from;
    }
    if grid_snap(s) == Snap::None {
        return target - from;
    }
    snap_place_precise(s, g, target, false) - from
}

fn catch_precise(s: &State, g: &PGeom, tick: f64, skip: &[usize]) -> Option<f64> {
    if !s.playlist.tempo_grid {
        return None;
    }
    let mut best: Option<(f64, f64)> = None;
    let mut consider = |t: f64| {
        let px = (t - tick).abs() * f64::from(g.ppt);
        if px <= f64::from(CATCH_PX) && best.is_none_or(|(_, old)| px < old) {
            best = Some((t, px));
        }
    };
    match s.playlist.snap {
        EditorSnap::Events => {
            for (i, c) in clips(&s.session).iter().enumerate() {
                if !skip.contains(&i) {
                    let (a, b) = c.precise_range();
                    consider(a);
                    consider(b);
                }
            }
        }
        EditorSnap::Markers => markers(&s.session)
            .iter()
            .for_each(|m| consider(f64::from(m.position))),
        _ => {}
    }
    best.map(|(t, _)| t)
}

/// The grid interval at this position, in the project's ticks.
pub fn snap_ticks_at(s: &State, sn: Snap, bar_w: f32, at: u32) -> u32 {
    let bars = Bars::new(&s.session);
    let start = bars.floor(at);
    let bar = bars
        .lines(start, start.saturating_add(1))
        .first()
        .map_or(1, |&(_, _, len)| len);
    grid_unit(
        sn,
        bars.beat_ticks(at),
        bar,
        f64::from(bar_w) / (f64::from(ppq(&s.session)) * 4.0),
    )
}

/// The interval at the start of the song. Use `snap_ticks_at` when a position is known.
pub fn snap_ticks(s: &State, sn: Snap, bar_w: f32) -> u32 {
    snap_ticks_at(s, sn, bar_w, 0)
}

/// The playlist's current snap unit in ticks at the zoom `bar_w` ([`snap_ticks`]).
pub fn snap_unit(s: &State, bar_w: f32) -> u32 {
    snap_ticks(s, grid_snap(s), bar_w)
}

/// Events and Markers catch a target this close: in FL's playlist a click 6.4 px from a marker landed on it, 7.6 and
/// 8.4 px away on the tick under the pointer (ui/playlist.md §4).
pub(super) const CATCH_PX: f32 = 7.0;

/// What Events and Markers catch in the playlist: its time markers (measured), or the starts and ends of the
/// arrangement's clips (`skip`: clips being dragged; Haze's reading of the piano roll's rule); the one nearest
/// `tick` within 7 px.
pub(super) fn catch(s: &State, g: &PGeom, tick: f32, skip: &[usize]) -> Option<u32> {
    if !s.playlist.tempo_grid {
        return None;
    }
    let mut best: Option<(u32, f32)> = None;
    let mut consider = |t: u32| {
        let px = (t as f32 - tick).abs() * g.ppt;
        if px <= CATCH_PX && best.is_none_or(|(_, old)| px < old) {
            best = Some((t, px));
        }
    };
    match s.playlist.snap {
        EditorSnap::Events => {
            let excluded: Option<std::collections::HashSet<usize>> =
                (skip.len() >= 16).then(|| skip.iter().copied().collect());
            for (i, c) in clips(&s.session).iter().enumerate() {
                if excluded
                    .as_ref()
                    .map_or_else(|| skip.contains(&i), |set| set.contains(&i))
                {
                    continue;
                }
                consider(c.position);
                consider(c.end());
            }
        }
        EditorSnap::Markers => markers(&s.session)
            .iter()
            .for_each(|m| consider(m.position)),
        _ => return None,
    }
    best.map(|(t, _)| t)
}

/// Where a click at `tick` lands (§4): the nearest unit (Cell: the start of the cell it is in), the tick under the
/// pointer for (none); under Events and Markers a clip edge or marker within 7 px, else the tick. Alt: no snapping.
pub fn snap_place(s: &State, g: &PGeom, tick: f32, alt: bool) -> u32 {
    let t = f64::from(tick.max(0.0));
    let result = snap_place_precise(s, g, t, alt);
    if alt || grid_snap(s) == Snap::None {
        result as u32
    } else {
        result.round() as u32
    }
}

/// The song position set on the ruler: down to the unit (Alt: the tick under the pointer).
pub(super) fn snap_down(s: &State, g: &PGeom, tick: f32, alt: bool) -> u32 {
    let t = tick.max(0.0) as u32;
    if alt {
        return t;
    }
    if let Some(c) = catch(s, g, tick.max(0.0), &[]) {
        return c;
    }
    let bars = Bars::new(&s.session);
    let o = bars.floor(t);
    let len = bars
        .lines(o, o.saturating_add(1))
        .first()
        .map_or(1, |&(_, _, len)| len);
    let u = grid_interval(grid_snap(s), bars.beat_ticks(o), len, f64::from(g.ppt));
    (f64::from(o) + (f64::from(t - o) / u).floor() * u).round() as u32
}

/// The ruler follows the nearest grid line, with Alt placing the cursor at the nearest tick.
pub(super) fn song_position_at(s: &State, g: &PGeom, x: f32, alt: bool) -> u32 {
    let tick = g.tick_at(x).max(0.0);
    if alt {
        tick.round() as u32
    } else {
        snap_place(s, g, tick, false)
    }
}

/// A drag's delta for the edge at `from` (a moved clip's start, a resized edge): under Events and Markers the edge goes
/// to a clip edge or marker within 7 px (`skip`: the dragged clips); otherwise [`snap_delta`].
pub(super) fn snap_edge(
    s: &State,
    g: &PGeom,
    from: u32,
    dt: f32,
    alt: bool,
    skip: &[usize],
) -> i64 {
    if dt.abs() < 0.5 {
        return 0;
    }
    if alt {
        return snap_delta(s, g, dt, true);
    }
    match catch(s, g, from as f32 + dt, skip) {
        Some(c) if !alt => i64::from(c) - i64::from(from),
        _ => {
            if grid_snap(s) == Snap::None {
                return dt.round() as i64;
            }
            let target = snap_place(s, g, (from as f32 + dt).max(0.0), false);
            i64::from(target) - i64::from(from)
        }
    }
}

/// Snap a tick delta to the nearest snap unit.
pub fn snap_delta(s: &State, g: &PGeom, dt: f32, alt: bool) -> i64 {
    if alt {
        return dt.round() as i64;
    }
    let u = snap_unit(s, g.bar_w) as f32;
    ((dt / u).round() * u) as i64
}

/// Outside attraction radius (logical px) when approaching an adjacent clip's edge on the same track.
const MAGNET_PULL_PX: f64 = 6.0;
/// Inside pushback/resistance radius (logical px) holding a clip flush against a same-track neighbor
/// before breaking through into overlap.
const MAGNET_RESIST_PX: f64 = 18.0;

#[inline]
fn magnet_limits(len: f64, other_len: f64, ppt: f64) -> (f64, f64) {
    let min_len = if len > 0.0 {
        len.min(other_len)
    } else {
        other_len
    };
    let cap = (min_len * ppt * 0.45).max(2.0);
    (MAGNET_PULL_PX.min(cap), MAGNET_RESIST_PX.min(cap))
}

/// Magnetic edge pull and overlap resistance for a dragged clip selection on its target tracks.
///
/// Reuses `RenderIndex`'s sorted `order` and `by_end` arrays for O(log N) zero-allocation lookups.
/// Returns a replacement tick delta when any dragged clip's edge is within the pull/resistance
/// zone of an adjacent clip on the same track; `None` lets the active grid snap proceed untouched.
pub(super) fn magnet_move_delta(
    s: &State,
    g: &PGeom,
    orig: &[(usize, Clip)],
    dk: i32,
    raw_dt: f64,
    skip: &[usize],
) -> Option<f64> {
    let ppt = f64::from(g.ppt);
    if !s.playlist.tempo_grid || ppt <= 0.0 || orig.is_empty() {
        return None;
    }
    {
        let mut idx = s.playlist.render_index.borrow_mut();
        idx.ensure(&s.session);
    }
    let idx = s.playlist.render_index.borrow();
    let all = clips(&s.session);
    if all.is_empty() {
        return None;
    }
    let excluded: Option<std::collections::HashSet<usize>> =
        (skip.len() >= 16).then(|| skip.iter().copied().collect());
    let is_skipped = |j: usize| {
        excluded
            .as_ref()
            .map_or_else(|| skip.contains(&j), |set| set.contains(&j))
    };
    let pad = (MAGNET_RESIST_PX / ppt).ceil() as u32 + 2;

    let mut best: Option<(f64, f64)> = None;
    for &(_, c) in orig {
        let cand_t = (i32::from(c.track) + dk) as u16;
        let target_track = if crate::track_links::fits(&s.session, c.source, cand_t) {
            cand_t
        } else {
            c.track
        };
        let (a, b) = c.precise_range();
        let len = (b - a).max(1.0);
        let raw_a = (a + raw_dt).max(0.0);
        let raw_b = raw_a + len;

        // Left edge approaching or pushing into a same-track neighbor's end.
        let ca = raw_a.round() as u32;
        for &j in idx.ends_in(all, ca.saturating_sub(pad), ca.saturating_add(pad)) {
            if all[j].track != target_track || is_skipped(j) {
                continue;
            }
            let (oa, ob) = all[j].precise_range();
            let (pull, resist) = magnet_limits(len, (ob - oa).max(1.0), ppt);
            let pen = (ob - raw_a) * ppt;
            if pen >= -pull && pen <= resist {
                let dist = pen.abs();
                if best.is_none_or(|(_, d)| dist < d) {
                    best = Some((ob - a, dist));
                }
            }
        }

        // Right edge approaching or pushing into a same-track neighbor's start.
        let cb = raw_b.round() as u32;
        for &j in idx.starts_in(all, cb.saturating_sub(pad), cb.saturating_add(pad)) {
            if all[j].track != target_track || is_skipped(j) {
                continue;
            }
            let (oa, ob) = all[j].precise_range();
            if oa < len {
                continue;
            }
            let (pull, resist) = magnet_limits(len, (ob - oa).max(1.0), ppt);
            let pen = (raw_b - oa) * ppt;
            if pen >= -pull && pen <= resist {
                let dist = pen.abs();
                if best.is_none_or(|(_, d)| dist < d) {
                    best = Some(((oa - len) - a, dist));
                }
            }
        }
    }
    best.map(|(dt, _)| dt)
}

/// Magnetic edge pull and overlap resistance when placing or dropping a clip at `raw_tick` on `track`.
///
/// Pass `len = 0.0` when the incoming clip's length is not yet known (snaps left edge only).
pub(super) fn magnet_place_pos(
    s: &State,
    g: &PGeom,
    track: u16,
    raw_tick: f64,
    len: f64,
    alt: bool,
) -> Option<f64> {
    let ppt = f64::from(g.ppt);
    if !s.playlist.tempo_grid || alt || ppt <= 0.0 {
        return None;
    }
    {
        let mut idx = s.playlist.render_index.borrow_mut();
        idx.ensure(&s.session);
    }
    let idx = s.playlist.render_index.borrow();
    let all = clips(&s.session);
    if all.is_empty() {
        return None;
    }
    let pad = (MAGNET_RESIST_PX / ppt).ceil() as u32 + 2;
    let raw_a = raw_tick.max(0.0);
    let mut best: Option<(f64, f64)> = None;

    // Left edge flush against a same-track neighbor's end.
    let ca = raw_a.round() as u32;
    for &j in idx.ends_in(all, ca.saturating_sub(pad), ca.saturating_add(pad)) {
        if all[j].track != track {
            continue;
        }
        let (oa, ob) = all[j].precise_range();
        let (pull, resist) = magnet_limits(len, (ob - oa).max(1.0), ppt);
        let pen = (ob - raw_a) * ppt;
        if pen >= -pull && pen <= resist {
            let dist = pen.abs();
            if best.is_none_or(|(_, d)| dist < d) {
                best = Some((ob, dist));
            }
        }
    }

    // Right edge flush against a same-track neighbor's start (when length is known).
    if len > 0.0 {
        let raw_b = raw_a + len;
        let cb = raw_b.round() as u32;
        for &j in idx.starts_in(all, cb.saturating_sub(pad), cb.saturating_add(pad)) {
            if all[j].track != track {
                continue;
            }
            let (oa, ob) = all[j].precise_range();
            if oa < len {
                continue;
            }
            let (pull, resist) = magnet_limits(len, (ob - oa).max(1.0), ppt);
            let pen = (raw_b - oa) * ppt;
            if pen >= -pull && pen <= resist {
                let dist = pen.abs();
                if best.is_none_or(|(_, d)| dist < d) {
                    best = Some((oa - len, dist));
                }
            }
        }
    }
    best.map(|(pos, _)| pos)
}

/// Place a clip of the current source at `(x, y)` using the active snap (fractional for audio clips),
/// with magnetic edge pull and overlap resistance against adjacent clips on the same track.
pub fn place_at(s: &mut State, g: &PGeom, x: f32, y: f32, alt: bool) -> Option<usize> {
    let track = g.track_at(y);
    let src = source_for(s, track);
    if !crate::track_links::fits(&s.session, src, track) {
        return None;
    }
    let raw_tick = g.tick_at64(x).max(0.0);
    let dur = match brush(s) {
        Some((b, false)) if b.source == src => {
            let (ba, bb) = b.precise_range();
            (bb - ba).max(1.0)
        }
        _ => f64::from(source_len(&s.session, src).max(1)),
    };
    let magnet = magnet_place_pos(s, g, track, raw_tick, dur, alt);
    let start = if !s.playlist.tempo_grid {
        raw_tick as u32
    } else {
        magnet.map_or_else(
            || snap_place(s, g, raw_tick as f32, alt),
            |p| p.round().max(0.0) as u32,
        )
    };
    let i = place(s, track, start);
    if source_kind(&s.session, src) == PickKind::Audio || !s.playlist.tempo_grid {
        let precise = magnet.unwrap_or_else(|| snap_place_precise(s, g, raw_tick, alt));
        let c = &mut arr_mut(&mut s.session).clips[i];
        let (a, b) = c.precise_range();
        c.set_precise_range(precise, precise + (b - a).max(1.0));
    }
    Some(i)
}

/// Place a clip during an active Paint gesture at `(x, y)`, preventing intra-gesture overlaps on the same track
/// without scanning the full arrangement.
pub fn paint_at(s: &mut State, g: &PGeom, x: f32, y: f32, alt: bool) -> Option<usize> {
    const OVERLAP_EPS: f64 = 1e-4;
    let track = g.track_at(y);
    let src = source_for(s, track);
    if !crate::track_links::fits(&s.session, src, track) {
        return None;
    }
    let is_audio = source_kind(&s.session, src) == PickKind::Audio;
    let raw_tick = g.tick_at64(x).max(0.0);
    let dur = match brush(s) {
        Some((b, false)) if b.source == src => {
            let (ba, bb) = b.precise_range();
            (bb - ba).max(1.0)
        }
        _ => f64::from(source_len(&s.session, src).max(1)),
    };
    let pos = magnet_place_pos(s, g, track, raw_tick, dur, alt).unwrap_or_else(|| {
        if is_audio || !s.playlist.tempo_grid {
            snap_place_precise(s, g, raw_tick, alt)
        } else {
            f64::from(snap_place(s, g, raw_tick as f32, alt))
        }
    });
    let end = pos + dur;
    if s.playlist.paint_placed.get(&track).is_some_and(|list| {
        list.iter()
            .any(|&(a, b)| pos < b - OVERLAP_EPS && end > a + OVERLAP_EPS)
    }) {
        return None;
    }
    let i = place_at(s, g, x, y, alt)?;
    let (placed_a, placed_b) = clips(&s.session)[i].precise_range();
    s.playlist
        .paint_placed
        .entry(track)
        .or_default()
        .push((placed_a, placed_b));
    Some(i)
}

/// Place a clip of the current source on `track` at `tick`; returns its index. With a brush of that source the clip
/// is a copy of it (§3): every property but its place, mute, group and selection.
pub fn place(s: &mut State, track: u16, tick: u32) -> usize {
    let src = source_for(s, track);
    let brush = brush(s);
    place_in(&mut s.session, src, track, tick, brush)
}

/// The clip brush as the session's `place_in` takes it.
pub fn brush(s: &State) -> Option<crate::edit::playlist::Brush> {
    s.playlist.brush.map(|c| (c, s.playlist.brush_whole))
}

/// The brush's source and the length its next clip gets (the one-click take, `one_click::tick_in`).
pub fn brush_len(s: &State) -> Option<(ClipSource, u32)> {
    let b = s.playlist.brush?;
    Some((
        b.source,
        if s.playlist.brush_whole {
            source_len(&s.session, b.source)
        } else {
            b.length
        },
    ))
}

/// Clip `c` becomes the brush (§3).
pub fn set_brush(s: &mut State, c: Clip) {
    s.playlist.brush_whole = c.window.is_none() && c.length == source_len(&s.session, c.source);
    s.playlist.brush = Some(c);
}

/// A source picked in the picker becomes the current one. The brush keeps only its length and window when it is of
/// that source (no fades, no gain), and goes when it is of another (FL, measured for issue #381; spec:
/// ui/playlist.md §3).
pub fn pick_source(s: &mut State, src: ClipSource) {
    s.playlist.source = Some(src);
    if let ClipSource::Pattern(n) = src {
        s.set_pattern(n);
    }
    s.playlist.brush = match s.playlist.brush {
        Some(b) if b.source == src => Some(Clip {
            window: b.window,
            subticks: b.subticks,
            ..fresh_clip(&s.session, src, b.length)
        }),
        _ => None,
    };
}

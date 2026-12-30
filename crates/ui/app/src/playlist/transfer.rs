// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Playlist destinations and edits for transfers from any list.

use model::{ChannelKind, ClipSource};
use ui::Rect;

use super::{PGeom, PickKind, TRACKS};
use crate::app::State;

/// A point on the visible grid. Audio clips retain fractional ticks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PlaylistSpot {
    pub(crate) track: u16,
    pub(crate) tick: u32,
    pub(crate) precise_tick: f64,
}

impl PlaylistSpot {
    /// Resolve the pointer against the current grid without editing the project.
    pub(crate) fn at(s: &State, grid: Rect, x: f32, y: f32, alt: bool) -> Option<Self> {
        if !grid.contains(x, y) {
            return None;
        }
        let g = PGeom::new(s, grid);
        let track = g.track_at(y);
        let raw_tick = g.tick_at64(x).max(0.0);
        let magnet = super::magnet_place_pos(s, &g, track, raw_tick, 0.0, alt);
        (track < TRACKS).then(|| Self {
            track,
            tick: magnet.map_or_else(
                || super::snap_place(s, &g, g.tick_at(x), alt),
                |p| p.round().max(0.0) as u32,
            ),
            precise_tick: magnet.unwrap_or_else(|| super::snap_place_precise(s, &g, raw_tick, alt)),
        })
    }
}

/// New audio files follow the free-track rule used by audio clip creation.
pub(crate) fn audio_spot(s: &State, mut spot: PlaylistSpot) -> Option<PlaylistSpot> {
    let session = &s.session;
    spot.track = crate::track_links::audio_drop_track(
        session,
        spot.track,
        spot.tick,
        spot.tick.saturating_add(1),
    );
    if crate::track_links::is_instrument(session, spot.track)
        || super::track_info(session, spot.track)
            .and_then(|t| t.clip_lock)
            .is_some()
    {
        return None;
    }
    Some(spot)
}

/// An existing project source and its exact destination and natural length.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PlaylistDrop {
    pub(crate) source: ClipSource,
    pub(crate) track: u16,
    pub(crate) tick: u32,
    pub(crate) precise_tick: f64,
    pub(crate) len_ticks: u32,
}

impl PlaylistDrop {
    /// Validate source and track once for both the placement indicator and the resulting edit.
    pub(crate) fn resolve(s: &State, source: ClipSource, spot: PlaylistSpot) -> Option<Self> {
        let session = &s.session;
        let valid = match source {
            ClipSource::Pattern(number) => session.project.pattern(number).is_some(),
            ClipSource::Channel(index) => session.project.channels.iter().any(|c| {
                c.index == index
                    && matches!(c.kind, ChannelKind::AudioClip | ChannelKind::Automation)
            }),
        };
        if !valid
            || !crate::track_links::fits(session, source, spot.track)
            || super::track_info(session, spot.track)
                .and_then(|t| t.clip_lock)
                .is_some_and(|lock| lock != source)
        {
            return None;
        }
        let precise_tick = if super::source_kind(session, source) == PickKind::Audio {
            spot.precise_tick
        } else {
            f64::from(spot.tick)
        };
        Some(Self {
            source,
            track: spot.track,
            tick: precise_tick.floor() as u32,
            precise_tick,
            len_ticks: super::source_len(session, source).max(1),
        })
    }
}

/// Place an existing source as a single undoable edit.
pub(crate) fn commit_transfer(s: &mut State, target: PlaylistDrop) {
    super::snapshot(&mut s.session);
    super::pick_source(s, target.source);
    s.playlist.picker = super::source_kind(&s.session, target.source);
    let index = super::place_in(
        &mut s.session,
        target.source,
        target.track,
        target.tick,
        None,
    );
    if s.playlist.picker == PickKind::Audio {
        let clip = &mut super::arr_mut(&mut s.session).clips[index];
        let (start, end) = clip.precise_range();
        clip.set_precise_range(target.precise_tick, target.precise_tick + end - start);
    }
    s.playlist.sel = vec![index];
}

/// A parameter creates an automation clip whose length follows the current time selection.
pub(crate) fn parameter_drop_len(s: &State) -> u32 {
    let (a, b) = s
        .playlist
        .range
        .filter(|(a, b)| b > a)
        .unwrap_or_else(|| super::automation_span(s));
    b.saturating_sub(a).max(1)
}

/// Place multiple selected Picker Panel sources on consecutive valid tracks in a single undoable edit.
pub(crate) fn commit_transfer_many(
    s: &mut State,
    sources: &[ClipSource],
    spot: PlaylistSpot,
) -> usize {
    if sources.is_empty() {
        return 0;
    }
    let mut plan: Vec<PlaylistDrop> = Vec::with_capacity(sources.len());
    let mut next_track = spot.track;
    for &src in sources {
        let mut chosen = None;
        while next_track < TRACKS {
            let candidate = PlaylistSpot {
                track: next_track,
                ..spot
            };
            next_track += 1;
            if let Some(drop) = PlaylistDrop::resolve(s, src, candidate) {
                chosen = Some(drop);
                break;
            }
        }
        if let Some(drop) = chosen {
            plan.push(drop);
        }
    }
    if plan.is_empty() {
        return 0;
    }
    super::snapshot(&mut s.session);
    let mut placed = Vec::with_capacity(plan.len());
    for target in &plan {
        let index = super::place_in(
            &mut s.session,
            target.source,
            target.track,
            target.tick,
            None,
        );
        if super::source_kind(&s.session, target.source) == PickKind::Audio {
            let clip = &mut super::arr_mut(&mut s.session).clips[index];
            let (start, end) = clip.precise_range();
            clip.set_precise_range(target.precise_tick, target.precise_tick + end - start);
        }
        placed.push(index);
    }
    super::pick_source(s, plan[0].source);
    s.playlist.picker = super::source_kind(&s.session, plan[0].source);
    s.playlist.sel = placed;
    plan.len()
}

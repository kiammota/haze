// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Derived playlist drawing data. The project revision includes edits, undo,
//! redo and replacement of the open project. Drag previews remain separate.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Bound::Excluded;

use model::crossfade::Overlaps;
use model::{Clip, ClipSource};

use crate::session::Session;

/// A segment tree over clips sorted by position. Nodes hold the latest end in
/// their range, so long clips are found even when they start before the view.
struct Ends {
    size: usize,
    max: Vec<u32>,
}

impl Ends {
    fn new(ends: impl ExactSizeIterator<Item = u32>) -> Self {
        let size = ends.len().max(1).next_power_of_two();
        let mut max = vec![0; size * 2];
        for (i, end) in ends.enumerate() {
            max[size + i] = end;
        }
        for i in (1..size).rev() {
            max[i] = max[2 * i].max(max[2 * i + 1]);
        }
        Self { size, max }
    }

    fn first_after(&self, from: usize, to: usize, end: u32) -> Option<usize> {
        self.first_in(1, 0, self.size, from, to, end)
    }

    fn first_in(
        &self,
        node: usize,
        lo: usize,
        hi: usize,
        from: usize,
        to: usize,
        end: u32,
    ) -> Option<usize> {
        if hi <= from || lo >= to || self.max[node] <= end {
            return None;
        }
        if hi - lo == 1 {
            return Some(lo);
        }
        let mid = (lo + hi) / 2;
        self.first_in(node * 2, lo, mid, from, to, end)
            .or_else(|| self.first_in(node * 2 + 1, mid, hi, from, to, end))
    }
}

#[derive(Default)]
pub(crate) struct RenderIndex {
    revision: Option<u64>,
    order: Vec<usize>,
    ends: Option<Ends>,
    by_end: Vec<usize>,
    audio_counts: HashMap<u16, usize>,
    track_counts: BTreeMap<u16, usize>,
    automation: HashSet<u16>,
    pub last_tick: u32,
    pub first_track: Option<u16>,
    pub last_track: Option<u16>,
    overlaps: Vec<Overlaps>,
}

impl RenderIndex {
    pub fn ensure(&mut self, s: &Session) {
        let revision = s.project.revision();
        if self.revision == Some(revision) {
            return;
        }
        let clips = super::clips(s);
        self.order = (0..clips.len()).collect();
        self.order.sort_unstable_by_key(|&i| (clips[i].position, i));
        self.ends = Some(Ends::new(self.order.iter().map(|&i| clips[i].end())));
        self.by_end = self.order.clone();
        self.by_end.sort_unstable_by_key(|&i| (clips[i].end(), i));
        self.automation = s
            .project
            .channels
            .iter()
            .filter(|c| c.kind == model::ChannelKind::Automation)
            .map(|c| c.index)
            .collect();
        self.audio_counts.clear();
        self.track_counts.clear();
        for c in clips {
            *self.track_counts.entry(c.track).or_default() += 1;
            if self.audio(c) {
                *self.audio_counts.entry(c.track).or_default() += 1;
            }
        }
        self.last_tick = clips.iter().map(Clip::end).max().unwrap_or(0);
        self.first_track = clips.iter().map(|c| c.track).min();
        self.last_track = clips.iter().map(|c| c.track).max();
        self.overlaps = if model::crossfade::on(&s.project) {
            indexed_overlaps(&s.project.channels, clips)
        } else {
            Vec::new()
        };
        self.revision = Some(revision);
    }

    /// Conservative candidates in original painting order, including clips
    /// which extend into the view from the left. The caller applies the exact
    /// drawing geometry and any drag preview.
    pub fn candidates(&self, clips: &[Clip], from: u32, to: u32) -> Vec<usize> {
        let hi = self.order.partition_point(|&i| clips[i].position <= to);
        let Some(ends) = &self.ends else {
            return Vec::new();
        };
        let mut out = Vec::new();
        self.collect(ends, clips, 1, 0, ends.size, hi, from, &mut out);
        out.sort_unstable();
        out
    }

    /// Clips whose integer `end()` lies in `[from, to]`, in O(log N) with zero allocations.
    pub fn ends_in(&self, clips: &[Clip], from: u32, to: u32) -> &[usize] {
        if from > to {
            return &[];
        }
        let lo = self.by_end.partition_point(|&i| clips[i].end() < from);
        let hi = self.by_end.partition_point(|&i| clips[i].end() <= to);
        &self.by_end[lo..hi]
    }

    /// Clips whose integer `position` lies in `[from, to]`, in O(log N) with zero allocations.
    pub fn starts_in(&self, clips: &[Clip], from: u32, to: u32) -> &[usize] {
        if from > to {
            return &[];
        }
        let lo = self.order.partition_point(|&i| clips[i].position < from);
        let hi = self.order.partition_point(|&i| clips[i].position <= to);
        &self.order[lo..hi]
    }

    #[allow(clippy::too_many_arguments)]
    fn collect(
        &self,
        ends: &Ends,
        clips: &[Clip],
        node: usize,
        lo: usize,
        hi: usize,
        limit: usize,
        from: u32,
        out: &mut Vec<usize>,
    ) {
        if lo >= limit || ends.max[node] < from {
            return;
        }
        if hi - lo == 1 {
            if let Some(&i) = self.order.get(lo)
                && clips[i].end() >= from
            {
                out.push(i);
            }
            return;
        }
        let mid = (lo + hi) / 2;
        self.collect(ends, clips, node * 2, lo, mid, limit, from, out);
        self.collect(ends, clips, node * 2 + 1, mid, hi, limit, from, out);
    }

    pub fn overlap(&self, i: usize) -> Overlaps {
        self.overlaps.get(i).copied().unwrap_or_default()
    }

    fn audio(&self, c: &Clip) -> bool {
        matches!(c.source, ClipSource::Channel(ch) if !self.automation.contains(&ch))
    }

    /// Summaries of displayed clips. Only the previewed entries need updating
    /// while dragging; the committed arrangement remains indexed.
    pub fn summary(
        &self,
        clips: &[Clip],
        preview: &HashMap<usize, Clip>,
    ) -> (HashSet<u16>, u32, Option<u16>, Option<u16>) {
        if preview.is_empty() {
            return (
                self.audio_counts.keys().copied().collect(),
                self.last_tick,
                self.first_track,
                self.last_track,
            );
        }
        let mut audio = self.audio_counts.clone();
        let mut tracks = self.track_counts.clone();
        let mut last = self
            .by_end
            .iter()
            .rev()
            .find(|&&i| !preview.contains_key(&i))
            .map_or(0, |&i| clips[i].end());
        for (&i, new) in preview {
            let Some(old) = clips.get(i) else { continue };
            if let Some(n) = tracks.get_mut(&old.track) {
                *n -= 1;
                if *n == 0 {
                    tracks.remove(&old.track);
                }
            }
            *tracks.entry(new.track).or_default() += 1;
            if self.audio(old)
                && let Some(n) = audio.get_mut(&old.track)
            {
                *n -= 1;
                if *n == 0 {
                    audio.remove(&old.track);
                }
            }
            if self.audio(new) {
                *audio.entry(new.track).or_default() += 1;
            }
            last = last.max(new.end());
        }
        (
            audio.keys().copied().collect(),
            last,
            tracks.first_key_value().map(|(&k, _)| k),
            tracks.last_key_value().map(|(&k, _)| k),
        )
    }
}

/// Compute the same longest, mutual-overlap candidates as
/// `model::crossfade::overlaps`, without scanning the whole arrangement for
/// each painted clip. Equal starts never overlap. Ties use original order.
fn indexed_overlaps(channels: &[model::Channel], clips: &[Clip]) -> Vec<Overlaps> {
    let mut audio = vec![
        false;
        channels
            .iter()
            .map(|c| usize::from(c.index) + 1)
            .max()
            .unwrap_or(0)
    ];
    for c in channels.iter().filter(|c| c.kind.is_sampler()) {
        audio[usize::from(c.index)] = true;
    }
    let mut order: Vec<usize> = (0..clips.len()).filter(|&i| {
        matches!(clips[i].source, ClipSource::Channel(ch) if audio.get(usize::from(ch)).copied().unwrap_or(false))
    }).collect();
    order.sort_unstable_by_key(|&i| (clips[i].track, clips[i].position, i));
    let mut out = vec![Overlaps::default(); clips.len()];
    let mut first = 0;
    while first < order.len() {
        let track = clips[order[first]].track;
        let count = order[first..].partition_point(|&i| clips[i].track == track);
        let row = &order[first..first + count];
        let ends = Ends::new(row.iter().map(|&i| clips[i].end()));
        let mut previous: BTreeMap<u32, usize> = BTreeMap::new();
        let mut a = 0;
        while a < row.len() {
            let pos = clips[row[a]].position;
            let n = row[a..].partition_point(|&i| clips[i].position == pos);
            // Earlier clips with the greatest end strictly inside this clip
            // make the longest fade-in. The first at each end wins ties.
            for &i in &row[a..a + n] {
                let c = &clips[i];
                if c.end() > c.position
                    && let Some((&end, &j)) = previous
                        .range((Excluded(c.position), Excluded(c.end())))
                        .next_back()
                {
                    out[i].fade_in = Some((j, end - c.position));
                }
                let hi = row.partition_point(|&j| clips[j].position < c.end());
                if let Some(k) = ends.first_after(a + n, hi, c.end()) {
                    let j = row[k];
                    out[i].fade_out = Some((j, c.end() - clips[j].position));
                }
            }
            for &i in &row[a..a + n] {
                previous.entry(clips[i].end()).or_insert(i);
            }
            a += n;
        }
        first += count;
    }
    out
}

/// The overview's pixel spans and its reusable output image.
#[derive(Default)]
pub(crate) struct OverviewCache {
    pub key: Option<OverviewKey>,
    pub spans: Vec<OverviewSpan>,
    pub image: Option<ui::RasterImage>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct OverviewKey {
    pub revision: u64,
    pub geometry: [u32; 10],
    pub fallback: ui::Color,
}

#[derive(Clone, Copy)]
pub(crate) struct OverviewSpan {
    pub rect: [i32; 4],
    pub color: ui::Color,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> model::Project {
        let mut p = crate::projects::test_project();
        p.channels[0].kind = model::ChannelKind::AudioClip;
        p.channels[1].kind = model::ChannelKind::Sampler;
        p.channels[2].kind = model::ChannelKind::Automation;
        p.channels[3].kind = model::ChannelKind::Plugin;
        p.auto_crossfades = Some(true);
        p
    }

    fn varied_clips(mut seed: u32, count: usize) -> Vec<Clip> {
        let mut rand = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed
        };
        (0..count)
            .map(|_| {
                let pos = rand() % 80;
                let len = rand() % 45;
                let track = (rand() % 5) as u16;
                let source = match rand() % 6 {
                    0..=3 => ClipSource::Channel((rand() % 5) as u16),
                    _ => ClipSource::Pattern(1),
                };
                Clip::new(pos, len, track, source)
            })
            .collect()
    }

    #[test]
    fn indexed_overlaps_match_the_model_with_unsorted_nested_and_tied_clips() {
        let p = project();
        for seed in 0..12 {
            let clips = varied_clips(seed, 300);
            let indexed = indexed_overlaps(&p.channels, &clips);
            assert_eq!(
                indexed,
                model::crossfade::overlaps(&p.channels, &clips),
                "seed {seed}"
            );
            for (i, &overlap) in indexed.iter().enumerate() {
                assert_eq!(
                    overlap,
                    model::crossfade::overlaps_of(&p.channels, &clips, i),
                    "seed {seed}, clip {i}"
                );
            }
        }
    }

    #[test]
    fn candidates_and_drag_summaries_match_a_full_scan() {
        let mut app = crate::app::App::new(None);
        app.state.session.project = crate::locked::Locked::new(project());
        let clips = varied_clips(79, 500);
        super::super::arr_mut(&mut app.state.session).clips = clips.clone();
        let mut index = RenderIndex::default();
        index.ensure(&app.state.session);
        for from in (0..130).step_by(3) {
            let to = from + 9;
            let expected: Vec<_> = clips
                .iter()
                .enumerate()
                .filter(|(_, c)| c.position <= to && c.end() >= from)
                .map(|(i, _)| i)
                .collect();
            assert_eq!(index.candidates(&clips, from, to), expected);
        }
        let mut preview = HashMap::new();
        for i in (0..clips.len()).step_by(13) {
            let mut c = clips[i];
            c.position += 200;
            c.track = 20 + (i % 3) as u16;
            c.source = if i % 2 == 0 {
                ClipSource::Channel(0)
            } else {
                ClipSource::Pattern(1)
            };
            preview.insert(i, c);
        }
        let displayed: Vec<_> = clips
            .iter()
            .enumerate()
            .map(|(i, c)| *preview.get(&i).unwrap_or(c))
            .collect();
        let (audio, last, top, bottom) = index.summary(&clips, &preview);
        let expected_audio = displayed
            .iter()
            .filter(|c| matches!(c.source, ClipSource::Channel(ch) if ch != 2))
            .map(|c| c.track)
            .collect();
        assert_eq!(audio, expected_audio);
        assert_eq!(last, displayed.iter().map(Clip::end).max().unwrap());
        assert_eq!(top, displayed.iter().map(|c| c.track).min());
        assert_eq!(bottom, displayed.iter().map(|c| c.track).max());
    }

    #[test]
    fn index_follows_real_edit_undo_redo_and_project_replacement() {
        let mut app = crate::app::App::new(None);
        app.state.session.project = crate::locked::Locked::new(project());
        super::super::arr_mut(&mut app.state.session).clips =
            vec![Clip::new(10, 20, 0, ClipSource::Channel(0))];
        let mut index = RenderIndex::default();
        let last = |index: &mut RenderIndex, s: &Session| {
            index.ensure(s);
            index.summary(super::super::clips(s), &HashMap::new()).1
        };
        assert_eq!(last(&mut index, &app.state.session), 30);
        super::super::arr_edit(&mut app.state, "Move test clip", |s| {
            super::super::arr_mut(&mut s.session).clips[0].position = 100;
        });
        assert_eq!(last(&mut index, &app.state.session), 120);
        assert!(crate::history::undo_in(&mut app.state.session).is_some());
        assert_eq!(last(&mut index, &app.state.session), 30);
        assert!(crate::history::redo_in(&mut app.state.session).is_some());
        assert_eq!(last(&mut index, &app.state.session), 120);
        app.state.session.project = crate::locked::Locked::new(project());
        assert_eq!(last(&mut index, &app.state.session), 0);
    }
}

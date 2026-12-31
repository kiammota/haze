// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Keeps sampler reverse buffers synchronized with the project's clips.

use model::{ClipSource, Project};

/// The rack rows (channel indexes into `project.channels`) whose clips, in any arrangement, include a reversed one.
pub fn rows_with_reversed(project: &Project) -> Vec<usize> {
    let mut chans: Vec<u16> = project
        .arrangements
        .iter()
        .flat_map(|a| a.clips.iter())
        .filter(|c| c.reversed())
        .filter_map(|c| match c.source {
            ClipSource::Channel(ch) => Some(ch),
            _ => None,
        })
        .collect();
    chans.sort_unstable();
    chans.dedup();
    project
        .channels
        .iter()
        .enumerate()
        .filter(|(_, c)| c.kind.is_sampler() && chans.binary_search(&c.index).is_ok())
        .map(|(r, _)| r)
        .collect()
}

/// Turns on "Keep a reversed copy" (a hidden parameter) in the Haze Sampler of every channel with a reversed clip,
/// and off again in those without one while the song is stopped (a voice still playing the copy is not cut; the copy
/// costs memory). A new instance starts without it.
pub fn sync(ses: &crate::session::Session) {
    let want = rows_with_reversed(&ses.project);
    let stopped = !ses.transport.playing();
    for (&row, h) in &ses.plugins.hosted {
        let sampler = ses
            .project
            .channels
            .get(row)
            .is_some_and(|c| c.kind.is_sampler())
            && h.name == crate::plugins::HAZE_SAMPLER;
        let need = want.contains(&row);
        if !sampler || !(need || stopped) {
            continue;
        }
        let on = ses
            .plugins
            .param_infos(row)
            .into_iter()
            .find(|i| i.name == haze_sampler::params::REVERSED_COPY)
            .and_then(|i| ses.plugins.param_value(row, i.id))
            .map(|v| v > 0.5);
        if on.is_some_and(|on| on != need) {
            ses.plugins.set_param_named(
                row,
                haze_sampler::params::REVERSED_COPY,
                if need { 1.0 } else { 0.0 },
            );
        }
    }
}

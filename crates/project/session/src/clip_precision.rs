// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Fractional audio clip positions in a Haze project. FLP's playlist records use whole ticks.

use flp::{lemon, Event, Value};
use model::Project;

use crate::haze_state::{start, Reader};

pub const FEATURE: &str = "Fractional audio clip positions";

pub fn used(project: &Project) -> bool {
    project
        .arrangements
        .iter()
        .flat_map(|a| &a.clips)
        .any(|c| c.subticks != [0; 2])
}

/// The arrangement, file-order clip id and start/end fractions for each nonintegral clip.
pub fn event(project: &Project) -> Event {
    let mut entries = Vec::new();
    for (a, arr) in project.arrangements.iter().enumerate() {
        for (i, id) in flp::project::clip_file_order(&arr.clips) {
            let [start, end] = arr.clips[i].subticks;
            if [start, end] != [0; 2] {
                entries.push((a as u16, id, start, end));
            }
        }
    }
    let mut bytes = start(entries.len());
    for (arr, id, first, last) in entries {
        bytes.extend_from_slice(&arr.to_le_bytes());
        bytes.extend_from_slice(&id.to_le_bytes());
        bytes.extend_from_slice(&first.to_le_bytes());
        bytes.extend_from_slice(&last.to_le_bytes());
    }
    Event::new(lemon::CLIP_SUBTICKS, Value::var(bytes))
}

pub fn read(project: &mut Project, data: &[u8]) {
    let mut r = Reader(data);
    for _ in 0..r.u32().unwrap_or(0) {
        let (Some(a), Some(id), Some(first), Some(last)) = (r.u16(), r.u32(), r.u16(), r.u16())
        else {
            break;
        };
        if let Some(clip) = project
            .arrangements
            .get_mut(usize::from(a))
            .and_then(|a| a.clips.iter_mut().find(|c| c.id() == id))
        {
            // Invalid external data cannot describe an end before the start.
            if clip.length > 1 || (clip.length == 1 && last >= first) {
                clip.subticks = [first, last];
            }
        }
    }
}

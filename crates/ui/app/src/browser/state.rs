// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

/// A browser sample preview while it sounds (spec §7b): the file, when it started and how long it plays.
#[derive(Debug, Clone, PartialEq)]
pub struct Play {
    pub path: String,
    pub since: std::time::Instant,
    /// Seconds it sounds: the file's length, at most the cut-off.
    pub secs: f32,
    /// The file's length in seconds (the waveform's width).
    pub file_secs: f32,
    /// An explicit Play continues to the end of the file.
    pub full: bool,
    /// Smoothed peak and the last time it was updated.
    pub level: f32,
    pub level_at: std::time::Instant,
}

impl Play {
    pub(super) fn update_level(&mut self, now: std::time::Instant, peak: f32) {
        let dt = now.saturating_duration_since(self.level_at).as_secs_f32();
        self.level = ui::kit::signal_light(self.level, peak, dt);
        self.level_at = now;
    }

    /// Whether this browser row names the auditioned sample.
    pub fn is_sample(&self, path: &str) -> bool {
        self.path == path
    }

    /// Seconds played at `now`, while it still sounds.
    pub fn at(&self, now: std::time::Instant) -> Option<f32> {
        let t = now.saturating_duration_since(self.since).as_secs_f32();
        (t < self.secs).then_some(t)
    }
}

/// A favorite file (spec §10): its path (or a factory preset's) and the label its row had when it was starred.
#[derive(Debug, Clone, PartialEq)]
pub struct Fav {
    pub path: String,
    pub label: String,
}

/// Keys of the rows that start opened (the project tab shows Patterns, like the screenshot).
pub fn default_open() -> std::collections::HashSet<String> {
    [
        "1:Current project",
        "1:Current project/Patterns",
        "2:Plugin library",
    ]
    .iter()
    .map(|k| k.to_string())
    .collect()
}

/// A hovered row whose label does not fit scrolls it slowly to its end and back (spec §9): the row, when the hover
/// began, the label's rect, how much of the label is cut and the offset last painted.
#[derive(Debug, Clone, PartialEq)]
pub struct Marquee {
    pub key: String,
    pub since: std::time::Instant,
    pub rect: ui::Rect,
    pub over: f32,
    pub off: f32,
}

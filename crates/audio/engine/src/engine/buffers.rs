// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::Engine;

#[derive(Default)]
pub(super) struct TrackCapture {
    tracks: Option<Vec<Vec<f32>>>,
}

impl TrackCapture {
    fn set(&mut self, enabled: bool, tracks: usize) {
        self.tracks = enabled.then(|| vec![Vec::new(); tracks]);
    }

    pub(super) fn as_deref_mut(&mut self) -> Option<&mut [Vec<f32>]> {
        self.tracks.as_deref_mut()
    }

    fn take(&mut self, frames: usize) -> Vec<Vec<f32>> {
        self.tracks
            .as_mut()
            .map(|tracks| {
                tracks
                    .iter_mut()
                    .map(|track| track.drain(..frames.min(track.len())).collect())
                    .collect()
            })
            .unwrap_or_default()
    }
}

impl Engine {
    /// Keeps every mixer track's post-fader output (before its sends) from now on: `take_track_audio` hands it over.
    pub fn set_track_capture(&mut self, on: bool) {
        self.capture.set(on, self.tracks.len());
        self.pdc.taken = self.pdc.handed;
    }

    /// The tracks' output kept since `set_track_capture` (interleaved L/R per track, master first), emptied: as much of
    /// each as has been handed out of the song since. With delay compensation each track skipped its own lateness at
    /// the start (a track less late than the song is ahead by the difference: what it has beyond is kept for the next
    /// call).
    pub fn take_track_audio(&mut self) -> Vec<Vec<f32>> {
        let frames = 2 * (self.pdc.handed - self.pdc.taken) as usize;
        self.pdc.taken = self.pdc.handed;
        self.capture.take(frames)
    }
}

// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::{load, load_window};

/// Seeking to a PCM packet boundary must preserve the exact requested frames.
#[test]
fn pcm_windows_match_the_full_decode_at_packet_and_file_boundaries() {
    let path = std::env::temp_dir().join(format!("haze-pcm-window-{}.wav", std::process::id()));
    for frames in [65_536, 65_537] {
        compare_windows(&path, frames);
    }
    std::fs::remove_file(&path).unwrap();
}

fn compare_windows(path: &std::path::Path, frames: usize) {
    let samples: Vec<f32> = (0..frames)
        .flat_map(|i| {
            let left = ((i * 17) % 101) as f32 / 128.0 - 0.4;
            let right = ((i * 29) % 97) as f32 / 128.0 - 0.3;
            [left, right]
        })
        .collect();
    crate::wav::write_f32_stereo(&mut std::fs::File::create(path).unwrap(), 48_000, &samples)
        .unwrap();
    let full = load(path).expect("full PCM decode");
    let windows: Vec<_> = [0, 1, 1023, 8191, 16_384, frames - 3, frames, frames + 5]
        .into_iter()
        .flat_map(|start| [0, 137].map(|length| (start, length, load_window(path, start, length))))
        .collect();
    for (start, length, window) in windows {
        let window = window.unwrap_or_else(|error| panic!("window at {start}: {error}"));
        let first = start.min(full.frames());
        let end = first.saturating_add(length).min(full.frames());
        assert_eq!(window.rate, full.rate);
        assert_eq!(window.left, full.left[first..end], "left at {start}");
        assert_eq!(window.right, full.right[first..end], "right at {start}");
    }
}

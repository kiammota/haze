// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::Engine;

/// The audio device's inputs as they arrive, for the mixer tracks that monitor one (spec: audio/track-io.md §2.2).
pub trait DeviceInput: Send {
    /// Inputs the device has open.
    fn channels(&self) -> usize;
    /// The next `out.len() / channels` frames of every input, interleaved; what has not arrived is silence.
    fn read(&mut self, out: &mut [f32]);
}

/// A stream's device: its inputs, and its output pairs, which the master and the tracks' direct outputs play on. With
/// it the engine hands out `2 × pairs` interleaved channels instead of the master (`Engine::set_device`).
pub(super) struct DeviceIo {
    pub(super) input: Option<Box<dyn DeviceInput>>,
    pub(super) pairs: usize,
    /// This tick's inputs (interleaved), and what the tracks send to the pairs directly.
    pub(super) inputs: Vec<f32>,
    pub(super) direct: Vec<f32>,
}

/// Input number `n` of a device with `channels` inputs as (left, right) channels: the stereo pairs first, then each
/// input alone, heard on both sides (spec: audio/track-io.md §2.1).
pub fn input_channels(n: i32, channels: usize) -> Option<(usize, usize)> {
    let n = usize::try_from(n).ok()?;
    let pairs = channels / 2;
    if n < pairs {
        Some((2 * n, 2 * n + 1))
    } else {
        (n - pairs < channels).then_some((n - pairs, n - pairs))
    }
}

impl Engine {
    /// Plays on a device with `pairs` stereo output pairs (at least one) and, for the tracks that monitor one, its
    /// inputs: from then on a tick hands out `2 × pairs` interleaved channels, the master on its output pair and each
    /// track's direct output added to its own (spec: audio/track-io.md §2.2). Set before the first tick.
    pub fn set_device(&mut self, pairs: usize, input: Option<Box<dyn DeviceInput>>) {
        let pairs = pairs.max(1);
        let outputs = self.max_frames.saturating_mul(2).saturating_mul(pairs);
        let inputs = self
            .max_frames
            .saturating_mul(input.as_ref().map_or(0, |i| i.channels()));
        self.out.reserve(outputs.saturating_sub(self.out.len()));
        self.io = Some(DeviceIo {
            input,
            pairs,
            inputs: Vec::with_capacity(inputs),
            direct: Vec::with_capacity(outputs),
        });
    }

    /// Samples in a frame of what the engine hands out: 2, or 2 × the device's output pairs (`set_device`).
    pub fn width(&self) -> usize {
        self.io.as_ref().map_or(2, |io| 2 * io.pairs)
    }
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The channel's volume and pan from Haze, as a Lemon instrument's SysEx message: the instrument works them
//! into its voices' final levels. Another host sends none, so its levels act on the output.
// spec: plugins/host-link.md "Channel levels"

use nih_plug::prelude::SysExMessage;

/// The channel's volume and pan (`hostlink::levels`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Levels(pub f32, pub f32);

impl SysExMessage for Levels {
    type Buffer = [u8; hostlink::levels::LEN];

    fn from_buffer(buffer: &[u8]) -> Option<Self> {
        hostlink::levels::decode(buffer).map(|(volume, pan)| Levels(volume, pan))
    }

    fn to_buffer(self) -> (Self::Buffer, usize) {
        (
            hostlink::levels::encode(self.0, self.1),
            hostlink::levels::LEN,
        )
    }
}

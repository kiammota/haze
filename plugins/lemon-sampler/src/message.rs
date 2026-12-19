// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use nih_plug::prelude::SysExMessage;

const MAX: usize = 520;
const HEADER: [u8; 4] = [0xF0, 0x7D, b'S', 1];

/// Messages sent by the host to a sampler during processing.
#[derive(Debug, Clone, Copy, PartialEq)]
#[expect(
    clippy::large_enum_variant,
    reason = "SysEx messages must remain inline and allocation-free on the audio thread"
)]
pub enum SamplerMessage {
    Levels(f32, f32),
    FileSettings([u8; MAX], usize),
}

/// Encode the sampler's persisted file settings as a MIDI SysEx message.
pub fn file_settings_message(settings: &str) -> Option<Vec<u8>> {
    let bytes = settings.as_bytes();
    if bytes.len() + HEADER.len() + 1 > MAX || bytes.iter().any(|&b| b > 0x7F) {
        return None;
    }
    Some([HEADER.as_slice(), bytes, &[0xF7]].concat())
}

impl SysExMessage for SamplerMessage {
    type Buffer = [u8; MAX];

    fn from_buffer(buffer: &[u8]) -> Option<Self> {
        if let Some((volume, pan)) = hostlink::levels::decode(buffer) {
            return Some(Self::Levels(volume, pan));
        }
        if buffer.len() < 5
            || buffer.len() > MAX
            || !buffer.starts_with(&HEADER)
            || buffer.last() != Some(&0xF7)
            || buffer[4..buffer.len() - 1].iter().any(|&b| b > 0x7F)
        {
            return None;
        }
        let mut bytes = [0; MAX];
        bytes[..buffer.len()].copy_from_slice(buffer);
        Some(Self::FileSettings(bytes, buffer.len()))
    }

    fn to_buffer(self) -> (Self::Buffer, usize) {
        let mut out = [0; MAX];
        match self {
            Self::Levels(volume, pan) => {
                let levels = hostlink::levels::encode(volume, pan);
                out[..levels.len()].copy_from_slice(&levels);
                (out, levels.len())
            }
            Self::FileSettings(bytes, len) => (bytes, len),
        }
    }
}

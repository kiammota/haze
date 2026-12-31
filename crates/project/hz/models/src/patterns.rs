// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::*;

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Pattern {
    /// The pattern's stable identity ([`Id`]).
    pub id: Id,
    /// 1-based.
    pub number: u16,
    pub name: Option<String>,
    /// `None` = default color.
    pub color: Option<Rgb>,
    /// Sorted by position.
    pub notes: Vec<Note>,
    /// Channel control points drawn in the piano roll's event panel, ordered by position
    /// (spec: flp/events/patterns.md, "Control points").
    pub controls: Vec<ControlPoint>,
    /// Length set in the channel rack's pattern length box, in ticks; `None` = Auto (whole bars past the last
    /// note). Stored as metadata event 164 plus a "Length" marker (spec: flp/events/patterns.md).
    pub length: Option<u32>,
    /// Per-channel loop points `(channel, value)` in channel order (events 160/161 after the notes), as FL 24.1.1 writes
    /// them: a length in steps, 0 = no loop, or [`Pattern::LOOP_STEP`], [`Pattern::LOOP_BEAT`], [`Pattern::LOOP_BAR`]
    /// (Advanced looping's units; Bar is also what "Loop all channels" writes for a channel that loops).
    pub loops: Vec<(u16, u32)>,
    /// Loop mode on, with its type: event 162 after event 26 = 1 in the metadata block, 1 = Loop step channels, 2 = Loop
    /// all channels, 3 = Advanced looping. FL 24.1.1 writes them while loop mode is on (spec: flp/events/patterns.md
    /// "Loop settings on FL 24.1.1"; what FL 26 writes is REQUESTS #15). `None` = loop mode off.
    pub loop_mode: Option<u32>,
    /// The pattern's own time markers (piano-roll Alt+T markers, time signatures, kinds kept as read), sorted by
    /// position; the "Length" marker is not among them (it follows `length`). Metadata marker groups (spec:
    /// flp/events/patterns.md, metadata block).
    pub markers: Vec<TimeMarker>,
}

impl Pattern {
    /// Loop points of [`Pattern::loops`]: Advanced looping's Step, Beat and Bar (−1, −2, −3).
    pub const LOOP_STEP: u32 = 0xFFFF_FFFF;
    pub const LOOP_BEAT: u32 = 0xFFFF_FFFE;
    pub const LOOP_BAR: u32 = 0xFFFF_FFFD;
    /// What "Loop all channels" writes for a channel that loops: Bar.
    pub const LOOP_FOLLOW: u32 = Self::LOOP_BAR;
}

/// One point of a pattern's channel control lane (event 223 record). `kind` is
/// `channel << 16 | parameter`; only [`ControlPoint::VOLUME`], [`ControlPoint::PAN`] and
/// [`ControlPoint::PITCH`] are edited, other targets are kept as read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ControlPoint {
    pub position: u32,
    #[serde(with = "target::wire")]
    pub kind: u32,
    /// Volume and pan 0..=12800 (pan centre 6400); pitch in signed cents.
    pub value: i32,
    /// Who it is: given by the session (`session::control::ids`), not saved; `==` ignores it.
    pub id: Id,
}

impl ControlPoint {
    pub const VOLUME: u16 = 0;
    pub const PAN: u16 = 1;
    pub const PITCH: u16 = 4;

    pub fn new(position: u32, channel: u16, param: u16, value: i32) -> Self {
        ControlPoint {
            position,
            kind: u32::from(channel) << 16 | u32::from(param),
            value,
            id: Id::NONE,
        }
    }

    pub fn channel(&self) -> u16 {
        (self.kind >> 16) as u16
    }

    pub fn param(&self) -> u16 {
        self.kind as u16
    }

    /// The point at timebase `to` instead of `from` ([`Project::set_ppq`]).
    pub fn rescale(&mut self, from: u16, to: u16) {
        self.position = rescale_tick(self.position, from, to);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Note {
    pub position: u32,
    /// 0 for a plain step.
    pub length: u32,
    pub channel: u16,
    /// MIDI-style key; 60 = C5.
    pub key: u16,
    /// 120 = centered.
    pub fine_pitch: u8,
    pub release: u8,
    /// 64 = centered.
    pub pan: u8,
    pub velocity: u8,
    pub mod_x: u8,
    pub mod_y: u8,
    /// Record flags (patterns.md: 0x4000 always, 0x0008 = slide); kept as read.
    pub flags: u16,
    /// Byte 19: colour group in the low nibble, `MUTED` bit; other bits kept as read.
    pub group: u8,
    /// Unknown record bytes 14–15, kept as read.
    pub unk14: u16,
    /// Note repeat index 0..=14 (byte 17; 0 = off; spec: flp/events/patterns.md).
    pub repeat: u8,
    /// Who it is: given by the session (`session::control::ids`), not saved; `==` ignores it.
    pub id: Id,
}

impl Note {
    /// Byte-19 bit of a muted note (spec: flp/events/patterns.md, note flags).
    pub const MUTED: u8 = 0x20;

    pub fn muted(&self) -> bool {
        self.group & Self::MUTED != 0
    }

    /// Flag of a slide note (spec: flp/events/patterns.md, note flags).
    pub const SLIDE: u16 = 0x0008;

    /// A slide note: it makes no sound and glides the channel's sounding voices (spec: audio/song-structure.md
    /// "Slide notes").
    pub fn slide(&self) -> bool {
        self.flags & Self::SLIDE != 0
    }

    /// The note's colour group, 0..=15 (the low nibble of byte 19).
    pub fn colour(&self) -> u8 {
        self.group & 0x0F
    }

    /// Byte-19 value of a note's own portamento switch (spec: audio/note-rules.md, "A note's own portamento switch").
    pub const PORTA: u8 = 0x10;

    /// The note's own portamento switch: it inverts the channel's portamento for this note (spec: as above).
    pub fn porta(&self) -> bool {
        self.group & Self::PORTA != 0
    }

    pub fn set_slide(&mut self, on: bool) {
        if on {
            self.flags |= Self::SLIDE;
        } else {
            self.flags &= !Self::SLIDE;
        }
    }

    pub fn set_porta(&mut self, on: bool) {
        if on {
            self.group |= Self::PORTA;
        } else {
            self.group &= !Self::PORTA;
        }
    }

    /// Highest repeat index (spec: flp/events/patterns.md, note repeat table).
    pub const MAX_REPEAT: u8 = 14;

    /// Spacing of the repeat in ticks at `ppq`, `None` when the note doesn't repeat. The table is the
    /// interval of each repeat name at PPQ 96 (derived from the names; the audible spacing is unverified).
    pub fn repeat_ticks(&self, ppq: u16) -> Option<u32> {
        const AT_96: [u32; 15] = [0, 96, 72, 64, 48, 36, 32, 24, 18, 16, 12, 9, 8, 6, 4];
        let base = *AT_96.get(usize::from(self.repeat))?;
        (base > 0).then(|| (base * u32::from(ppq) / 96).max(1))
    }

    pub fn set_muted(&mut self, on: bool) {
        if on {
            self.group |= Self::MUTED;
        } else {
            self.group &= !Self::MUTED;
        }
    }

    /// The note at timebase `to` instead of `from` ([`Project::set_ppq`]): position and length.
    pub fn rescale(&mut self, from: u16, to: u16) {
        self.position = rescale_tick(self.position, from, to);
        self.length = rescale_length(self.length, from, to);
    }

    /// A step-sequencer step with default parameters.
    pub fn step(channel: u16, position: u32) -> Self {
        Note {
            id: Id::NONE,
            position,
            length: 0,
            channel,
            key: 60,
            fine_pitch: 120,
            release: 64,
            pan: 64,
            velocity: 100,
            mod_x: 128,
            mod_y: 128,
            flags: 0x4000,
            group: 0,
            unk14: 0,
            repeat: 0,
        }
    }
}

// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

/// A stable identity for a channel, pattern, mixer track, arrangement, playlist clip or mixer slot's plugin: it stays
/// with the thing through moves, renumbering and the deletion of others, so commands can name it (the control plane,
/// `app`'s `control`). [`Id::NONE`] until the app assigns one; project files don't store ids, so an opened project
/// gets new ones.
///
/// An id is who a thing is, not what it holds: two things compare equal whatever their ids (`==` on a project, a
/// channel, a clip compares their contents, as it did before ids). Compare ids by their numbers (`id.0`).
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub struct Id(pub u32);

impl Id {
    /// Not assigned yet.
    pub const NONE: Id = Id(0);

    pub fn is_none(self) -> bool {
        self.0 == 0
    }
}

impl PartialEq for Id {
    fn eq(&self, _: &Id) -> bool {
        true
    }
}

impl Eq for Id {}

/// An RGB color.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Rgb { r, g, b }
    }

    /// FL's channel colour convention raises each component to at least 0x14.
    pub const fn for_channel(self) -> Rgb {
        const MIN: u8 = 0x14;
        Rgb {
            r: if self.r < MIN { MIN } else { self.r },
            g: if self.g < MIN { MIN } else { self.g },
            b: if self.b < MIN { MIN } else { self.b },
        }
    }
}

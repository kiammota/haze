// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Versioned Haze application settings stored alongside the musical model.

use serde::{Deserialize, Serialize};

/// A setting owned by a Haze component. Unknown keys survive a save.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Setting {
    pub id: u8,
    pub value: Vec<u8>,
}

impl Setting {
    pub fn new(id: u8, value: impl Into<Vec<u8>>) -> Self {
        Self {
            id,
            value: value.into(),
        }
    }

    pub fn data(&self) -> Option<&[u8]> {
        Some(&self.value)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    pub entries: Vec<Setting>,
}

impl Settings {
    pub fn data(&self, id: u8) -> Option<Vec<u8>> {
        self.entries
            .iter()
            .rev()
            .find(|entry| entry.id == id)
            .map(|entry| entry.value.clone())
    }

    /// Replace updated keys while retaining settings owned by newer Haze versions.
    pub fn updated(&self, updates: Vec<Setting>) -> Self {
        let mut entries = self.entries.clone();
        entries.retain(|entry| !updates.iter().any(|update| update.id == entry.id));
        entries.extend(updates);
        Self { entries }
    }
}

/// Stable keys in the native settings section.
pub mod keys {
    pub const SAVED_BY: u8 = 192;
    pub const ICONS: u8 = 193;
    pub const SLOT_NAMES: u8 = 194;
    pub const SLOT_COLORS: u8 = 195;
    pub const PERFORMANCE: u8 = 196;
    pub const MIXER: u8 = 197;
    pub const SCALING: u8 = 198;
    pub const CHANNEL_CHECKS: u8 = 199;
    pub const KEY_FOCUS: u8 = 200;
    pub const TRACK_LOCKS: u8 = 201;
    pub const NOTE_LOCKS: u8 = 202;
    pub const FEATURES: u8 = 203;
    pub const TRACK_OPACITY: u8 = 206;
    pub const MIXER_SLOTS: u8 = 208;
}

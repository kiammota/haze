// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;
use crate::playlist::PlDrag;

impl App {
    /// Restore the selection from before the gesture when Escape cancels a box.
    pub(super) fn cancel_timeline_selection(&mut self) -> bool {
        match self.drag.clone() {
            Some(Drag::Marquee { original, .. }) => {
                let s = &mut self.state;
                if let Some(channel) = piano::channel(s) {
                    s.piano.select(s.pattern(), channel, original);
                }
                s.piano.overlay = None;
                self.damage_piano();
            }
            Some(Drag::Pl(PlDrag::Marquee { original, .. })) => {
                self.state.playlist.sel = original;
                self.state.playlist.overlay = None;
                self.damage_win(Win::Playlist);
            }
            _ => return false,
        }
        self.drag = None;
        self.pressed = None;
        true
    }
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl State {
    pub fn shown(&self, w: Win) -> bool {
        self.z.contains(&w)
    }

    /// The maximized window in front (the one filling the workspace), if any.
    pub fn docked(&self) -> Option<Win> {
        self.z.iter().rev().copied().find(|&w| self.is_max(w))
    }

    /// Show `w` and bring it to the front.
    pub fn raise(&mut self, w: Win) {
        self.keyboard_follows_pointer = false;
        if self.dock_manages(w) {
            if self.dock_zoom.is_some_and(|zoom| zoom != w) {
                self.dock_zoom = None;
            }
            self.dock.activate(w);
        }
        if w.can_detach()
            && !self.shown(w)
            && WindowManagement::configured() == WindowManagement::Native
        {
            self.detach_window(w);
        }
        self.z.retain(|&o| o != w);
        self.z.push(w);
        // Keep an anchored plugin palette visually attached above its summoning window.
        if w != Win::PluginPalette
            && self.palette.anchor_win == Some(w)
            && self.shown(Win::PluginPalette)
        {
            self.z.retain(|&o| o != Win::PluginPalette);
            self.z.push(Win::PluginPalette);
        }
        self.no_focus = false;
    }

    pub fn hide(&mut self, w: Win) {
        if self.dock_zoom == Some(w) {
            self.dock_zoom = None;
        }
        if self.pointer_focus == Some(crate::focus::PointerFocus::Window(w)) {
            self.keyboard_follows_pointer = false;
        }
        self.z.retain(|&o| o != w);
        if w == Win::PluginPalette {
            self.palette.anchor_win = None;
        } else if self.palette.anchor_win == Some(w) {
            self.z.retain(|&o| o != Win::PluginPalette);
            self.palette.anchor_win = None;
        }
    }
}

// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl State {
    /// Windows painted into the main surface, in stacking order. Windows behind a
    /// maximized window and windows on native surfaces are omitted.
    pub fn internal_windows(&self) -> impl Iterator<Item = (usize, Win)> + '_ {
        let zoom = self.dock_zoom.filter(|&w| self.dock_visible(w));
        let first = self.z.iter().rposition(|&w| self.is_max(w)).unwrap_or(0);
        let panels = if let Some(win) = zoom {
            vec![crate::dock::Panel {
                win,
                rect: self.dock_workspace(),
            }]
        } else if self.docked().is_none() {
            self.dock.geometry(self).panels
        } else {
            Vec::new()
        };
        let docked = panels.into_iter().map(|panel| {
            (
                self.z.iter().position(|&w| w == panel.win).unwrap_or(0),
                panel.win,
            )
        });
        let floating = self
            .z
            .iter()
            .copied()
            .enumerate()
            .skip(first)
            .filter(move |&(_, w)| {
                zoom.is_none()
                    && !self.is_detached(w)
                    && !self.dock_manages(w)
                    && (w != Win::Browser || (self.browser_shown() && !self.browser_legacy()))
            });
        docked.chain(floating)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compositor_orders_visible_windows_and_excludes_native_surfaces() {
        let mut app = App::new(None);
        let s = &mut app.state;
        s.z = vec![Win::Playlist, Win::Mixer, Win::PianoRoll, Win::ChannelRack];
        s.wins[1].maxed = true;
        s.wins[1].mini = false;
        s.detached.push((Win::PianoRoll, (600.0, 400.0)));
        assert_eq!(
            s.internal_windows().collect::<Vec<_>>(),
            vec![(1, Win::Mixer), (3, Win::ChannelRack)]
        );
        s.raise(Win::Mixer);
        assert_eq!(
            s.internal_windows().collect::<Vec<_>>(),
            vec![(3, Win::Mixer)]
        );
    }
}

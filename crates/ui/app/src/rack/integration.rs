// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// What follows a pattern switch. Run on every tick and before each frame (`App::follow_settings`), so every way of
/// switching pattern counts (numpad - / +, the pattern picker and box, a new pattern, the playlist...); a new or opened
/// project is not a switch. Two General ▸ Miscellaneous checks (spec: ui/settings-choices.md "Miscellaneous"):
/// - "Auto-collapse empty channels": the channels with notes or steps in the new pattern are unzipped and every other one
///   is zipped; a pattern without any unzips every channel. Zipping by hand works as ever between switches.
/// - "Select first channel with notes when the pattern changes": the lowest-numbered channel with notes or steps in
///   the new pattern becomes the only selected channel and the focused one; a pattern without any (also one just made
///   with "+") leaves the selection alone.
impl App {
    pub fn pattern_tick(&mut self) {
        let now = self.state.pattern();
        let seen = self.state.rack.pattern_seen.replace(now);
        if seen.is_none_or(|p| p == now) {
            return;
        }
        // Per rack row: the channel has notes or steps in the new pattern.
        let s = &self.state;
        let used: Vec<bool> = match s.session.project.pattern(now) {
            Some(p) => s
                .session
                .project
                .channels
                .iter()
                .map(|c| p.notes.iter().any(|n| n.channel == c.index))
                .collect(),
            None => vec![false; s.session.project.channels.len()],
        };
        if crate::prefs::check(&crate::prefs::AUTO_ZIP_EMPTY) {
            let s = &mut self.state;
            let zipped: BTreeSet<usize> = used
                .iter()
                .enumerate()
                .filter(|&(_, &u)| !u)
                .map(|(r, _)| r)
                .collect();
            zip_rows(
                s,
                &if zipped.len() == used.len() {
                    BTreeSet::new()
                } else {
                    zipped
                },
            );
            autosize(s);
            self.invalidate();
        }
        if crate::prefs::check(&crate::prefs::SELECT_FIRST_CHANNEL)
            && let Some(r) = used.iter().position(|&u| u)
        {
            self.state.rack.select_only(r);
            self.focus_channel(r);
            self.invalidate();
        }
    }
}

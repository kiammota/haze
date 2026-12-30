// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Tracks and their previous enable states before a solo.
pub type SoloSnapshot = (Vec<u32>, Vec<(u32, bool)>);

/// Mixer state that is not project data.
pub struct MixerUi {
    pub find: String,
    pub find_cursor: usize,
    pub find_anchor: Option<usize>,
    pub finding: bool,
    pub find_view: crate::line_edit::SearchView,
    /// Selected tracks besides the current one (Ctrl+click, §2).
    pub sel: Vec<u16>,
    pub layout: u8,
    /// Meter state per track (`meters::Meter`), fed by `feed_meters`.
    pub meters: Vec<crate::meters::Meter>,
    /// Activity lights follow raw post-fader peaks independently of meter ballistics.
    pub activity: crate::activity::Levels,
    /// Meter ballistics and look.
    pub meter_cfg: crate::meters::Settings,
    /// When the meters last advanced.
    pub meter_at: Option<std::time::Instant>,
    /// The last solo: the tracks it kept on and the states (track, enabled) from before the first solo, put back by
    /// unsolo when "Restore previous state after solo" is on. By track id: a track keeps them when it moves.
    pub solo: Option<SoloSnapshot>,
    /// Track IDs explicitly soloed, excluding their routing destinations.
    pub solo_targets: Vec<u32>,
    /// Whether the current solo was invoked with Alt.
    pub solo_alt: bool,
    /// Whether the current solo temporarily controls locked tracks as well.
    pub solo_routing: bool,
    /// The track and effect slot the wheel last moved, and where the mouse was then (`slot_wheel`).
    pub wheel_grab: Option<(u16, u8, (f32, f32))>,
    /// View ▸ Waveforms: signed post-fader, post-mute envelopes, newest last.
    pub waveforms: bool,
    pub waves: Vec<std::collections::VecDeque<[f32; 2]>>,
    pub wave_ends: std::collections::VecDeque<u64>,
    pub wave_cursor: f64,
    pub wave_rate: u32,
    pub wave_at: Option<std::time::Instant>,
    pub wave_playing: bool,
    pub wave_last_signal: Option<u64>,
    /// View ▸ Extra properties (Haze's design, saved in `.lemon` files, on by default): the strips show the reverse
    /// polarity and swap buttons and the stereo separation knob.
    pub extra: bool,
    /// What drags on the selected faders keep while the selection lasts.
    pub faders: FaderGroup,
    /// The track Shift+wheel last moved, and where the mouse was then (`wheel_move`).
    pub move_grab: Option<(u16, (f32, f32))>,
    /// Create submix... waiting for its name box.
    pub submix: Option<Submix>,
    /// Scroll offset to apply when the backend blocks cursor warping after clicking the "+" add-track button.
    pub add_scroll_fallback: Option<f32>,
    /// Independent vertical scroll offset (content pixels) per mixer track for the side effects panel.
    pub slot_scroll: std::collections::HashMap<u16, f32>,
}

impl MixerUi {
    /// Current vertical scroll position of `track`'s side effect slot panel.
    pub fn slot_scroll(&self, track: u16) -> f32 {
        self.slot_scroll.get(&track).copied().unwrap_or(0.0)
    }

    /// Sets vertical scroll position of `track`'s side effect slot panel (`0.0` clears the entry).
    pub fn set_slot_scroll(&mut self, track: u16, pos: f32) {
        let pos = pos.max(0.0);
        if pos <= 0.0 {
            self.slot_scroll.remove(&track);
        } else {
            self.slot_scroll.insert(track, pos);
        }
    }
}

/// What drags on selected faders keep while the selection lasts (spec: ui/mixer.md §4): each selected track's level at
/// the press that started them, which is what every fader moves from, and the pressed fader's last move. So a fader
/// stopped at the top stays there until the others have come down, and a group taken to -INF comes back as it was.
#[derive(Default)]
pub struct FaderGroup {
    pub(super) levels: Vec<(u16, f64)>,
    pub moved: Option<(u16, f64)>,
    /// The value a Shift+drag gave every selected fader: it leaves the kept levels as they were (spec: ui/mixer.md §4).
    pub shifted: Option<f64>,
}

impl FaderGroup {
    /// A drag on the selected faders took the pressed one, `track`, to `v`; `same`: a Shift+drag, all of them to `v`.
    pub fn moved_to(&mut self, track: u16, v: f64, same: bool) {
        if same {
            self.shifted = Some(v);
        } else {
            (self.moved, self.shifted) = (Some((track, v)), None);
        }
    }

    /// Whether these are the levels of the tracks `sel` (sorted), with every fader where the last drag left it.
    pub(super) fn holds(&self, s: &crate::session::Session, sel: &[u16]) -> bool {
        let level_of = |t: u16| self.levels.iter().find(|l| l.0 == t).map_or(0.0, |l| l.1);
        if let Some(v) = self.shifted {
            return self.levels.iter().map(|l| l.0).eq(sel.iter().copied())
                && sel.iter().all(|&t| volume(s, t) == v);
        }
        self.levels.iter().map(|l| l.0).eq(sel.iter().copied())
            && self.levels.iter().all(|&(t, level)| {
                let left = match self.moved {
                    Some((p, v)) if p == t => v,
                    Some((p, v)) => group_fader(level, level_of(p), v),
                    None => level,
                };
                volume(s, t) == left
            })
    }
}

impl Default for MixerUi {
    fn default() -> Self {
        MixerUi {
            find: String::new(),
            find_cursor: 0,
            find_anchor: None,
            finding: false,
            find_view: Default::default(),
            sel: Vec::new(),
            layout: saved_layout(),
            meters: Vec::new(),
            activity: Default::default(),
            meter_cfg: Default::default(),
            meter_at: None,
            solo: None,
            solo_targets: Vec::new(),
            solo_alt: false,
            solo_routing: false,
            wheel_grab: None,
            waveforms: false,
            waves: Vec::new(),
            wave_ends: Default::default(),
            wave_cursor: 0.0,
            wave_rate: 0,
            wave_at: None,
            wave_playing: false,
            wave_last_signal: None,
            extra: true,
            faders: FaderGroup::default(),
            move_grab: None,
            submix: None,
            add_scroll_fallback: None,
            slot_scroll: Default::default(),
        }
    }
}

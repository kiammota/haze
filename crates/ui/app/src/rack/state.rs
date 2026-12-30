// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Rack UI state. Lock, zip, groups, the filter and loop lengths are saved through [`to_model`] / [`from_model`].
#[derive(Debug, Clone)]
pub struct RackUi {
    /// Selected channels (§8); the focused channel is `State::selected_channel`.
    pub sel: BTreeSet<usize>,
    /// The channel the last solo click soloed.
    pub soloed: Option<usize>,
    /// Mute states (`enabled` per row) from before the first solo: what unsolo puts back when "Restore previous
    /// state after solo" is on.
    pub pre_solo: Option<Vec<bool>>,
    /// The current pattern at the last tick (`None` = not yet seen), to notice a switch ([`App::pattern_tick`]).
    pub pattern_seen: Option<u16>,
    /// Name button width in percent (§17).
    pub name_pct: u32,
    pub show_mixer: bool,
    pub colorful: bool,
    pub align_left: bool,
    pub auto_resize: AutoResize,
    pub graph_open: bool,
    pub graph_tab: Tab,
    /// Steps copied by Cut / Copy: the copied channels' notes of the pattern, a row each (§11).
    pub clipboard: Option<Vec<Vec<Note>>>,
    /// Copied knob value (knob menu, §19).
    /// Menu checkboxes that have no effect yet (greyed out): their default ticks.
    pub opts: BTreeSet<&'static str>,
    /// Channels waiting for the delete confirmation's Ok.
    pub pending_delete: Option<Vec<usize>>,
    /// The channels waiting are unused audio clips (Purge unused audio clips, spec: ui/unused-channels.md §4).
    pub purging: bool,
    /// Channels to delete now (the confirmation was accepted; the app removes them).
    pub delete_now: Option<Vec<usize>>,
    /// Advanced fill dialog (§22).
    pub fill: Option<FillDlg>,
    /// The channel Shift+wheel last moved and where the mouse was then (`wheel_move`).
    pub wheel_grab: Option<(usize, (f32, f32))>,
    /// Whether playback ran at the last tick (`focus_tick`).
    pub played: bool,
    /// The selected channel at the last tick (`filter_tick`).
    pub filter_seen: Option<usize>,
    /// The channel each live note source is locked to (§18 Receive notes from ▸), indexed by [`NoteSrc`]; a source
    /// without one plays the focused channel. Saved in `.lemon` files only (`haze_state`; the original's file was not
    /// measured).
    pub note_lock: [Option<usize>; 2],
    /// Show waveform preview (§18, Haze's design): the channels, by id, whose name button shows their sample's
    /// waveform. Saved in `.lemon` files only (`haze_state`; the original's file was not measured).
    pub wave_preview: BTreeSet<u32>,
    /// MIDI channel through (§18): the channels, by id, with it unticked; it is ticked by default. Saved in `.lemon` files
    /// only (`haze_state`).
    pub through_off: BTreeSet<u32>,
}

impl Default for RackUi {
    fn default() -> Self {
        RackUi {
            sel: BTreeSet::from([0]),
            soloed: None,
            pre_solo: None,
            pattern_seen: None,
            name_pct: 100,
            show_mixer: true,
            colorful: false,
            align_left: false,
            auto_resize: AutoResize::Min,
            graph_open: false,
            graph_tab: Tab::Vel,
            clipboard: None,
            opts: [COMPLETE_PREVIEW, PREVIEW_MUTE].into_iter().collect(),
            pending_delete: None,
            purging: false,
            delete_now: None,
            fill: None,
            wheel_grab: None,
            played: false,
            filter_seen: None,
            note_lock: [None; 2],
            wave_preview: BTreeSet::new(),
            through_off: BTreeSet::new(),
        }
    }
}

impl RackUi {
    /// The row `src`'s notes play: the channel locked to it, else the focused one (`focused`).
    pub fn note_row(&self, src: NoteSrc, focused: usize) -> usize {
        self.note_lock[src as usize].unwrap_or(focused)
    }

    pub fn select_only(&mut self, r: usize) {
        self.sel.clear();
        self.sel.insert(r);
    }

    /// Back to the defaults for a new or opened project (view options stay).
    pub fn reset(&mut self) {
        let keep = (
            self.name_pct,
            self.show_mixer,
            self.colorful,
            self.align_left,
            self.auto_resize,
            self.opts.clone(),
        );
        *self = RackUi::default();
        (
            self.name_pct,
            self.show_mixer,
            self.colorful,
            self.align_left,
            self.auto_resize,
            self.opts,
        ) = keep;
    }

    /// Follow a channel renumbering (`m(old row) = new row`, `None` = removed).
    pub(super) fn remap(&mut self, m: &dyn Fn(usize) -> Option<usize>) {
        self.sel = self.sel.iter().filter_map(|&r| m(r)).collect();
        self.soloed = self.soloed.and_then(m);
        self.pre_solo = None; // rows renumbered: unsolo turns everything on
        for l in &mut self.note_lock {
            *l = l.and_then(m);
        }
        if let Some(f) = self.fill.as_mut() {
            match m(f.row) {
                Some(r) => f.row = r,
                None => self.fill = None,
            }
        }
    }
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

#[derive(Debug, Clone)]
pub struct PianoState {
    /// Time scroll in ticks (left edge of the grid).
    pub scroll_x: f32,
    /// Key scroll in pixels from the top of the highest key's row.
    pub scroll_y: f32,
    /// Horizontal zoom (§3: 96 px per beat in the default floating window).
    pub px_per_beat: f32,
    /// The horizontal scroll bar's length in ticks, held while an end of its thumb is dragged (spec:
    /// ui/scroll-bars.md §4): its usual length follows the view, which would move the end away from the mouse.
    pub bar_span: Option<f32>,
    /// Length of the last note added, moved or resized; 0 = not yet (§8: first note is PPQ/2).
    pub last_len: u32,
    /// The last note clicked or edited in the event panel: new notes take its controls (velocity, pan, release, cutoff,
    /// resonance, fine pitch, repeat, colour), as FL does; `None` = the defaults.
    pub last_controls: Option<Note>,
    /// Key held with the mouse (keyboard press or a dragged note), lit on the keyboard (§4).
    pub held: Option<i32>,
    /// Keys held on the typing keyboard as (channel index, key), lit too (ui/typing-keyboard.md).
    pub typed: Vec<(u16, i32)>,
    pub tool: Tool,
    /// Event panel target.
    pub lane: Lane,
    /// Cents at the middle of the channel pitch lane's window (its scroll position, §7b).
    pub pitch_center: i32,
    pub overlay: Option<Overlay>,
    /// Ctrl+C copies (positions as copied).
    pub clipboard: Vec<Note>,
    /// Zoom tool: the view before "zoom out" (px per beat, scroll x, scroll y), for right-click.
    pub zoom_back: Option<(f32, f32, f32)>,
    /// The user put the play-start marker somewhere (a click or drag in the ruler, the song position slider in pattern
    /// mode) since the project opened: Ctrl+V pastes there (spec: ui/piano-keys.md §4 rule 7).
    pub marker_placed: bool,
    /// Time selection made by right-dragging the ruler (ticks, start..end); the only selection
    /// that shades the grid (§10).
    pub range: Option<(u32, u32)>,
    /// Key row pitch in pixels (vertical zoom, §3a; the measured default is [`ROW`]).
    pub row_h: f32,
    /// Ghost channels: other channels' notes of the pattern drawn dimmed (§5, Alt+V).
    pub ghosts: bool,
    /// Note grid highlights (Alt+B, spec: ui/piano-scale-highlighting.md §1): off, every row is drawn light.
    pub highlights: bool,
    /// The root note Scale highlighting ▸ gives the next scale picked (§1), while no scale is chosen.
    pub scale_root: u8,
    /// Random state of the Randomize and humanize tools (§11).
    pub rng: u64,
    /// The grid / event panel split (a program setting, spec: ui/event-panel-splitter.md).
    pub split: crate::piano_split::Split,
    /// Last press on the splitter, for its double click.
    pub split_click: Option<std::time::Instant>,
    /// Last press on the vertical zoom corner handle, for double-click zoom-to-fit.
    pub zoom_click: Option<std::time::Instant>,
    /// Whether the window was shown at the last tick (`None` = not yet seen), to notice it opening ([`open_tick`]).
    pub was_shown: Option<bool>,
    /// The magnet button's setting (spec: ui/piano-snap.md): a program setting, kept in the user folder (crate::snap).
    pub snap: crate::snap::EditorSnap,
    /// Snap to scale (spec: ui/piano-scale-snap.md §1).
    pub scale_snap: crate::scale_snap::Settings,
    /// The title's channel menu > Auto locate (spec: ui/piano-target-channel.md §2): a pattern change shows the first
    /// channel with notes in the new pattern.
    pub auto_locate: bool,
    /// The pattern Auto locate last saw (`piano_tools::locate_tick`).
    pub locate_seen: Option<u16>,
    /// The Stamp picked in the toolbar's stamp menu, if any (spec: ui/piano-chord-stamp.md §1).
    pub stamp: Option<crate::chord_stamp::Stamp>,
    /// ▸ View > Show chord name for selection (spec: ui/piano-chord-stamp.md §4).
    pub chord_name: bool,
    /// The group a click on a grouped note highlights (spec: ui/piano-note-groups.md §3).
    pub group_hl: Option<crate::note_groups::Highlight>,
    /// Show pitch labels on all keyboard keys (off = FL Studio default: octave C + scale root only).
    pub all_key_labels: bool,
    /// Allow dragging a note's left edge to trim/extend its start time (FL Studio: Allow resizing from left).
    pub allow_left_resize: bool,
    /// Hovered note index and optional left/right resize handle for mouse-first visual feedback.
    pub hover_note: Option<(usize, Option<NoteEdge>)>,
    /// Keyboard key currently under the pointer for subtle hover feedback.
    pub hover_key: Option<i32>,
    pub(super) sel: Vec<usize>,
    pub(super) sel_key: (u16, u16),
}

impl Default for PianoState {
    fn default() -> Self {
        PianoState {
            scroll_x: 0.0,
            scroll_y: ((TOP_KEY - 72) as f32) * ROW,
            px_per_beat: 96.0,
            bar_span: None,
            last_len: 0,
            last_controls: None,
            held: None,
            typed: Vec::new(),
            tool: Tool::Draw,
            lane: Lane::Velocity,
            pitch_center: 0,
            overlay: None,
            clipboard: Vec::new(),
            zoom_back: None,
            marker_placed: false,
            range: None,
            row_h: ROW,
            ghosts: true,
            highlights: true,
            chord_name: true,
            scale_root: 0,
            rng: crate::clip_colors::clock() | 1,
            split: crate::piano_split::load(),
            split_click: None,
            zoom_click: None,
            was_shown: None,
            snap: crate::snap::EditorSnap::default(),
            scale_snap: Default::default(),
            auto_locate: false,
            locate_seen: None,
            stamp: None,
            group_hl: None,
            all_key_labels: false,
            allow_left_resize: true,
            hover_note: None,
            hover_key: None,
            sel: Vec::new(),
            sel_key: (0, 0),
        }
    }
}

impl PianoState {
    /// Selected note indices (into the pattern's notes) for this pattern and channel.
    pub fn selection(&self, pattern: u16, channel: Option<u16>) -> Vec<usize> {
        match channel {
            Some(c) if self.sel_key == (pattern, c) => self.sel.clone(),
            _ => Vec::new(),
        }
    }

    pub fn select(&mut self, pattern: u16, channel: u16, sel: Vec<usize>) {
        self.sel_key = (pattern, channel);
        self.sel = sel;
        self.range = None;
    }

    pub fn clear_selection(&mut self) {
        self.sel.clear();
        self.range = None;
    }

    /// Forget everything tied to the previous project.
    pub fn reset(&mut self) {
        *self = PianoState {
            px_per_beat: self.px_per_beat,
            row_h: self.row_h,
            ghosts: self.ghosts,
            highlights: self.highlights,
            chord_name: self.chord_name,
            all_key_labels: self.all_key_labels,
            allow_left_resize: self.allow_left_resize,
            scale_snap: self.scale_snap,
            auto_locate: self.auto_locate,
            tool: self.tool,
            rng: self.rng,
            split: self.split,
            snap: self.snap,
            ..PianoState::default()
        };
    }
}

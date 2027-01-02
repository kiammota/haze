// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

/// Semantic cursor shared with the platform shell.
pub use shell::cursor::Cursor;

#[derive(Debug, Clone)]
pub enum Drag {
    /// Settings > MIDI: a handle of the mapping curve window (0 start, 1 middle, 2 end).
    MidiCurve(u8),
    /// Settings > MIDI: a Port or offset box, a step per 8 px up or down (`steps` taken so far).
    MidiBox {
        part: crate::views::midi_page::MAct,
        y0: f32,
        steps: i32,
    },
    /// A value box of the Remote control settings box: a step per 8 px up or down (`steps` taken so far).
    LinkBox {
        part: crate::remote::RAct,
        y0: f32,
        steps: i32,
    },
    /// A Touch controller pad or key held: the note follows the mouse (spec: ui/touch-controller.md §2).
    Touch,
    /// A stroke in the event editor (spec: ui/event-editor.md §3).
    Events(crate::events::Stroke),
    /// Vertical drag on the pattern name box steps the number (spec: ui/pattern-menu.md §1).
    PatternBox {
        y0: f32,
        p0: u16,
    },
    /// A plugin editor owns the pointer until its drag ends.
    InlinePlugin {
        row: usize,
        last: (f32, f32),
    },
    /// Move a workspace panel, committing the docking operation on release.
    Panel {
        win: Win,
        start: (f32, f32),
        original: Rect,
    },
    /// Resize a workspace split in logical pixels.
    DockDivider {
        path: Vec<bool>,
        axis: crate::dock::Axis,
        parent: Rect,
        /// Pointer offset within the divider when it was grabbed.
        grab_offset: f32,
    },
    BrowserFloatResize {
        start: (f32, f32),
        original: Rect,
        edges: u8,
    },
    /// Move a floating window (offset of the mouse from its top-left).
    Window {
        win: Win,
        dx: f32,
        dy: f32,
    },
    /// The toolbar editor: a panel, a palette tile, the logo or a row carried (spec: ui/toolbar-menu.md §8).
    Bar(crate::toolbar::BarDrag),
    /// Resize a Playlist / Mixer / Piano roll window (`r0` = its rect when the drag began).
    WinResize {
        win: Win,
        edges: u8,
        m0: (f32, f32),
        r0: Rect,
    },
    /// Resize the Settings window from any edge or corner (`r0` = its rect when the drag began).
    SettingsResize {
        edges: u8,
        m0: (f32, f32),
        r0: Rect,
    },
    /// Change a channel's mixer track (spec: ui/channel-rack.md §5).
    RackMixer {
        ch: usize,
        y0: f32,
        v0: u16,
    },
    SamplerPitch {
        row: usize,
        y0: f32,
        v0: i32,
    },
    /// A mixer fader: `track` follows the mouse from `v0`. `others` are the other selected tracks, which move with it, with
    /// their kept levels, `level` being `track`'s (spec: ui/mixer.md §4). `rate`: a quarter with Ctrl; `same`: Shift,
    /// the others take `track`'s value.
    Fader {
        track: u16,
        y0: f32,
        v0: f64,
        level: f64,
        others: Vec<(u16, f64)>,
        rate: f64,
        same: bool,
        detent: bool,
    },
    /// A press on a track's equaliser graph `g`: band `band` follows the cursor.
    EqGraph {
        track: u16,
        band: u8,
        g: Rect,
    },
    /// The Limit dialog's keys held (either button): the key under the mouse becomes the green key; its name strip held:
    /// range end `high` (else the low one) follows; its scroll bar's handle held `dx` px right of its left edge (spec:
    /// ui/piano-limit.md §1, §5).
    LimitKeys,
    LimitEnd {
        high: bool,
    },
    LimitScroll {
        dx: f32,
    },
    /// A plain press on a mixer strip, held: the strip under the cursor is selected as it slides across, to preview
    /// tracks one after another.
    MixSelect,
    /// Ctrl+Shift+press on a mixer strip, held: every strip from `from` to the one under the cursor joins the selection,
    /// which keeps the tracks selected before (spec: ui/mixer.md §2).
    MixSweep {
        from: u16,
    },
    /// The mixer slot menu's "Save preset as..." dragged out of the menu: a copy of slot `slot` of track `track` goes
    /// where it is released (spec: ui/mixer-selection.md §2, `crate::mixer::slot_drag`).
    SlotCopy {
        track: u16,
        slot: u8,
    },
    Tempo {
        y0: f32,
        t0: f64,
        step: f64,
    },
    /// The song position slider's handle (`dx` = grab offset from its centre), or the button held on its track (the
    /// next step is due at `next`) (spec: ui/song-position-slider.md §3).
    SongPos {
        dx: f32,
    },
    SongPosHold {
        next: std::time::Instant,
    },
    /// The piano roll's grid / event panel splitter: `dy` = grab offset from the band's top, `top` = the grid's top,
    /// `h` = the height the grid and the panel share.
    PianoSplit {
        dy: f32,
        top: f32,
        h: f32,
    },
    /// The browser's splitter: `dx` = grab offset from the browser's right edge (spec: ui/browser.md §9).
    BrowserSplit {
        dx: f32,
    },
    /// Dragging within a shared search field selects text from the anchor.
    SearchSelect {
        field: crate::line_edit::SearchField,
        anchor: usize,
    },
    /// Monitor debug panel slider.
    MonParam(usize),
    /// Cable physics debug panel slider.
    CableParam(usize),
    /// Piano roll: move notes (originals by index), resize their ends, erase, draw velocities.
    NoteMove {
        x0: f32,
        y0: f32,
        orig: Vec<(usize, Note)>,
    },
    NoteResize {
        x0: f32,
        left: bool,
        orig: Vec<(usize, Note)>,
    },
    NoteErase,
    /// Mute tool swipe: every note touched gets `on` (the first note's new state, §9).
    NoteMute {
        on: bool,
    },
    /// Paint tool: notes back to back on `key` from `start`, `len` apart (§9).
    NotePaint {
        key: i32,
        start: u32,
        len: u32,
    },
    /// Select tool marquee anchored in the pattern; `base` is kept while dragging.
    Marquee {
        anchor: crate::timeline_selection::TimelinePoint,
        base: Vec<usize>,
        original: Vec<usize>,
    },
    /// Slice tool line (tracks start y so only swept pitch rows are sliced), Zoom tool box, Playback scrub.
    Slice {
        y0: f32,
    },
    ZoomBox {
        x0: f32,
        y0: f32,
    },
    Scrub {
        tick: f32,
    },
    /// Ruler: move the play-start marker; right-drag a time selection from `t0`.
    Marker,
    /// Ruler in SONG mode over a pattern the playlist plays: the song position follows (see `piano_song_seek`).
    SongRuler,
    TimeSel {
        t0: u32,
    },
    /// Painting the event panel (note property or channel control points).
    Velocity {
        last_x: f32,
        last_y: f32,
    },
    /// Right-drag in a channel lane deletes its points (a Haze choice, spec §7b).
    ControlErase {
        last_x: f32,
    },
    Knob {
        id: crate::knobs::KnobId,
        y0: f32,
        v0: f32,
        fine: bool,
    },
    /// Left button held on the piano keyboard: each key entered is auditioned (§8).
    PianoKeys {
        key: i32,
    },
    /// Scroll axes from a start mouse position: value = start + (mouse - m0) × ratio per axis
    /// (ratio < 0 grabs the content, as with the middle button).
    Scroll {
        m0: (f32, f32),
        axes: Vec<(Scroll, bool, f32, f32)>,
    },
    /// Ctrl+middle-drag in the piano roll: vertical movement zooms the key rows around `y0` (up = taller rows,
    /// spec: ui/piano-roll.md §3a).
    PianoRowZoom {
        y0: f32,
        row0: f32,
        anchor_y: f32,
    },
    /// Dragging the Playlist vertical-zoom ("stretch") corner button zooms track height around `anchor_y`.
    PlaylistRowZoom {
        y0: f32,
        row0: f32,
        anchor_y: f32,
    },
    /// Dragging a track header's `...` grip resizes that single track's height; a quick click toggles expand/reset.
    PlTrackResize {
        row: u16,
        y0: f32,
        h0: f32,
        moved: bool,
    },
    /// Right-drag on a horizontal scroll bar: horizontal mouse movement scrolls the bar, vertical movement
    /// zooms its axis around the view centre (up = zoom in).
    BarZoom {
        t: Scroll,
        m0: (f32, f32),
        p0: f32,
        ratio: f32,
        z0: f32,
        center: f32,
        view: f32,
    },
    /// Left-drag on an end of the Playlist's or Piano roll's horizontal thumb (spec: ui/scroll-bars.md §4): the end
    /// follows the mouse while the other end stays on the same time, so the view zooms. `fixed` = the other end and `units` = the
    /// whole bar, both in content pixels at zoom 1; `grab` = where the mouse held the end, relative to it.
    BarEdge {
        t: Scroll,
        right: bool,
        fixed: f32,
        units: f32,
        grab: f32,
    },
    /// Right-drag on a vertical scroll bar: vertical movement scrolls (as in FL), horizontal movement resizes the
    /// rows around the view centre where the bar has rows (right = taller). `last` = mouse at the previous move,
    /// `row` = unrounded row height so slow drags still add up (None: the bar only scrolls). Spec: ui/scroll-bars.md.
    BarRows {
        t: Scroll,
        last: (f32, f32),
        row: Option<f32>,
    },
    /// A playlist drag (spec: ui/playlist.md).
    Pl(crate::playlist::PlDrag),
    /// An item carried from a list to another editor (`started` after the drag threshold).
    Transfer {
        item: views::browser::Item,
        label: String,
        m0: (f32, f32),
        started: bool,
    },
    /// Channel rack (spec: ui/channel-rack.md): step painting along the start row (§9), slot range select (§8),
    /// name width (§7), pattern length (§7), a row's loop length (§15), graph editor values (§14).
    RackPaint {
        row: usize,
        on: bool,
        last: u32,
    },
    RackSel {
        from: usize,
    },
    /// A channel name press becomes a reorder only after the pointer moves.
    RackChannel {
        from: usize,
        start: (f32, f32),
        started: bool,
    },
    RackDots {
        x0: f32,
        p0: u32,
    },
    RackLen {
        y0: f32,
        v0: u32,
    },
    RackLoopLen {
        row: usize,
        y0: f32,
        v0: i32,
    },
    RackGraph,
    /// A dialog's caption (offset of the mouse from its top-left), the file list's scroll bar (`ratio` = list pixels
    /// per pixel moved), spec: ui/dialogs.md.
    Dialog {
        dx: f32,
        dy: f32,
    },
    DialogBar {
        y0: f32,
        s0: f32,
        ratio: f32,
    },
    /// The settings window's title bar (offset of the mouse from the window's top-left; issue #481).
    Settings {
        dx: f32,
        dy: f32,
    },
    /// A slider declared in `crate::prefs` follows the mouse along its track (`w` wide from `x`).
    PrefSlider {
        label: &'static str,
        x: f32,
        w: f32,
    },
    /// A live smooth/animation tuning slider in Settings ▸ Appearance.
    MotionSlider {
        idx: usize,
        x: f32,
        w: f32,
    },
    /// General ▸ Display's PPI ruler, pressed at `x0` while it showed `n0` (`crate::ppi::dragged`).
    Ppi {
        x0: f32,
        n0: u16,
    },
    /// Theme ▸ Adjustments knob `i`, pressed at height `y0` at position `p0` (`crate::theme_adjust`).
    ThemeKnob {
        i: usize,
        y0: f32,
        p0: f32,
    },
    /// The colour picker's saturation / brightness square and hue strip (their rects).
    PickSv(Rect),
    PickHue(Rect),
    /// A colour-map stop dragged along the sample frequency scale.
    WaveStop {
        i: usize,
        track: Rect,
    },
    /// The custom channel colour's saturation/brightness or hue control.
    ColorSv(Rect),
    ColorHue(Rect),
}

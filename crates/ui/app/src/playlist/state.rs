use super::*;

pub struct PlaylistState {
    /// Derived drawing data, rebuilt whenever the open project changes.
    pub(crate) render_index: std::cell::RefCell<RenderIndex>,
    pub(crate) overview_cache: std::cell::RefCell<OverviewCache>,
    /// Transient positions during a move. The project is updated once on release.
    pub move_preview: std::collections::HashMap<usize, Clip>,
    /// Smoothed Playlist track levels and floating peak holds, indexed by Playlist track.
    pub lights: Vec<f32>,
    pub light_peaks: Vec<f32>,
    pub light_hold_t: Vec<f32>,
    pub light_at: Option<std::time::Instant>,
    /// Display mode of the right-edge Playlist track header strip (Peak meter vs Activity light).
    pub meter_mode: TrackMeterMode,
    /// The automation points' edit or drag under way (`auto_begin`): its step's name, the channel and its points before.
    pub auto_before: Option<(&'static str, u16, Vec<AutoPoint>)>,
    /// Commands `arr_commit` applies before the clips' (`arr_commit_first`).
    pub arr_first: Vec<Command>,
    /// The edit or drag under way (`arr_begin`): its step's name and the shown arrangement's clips and markers before.
    pub arr_before: Option<(&'static str, Vec<Clip>, Vec<TimeMarker>)>,
    pub tool: PlTool,
    /// The magnet's setting (§4); Main follows the global snap (spec: ui/global-snap.md).
    pub snap: EditorSnap,
    /// The current clip source (what Draw / Paint place); `None` = the current pattern.
    pub source: Option<ClipSource>,
    pub picker: PickKind,
    /// Multi-selection in the Picker Panel (works across Patterns, Audio clips, and Automation clips).
    pub pick_sel: Vec<ClipSource>,
    /// Anchor source for Shift+click range selection in the Picker Panel.
    pub pick_anchor: Option<ClipSource>,
    /// When clicking an already-selected item in a multi-selection, collapse to it on release if no drag started.
    pub pick_drag_pending_solo: Option<ClipSource>,
    /// Picker list scroll, pixels.
    pub pick_scroll: f32,
    /// Picker item pitch of each list (patterns, audio clips, automation clips), pixels: a right-drag on the picker's
    /// scroll bar resizes the shown list's (`set_pick_row`).
    pub pick_rows: [f32; 3],
    /// Selected clips (indices into the first arrangement's clips).
    pub sel: Vec<usize>,
    /// Selected track (Ctrl+Up / Down, header click; anchor for Shift+click range selection).
    pub track: u16,
    /// Multi-track header selection (Shift+click); empty means only `track` is selected.
    pub track_sel: Vec<u16>,
    /// The ▸ menu's Quantize song jumps (§7a): a move of the song position while the song plays waits for the next
    /// beat (1), bar (2), 2, 4 or 8 bars (3 to 5); 0 = Off. Kept for the session only (Haze's choice).
    pub jump_quantize: u8,
    /// Add key marker ▸ (§7a): the Root note radio (0 = C) and the scale last added (a place in `model::SCALES`,
    /// −1 Default, −2 Black notes), which the list checks. Kept for the session only (Haze's choice).
    pub key_root: u8,
    pub key_scale: i32,
    /// Time selection (ticks).
    pub range: Option<(u32, u32)>,
    pub clipboard: Vec<Clip>,
    pub overlay: Option<Overlay>,
    pub popup: Option<Popup>,
    pub edit: Option<TextEdit>,
    /// The value box's mode last accepted: normalized (spec: ui/type-in-value.md §3).
    pub typein_norm: bool,
    /// Soloed track: its own state and the others' before the solo.
    pub solo: Option<(u16, Vec<bool>)>,
    /// Zoom tool: the view before "zoom out" (bar width, scroll x, scroll y).
    pub zoom_back: Option<(f32, f32, f32)>,
    /// Automation or audio clip under the mouse (its points / handles are drawn).
    pub hover_clip: Option<usize>,
    /// Any clip under the pointer, including patterns that have no hover handles.
    pub cursor_clip: Option<usize>,
    /// The audio clip handle under the mouse (drawn highlighted).
    pub hover_handle: Option<Handle>,
    /// Where the arrangement name sits in the title bar (its rename box opens there).
    pub arr_anchor: (f32, f32),
    /// The step of the arrangement just added or cloned, whose name box is open: the name typed joins that step, one
    /// step as in FL (spec: ui/undo-steps.md).
    pub arr_added: Option<u64>,
    /// Stretch mode (Shift+M, §9b): resizing an audio clip stretches it; while a resize runs, how many beats each
    /// audio clip's channel's whole sample lasted when it started.
    pub stretch: bool,
    pub stretch_base: Vec<(u16, f64)>,
    /// Track-indexed temporal intervals placed during the active Paint drag, preventing intra-gesture overlaps
    /// without scanning the entire arrangement on every pointer move.
    pub paint_placed: std::collections::HashMap<u16, Vec<(f64, f64)>>,
    /// The clip brush (spec: ui/playlist.md §3, issue #381): the last clip clicked or resized. New clips of its source
    /// are placed / painted as copies of it (length, window, fades, gain), not of its mute ([`place`]); picking its
    /// source in the picker keeps only its length and window ([`pick_source`]).
    pub brush: Option<Clip>,
    /// The brush showed its whole source: new clips take the source's length as it is then (a pattern that grew).
    pub brush_whole: bool,
    /// Track row pitch (vertical zoom: Alt+wheel; saved in the project's playlist view).
    pub row_h: f32,
    /// Per-track height multipliers adjusted via the track header `...` grip (default 1.0).
    pub track_scales: std::collections::HashMap<u16, f32>,
    /// Last header click (track, time) for double-click rename.
    pub last_header: Option<(u16, std::time::Instant)>,
    /// Last left click on an audio clip (clip, time): a second one soon after opens its sampler.
    pub last_clip: Option<(usize, std::time::Instant)>,
    /// Last left click in the ruler: a second one soon after clears the time selection.
    pub last_ruler: Option<std::time::Instant>,
    /// Last click on the vertical-zoom corner button for double-click fit/reset.
    pub zoom_click: Option<std::time::Instant>,
    /// Performance mode's progress displays on the zone's clips and in the track headers, and whether Ctrl+click
    /// triggers a +Scene instead of a Scene (spec: ui/performance-mode.md §3, §3a).
    pub perf_clip_progress: bool,
    pub perf_track_progress: bool,
    pub perf_plus_scene: bool,
    /// A Performance mode MIDI note's velocity picks the slot's sub-clip (§3a).
    pub perf_velocity_subclips: bool,
}

impl Default for PlaylistState {
    fn default() -> Self {
        PlaylistState {
            render_index: Default::default(),
            overview_cache: Default::default(),
            move_preview: std::collections::HashMap::new(),
            lights: Vec::new(),
            light_peaks: Vec::new(),
            light_hold_t: Vec::new(),
            light_at: None,
            meter_mode: TrackMeterMode::default(),
            auto_before: None,
            arr_first: Vec::new(),
            arr_before: None,
            tool: PlTool::Draw,
            snap: EditorSnap::Main,
            source: None,
            picker: PickKind::Pattern,
            pick_sel: Vec::new(),
            pick_anchor: None,
            pick_drag_pending_solo: None,
            pick_scroll: 0.0,
            pick_rows: [PICK_ROW; 3],
            sel: Vec::new(),
            track: 0,
            track_sel: Vec::new(),
            jump_quantize: 0,
            key_root: 0,
            key_scale: -2,
            range: None,
            clipboard: Vec::new(),
            overlay: None,
            popup: None,
            edit: None,
            typein_norm: false,
            solo: None,
            zoom_back: None,
            hover_clip: None,
            cursor_clip: None,
            hover_handle: None,
            arr_anchor: (300.0, 90.0),
            arr_added: None,
            stretch: false,
            stretch_base: Vec::new(),
            paint_placed: std::collections::HashMap::new(),
            brush: None,
            brush_whole: false,
            row_h: ROW_H,
            track_scales: std::collections::HashMap::new(),
            last_header: None,
            last_clip: None,
            last_ruler: None,
            zoom_click: None,
            perf_clip_progress: true,
            perf_track_progress: false,
            perf_plus_scene: false,
            perf_velocity_subclips: true,
        }
    }
}

impl PlaylistState {
    /// Whether `src` is selected in the Picker Panel (falls back to the active source `cur` when `pick_sel` is empty).
    pub fn pick_is_selected(&self, src: ClipSource, cur: ClipSource) -> bool {
        if self.pick_sel.is_empty() { src == cur } else { self.pick_sel.contains(&src) }
    }

    /// Selected Picker Panel sources in the visual order of `items`, always containing at least `fallback`.
    pub fn pick_selected_ordered(&self, items: &[ClipSource], fallback: ClipSource) -> Vec<ClipSource> {
        let mut out: Vec<ClipSource> =
            items.iter().copied().filter(|s| self.pick_sel.contains(s)).collect();
        if out.is_empty() {
            out.push(fallback);
        }
        out
    }

    /// Advance the track levels and peak-hold bars by elapsed time using peaks from the playback feeder.
    pub fn update_lights(&mut self, peaks: &[f32], now: std::time::Instant) -> bool {
        const FALL_TAU: f32 = 0.085;
        const HOLD_SECS: f32 = 0.65;
        const PEAK_FALL_TAU: f32 = 0.22;
        let dt = self.light_at.map_or(1.0 / 60.0, |t| now.saturating_duration_since(t).as_secs_f32()).clamp(0.0, 0.25);
        self.light_at = Some(now);
        let len = self.lights.len().max(peaks.len());
        self.lights.resize(len, 0.0);
        self.light_peaks.resize(len, 0.0);
        self.light_hold_t.resize(len, 0.0);
        let fall = (-dt / FALL_TAU).exp();
        let peak_fall = (-dt / PEAK_FALL_TAU).exp();
        let mut changed = false;
        for i in 0..len {
            let target = peaks.get(i).copied().unwrap_or(0.0).clamp(0.0, 2.0);
            let prev = self.lights[i];
            let next = if target >= prev {
                target
            } else {
                let decayed = prev * fall;
                if decayed < 0.001 { 0.0 } else { decayed }
            };
            changed |= (next - prev).abs() >= 0.001 || (next == 0.0 && prev != 0.0);
            self.lights[i] = next;

            let prev_peak = self.light_peaks[i];
            let next_peak = if target >= prev_peak && target > 0.001 {
                self.light_hold_t[i] = HOLD_SECS;
                target
            } else if self.light_hold_t[i] > 0.0 {
                self.light_hold_t[i] = (self.light_hold_t[i] - dt).max(0.0);
                prev_peak
            } else {
                let decayed = prev_peak * peak_fall;
                if decayed < 0.001 { 0.0 } else { decayed }
            };
            changed |= (next_peak - prev_peak).abs() >= 0.001 || (next_peak == 0.0 && prev_peak != 0.0);
            self.light_peaks[i] = next_peak;
        }
        changed
    }

    pub fn lights_fading(&self) -> bool {
        self.lights.iter().any(|&v| v > 0.0) || self.light_peaks.iter().any(|&v| v > 0.0)
    }
    /// Forget everything tied to the previous project (keeps tool, snap, meter mode and the picker's item sizes;
    /// the track height comes with the project, `load_view`).
    pub fn reset(&mut self) {
        let (tool, snap, pick_rows, meter_mode) = (self.tool, self.snap, self.pick_rows, self.meter_mode);
        *self = PlaylistState { tool, snap, pick_rows, meter_mode, ..PlaylistState::default() };
    }

    /// The shown picker list's item pitch.
    pub fn pick_row(&self) -> f32 {
        self.pick_rows[self.picker as usize]
    }
}

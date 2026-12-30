// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Shared Hazeum editor. Native windows and the inline host use the same layout and actions.

use std::any::Any;
use std::cell::Cell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use nih_plug::prelude::*;
use plugkit::vals::Vals;
use theme::Palette;
use ui::{Canvas, Font, Rect};
use ui::visualization;

use crate::HazeumState;

mod browser;
#[cfg(test)]
mod browser_visual_tests;
mod dialog;
mod fx_page;
mod hosted;
mod keyboard;
mod mod_page;
mod osc;
mod overview;
mod sequencer_page;
mod source_page;
mod wave_view;
#[cfg(windows)]
mod win;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod unix;

use osc::{FilterUi, OscUi};
use wave_view::{WaveAction, WaveView};
use browser::BrowserAction;

pub const SIZE: (u32, u32) = (1080, 820);
const BODY: Rect = Rect::new(18.0, 94.0, 1044.0, 584.0);
// Formats supported by the shared sample decoder.
const AUDIO_EXTENSIONS: &[&str] = &[
    "wav", "wave", "aif", "aiff", "aifc", "flac", "ogg", "oga", "mp3", "wv", "m4a", "mp4", "aac",
    "alac",
];

#[derive(Clone, Copy)]
pub(super) enum ControlKind {
    Knob,
    Choice(&'static [&'static str]),
    Toggle,
}

#[derive(Clone, Copy)]
pub(super) struct Control {
    pub id: &'static str,
    pub label: &'static str,
    pub rect: Rect,
    pub kind: ControlKind,
}

fn target_modulation_depth(vals: &Vals, control_id: &str) -> f32 {
    // Map control parameter IDs to TARGET_V2 ordinals (1..=39) for visual modulation indicators.
    let target_idx: i32 = match control_id {
        "position" => 1,
        "level" => 3,
        "cutoff" => 5,
        "mod-depth" => 6,
        "warp-amount" => 7,
        "oa_fine" => 9,
        "oa_lvl" => 10,
        "oa_pan" => 11,
        "detune" => 12,
        "spread" => 13,
        "oa_blend" => 14,
        "ob_pos" => 15,
        "ob_fine" => 17,
        "ob_lvl" => 18,
        "ob_pan" => 19,
        "ob_det" => 20,
        "ob_spr" => 21,
        "ob_blend" => 22,
        "oc_pos" => 23,
        "oc_fine" => 25,
        "oc_lvl" => 26,
        "oc_pan" => 27,
        "oc_det" => 28,
        "oc_spr" => 29,
        "oc_blend" => 30,
        "mod-ratio" => 31,
        "warp2-amount" => 32,
        "resonance" => 33,
        "f2_cutoff" => 34,
        "f2_resonance" => 35,
        "sub" => 36,
        "sub_pan" => 37,
        "noise" => 38,
        "noise_pan" => 39,
        _ => return 0.0,
    };
    let mut sum = 0.0_f32;
    const LEGACY_ROUTES: [(&str, &str, &str, &str, &str); 4] = [
        (
            "route1_source",
            "route1_target",
            "route1_source-v2",
            "route1_target-v2",
            "route1_amount",
        ),
        (
            "route2_source",
            "route2_target",
            "route2_source-v2",
            "route2_target-v2",
            "route2_amount",
        ),
        (
            "route3_source",
            "route3_target",
            "route3_source-v2",
            "route3_target-v2",
            "route3_amount",
        ),
        (
            "route4_source",
            "route4_target",
            "route4_source-v2",
            "route4_target-v2",
            "route4_amount",
        ),
    ];
    for (src1, tgt1, src2, tgt2, amt) in LEGACY_ROUTES {
        let s2 = vals.plain(src2).round() as i32;
        let t2 = vals.plain(tgt2).round() as i32;
        let s = if s2 == 0 {
            vals.plain(src1).round() as i32
        } else {
            s2 - 1
        };
        let t = if t2 == 0 {
            vals.plain(tgt1).round() as i32
        } else {
            t2 - 1
        };
        if s > 0 && t == target_idx {
            sum += vals.plain(amt);
        }
    }
    const EXT_ROUTES: [(&str, &str, &str); 12] = [
        ("route5_source", "route5_target", "route5_amount"),
        ("route6_source", "route6_target", "route6_amount"),
        ("route7_source", "route7_target", "route7_amount"),
        ("route8_source", "route8_target", "route8_amount"),
        ("route9_source", "route9_target", "route9_amount"),
        ("route10_source", "route10_target", "route10_amount"),
        ("route11_source", "route11_target", "route11_amount"),
        ("route12_source", "route12_target", "route12_amount"),
        ("route13_source", "route13_target", "route13_amount"),
        ("route14_source", "route14_target", "route14_amount"),
        ("route15_source", "route15_target", "route15_amount"),
        ("route16_source", "route16_target", "route16_amount"),
    ];
    for (src, tgt, amt) in EXT_ROUTES {
        if vals.plain(src).round() as i32 > 0 && vals.plain(tgt).round() as i32 == target_idx {
            sum += vals.plain(amt);
        }
    }
    sum.clamp(-1.0, 1.0)
}

fn paint_controls(c: &mut Canvas, t: &Palette, vals: &Vals, controls: &[Control]) {
    let label = Font::new(11).bold();
    let value = Font::new(10);
    for control in controls {
        let r = control.rect;
        if !vals.ptrs.contains_key(control.id) {
            continue;
        }
        let cell = r.inset(1.5);
        c.fill_rrect(cell, 2.0, t.sunken_dark.mix(t.window_body, 0.30));
        c.stroke_rrect(cell, 2.0, 1.0, t.text.with_alpha(24));
        match control.kind {
            ControlKind::Knob => {
                let radius = (r.h * 0.21).min(r.w * 0.24).clamp(11.0, 22.0);
                let norm = vals.norm(control.id);
                let cx = r.cx();
                let cy = r.y + radius + 8.0;
                c.fill_circle(cx, cy, radius + 2.5, t.sunken_dark);
                c.stroke_circle(cx, cy, radius + 2.5, 1.0, t.text.with_alpha(28));
                ui::kit::eq::arc_knob(c, cx, cy, radius, norm, t.accent, ui::kit::State::default());
                let mod_depth = target_modulation_depth(vals, control.id);
                if mod_depth.abs() > 0.005 {
                    let bar_w = (r.w - 14.0).max(8.0);
                    let bar_x = r.x + 7.0;
                    let bar_y = r.y + 4.0;
                    c.fill_rect(Rect::new(bar_x, bar_y, bar_w, 2.5), t.sunken_dark);
                    let start = (norm * bar_w).clamp(0.0, bar_w);
                    let end = ((norm + mod_depth).clamp(0.0, 1.0) * bar_w).clamp(0.0, bar_w);
                    let (lo, hi) = if start <= end {
                        (start, end)
                    } else {
                        (end, start)
                    };
                    let color = if mod_depth >= 0.0 {
                        t.accent
                    } else {
                        t.text_dim
                    };
                    c.fill_rect(Rect::new(bar_x + lo, bar_y, (hi - lo).max(2.0), 2.5), color);
                    c.fill_rect(
                        Rect::new(bar_x + start - 1.0, bar_y - 0.5, 2.0, 3.5),
                        t.text,
                    );
                }
                c.text_center(
                    label,
                    Rect::new(r.x + 3.0, r.bottom() - 36.0, r.w - 6.0, 14.0),
                    t.text,
                    control.label,
                );
                let readout = Rect::new(r.x + 8.0, r.bottom() - 20.0, (r.w - 16.0).max(24.0), 15.0);
                c.fill_rrect(readout, 1.5, t.sunken_dark);
                c.stroke_rrect(readout, 1.5, 1.0, t.text.with_alpha(20));
                c.text_center(value, readout, t.text_dim, &value_text(vals, control.id));
            }
            ControlKind::Choice(labels) => {
                let button = Rect::new(
                    r.x + 6.0,
                    r.y + 8.0,
                    r.w - 12.0,
                    (r.h - 32.0).clamp(22.0, 30.0),
                );
                c.fill_rrect(button, 2.0, t.sunken_dark);
                c.stroke_rrect(button, 2.0, 1.0, t.text.with_alpha(38));
                let index = vals.plain(control.id).round().max(0.0) as usize;
                let text = labels.get(index).copied().unwrap_or("—");
                c.text_center(label, button, t.text, text);
                c.text_center(
                    value,
                    Rect::new(r.x + 3.0, r.bottom() - 20.0, r.w - 6.0, 15.0),
                    t.text_dim,
                    control.label,
                );
            }
            ControlKind::Toggle => {
                let on = vals.norm(control.id) >= 0.5;
                let button = Rect::new(
                    r.x + 6.0,
                    r.y + 8.0,
                    r.w - 12.0,
                    (r.h - 32.0).clamp(22.0, 30.0),
                );
                c.fill_rrect(
                    button,
                    2.0,
                    if on {
                        t.accent.with_alpha(30)
                    } else {
                        t.sunken_dark
                    },
                );
                c.stroke_rrect(
                    button,
                    2.0,
                    1.0,
                    if on { t.accent } else { t.text.with_alpha(32) },
                );
                let led = Rect::new(button.x + 6.0, button.cy() - 3.0, 6.0, 6.0);
                c.fill_rect(
                    led,
                    if on {
                        t.accent
                    } else {
                        t.text_dim.with_alpha(90)
                    },
                );
                c.text_center(
                    label,
                    Rect::new(button.x + 10.0, button.y, button.w - 10.0, button.h),
                    if on { t.text } else { t.text_dim },
                    if on { "ON" } else { "OFF" },
                );
                c.text_center(
                    value,
                    Rect::new(r.x + 3.0, r.bottom() - 20.0, r.w - 6.0, 15.0),
                    t.text_dim,
                    control.label,
                );
            }
        }
    }
}

fn value_text(vals: &Vals, id: &str) -> String {
    let value = vals.plain(id);
    if !value.is_finite() {
        return "—".into();
    }
    match id {
        "cutoff" | "f2_cutoff" => {
            if value >= 1000.0 {
                format!("{:.1} kHz", value / 1000.0)
            } else {
                format!("{value:.0} Hz")
            }
        }
        "attack" | "decay" | "release" | "glide" | "fx_delay-time" => {
            if value < 1.0 {
                format!("{:.0} ms", value * 1000.0)
            } else {
                format!("{value:.2} s")
            }
        }
        "resonance" | "f2_resonance" => format!("{value:.2} Q"),
        "detune" | "ob_det" | "oc_det" | "oa_fine" | "ob_fine" | "oc_fine" => {
            format!("{value:.1} ct")
        }
        "mod-ratio" => format!("{value:.2}×"),
        _ => vals.text(id),
    }
}

pub struct HazeumEditor {
    state: HazeumState,
    scale: AtomicU32,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    slot: plugkit::gui::Slot,
}

impl HazeumEditor {
    pub fn new(state: HazeumState) -> Self {
        Self {
            state,
            scale: AtomicU32::new(1.0f32.to_bits()),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            slot: Default::default(),
        }
    }
}

impl Editor for HazeumEditor {
    fn spawn(
        &self,
        parent: ParentWindowHandle,
        context: Arc<dyn GuiContext>,
    ) -> Box<dyn Any + Send> {
        #[cfg(any(windows, target_os = "linux"))]
        let scale = f32::from_bits(self.scale.load(Ordering::Relaxed));
        let view = View::new(self.state.clone(), Some(context));
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let view = {
            let mut view = view;
            let wake = self.slot.clone();
            view.wake = Arc::new(move || plugkit::gui::notify(&wake));
            view
        };
        match parent {
            #[cfg(windows)]
            ParentWindowHandle::Win32Hwnd(hwnd) => Box::new(win::open(hwnd, scale, view)),
            #[cfg(target_os = "linux")]
            ParentWindowHandle::X11Window(window) => {
                Box::new(unix::open(window, scale, view, &self.slot))
            }
            #[cfg(target_os = "macos")]
            ParentWindowHandle::AppKitNsView(window) => {
                let scale = plugkit::gui::backing_scale(window as usize);
                Box::new(unix::open(window as usize, scale, view, &self.slot))
            }
            #[allow(unreachable_patterns)]
            _ => Box::new(()),
        }
    }

    fn size(&self) -> (u32, u32) {
        SIZE
    }

    fn set_scale_factor(&self, factor: f32) -> bool {
        if !factor.is_finite() || !(0.5..=4.0).contains(&factor) {
            return false;
        }
        self.scale.store(factor.to_bits(), Ordering::Relaxed);
        true
    }

    fn param_value_changed(&self, _: &str, _: f32) {}
    fn param_modulation_changed(&self, _: &str, _: f32) {}
    fn param_values_changed(&self) {}
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Overview,
    Osc,
    Mix,
    Fx,
    Matrix,
    Sequence,
    Sources,
    Global,
    Browser,
    Scope,
}

impl Page {
    const MAIN: [(Self, &'static str); 8] = [
        (Self::Overview, "OVERVIEW"),
        (Self::Osc, "OSC"),
        (Self::Mix, "FILTERS"),
        (Self::Fx, "FX"),
        (Self::Matrix, "MATRIX"),
        (Self::Sequence, "SEQUENCE"),
        (Self::Sources, "SOURCES"),
        (Self::Global, "GLOBAL"),
    ];

    fn tab(index: usize, width: f32) -> Rect {
        let step = (width - 36.0) / Self::MAIN.len() as f32;
        Rect::new(18.0 + index as f32 * step, 49.0, step - 5.0, 32.0)
    }

    fn tab_at(x: f32, y: f32, width: f32) -> Option<Self> {
        Self::MAIN
            .iter()
            .enumerate()
            .find(|(i, _)| Self::tab(*i, width).contains(x, y))
            .map(|(_, p)| p.0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum GlobalSection {
    #[default]
    Voice,
    Sources,
    Warp,
}

#[derive(Clone, Copy)]
struct Drag {
    id: &'static str,
    y: f32,
}

#[derive(Clone, Copy)]
struct RouteDrag {
    source: usize,
    x: f32,
    y: f32,
}

#[derive(Clone, Copy)]
struct ChoiceMenu {
    id: &'static str,
    labels: &'static [&'static str],
    anchor: Rect,
    native: bool,
    scroll: usize,
}

#[derive(Clone)]
enum FileRequest {
    Audio {
        slot: usize,
        revision: u64,
        frame_size: usize,
    },
    Source {
        slot: usize,
        revision: u64,
        append: bool,
    },
    PresetOpen,
    PresetSave,
    PresetExport(crate::hzum::PresetKey),
}

impl FileRequest {
    fn id(&self) -> u32 {
        match self {
            Self::Audio { .. } => 1,
            Self::Source { .. } => 4,
            Self::PresetOpen => 2,
            Self::PresetSave => 3,
            Self::PresetExport(_) => 5,
        }
    }
}

enum UiEvent {
    Begin(String),
    Value(String, f32),
    End(String),
    Edited,
    TypeIn(String, f32, f32),
    Menu(ChoiceMenu),
}

enum JobResult {
    Audio,
    Sources {
        slot: usize,
        count: usize,
    },
    SlicesAnalyzed {
        slot: usize,
        zone: usize,
        revision: u64,
        sensitivity: f32,
        preview: crate::sources::sample::slicing::SlicePreview,
    },
    SlicesApplied {
        slot: usize,
        zone: usize,
    },
    TableEdited,
    Preview(crate::library::ImportPreview),
    InstallFailed(crate::library::ImportPreview, String),
    Library(crate::library::Library, String),
    Prepared(Box<PreparedJob>),
    Saved(String),
}

struct PreparedJob {
    preset: crate::hzum::PreparedPreset,
    key: crate::hzum::PresetKey,
    name: String,
    revision: u64,
    values: u64,
    shapes: crate::shapes::ShapeBank,
    source_revision: u64,
    tables: [dsp::wavetable::Wavetable; crate::table::TABLE_SLOTS],
}

struct ImportJob {
    done: Arc<AtomicBool>,
    result: Arc<Mutex<Option<Result<JobResult, String>>>>,
    thread: JoinHandle<()>,
}

struct TextEdit {
    id: String,
    text: String,
    selected: bool,
}

/// Logical coordinates, hit testing and gesture state are shared by all adapters.
pub struct View {
    state: HazeumState,
    vals: Vals,
    page: Page,
    global: GlobalSection,
    osc: OscUi,
    overview: overview::State,
    sequence: sequencer_page::State,
    source_page: source_page::SourcePage,
    keyboard: keyboard::State,
    filters: FilterUi,
    wave: WaveView,
    modulation: mod_page::State,
    effects: fx_page::State,
    browser: browser::Browser,
    library: crate::library::Library,
    library_loaded: bool,
    current_preset: Option<crate::hzum::PresetKey>,
    table_hash: Cell<((u64, u64), u64)>,
    ui_revision: u64,
    inline: bool,
    drag: Option<Drag>,
    wave_gesture: Option<&'static str>,
    wave_slot: Option<usize>,
    route_drag: Option<RouteDrag>,
    shape_at_drag: Option<crate::shapes::ShapeBank>,
    menu: Option<ChoiceMenu>,
    text_edit: Option<TextEdit>,
    events: Vec<UiEvent>,
    pending_file: Option<FileRequest>,
    file_requested: bool,
    dialog: Option<dialog::Dialog>,
    dialog_directory: Option<PathBuf>,
    import: Option<ImportJob>,
    status: String,
    table_changed: bool,
    last_stamp: u64,
    last_active_notes: u128,
    scope_start: u64,
    scope_generation: u64,
    scope_hop: u64,
    last_scope_revision: u64,
    last_scope_audible: bool,
    spectrogram: visualization::Spectrogram,
    spectra: [visualization::Spectrum; 2],
    scope_wave: [[f32; crate::scope::WINDOW]; 2],
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl View {
    pub fn new(state: HazeumState, context: Option<Arc<dyn GuiContext>>) -> Self {
        let inline = context.is_none();
        let vals = Vals::new(&*state.params, state.params.live.clone(), context);
        let initial = state.params.table.revision() == 0
            && state.params.shapes.snapshot() == crate::shapes::ShapeBank::default()
            && state
                .params
                .sources
                .snapshot()
                .banks
                .iter()
                .all(|bank| bank.zones().is_empty())
            && vals
                .ptrs
                .keys()
                .all(|id| (vals.actual(id) - vals.default_norm(id)).abs() < 1e-6);
        let library = crate::library::Library::memory();
        // A fresh instance starts at Init. Store its identity once so later edits and
        // host state reloads use the same persistent source of truth as loaded presets.
        if initial
            && state
                .params
                .preset_identity
                .lock()
                .expect("preset lock poisoned")
                .is_none()
            && let Some(entry) = library
                .entries("", false)
                .into_iter()
                .find(|e| e.key().preset_id == crate::presets::INIT_PRESET_ID)
        {
            let identity = (
                entry.key().container_id.clone(),
                entry.key().preset_id.clone(),
                entry.name().to_owned(),
                parameter_snapshot(&vals),
                sound_hash(
                    &state.params.table.snapshot_bank(),
                    &state.params.sources.snapshot(),
                ),
                shape_hash(&state.params.shapes.snapshot()),
            );
            *state
                .params
                .preset_identity
                .lock()
                .expect("preset lock poisoned") = Some(identity);
        }
        Self {
            state,
            vals,
            page: Page::Overview,
            global: GlobalSection::Voice,
            osc: Default::default(),
            overview: Default::default(),
            sequence: Default::default(),
            source_page: Default::default(),
            keyboard: Default::default(),
            filters: FilterUi,
            wave: Default::default(),
            modulation: Default::default(),
            effects: Default::default(),
            browser: Default::default(),
            library,
            library_loaded: false,
            current_preset: None,
            table_hash: Cell::new(((u64::MAX, u64::MAX), 0)),
            ui_revision: 0,
            inline,
            drag: None,
            wave_gesture: None,
            wave_slot: None,
            route_drag: None,
            shape_at_drag: None,
            menu: None,
            text_edit: None,
            events: Vec::new(),
            pending_file: None,
            file_requested: false,
            dialog: None,
            dialog_directory: None,
            import: None,
            status: String::new(),
            table_changed: false,
            last_stamp: 0,
            last_active_notes: 0,
            scope_start: 0,
            scope_generation: 0,
            scope_hop: 0,
            last_scope_revision: 0,
            last_scope_audible: false,
            spectrogram: visualization::Spectrogram::new(64, 32, -80.0, 0.0),
            spectra: std::array::from_fn(|_| visualization::Spectrum::new(crate::scope::WINDOW)),
            scope_wave: [[0.0; crate::scope::WINDOW]; 2],
            wake: Arc::new(|| {
                #[cfg(feature = "linked")]
                plugkit::inline::wake();
            }),
        }
    }

    fn begin(&mut self, id: &str) {
        self.vals.begin(id);
        self.events.push(UiEvent::Begin(id.into()));
    }
    fn set_value(&mut self, id: &str, value: f32) {
        let value = value.clamp(0.0, 1.0);
        self.vals.set(id, value);
        self.events.push(UiEvent::Value(id.into(), value));
    }
    fn end(&mut self, id: &str) {
        self.vals.end(id);
        self.events.push(UiEvent::End(id.into()));
    }
    fn edit(&mut self, id: &str, value: f32) {
        self.begin(id);
        self.set_value(id, value);
        self.end(id);
    }
    fn edited(&mut self) {
        self.table_changed = true;
        self.events.push(UiEvent::Edited);
    }
    fn take_events(&mut self) -> Vec<UiEvent> {
        std::mem::take(&mut self.events)
    }
    fn take_table_change(&mut self) -> bool {
        std::mem::take(&mut self.table_changed)
    }

    fn set_page(&mut self, page: Page) {
        if page == self.page {
            return;
        }
        self.cancel_interaction();
        if self.page == Page::Scope {
            self.state.scope.unsubscribe();
        }
        self.page = page;
        self.touch();
        if page == Page::Browser && !self.library_loaded && self.import.is_none() {
            self.load_library();
        }
        if page == Page::Scope {
            self.state.scope.subscribe();
            self.scope_start = self.state.scope.position();
            self.scope_generation = self.state.scope.generation();
            self.scope_hop = self.scope_start / crate::scope::HOP;
            self.spectrogram.clear();
        }
    }

    fn body(&self) -> Rect {
        BODY
    }

    fn controls(&self) -> Vec<Control> {
        match self.page {
            Page::Overview => self.overview.controls(&self.vals),
            Page::Osc => self.osc.controls(self.body(), &self.vals),
            Page::Mix => self.filters.controls(self.body(), &self.vals),
            Page::Fx => self.effects.controls(self.body(), &self.vals),
            Page::Matrix => self.modulation.controls(self.body(), &self.vals),
            Page::Sequence => self.sequence.controls(self.body(), &self.vals),
            Page::Sources => self.source_page.controls(&self.vals),
            Page::Global => self.global_controls(),
            Page::Browser | Page::Scope => Vec::new(),
        }
    }

    fn global_tab(&self, index: usize) -> Rect {
        let b = self.body();
        Rect::new(b.x + index as f32 * b.w / 3.0, b.y, b.w / 3.0 - 5.0, 32.0)
    }

    fn global_specs(&self) -> &'static [(&'static str, &'static str, ControlKind)] {
        use ControlKind::*;
        match self.global {
            GlobalSection::Voice => &[
                (
                    "voice-mode",
                    "Voice mode",
                    Choice(&["Poly", "Mono", "Legato"]),
                ),
                ("glide", "Glide", Knob),
                ("level", "Output", Knob),
                ("oversampling", "Quality", Choice(&["1×", "2×", "4×"])),
            ],
            GlobalSection::Sources => &[
                ("sub", "Sub level", Knob),
                (
                    "sub_shape",
                    "Sub shape",
                    Choice(&["Sine", "Triangle", "Saw", "Square"]),
                ),
                ("sub_oct", "Sub octave", Knob),
                ("sub_ph", "Sub phase", Knob),
                ("sub_pan", "Sub pan", Knob),
                ("noise", "Noise level", Knob),
                ("noise_pan", "Noise pan", Knob),
            ],
            GlobalSection::Warp => &[
                (
                    "mod-mode",
                    "Modulation",
                    Choice(&["Off", "Frequency", "Phase", "Ring"]),
                ),
                ("mod-ratio", "Mod ratio", Knob),
                ("mod-depth", "Mod depth", Knob),
                ("warp-mode", "Warp 1", Choice(crate::modulation::WARP_NAMES)),
                ("warp-amount", "Warp 1 amount", Knob),
                (
                    "warp2-mode",
                    "Warp 2",
                    Choice(crate::modulation::WARP_NAMES),
                ),
                ("warp2-amount", "Warp 2 amount", Knob),
            ],
        }
    }

    fn global_controls(&self) -> Vec<Control> {
        self.global_specs()
            .iter()
            .enumerate()
            .map(|(i, &(id, label, kind))| Control {
                id,
                label,
                kind,
                rect: Rect::new(
                    self.body().x + (i % 4) as f32 * 156.0 + 3.0,
                    self.body().y + 54.0 + (i / 4) as f32 * 110.0,
                    150.0,
                    104.0,
                ),
            })
            .collect()
    }

    fn control_at(&self, x: f32, y: f32) -> Option<Control> {
        self.controls()
            .into_iter()
            .find(|control| control.rect.contains(x, y))
    }

    fn preset_prev() -> Rect {
        Rect::new(212.0, 10.0, 30.0, 27.0)
    }
    fn preset_bar() -> Rect {
        Rect::new(246.0, 10.0, 382.0, 27.0)
    }
    fn preset_next() -> Rect {
        Rect::new(632.0, 10.0, 30.0, 27.0)
    }
    fn browser_button() -> Rect {
        Rect::new(670.0, 10.0, 82.0, 27.0)
    }
    fn scope_button() -> Rect {
        Rect::new(760.0, 10.0, 74.0, 27.0)
    }
    fn source_button(&self, index: usize) -> Rect {
        Rect::new(
            SIZE.0 as f32 - 308.0 + index as f32 * 72.0,
            SIZE.1 as f32 - 45.0,
            67.0,
            29.0,
        )
    }

    fn preset_caption(&self) -> String {
        let identity = self
            .state
            .params
            .preset_identity
            .lock()
            .expect("preset lock poisoned");
        let Some((container, preset, name, baseline, tables, shapes)) = identity.as_ref() else {
            return "Custom".into();
        };
        if !crate::hzum::valid_id(container)
            || !crate::hzum::valid_id(preset)
            || name.chars().count() > 256
        {
            return "Custom".into();
        }
        let key = crate::hzum::PresetKey {
            container_id: container.clone(),
            preset_id: preset.clone(),
        };
        let name = self
            .library
            .get(&key)
            .map_or(name.as_str(), |entry| entry.name());
        let modified = !matches_parameters(&self.vals, baseline)
            || *tables != self.table_signature()
            || *shapes != self.shape_signature();
        if modified {
            format!("{name} *")
        } else {
            name.into()
        }
    }

    fn active_preset(&self) -> Option<crate::hzum::PresetKey> {
        let identity = self
            .state
            .params
            .preset_identity
            .lock()
            .expect("preset lock poisoned");
        let (container, preset, ..) = identity.as_ref()?;
        (crate::hzum::valid_id(container) && crate::hzum::valid_id(preset)).then(|| {
            crate::hzum::PresetKey {
                container_id: container.clone(),
                preset_id: preset.clone(),
            }
        })
    }

    fn table_signature(&self) -> u64 {
        let revision = (
            self.state.params.table.revision(),
            self.state.params.sources.revision(),
        );
        let (cached_revision, hash) = self.table_hash.get();
        if revision == cached_revision {
            return hash;
        }
        let hash = sound_hash(
            &self.state.params.table.snapshot_bank(),
            &self.state.params.sources.snapshot(),
        );
        self.table_hash.set((revision, hash));
        hash
    }

    fn step_preset(&mut self, backwards: bool) {
        let keys: Vec<_> = self
            .library
            .entries("", false)
            .into_iter()
            .map(|e| e.key().clone())
            .collect();
        if keys.is_empty() {
            return;
        }
        let current = self
            .active_preset()
            .and_then(|key| keys.iter().position(|k| *k == key));
        let index = match (current, backwards) {
            (Some(i), true) => (i + keys.len() - 1) % keys.len(),
            (Some(i), false) => (i + 1) % keys.len(),
            (None, true) => keys.len() - 1,
            (None, false) => 0,
        };
        self.load_preset(keys[index].clone());
    }

    fn current_slot(&self) -> usize {
        self.osc.table_slot(&self.vals)
    }
    fn position_id(&self) -> &'static str {
        self.osc.position_id(&self.vals)
    }
    fn frame_size(&self) -> usize {
        256usize << (self.vals.plain("frame-size") as usize).min(4)
    }

    fn wave_action(&mut self, action: WaveAction) {
        match action {
            WaveAction::None => (),
            WaveAction::BeginSelect(value) => {
                let id = self.position_id();
                self.wave_gesture = Some(id);
                self.begin(id);
                self.set_value(id, value);
            }
            WaveAction::Select(value) => {
                if let Some(id) = self.wave_gesture {
                    self.set_value(id, value);
                }
            }
            WaveAction::SelectOnce(value) => self.edit(self.position_id(), value),
            WaveAction::EndSelect => {
                if let Some(id) = self.wave_gesture.take() {
                    self.end(id);
                }
            }
            WaveAction::Commit {
                frame,
                samples,
                revision,
            } => {
                let slot = self.wave_slot.take().unwrap_or_else(|| self.current_slot());
                let state = self.state.clone();
                self.spawn_job("Updating wavetable...", move || {
                    state
                        .params
                        .table
                        .edit_slot_frame_if_revision(slot, frame, &samples, Some(revision))
                        .map_err(|error| format!("Wave edit: {error}"))?;
                    Ok(JobResult::TableEdited)
                });
            }
            WaveAction::Import => {
                let slot = self.current_slot();
                if let Some(revision) = self.state.params.table.slot_revision(slot) {
                    self.request_file(FileRequest::Audio {
                        slot,
                        revision,
                        frame_size: self.frame_size(),
                    });
                }
            }
            WaveAction::CycleFrameSize => {
                let next = (self.vals.plain("frame-size") as usize + 1) % 5;
                let value = self.vals.plain_to_norm("frame-size", next as f32);
                self.edit("frame-size", value);
            }
        }
    }

    fn cancel_interaction(&mut self) {
        self.keyboard.release(&self.state.params.preview);
        self.browser.blur_search();
        if let Some(drag) = self.drag.take() {
            self.end(drag.id);
        }
        if self.wave.captured() {
            let action = self.wave.cancel();
            self.wave_action(action);
        }
        self.wave_slot = None;
        self.route_drag = None;
        self.shape_at_drag = None;
        if let Some(ids) = self.modulation.envelope_up() {
            for id in ids.into_iter().flatten() {
                self.end(id);
            }
        }
        self.modulation.cancel();
        self.menu = None;
        self.text_edit = None;
    }

    fn request_file(&mut self, request: FileRequest) {
        if self.import.is_none() {
            if self.dialog.is_some() {
                return;
            }
            if !self.inline {
                self.dialog = Some(dialog::Dialog::new(
                    &request,
                    self.dialog_directory.as_deref(),
                ));
            }
            self.pending_file = Some(request);
            self.file_requested = self.inline;
            self.touch();
        }
    }

    fn dialog_action(&mut self, action: dialog::Action) {
        if matches!(action, dialog::Action::None) {
            return;
        }
        self.dialog_directory = self
            .dialog
            .take()
            .map(|dialog| dialog.directory().to_path_buf());
        match action {
            dialog::Action::None => (),
            dialog::Action::Cancel => self.cancel_file(),
            dialog::Action::Choose { path, replace } => {
                if let Some(id) = self.pending_file.as_ref().map(FileRequest::id) {
                    self.file_chosen_with(id, path, replace);
                }
            }
        }
        self.touch();
    }

    fn take_file_request(&mut self) -> Option<FileRequest> {
        if std::mem::take(&mut self.file_requested) {
            self.pending_file.clone()
        } else {
            None
        }
    }

    fn cancel_file(&mut self) {
        self.pending_file = None;
        self.file_requested = false;
    }

    fn spawn_job<F>(&mut self, message: &str, work: F)
    where
        F: FnOnce() -> Result<JobResult, String> + Send + 'static,
    {
        if self.import.is_some() {
            self.status = "Another operation is in progress".into();
            return;
        }
        let done = Arc::new(AtomicBool::new(false));
        let result = Arc::new(Mutex::new(None));
        let (worker_done, worker_result, wake) = (done.clone(), result.clone(), self.wake.clone());
        match std::thread::Builder::new()
            .name("hazeum-editor".into())
            .spawn(move || {
                let result = work();
                *worker_result.lock().expect("editor result poisoned") = Some(result);
                worker_done.store(true, Ordering::Release);
                wake();
            }) {
            Ok(thread) => {
                self.status = message.into();
                self.import = Some(ImportJob {
                    done,
                    result,
                    thread,
                });
            }
            Err(error) => self.status = format!("Operation failed: {error}"),
        }
        self.touch();
    }

    fn load_library(&mut self) {
        self.spawn_job("Loading preset library...", || {
            let library = crate::library::Library::default();
            let message = library
                .warning()
                .unwrap_or("Preset library ready")
                .to_owned();
            Ok(JobResult::Library(library, message))
        });
    }

    fn file_chosen(&mut self, id: u32, path: PathBuf) {
        self.file_chosen_with(id, path, true);
    }

    fn file_chosen_with(&mut self, id: u32, path: PathBuf, replace: bool) {
        if self
            .pending_file
            .as_ref()
            .is_none_or(|request| request.id() != id)
        {
            return;
        }
        let Some(request) = self.pending_file.take() else {
            return;
        };
        self.file_requested = false;
        match request {
            FileRequest::Audio {
                slot,
                revision,
                frame_size,
            } => {
                let state = self.state.clone();
                self.spawn_job("Importing wavetable...", move || {
                    crate::import::load_into(
                        &state.params.table,
                        slot,
                        &path,
                        frame_size,
                        revision,
                    )?;
                    Ok(JobResult::Audio)
                });
            }
            FileRequest::Source {
                slot,
                revision,
                append,
            } => {
                let params = self.state.params.clone();
                self.spawn_job("Importing sample...", move || {
                    if params.sources.revision() != revision {
                        return Err("Sample bank changed during import".into());
                    }
                    let snapshot = params.sources.snapshot();
                    let bank = crate::sources::import::load(&path, &snapshot.banks[slot], append)?;
                    let count = bank.zones().len();
                    params
                        .sources
                        .publish_slot(slot, bank, Some(revision))
                        .map_err(str::to_owned)?;
                    Ok(JobResult::Sources { slot, count })
                });
            }
            FileRequest::PresetOpen => self.spawn_job("Reading preset bank...", move || {
                crate::library::ImportPreview::read(&path).map(JobResult::Preview)
            }),
            FileRequest::PresetSave => self.save_preset(path, replace),
            FileRequest::PresetExport(key) => {
                let library = self.library.clone();
                self.spawn_job("Exporting preset...", move || {
                    library.export(&path, &[key])?;
                    Ok(JobResult::Saved(path.display().to_string()))
                });
            }
        }
    }

    fn drop_file(&mut self, path: PathBuf) {
        if self.import.is_some() || self.dialog.is_some() {
            self.status = "Another operation is in progress".into();
            return;
        }
        let extension = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let request = match extension.as_str() {
            "hzum" => FileRequest::PresetOpen,
            ext if AUDIO_EXTENSIONS
                .iter()
                .any(|known| ext.eq_ignore_ascii_case(known)) =>
            {
                if self.page == Page::Sources {
                    FileRequest::Source {
                        slot: self.source_page.oscillator(),
                        revision: self.state.params.sources.revision(),
                        append: false,
                    }
                } else {
                    let slot = self.current_slot();
                    let Some(revision) = self.state.params.table.slot_revision(slot) else {
                        return;
                    };
                    FileRequest::Audio {
                        slot,
                        revision,
                        frame_size: self.frame_size(),
                    }
                }
            }
            _ => {
                self.status = "Unsupported file".into();
                return;
            }
        };
        let id = request.id();
        self.pending_file = Some(request);
        self.file_chosen(id, path);
    }

    fn poll_import(&mut self) {
        if !self
            .import
            .as_ref()
            .is_some_and(|job| job.done.load(Ordering::Acquire))
        {
            return;
        }
        let job = self.import.take().expect("completed operation");
        let joined = job.thread.join();
        let result = job.result.lock().expect("editor result poisoned").take();
        match (joined, result) {
            (Ok(()), Some(Ok(JobResult::Audio))) => {
                self.edited();
                self.status = "Wavetable imported".into();
            }
            (
                Ok(()),
                Some(Ok(JobResult::SlicesAnalyzed {
                    slot,
                    zone,
                    revision,
                    sensitivity,
                    preview,
                })),
            ) => {
                self.accept_slices(slot, zone, revision, sensitivity, preview);
            }
            (Ok(()), Some(Ok(JobResult::SlicesApplied { slot, zone }))) => {
                self.slices_applied(slot, zone);
            }
            (Ok(()), Some(Ok(JobResult::Sources { slot, count }))) => {
                if slot == self.source_page.oscillator() {
                    self.source_page.select_last(count);
                }
                self.edited();
                self.status = "Sample bank imported".into();
            }
            (Ok(()), Some(Ok(JobResult::TableEdited))) => {
                self.edited();
                self.status = "Wavetable updated".into();
            }
            (Ok(()), Some(Ok(JobResult::Preview(preview)))) => {
                self.browser.show_import(preview);
                self.set_page(Page::Browser);
                self.status = "Select presets to import".into();
            }
            (Ok(()), Some(Ok(JobResult::InstallFailed(preview, error)))) => {
                self.browser.show_import(preview);
                self.status = format!("Import failed: {error}");
            }
            (Ok(()), Some(Ok(JobResult::Library(library, message)))) => {
                self.library = library;
                self.library_loaded = true;
                self.status = message;
            }
            (Ok(()), Some(Ok(JobResult::Prepared(prepared)))) => self.apply_prepared(*prepared),
            (Ok(()), Some(Ok(JobResult::Saved(message)))) => self.status = message,
            (Ok(()), Some(Err(error))) => self.status = error,
            _ => self.status = "Operation failed".into(),
        }
        self.touch();
    }

    fn poll_browser_search(&mut self) -> bool {
        let changed = self.browser.poll_search();
        if changed {
            self.touch();
        }
        changed
    }

    fn touch(&mut self) {
        self.ui_revision = self.ui_revision.wrapping_add(1);
    }

    fn menu_rect(&self, menu: ChoiceMenu) -> Rect {
        let rows = menu.labels.len().min(18) as f32;
        let h = rows * 25.0 + 8.0;
        let w = menu.anchor.w.clamp(156.0, 300.0);
        let x = menu.anchor.x.clamp(8.0, SIZE.0 as f32 - w - 8.0);
        let y = if menu.anchor.bottom() + h <= SIZE.1 as f32 - 8.0 {
            menu.anchor.bottom()
        } else {
            (menu.anchor.y - h).max(8.0)
        };
        Rect::new(x, y, w, h)
    }

    fn menu_pick(&mut self, index: usize) {
        let Some(menu) = self.menu.take() else { return };
        if index < menu.labels.len() {
            let value = self.vals.plain_to_norm(menu.id, index as f32);
            self.edit(menu.id, value);
        }
    }

    fn open_choice(&mut self, control: Control, labels: &'static [&'static str]) {
        let menu = ChoiceMenu {
            id: control.id,
            labels,
            anchor: control.rect,
            native: !self.inline,
            scroll: 0,
        };
        self.menu = Some(menu);
        if self.inline {
            self.events.push(UiEvent::Menu(menu));
        }
    }

    fn request_text(&mut self, id: &str, x: f32, y: f32) {
        if self.inline {
            self.events.push(UiEvent::TypeIn(id.into(), x, y));
        } else if let Some(text) = self.text(id) {
            self.text_edit = Some(TextEdit {
                id: id.into(),
                text,
                selected: true,
            });
        }
    }

    fn text(&self, id: &str) -> Option<String> {
        if id == "browser-search" {
            Some(self.browser.query().into())
        } else if self.vals.ptrs.contains_key(id) {
            Some(self.vals.text(id))
        } else {
            None
        }
    }

    fn accept_text(&mut self, id: &str, text: &str) {
        if id == "browser-search" {
            self.browser.set_query(text.into());
            self.touch();
            return;
        }
        if !self.vals.ptrs.contains_key(id) {
            return;
        }
        if let Some(value) = self.vals.parse(id, text) {
            self.edit(id, value);
        } else {
            self.status = format!("Invalid value for {id}");
        }
    }

    /// Native adapters call this only for keys delivered to the focused editor.
    fn key(&mut self, sym: u32, character: Option<char>, ctrl: bool, shift: bool) {
        self.touch();
        if let Some(dialog) = &mut self.dialog {
            let action = dialog.key(BODY, sym, character, ctrl);
            self.dialog_action(action);
            return;
        }
        let Some(edit) = self.text_edit.as_mut() else {
            use plugkit::inline::EditorKey;
            let key = match sym {
                0xff1b => Some(EditorKey::Escape),
                0xff52 => Some(EditorKey::Up),
                0xff54 => Some(EditorKey::Down),
                0xff51 => Some(EditorKey::Left),
                0xff53 => Some(EditorKey::Right),
                0xff50 => Some(EditorKey::Home),
                0xff57 => Some(EditorKey::End),
                0xff0d | 0xff8d => Some(EditorKey::Char('\n')),
                0xff08 => Some(EditorKey::Char('\u{8}')),
                0xffff => Some(EditorKey::Delete),
                _ => character.filter(|c| !c.is_control()).map(EditorKey::Char),
            };
            if self.page == Page::Browser {
                if let Some(key) = key {
                    self.browser_key(
                        key,
                        plugkit::inline::Mods {
                            ctrl,
                            shift,
                            alt: false,
                        },
                    );
                }
            } else if sym == 0xff1b {
                self.cancel_interaction();
            }
            return;
        };
        match sym {
            0xff1b => {
                self.text_edit = None;
            }
            0xff0d | 0xff8d => {
                let edit = self.text_edit.take().expect("active text edit");
                self.accept_text(&edit.id, &edit.text);
            }
            0xff08 | 0xffff => {
                if edit.selected {
                    edit.text.clear();
                    edit.selected = false;
                } else {
                    edit.text.pop();
                }
            }
            _ if ctrl && matches!(character, Some('a' | 'A')) => edit.selected = true,
            _ if !ctrl => {
                if let Some(ch) = character.filter(|ch| !ch.is_control()) {
                    if edit.selected {
                        edit.text.clear();
                        edit.selected = false;
                    }
                    if edit.text.len() < 256 {
                        edit.text.push(ch);
                    }
                }
            }
            _ => (),
        }
    }
    fn browser_action(&mut self, action: BrowserAction) {
        match action {
            BrowserAction::None => (),
            BrowserAction::Close => self.set_page(Page::Osc),
            BrowserAction::Open => self.request_file(FileRequest::PresetOpen),
            BrowserAction::Save => self.request_file(FileRequest::PresetSave),
            BrowserAction::Load(key) => {
                self.current_preset = Some(key.clone());
                self.load_preset(key);
            }
            BrowserAction::Export(key) => self.request_file(FileRequest::PresetExport(key)),
            BrowserAction::Duplicate(key) => {
                if !self.library_loaded {
                    self.status = "Preset library is not ready".into();
                    if self.import.is_none() {
                        self.load_library();
                    }
                    return;
                }
                let mut library = self.library.clone();
                self.spawn_job("Duplicating preset...", move || {
                    library.duplicate_preset(&key)?;
                    Ok(JobResult::Library(
                        library,
                        "Preset duplicated to User bank".into(),
                    ))
                });
            }
            BrowserAction::Prev => {
                if let Some(key) =
                    self.browser
                        .adjacent_in_view(&self.library, self.current_preset.as_ref(), -1)
                {
                    self.current_preset = Some(key.clone());
                    self.load_preset(key);
                }
            }
            BrowserAction::Next => {
                if let Some(key) =
                    self.browser
                        .adjacent_in_view(&self.library, self.current_preset.as_ref(), 1)
                {
                    self.current_preset = Some(key.clone());
                    self.load_preset(key);
                }
            }
            BrowserAction::Favorite(key) => {
                if !self.library_loaded {
                    self.status = "Preset library is not ready".into();
                    if self.import.is_none() {
                        self.load_library();
                    }
                    return;
                }
                let mut library = self.library.clone();
                self.spawn_job("Updating favorites...", move || {
                    library.toggle_favorite(&key)?;
                    Ok(JobResult::Library(library, "Favorites updated".into()))
                });
            }
            BrowserAction::Import(keys) => {
                if self.import.is_some() {
                    return;
                }
                if !self.library_loaded {
                    self.status = "Preset library is not ready".into();
                    self.load_library();
                    return;
                }
                let policy = self.browser.conflict_policy();
                if let Some(preview) = self.browser.take_import() {
                    let mut library = self.library.clone();
                    self.spawn_job("Installing selected presets...", move || {
                        match library.install(preview.clone(), &keys, policy) {
                            Ok(result) => Ok(JobResult::Library(
                                library,
                                format!(
                                    "Installed {}, replaced {}, skipped {}",
                                    result.installed, result.replaced, result.skipped
                                ),
                            )),
                            Err(error) => Ok(JobResult::InstallFailed(preview, error)),
                        }
                    });
                }
            }
        }
    }

    fn connect(&mut self, drag: RouteDrag) {
        let Some(target) = self
            .control_at(drag.x, drag.y)
            .and_then(|c| mod_page::target_for(c.id))
        else {
            self.status = "Drop on a modulation destination".into();
            return;
        };
        let routes = mod_page::route_ids();
        let effective = |i: usize, column: usize| -> i32 {
            let id = routes[i][column];
            let value = self.vals.plain(id).round() as i32;
            if i < 4 {
                if value > 0 {
                    value - 1
                } else {
                    let legacy = format!(
                        "route{}_{}",
                        i + 1,
                        if column == 0 { "source" } else { "target" }
                    );
                    self.vals.plain(&legacy).round() as i32
                }
            } else {
                value
            }
        };
        if (0..routes.len())
            .any(|i| effective(i, 0) == drag.source as i32 && effective(i, 1) == target)
        {
            self.status = "This modulation route already exists".into();
            return;
        }
        let Some(i) = (0..routes.len()).find(|&i| effective(i, 0) == 0 || effective(i, 1) == 0)
        else {
            self.status = "All modulation routes are in use".into();
            return;
        };
        let [source, destination, amount] = routes[i];
        let offset = i32::from(i < 4);
        for (id, plain) in [
            (source, (drag.source as i32 + offset) as f32),
            (destination, (target + offset) as f32),
            (amount, 0.5),
        ] {
            self.edit(id, self.vals.plain_to_norm(id, plain));
        }
        self.status = "Modulation route added".into();
    }

    pub fn down(&mut self, x: f32, y: f32, right: bool, double: bool, _fine: bool) {
        self.touch();
        if let Some(dialog) = &mut self.dialog {
            if !right {
                let action = dialog.down(BODY, x, y, double);
                self.dialog_action(action);
            }
            return;
        }
        if let Some(edit) = self.text_edit.take() {
            self.accept_text(&edit.id, &edit.text);
            return;
        }
        if self.menu.is_some_and(|m| !m.native) {
            self.menu = None;
        }
        if let Some(menu) = self.menu {
            let rect = self.menu_rect(menu);
            if !right && rect.contains(x, y) && y >= rect.y + 4.0 {
                let index = menu.scroll + ((y - rect.y - 4.0) / 25.0) as usize;
                self.menu_pick(index);
            } else {
                self.menu = None;
            }
            return;
        }
        if !right && self.keyboard.down(x, y, &self.state.params.preview) {
            return;
        }
        if right {
            if self.page == Page::Browser && self.browser.search_at(x, y, self.body()) {
                self.request_text("browser-search", x, y);
                return;
            }
            if self.page == Page::Matrix
                && self.modulation.remove_point(
                    x,
                    y,
                    self.body(),
                    &self.state.params.shapes,
                    &self.vals,
                )
            {
                self.edited();
                return;
            }
            if let Some(control) = self.control_at(x, y) {
                self.request_text(control.id, x, y);
            }
            return;
        }
        if let Some(page) = Page::tab_at(x, y, SIZE.0 as f32) {
            self.set_page(page);
            return;
        }
        if Self::scope_button().contains(x, y) {
            self.set_page(if self.page == Page::Scope {
                Page::Osc
            } else {
                Page::Scope
            });
            return;
        }
        if Self::browser_button().contains(x, y) {
            self.set_page(if self.page == Page::Browser {
                Page::Osc
            } else {
                Page::Browser
            });
            return;
        }
        if Self::preset_prev().contains(x, y) {
            self.step_preset(true);
            return;
        }
        if Self::preset_next().contains(x, y) {
            self.step_preset(false);
            return;
        }
        if Self::preset_bar().contains(x, y) {
            self.set_page(Page::Browser);
            return;
        }
        for (i, source) in [1usize, 2, 5, 6].into_iter().enumerate() {
            if self.source_button(i).contains(x, y) {
                self.route_drag = Some(RouteDrag { source, x, y });
                return;
            }
        }
        match self.page {
            Page::Overview => {
                if let Some(action) = self.overview.click(x, y) {
                    match action {
                        overview::Action::Osc(i) => {
                            self.osc.select(i);
                            self.set_page(Page::Osc);
                        }
                        overview::Action::Page(page) => self.set_page(page),
                        overview::Action::Envelope => {
                            self.modulation.show_envelopes();
                            self.set_page(Page::Matrix);
                        }
                        overview::Action::Lfo(i) => {
                            self.modulation.show_lfo(i);
                            self.set_page(Page::Matrix);
                        }
                        overview::Action::Select => (),
                    }
                    return;
                }
            }
            Page::Browser => {
                let action = self.browser.down(x, y, double, self.body(), &self.library);
                self.browser_action(action);
                return;
            }
            Page::Scope => return,
            Page::Osc => {
                if self.osc.click(x, y, self.body()) {
                    self.wave_slot = None;
                    return;
                }
                let bounds = self.osc.wave_bounds(self.body());
                if bounds.contains(x, y) {
                    let slot = self.current_slot();
                    if let Some((table, revision)) = self.state.params.table.snapshot_slot(slot) {
                        let action = self.wave.down(
                            bounds,
                            &table,
                            self.vals.norm(self.position_id()),
                            revision,
                            x,
                            y,
                        );
                        self.wave_slot = Some(slot);
                        self.wave_action(action);
                        if !self.wave.captured() {
                            self.wave_slot = None;
                        }
                    }
                    return;
                }
            }
            Page::Matrix => {
                if self.modulation.click(x, y, self.body()) {
                    return;
                }
                if let Some(ids) = self.modulation.envelope_down(x, y, self.body(), &self.vals) {
                    for id in ids.into_iter().flatten() {
                        self.begin(id);
                    }
                    return;
                }
                if self.modulation.pointer_down(
                    x,
                    y,
                    self.body(),
                    &self.state.params.shapes,
                    &self.vals,
                ) {
                    self.shape_at_drag = Some(self.state.params.shapes.snapshot());
                    return;
                }
            }
            Page::Sequence => {
                if self.sequence.click(x, y, self.body(), &self.vals) {
                    return;
                }
            }
            Page::Sources => {
                let snapshot = self.state.params.sources.snapshot();
                let slot = self.source_page.oscillator();
                if let Some(action) =
                    self.source_page
                        .click(x, y, &self.vals, &snapshot.banks[slot])
                {
                    self.source_action(action);
                    return;
                }
            }
            Page::Fx => {
                if let Some(edits) = self.effects.click(x, y, self.body(), &self.vals) {
                    for (id, value) in edits {
                        self.edit(id, value);
                    }
                    return;
                }
            }
            Page::Global => {
                for (i, section) in [
                    GlobalSection::Voice,
                    GlobalSection::Sources,
                    GlobalSection::Warp,
                ]
                .into_iter()
                .enumerate()
                {
                    if self.global_tab(i).contains(x, y) {
                        self.global = section;
                        return;
                    }
                }
            }
            Page::Mix => (),
        }
        let Some(control) = self.control_at(x, y) else {
            return;
        };
        if double {
            self.edit(control.id, self.vals.default_norm(control.id));
            return;
        }
        match control.kind {
            ControlKind::Choice(labels) => self.open_choice(control, labels),
            ControlKind::Toggle => self.edit(
                control.id,
                if self.vals.norm(control.id) >= 0.5 {
                    0.0
                } else {
                    1.0
                },
            ),
            ControlKind::Knob => {
                self.begin(control.id);
                self.drag = Some(Drag { id: control.id, y });
            }
        }
    }

    pub fn move_to(&mut self, x: f32, y: f32, fine: bool) {
        self.touch();
        if self.dialog.is_some() {
            return;
        }
        if self.page == Page::Browser && self.browser.captured() {
            self.browser.move_to(x, self.body());
            return;
        }
        if self.keyboard.captured() {
            self.keyboard.move_to(x, y, &self.state.params.preview);
            return;
        }
        if let Some(drag) = &mut self.route_drag {
            drag.x = x;
            drag.y = y;
            return;
        }
        if self.wave.captured() {
            let action = self.wave.move_to(self.osc.wave_bounds(self.body()), x, y);
            self.wave_action(action);
            return;
        }
        if let Some(edits) = self.modulation.envelope_move(x, y, self.body(), &self.vals) {
            for (id, value) in edits.into_iter().flatten() {
                self.set_value(id, value);
            }
            return;
        }
        if self.modulation.capturing() {
            self.modulation.pointer_move(x, y, self.body());
            return;
        }
        if let Some(Drag { id, y: previous }) = self.drag {
            self.set_value(
                id,
                self.vals.norm(id) + (previous - y) / if fine { 1200.0 } else { 220.0 },
            );
            self.drag = Some(Drag { id, y });
        }
    }

    pub fn up(&mut self) {
        self.touch();
        self.browser.up();
        self.keyboard.release(&self.state.params.preview);
        if self.dialog.is_some() {
            return;
        }
        if let Some(drag) = self.route_drag.take() {
            self.connect(drag);
        }
        if self.wave.captured() {
            let action = self.wave.up();
            self.wave_action(action);
        }
        self.wave_slot = None;
        if self.modulation.capturing() {
            if self.shape_at_drag == Some(self.state.params.shapes.snapshot()) {
                if self.modulation.pointer_up(&self.state.params.shapes) {
                    self.edited();
                    self.status = "LFO curve updated".into();
                }
            } else {
                self.modulation.cancel();
                self.status = "LFO edit was superseded".into();
            }
        }
        self.shape_at_drag = None;
        if let Some(ids) = self.modulation.envelope_up() {
            for id in ids.into_iter().flatten() {
                self.end(id);
            }
        }
        if let Some(drag) = self.drag.take() {
            self.end(drag.id);
        }
    }

    pub fn wheel(&mut self, x: f32, y: f32, delta: f32, fine: bool) {
        self.touch();
        if let Some(dialog) = &mut self.dialog {
            dialog.wheel(BODY, x, y, delta);
            return;
        }
        if let Some(menu) = self.menu.as_mut().filter(|m| m.native) {
            let max = menu.labels.len().saturating_sub(18);
            if delta > 0.0 {
                menu.scroll = menu.scroll.saturating_sub(1);
            }
            if delta < 0.0 {
                menu.scroll = (menu.scroll + 1).min(max);
            }
            return;
        }
        if self.page == Page::Browser {
            self.browser.wheel(delta);
            return;
        }
        let Some(control) = self.control_at(x, y) else {
            return;
        };
        match control.kind {
            ControlKind::Choice(labels) => {
                let next = (self.vals.plain(control.id).round() as i32 + delta.signum() as i32)
                    .clamp(0, labels.len().saturating_sub(1) as i32);
                self.edit(control.id, self.vals.plain_to_norm(control.id, next as f32));
            }
            ControlKind::Toggle => self.edit(control.id, if delta > 0.0 { 1.0 } else { 0.0 }),
            ControlKind::Knob => self.edit(
                control.id,
                self.vals.norm(control.id) + delta * if fine { 0.001 } else { 0.0125 },
            ),
        }
    }

    fn captured(&self) -> bool {
        self.browser.captured()
            || self.keyboard.captured()
            || self.drag.is_some()
            || self.route_drag.is_some()
            || self.wave.captured()
            || self.modulation.capturing()
    }

    fn shape_signature(&self) -> u64 {
        shape_hash(&self.state.params.shapes.snapshot())
    }

    fn load_preset(&mut self, key: crate::hzum::PresetKey) {
        let Some(entry) = self.library.get(&key).cloned() else {
            self.status = "Preset not found".into();
            return;
        };
        let params = self.state.params.clone();
        let revision = params.table.revision();
        let source_revision = params.sources.revision();
        let values = self.vals.signature();
        let shapes = params.shapes.snapshot();
        self.spawn_job("Preparing preset...", move || {
            let name = entry.name().to_owned();
            let registry = crate::hzum::WaveRegistry::new(&params);
            let mut prepared =
                crate::hzum::prepare_preset(entry.preset(), entry.resources(), &registry)
                    .map_err(|e| e.to_string())?;
            // Missing slots in an older or partial preset use factory tables.
            // Build the complete bank here, away from the editor thread.
            let factory = crate::table::TableStore::default().snapshot();
            let mut tables = std::array::from_fn(|_| factory.as_ref().clone());
            for (slot, table) in std::mem::take(&mut prepared.tables) {
                tables[slot.bank_index()] = table;
            }
            Ok(JobResult::Prepared(Box::new(PreparedJob {
                preset: prepared,
                key,
                name,
                revision,
                source_revision,
                values,
                shapes,
                tables,
            })))
        });
    }

    fn apply_prepared(&mut self, job: PreparedJob) {
        let PreparedJob {
            preset,
            key,
            name,
            revision,
            source_revision,
            values,
            shapes,
            tables,
        } = job;
        if self.state.params.table.revision() != revision
            || self.state.params.sources.revision() != source_revision
            || self.state.params.shapes.snapshot() != shapes
            || self.vals.signature() != values
        {
            self.status = "Preset was superseded by an edit".into();
            return;
        }
        if let Err(error) = self
            .state
            .params
            .table
            .publish_slots_if_revision(tables, Some(revision))
        {
            self.status = format!("Preset resources: {error}");
            return;
        }
        if let Err(error) = self
            .state
            .params
            .shapes
            .publish(preset.shapes.unwrap_or_default())
        {
            self.status = format!("Preset curves: {error}");
            return;
        }
        self.state.params.sources.publish_all(preset.sources);
        for (id, value) in preset.params {
            if self.vals.ptrs.contains_key(&id) && (self.vals.norm(&id) - value).abs() > 1e-6 {
                self.edit(&id, value);
            }
        }
        let identity = (
            key.container_id,
            key.preset_id,
            name.clone(),
            parameter_snapshot(&self.vals),
            self.table_signature(),
            self.shape_signature(),
        );
        *self
            .state
            .params
            .preset_identity
            .lock()
            .expect("preset lock poisoned") = Some(identity);
        self.edited();
        self.status = format!("Loaded {name}");
    }

    fn save_preset(&mut self, path: PathBuf, replace: bool) {
        let params = self.state.params.clone();
        let values: std::collections::BTreeMap<_, _> = self
            .vals
            .ptrs
            .keys()
            .map(|id| (id.clone(), self.vals.norm(id)))
            .collect();
        let revision = params.table.revision();
        let source_revision = params.sources.revision();
        let shapes = params.shapes.snapshot();
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Hazeum Preset")
            .to_owned();
        self.spawn_job("Saving preset...", move || {
            let check = || {
                params.table.revision() == revision
                    && params.sources.revision() == source_revision
                    && params.shapes.snapshot() == shapes
            };
            if !check() {
                return Err("Preset changed before it could be saved".into());
            }
            let container_id = crate::hzum::new_id();
            let meta = crate::hzum::PresetMeta {
                name: name.clone(),
                author: "Haze".into(),
                ..Default::default()
            };
            let mut container = crate::hzum::Container::new(
                container_id.clone(),
                crate::hzum::ContainerMeta {
                    name: name.clone(),
                    app_version: env!("CARGO_PKG_VERSION").into(),
                    ..Default::default()
                },
            );
            let preset = crate::hzum::capture_preset_with(
                &params,
                crate::hzum::new_id(),
                container_id,
                meta,
                &mut container.resources,
                |id, value| values.get(id).copied().unwrap_or(value),
            )
            .map_err(|e| e.to_string())?;
            container.presets.push(preset);
            if !check() {
                return Err("Preset changed while it was being captured".into());
            }
            let write = if replace {
                crate::hzum::write_atomic
            } else {
                crate::hzum::write_atomic_new
            };
            write(&path, &container).map_err(|e| e.to_string())?;
            Ok(JobResult::Saved(format!("Saved {name}")))
        });
    }

    fn command(&self, x: f32, y: f32) -> Option<usize> {
        let id = self.control_at(x, y)?.id;
        self.state
            .params
            .param_map()
            .iter()
            .position(|(key, _, _)| key == id)
    }

    fn browser_key(&mut self, key: plugkit::inline::EditorKey, mods: plugkit::inline::Mods) {
        if self.page != Page::Browser {
            return;
        }
        let action = self.browser.key(key, mods, &self.library);
        self.browser_action(action);
        self.touch();
    }

    fn scope_revision(&self) -> u64 {
        if self.page == Page::Scope {
            (self.state.scope.position() / 2048)
                .wrapping_add(self.state.scope.generation().rotate_left(32))
                .wrapping_add(1 << 60)
        } else {
            0
        }
    }

    pub(super) fn poll_active_notes(&mut self) -> bool {
        let mask = self.state.params.active_notes.snapshot();
        if mask != self.last_active_notes {
            self.last_active_notes = mask;
            true
        } else {
            false
        }
    }

    fn stamp(&self, palette: &Palette) -> u64 {
        self.vals.signature()
            ^ self.state.params.table.revision().rotate_left(17)
            ^ self.state.params.sources.revision().rotate_left(37)
            ^ self.shape_signature().rotate_left(29)
            ^ self.ui_revision.rotate_left(7)
            ^ self.wave.revision().rotate_left(13)
            ^ self
                .dialog
                .as_ref()
                .map_or(0, |dialog| dialog.revision().rotate_left(23))
            ^ u64::from(
                self.import
                    .as_ref()
                    .is_some_and(|j| j.done.load(Ordering::Acquire)),
            )
            .rotate_left(59)
            ^ self.scope_revision()
            ^ {
                let active = self.state.params.active_notes.snapshot();
                (active as u64).rotate_left(41) ^ ((active >> 64) as u64).rotate_left(53)
            }
            ^ (palette as *const Palette as usize as u64)
    }

    fn analyze_scope(&mut self) {
        self.last_scope_revision = self.scope_revision();
        self.last_scope_audible = self.state.scope.audible();
        use crate::scope::{HOP, WINDOW};
        let generation = self.state.scope.generation();
        if generation != self.scope_generation {
            self.scope_generation = generation;
            self.scope_start = 0;
            self.scope_hop = 0;
            self.spectrogram.clear();
        }
        let current = self.state.scope.position() / HOP;
        if current <= self.scope_hop {
            return;
        }
        let first = (self.scope_hop + 1)
            .max(current.saturating_sub(7))
            .max((self.scope_start + WINDOW as u64).div_ceil(HOP));
        let rate = f32::from_bits(self.state.params.rate.load(Ordering::Relaxed));
        for hop in first..=current {
            if self.state.scope.snapshot(hop * HOP, &mut self.scope_wave) {
                for ch in 0..2 {
                    self.spectra[ch].analyze(&self.scope_wave[ch]);
                }
                self.spectrogram
                    .push(&[&self.spectra[0], &self.spectra[1]], rate);
            }
        }
        self.scope_hop = current;
    }

    fn paint_scope(&mut self, c: &mut Canvas, t: &Palette) {
        self.analyze_scope();
        let small = Font::new(10).bold();
        c.text(small, 20.0, 98.0, t.text_dim, "STEREO SPECTROGRAM");
        c_fill_scope(c, t, Rect::new(18.0, 118.0, 1044.0, 310.0));
        self.spectrogram.draw(
            c,
            Rect::new(18.0, 118.0, 1044.0, 310.0),
            [t.sunken_dark, t.accent, t.text],
        );
        c.text(small, 20.0, 445.0, t.text_dim, "SPECTRUM");
        c.text(small, 548.0, 445.0, t.text_dim, "OSCILLOSCOPE");
        let a = Rect::new(18.0, 466.0, 516.0, 200.0);
        let b = Rect::new(546.0, 466.0, 516.0, 200.0);
        c_fill_scope(c, t, a);
        c_fill_scope(c, t, b);
        let rate = f32::from_bits(self.state.params.rate.load(Ordering::Relaxed));
        let high = (rate * 0.49).clamp(21.0, 20000.0);
        let bins: [f32; 192] = std::array::from_fn(|i| {
            let lo = visualization::log_frequency(i as f32 / 192.0, 20.0, high);
            let hi = visualization::log_frequency((i + 1) as f32 / 192.0, 20.0, high);
            20.0 * self
                .spectra
                .iter()
                .map(|s| s.band(lo, hi, rate))
                .fold(1e-8_f32, f32::max)
                .log10()
        });
        visualization::spectrum_db(c, a.inset(6.0), &bins, -80.0, 0.0, t.accent);
        visualization::oscilloscope(c, b.inset(6.0), &self.scope_wave[0], t.accent);
        visualization::oscilloscope(
            c,
            b.inset(6.0),
            &self.scope_wave[1],
            t.text_dim.with_alpha(100),
        );
    }

    fn paint_menu(&self, c: &mut Canvas, t: &Palette, menu: ChoiceMenu) {
        let rect = self.menu_rect(menu);
        c.fill_rrect(rect, 6.0, t.window_body);
        c.stroke_rrect(rect, 6.0, 1.0, t.text_dim);
        let selected = self.vals.plain(menu.id).round() as usize;
        for (row, label) in menu.labels.iter().enumerate().skip(menu.scroll).take(18) {
            let y = rect.y + 4.0 + (row - menu.scroll) as f32 * 25.0;
            let r = Rect::new(rect.x + 4.0, y, rect.w - 8.0, 24.0);
            if row == selected {
                c.fill_rrect(r, 4.0, t.accent_dim);
            }
            c.text(Font::new(11), r.x + 7.0, r.y + 5.0, t.text, label);
        }
    }

    pub fn paint(&mut self, c: &mut Canvas, t: &Palette) {
        self.poll_import();
        self.vals.expire();
        c.begin_frame(None);
        let chassis = t.sunken_dark.mix(t.window_body, 0.24);
        c.clear(chassis);
        // Rigid dark hardware header plate with crisp 1px metallic divider.
        c.fill_rect(
            Rect::new(0.0, 0.0, SIZE.0 as f32, 44.0),
            t.sunken_dark.mix(t.window_body, 0.44),
        );
        c.line(0.0, 44.0, SIZE.0 as f32, 44.0, 1.0, t.text.with_alpha(28));
        c.fill_rect(Rect::new(18.0, 12.0, 3.0, 20.0), t.accent);
        c.text(Font::condensed(26, 0).bold(), 27.0, 8.0, t.text, "HAZEUM");
        c.text(
            Font::new(10).bold(),
            902.0,
            16.0,
            t.text_dim,
            "WAVETABLE SYNTH",
        );
        let small = Font::new(11).bold();
        for (rect, label, active) in [
            (Self::preset_prev(), "‹".to_owned(), false),
            (
                Self::preset_bar(),
                self.preset_caption(),
                self.page == Page::Browser,
            ),
            (Self::preset_next(), "›".to_owned(), false),
            (
                Self::browser_button(),
                "BROWSER".to_owned(),
                self.page == Page::Browser,
            ),
            (
                Self::scope_button(),
                "SCOPE".to_owned(),
                self.page == Page::Scope,
            ),
        ] {
            c.fill_rrect(
                rect,
                2.0,
                if active {
                    t.accent.with_alpha(30)
                } else {
                    t.sunken_dark
                },
            );
            c.stroke_rrect(
                rect,
                2.0,
                1.0,
                if active {
                    t.accent
                } else {
                    t.text.with_alpha(34)
                },
            );
            c.text_center(small, rect, t.text, &label);
        }
        // Pixel-aligned rigid hardware tab bar (Page::tab sits at y=49..81, x=18..SIZE.0-23).
        let tab_trough = Rect::new(16.0, 47.0, SIZE.0 as f32 - 37.0, 36.0);
        c.fill_rrect(tab_trough, 2.0, t.sunken_dark);
        c.stroke_rrect(tab_trough, 2.0, 1.0, t.text.with_alpha(26));
        for (i, (page, label)) in Page::MAIN.iter().enumerate() {
            let r = Page::tab(i, SIZE.0 as f32);
            let active = self.page == *page;
            if active {
                c.fill_rrect(r, 1.5, t.sunken_dark.mix(t.window_body, 0.72));
                c.stroke_rrect(r, 1.5, 1.0, t.text.with_alpha(44));
                c.fill_rect(
                    Rect::new(r.x + 1.0, r.bottom() - 2.5, r.w - 2.0, 2.5),
                    t.accent,
                );
            } else if i > 0 {
                c.line(
                    r.x - 2.5,
                    r.y + 6.0,
                    r.x - 2.5,
                    r.bottom() - 6.0,
                    1.0,
                    t.text.with_alpha(18),
                );
            }
            c.text_center(
                Font::new(11).bold(),
                r,
                if active { t.text } else { t.text_dim },
                label,
            );
        }
        let b = self.body();
        match self.page {
            Page::Overview => {
                let tables = self.state.params.table.snapshot_bank();
                let shapes = self.state.params.shapes.snapshot();
                let rate = f64::from(f32::from_bits(
                    self.state.params.rate.load(Ordering::Relaxed),
                ));
                self.overview
                    .paint(c, t, &self.vals, &tables, &shapes, rate);
            }
            Page::Osc => {
                self.osc.paint(c, t, &self.vals, b);
                if let Some((table, revision)) =
                    self.state.params.table.snapshot_slot(self.current_slot())
                {
                    self.wave.paint(
                        c,
                        t,
                        self.osc.wave_bounds(b),
                        (&table, revision),
                        self.vals.norm(self.position_id()),
                        self.frame_size(),
                    );
                }
            }
            Page::Mix => {
                let rate = f64::from(f32::from_bits(
                    self.state.params.rate.load(Ordering::Relaxed),
                ));
                self.filters.paint(c, t, &self.vals, b, rate);
            }
            Page::Fx => self.effects.paint(c, t, &self.vals, b),
            Page::Matrix => self
                .modulation
                .paint(c, t, &self.vals, b, &self.state.params.shapes),
            Page::Sequence => self.sequence.paint(c, t, &self.vals, b),
            Page::Sources => {
                let snapshot = self.state.params.sources.snapshot();
                self.source_page.paint(
                    c,
                    t,
                    &self.vals,
                    &snapshot.banks[self.source_page.oscillator()],
                );
            }
            Page::Global => {
                for (i, (section, label)) in [
                    (GlobalSection::Voice, "Voice"),
                    (GlobalSection::Sources, "Sub & noise"),
                    (GlobalSection::Warp, "Modulation & warp"),
                ]
                .into_iter()
                .enumerate()
                {
                    let r = self.global_tab(i);
                    let active = section == self.global;
                    c.fill_rrect(
                        r,
                        2.0,
                        if active {
                            t.sunken_dark.mix(t.window_body, 0.72)
                        } else {
                            t.sunken_dark
                        },
                    );
                    c.stroke_rrect(
                        r,
                        2.0,
                        1.0,
                        if active {
                            t.text.with_alpha(44)
                        } else {
                            t.text.with_alpha(24)
                        },
                    );
                    if active {
                        c.fill_rect(
                            Rect::new(r.x + 1.0, r.bottom() - 2.5, r.w - 2.0, 2.5),
                            t.accent,
                        );
                    }
                    c.text_center(small, r, if active { t.text } else { t.text_dim }, label);
                }
            }
            Page::Browser => self.browser.paint(c, t, b, &self.library),
            Page::Scope => self.paint_scope(c, t),
        }
        if self.page == Page::Overview {
            overview::paint_controls(c, t, &self.vals, &self.controls());
        } else {
            paint_controls(c, t, &self.vals, &self.controls());
        }
        self.keyboard
            .paint_with_active(c, t, self.state.params.active_notes.snapshot());
        c.text(Font::new(10), 18.0, 790.0, t.text_dim, &self.status);
        for (i, source) in [1usize, 2, 5, 6].into_iter().enumerate() {
            let name = mod_page::source_items()[source];
            let r = self.source_button(i);
            let dragging = self.route_drag.is_some_and(|d| d.source == source);
            c.fill_rrect(
                r,
                2.0,
                if dragging {
                    t.accent.with_alpha(38)
                } else {
                    t.sunken_dark
                },
            );
            c.stroke_rrect(
                r,
                2.0,
                1.0,
                if dragging {
                    t.accent
                } else {
                    t.text.with_alpha(32)
                },
            );
            c.fill_rect(Rect::new(r.x + 7.0, r.cy() - 2.5, 5.0, 5.0), t.accent);
            c.text_center(
                small,
                Rect::new(r.x + 8.0, r.y, r.w - 8.0, r.h),
                t.text,
                name,
            );
        }
        if let Some(drag) = self.route_drag
            && let Some(i) = [1, 2, 5, 6].iter().position(|s| *s == drag.source)
        {
            let r = self.source_button(i);
            c.line(r.cx(), r.cy(), drag.x, drag.y, 2.0, t.accent);
        }
        if let Some(menu) = self.menu.filter(|m| m.native) {
            self.paint_menu(c, t, menu);
        }
        if let Some(edit) = &self.text_edit {
            let r = Rect::new(130.0, 311.0, 400.0, 100.0);
            c.fill_rrect(r, 8.0, t.window_body);
            c.stroke_rrect(r, 8.0, 1.5, t.accent);
            c.text(small, r.x + 14.0, r.y + 10.0, t.text_dim, &edit.id);
            let field = Rect::new(r.x + 14.0, r.y + 32.0, r.w - 28.0, 34.0);
            c.fill_rrect(
                field,
                5.0,
                if edit.selected {
                    t.accent_dim
                } else {
                    t.sunken_dark
                },
            );
            c.text(
                Font::new(14),
                field.x + 8.0,
                field.y + 8.0,
                t.text,
                &edit.text,
            );
            c.text(
                Font::new(10),
                r.x + 14.0,
                r.y + 77.0,
                t.text_dim,
                "Enter to apply · Esc to cancel",
            );
        }
        if let Some(dialog) = &self.dialog {
            dialog.paint(c, t, self.body());
        }
    }
}

fn c_fill_scope(c: &mut Canvas, t: &Palette, r: Rect) {
    c.fill_rrect(r, 5.0, t.sunken_dark);
}

fn canonical_value(ptr: ParamPtr, value: f32) -> f32 {
    // SAFETY: the caller holds the owning parameters for the lifetime of this call.
    unsafe {
        match ptr {
            ParamPtr::BoolParam(_) => {
                if value >= 0.5 {
                    1.0
                } else {
                    0.0
                }
            }
            _ => ptr.preview_normalized(ptr.preview_plain(value)),
        }
    }
}

fn parameter_snapshot(vals: &Vals) -> Vec<(String, f32)> {
    let mut values: Vec<_> = vals
        .ptrs
        .iter()
        .map(|(id, ptr)| (id.clone(), canonical_value(*ptr, vals.norm(id))))
        .collect();
    values.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    values
}

fn matches_parameters(vals: &Vals, baseline: &[(String, f32)]) -> bool {
    baseline.len() == vals.ptrs.len()
        && baseline.windows(2).all(|pair| pair[0].0 < pair[1].0)
        && baseline.iter().all(|(id, value)| {
            value.is_finite()
                && (0.0..=1.0).contains(value)
                && vals
                    .ptrs
                    .get(id)
                    .is_some_and(|ptr| (canonical_value(*ptr, vals.norm(id)) - value).abs() <= 1e-5)
        })
}

// Revisions are local to an instance. Hash source samples so the comparison
// survives a project reload and recognizes a restored table after an edit.
fn table_hash(bank: &crate::table::TableSnapshot) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for table in bank.refs() {
        hash = (hash ^ table.len() as u64).wrapping_mul(0x100000001b3);
        for index in 0..table.len() {
            for &value in table.frame(index).expect("valid frame index") {
                let bits = if value == 0.0 { 0 } else { value.to_bits() };
                hash = (hash ^ u64::from(bits)).wrapping_mul(0x100000001b3);
            }
        }
    }
    hash
}

fn sound_hash(
    tables: &crate::table::TableSnapshot,
    sources: &crate::sources::SourceSnapshot,
) -> u64 {
    let mut hash = table_hash(tables);
    // Preserve the old identity hash when no sample banks are present.
    if sources.hashes.iter().any(|hash| *hash != 0) {
        for value in sources.hashes {
            hash = (hash ^ value).wrapping_mul(0x100000001b3);
        }
    }
    hash
}

fn shape_hash(bank: &crate::shapes::ShapeBank) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for lfo in &bank.lfos {
        hash = (hash ^ u64::from(lfo.len)).wrapping_mul(0x100000001b3);
        for p in lfo.points.iter().take(usize::from(lfo.len)) {
            for v in [p.x, p.y, p.curve] {
                let bits = if v == 0.0 { 0 } else { v.to_bits() };
                hash = (hash ^ u64::from(bits)).wrapping_mul(0x100000001b3);
            }
        }
    }
    hash
}

impl Drop for View {
    fn drop(&mut self) {
        self.cancel_interaction();
        if self.page == Page::Scope {
            self.state.scope.unsubscribe();
        }
        // The plugin library may unload as soon as the editor closes.
        if let Some(job) = self.import.take() {
            let _ = job.thread.join();
        }
    }
}

fn pixel_size(scale: f32) -> (u32, u32) {
    (
        (SIZE.0 as f32 * scale).round() as u32,
        (SIZE.1 as f32 * scale).round() as u32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use plugkit::inline::{Button, Editor as InlineEditor, Gesture, Input, Mods, Output};

    fn view() -> View {
        View::new(
            HazeumState::new(Arc::new(crate::params::WaveParams::default())),
            None,
        )
    }

    fn control(view: &View, id: &str) -> Control {
        view.controls()
            .into_iter()
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("missing control {id}"))
    }

    fn click(view: &mut View, x: f32, y: f32, button: Button) -> Vec<Output> {
        InlineEditor::input(
            view,
            Input::Down {
                x,
                y,
                button,
                mods: Mods::default(),
                double: false,
            },
        )
    }

    fn wait_for_job(view: &mut View) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while view.import.is_some() && std::time::Instant::now() < deadline {
            view.poll_import();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(view.import.is_none(), "editor operation timed out");
    }

    fn check_controls(view: &View) {
        let mut ids = std::collections::BTreeSet::new();
        for c in view.controls() {
            assert!(
                view.vals.ptrs.contains_key(c.id),
                "unknown parameter {}",
                c.id
            );
            assert!(ids.insert(c.id), "duplicate parameter {}", c.id);
            assert!(
                c.rect.x >= BODY.x && c.rect.y >= BODY.y,
                "outside body: {}",
                c.id
            );
            assert!(
                c.rect.right() <= BODY.right() + 0.01 && c.rect.bottom() <= BODY.bottom() + 0.01,
                "outside body: {}",
                c.id
            );
            assert_eq!(
                view.control_at(c.rect.cx(), c.rect.cy()).map(|v| v.id),
                Some(c.id)
            );
        }
    }

    #[test]
    fn all_pages_paint_and_hit_real_parameters() {
        let mut view = view();
        let mut canvas = Canvas::new(SIZE.0, SIZE.1, 1.0).expect("create test canvas");
        let palette = theme::current();
        for page in Page::MAIN
            .map(|p| p.0)
            .into_iter()
            .chain([Page::Browser, Page::Scope])
        {
            view.set_page(page);
            check_controls(&view);
            view.paint(&mut canvas, &palette);
            match page {
                Page::Osc => {
                    for i in 0..3 {
                        view.down(
                            BODY.x + i as f32 * BODY.w / 3.0 + 12.0,
                            BODY.y + 12.0,
                            false,
                            false,
                            false,
                        );
                        assert_eq!(view.osc.index(), i);
                        check_controls(&view);
                    }
                }
                Page::Mix => {
                    for id in FilterUi::all_ids() {
                        assert!(
                            view.vals.ptrs.contains_key(id),
                            "unknown filter parameter {id}"
                        );
                    }
                }
                Page::Fx => {
                    for i in 0..crate::effects::COUNT {
                        view.down(
                            BODY.x + 15.0,
                            BODY.y + 60.0 + i as f32 * 62.0,
                            false,
                            false,
                            false,
                        );
                        check_controls(&view);
                    }
                    for id in fx_page::all_ids() {
                        assert!(
                            view.vals.ptrs.contains_key(id),
                            "unknown effect parameter {id}"
                        );
                    }
                }
                Page::Matrix => {
                    for i in 0..4 {
                        view.down(
                            BODY.x + 12.0 + i as f32 * 158.0,
                            BODY.y + 12.0,
                            false,
                            false,
                            false,
                        );
                        check_controls(&view);
                    }
                    for id in mod_page::all_ids() {
                        assert!(
                            view.vals.ptrs.contains_key(id),
                            "unknown modulation parameter {id}"
                        );
                    }
                }
                Page::Global => {
                    for i in 0..3 {
                        view.down(
                            BODY.x + 12.0 + i as f32 * BODY.w / 3.0,
                            BODY.y + 12.0,
                            false,
                            false,
                            false,
                        );
                        check_controls(&view);
                    }
                }
                _ => (),
            }
        }
        for id in OscUi::all_ids() {
            assert!(
                view.vals.ptrs.contains_key(id),
                "unknown oscillator parameter {id}"
            );
        }
        view.set_page(Page::Osc);
        assert!(!view.state.scope.active());
    }

    #[test]
    fn hosted_gestures_and_menu_reach_the_sound() {
        let mut view = view();
        view.set_page(Page::Global);
        let r = control(&view, "level").rect;
        let before = view.vals.norm("level");
        let out = click(&mut view, r.cx(), r.cy(), Button::Left);
        assert!(
            matches!(&out[..], [Output::Gesture { id, phase: Gesture::Begin }, Output::Repaint] if id == "level")
        );
        let out = InlineEditor::input(
            &mut view,
            Input::Move {
                x: r.cx(),
                y: r.cy() - 22.0,
                dx: 0.0,
                dy: -22.0,
                mods: Mods::default(),
            },
        );
        assert!(matches!(&out[..], [Output::Param { id, .. }, Output::Repaint] if id == "level"));
        assert!(view.vals.norm("level") > before);
        assert!((view.state.params.settings().level - view.vals.plain("level")).abs() < 1e-5);
        let out = InlineEditor::input(&mut view, Input::Cancel);
        assert!(
            matches!(&out[..], [Output::Gesture { id, phase: Gesture::End }, Output::Repaint] if id == "level")
        );
        assert!(!view.captured());

        view.set_page(Page::Mix);
        let r = control(&view, "filter-mode").rect;
        let out = click(&mut view, r.cx(), r.cy(), Button::Left);
        assert!(
            matches!(&out[..], [Output::Menu { items, .. }, Output::Repaint] if items.len() == crate::filter::MODE_NAMES.len())
        );
        let out = InlineEditor::input(&mut view, Input::MenuPick(3));
        assert!(matches!(&out[..], [
            Output::Gesture { phase: Gesture::Begin, .. }, Output::Param { id, .. },
            Output::Gesture { phase: Gesture::End, .. }, Output::Repaint
        ] if id == "filter-mode"));
        assert_eq!(
            view.state.params.settings().filter.filters[0].mode,
            crate::filter::Mode::HighPass
        );
    }

    #[test]
    fn route_drag_uses_real_matrix_and_does_not_replace_existing_routes() {
        let mut view = view();
        view.set_page(Page::Global);
        let src = view.source_button(0);
        let dst = control(&view, "level").rect;
        view.down(src.cx(), src.cy(), false, false, false);
        view.move_to(dst.cx(), dst.cy(), false);
        view.up();
        let route = view.state.params.settings().matrix.routes[0];
        assert_eq!(route.source, crate::matrix::Source::Lfo1);
        assert_eq!(route.target, crate::matrix::Target::Level);
        assert!((route.amount - 0.5).abs() < 1e-5);
        let signature = view.vals.signature();
        view.down(src.cx(), src.cy(), false, false, false);
        view.move_to(dst.cx(), dst.cy(), false);
        view.up();
        assert_eq!(view.vals.signature(), signature);
    }

    #[test]
    fn browser_search_and_native_text_reach_their_targets() {
        let mut view = view();
        view.set_page(Page::Browser);
        wait_for_job(&mut view);
        let out = click(
            &mut view,
            BODY.x + BODY.w * 0.1,
            BODY.y + BODY.h * 0.13,
            Button::Left,
        );
        assert!(matches!(&out[..], [Output::Repaint]));
        assert!(view.browser.search_focused());
        for ch in "glass".chars() {
            InlineEditor::input(
                &mut view,
                Input::Key {
                    key: plugkit::inline::EditorKey::Char(ch),
                    mods: Default::default(),
                },
            );
        }
        assert_eq!(view.browser.query(), "glass");
        view.key(0xff08, None, false, false);
        assert_eq!(view.browser.query(), "glas");

        view.inline = false;
        view.set_page(Page::Global);
        let r = control(&view, "level").rect;
        view.down(r.cx(), r.cy(), true, false, false);
        assert!(view.text_edit.is_some());
        view.key(0, Some('7'), false, false);
        view.key(0, Some('0'), false, false);
        view.key(0xff0d, None, false, false);
        assert!((view.vals.plain("level") - 0.7).abs() < 1e-5);
        view.down(r.cx(), r.cy(), true, false, false);
        view.key(0, Some('0'), false, false);
        view.key(0xff1b, None, false, false);
        assert!((view.vals.plain("level") - 0.7).abs() < 1e-5);
    }

    #[test]
    fn hosted_search_wakes_and_repaints_without_enter() {
        let mut view = view();
        view.set_page(Page::Browser);
        wait_for_job(&mut view);
        click(
            &mut view,
            BODY.x + BODY.w * 0.1,
            BODY.y + BODY.h * 0.13,
            Button::Left,
        );
        InlineEditor::input(
            &mut view,
            Input::Key {
                key: plugkit::inline::EditorKey::Char('b'),
                mods: Default::default(),
            },
        );
        assert!(InlineEditor::animating(&view));
        assert!(InlineEditor::text_input_active(&view));
        assert!(InlineEditor::input(&mut view, Input::Tick).is_empty());

        std::thread::sleep(std::time::Duration::from_millis(510));
        assert!(matches!(
            &InlineEditor::input(&mut view, Input::Tick)[..],
            [Output::Repaint]
        ));
        assert!(!InlineEditor::animating(&view));
        assert!(InlineEditor::text_input_active(&view));
        assert_eq!(view.browser.query(), "b");
    }

    #[test]
    fn hosted_search_can_open_the_host_text_editor() {
        let mut view = view();
        view.set_page(Page::Browser);
        wait_for_job(&mut view);
        let out = click(
            &mut view,
            BODY.x + BODY.w * 0.1,
            BODY.y + BODY.h * 0.13,
            Button::Right,
        );
        assert!(
            matches!(&out[..], [Output::TypeIn { id, .. }, Output::Repaint] if id == "browser-search")
        );
        InlineEditor::input(
            &mut view,
            Input::TextNamed {
                id: "browser-search".into(),
                value: "Baß 🎹".into(),
            },
        );
        assert_eq!(view.browser.query(), "Baß 🎹");
        assert!(InlineEditor::animating(&view));
    }

    #[test]
    fn asynchronous_preset_does_not_overwrite_a_newer_edit() {
        let mut view = view();
        let key = view.active_preset().expect("factory preset");
        let revision = view.state.params.table.revision();
        view.load_preset(key);
        view.edit("level", 0.73);
        wait_for_job(&mut view);
        assert_eq!(view.state.params.table.revision(), revision);
        assert!((view.vals.norm("level") - 0.73).abs() < 1e-5);
        assert!(view.status.contains("superseded"));
    }

    #[test]
    fn preset_identity_survives_state_reload_and_tracks_restored_edits() {
        let mut original = view();
        let caption = original.preset_caption();
        assert_ne!(caption, "Custom");
        let key = original.active_preset().unwrap();
        let saved = original.state.params.serialize_fields();

        let restored_params = Arc::new(crate::params::WaveParams::default());
        restored_params.deserialize_fields(&saved);
        let restored = View::new(HazeumState::new(restored_params.clone()), None);
        assert_eq!(restored.active_preset(), Some(key));
        assert_eq!(restored.preset_caption(), caption);

        let level = original.vals.norm("level");
        original.edit("level", 0.73);
        assert_eq!(original.preset_caption(), format!("{caption} *"));
        original.edit("level", level);
        assert_eq!(original.preset_caption(), caption);

        original
            .state
            .params
            .table
            .edit_frame(0, &[0.0; dsp::wavetable::TABLE_SIZE])
            .unwrap();
        assert_eq!(original.preset_caption(), format!("{caption} *"));
        original.state.params.table.restore_slot_factory(0).unwrap();
        assert_eq!(original.preset_caption(), caption);

        let mut curves = original.state.params.shapes.snapshot();
        curves.lfos[0].points[1].y = 0.25;
        original.state.params.shapes.publish(curves).unwrap();
        assert_eq!(original.preset_caption(), format!("{caption} *"));
    }

    #[test]
    fn native_picker_stays_in_the_editor_and_hosted_requests_keep_their_id() {
        let mut native = view();
        native.inline = false;
        native.dialog_directory = Some(std::env::current_dir().unwrap());
        native.request_file(FileRequest::PresetOpen);
        assert!(native.dialog.is_some());
        assert!(native.take_file_request().is_none());
        let mut canvas = Canvas::new(SIZE.0, SIZE.1, 1.0).unwrap();
        native.paint(&mut canvas, &theme::current());
        native.key(0xff1b, None, false, false);
        assert!(native.dialog.is_none());
        assert!(native.pending_file.is_none());

        let mut hosted = view();
        hosted.request_file(FileRequest::PresetOpen);
        assert_eq!(hosted.take_file_request().unwrap().id(), 2);
        hosted.file_chosen(3, "wrong.hzum".into());
        assert_eq!(hosted.pending_file.as_ref().unwrap().id(), 2);
        hosted.cancel_file();
    }

    #[test]
    fn audio_drop_updates_only_the_selected_slot() {
        let fixture = crate::import::tests::Fixture::new();
        let mut view = view();
        view.edit("frame-size", view.vals.plain_to_norm("frame-size", 0.0));
        view.edit("oa_table", view.vals.plain_to_norm("oa_table", 2.0));
        let untouched = view.state.params.table.snapshot_slot(0).unwrap().0;
        view.drop_file(fixture.0.clone());
        wait_for_job(&mut view);
        assert_eq!(view.state.params.table.snapshot_slot(2).unwrap().0.len(), 2);
        assert!(Arc::ptr_eq(
            &untouched,
            &view.state.params.table.snapshot_slot(0).unwrap().0
        ));
        assert!(view.take_table_change());
    }
}

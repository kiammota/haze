// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Platform-independent Hazeum editor. The native window and the Haze host share the same view.

use std::any::Any;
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

mod hosted;
#[cfg(windows)]
mod win;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod unix;

pub const SIZE: (u32, u32) = (660, 735);

const CONTROLS: [(&str, &str); 22] = [
    ("position", "Frame"),
    ("voices", "Unison"),
    ("detune", "Detune"),
    ("spread", "Spread"),
    ("phase", "Phase"),
    ("sub", "Sub"),
    ("noise", "Noise"),
    ("attack", "Attack"),
    ("decay", "Decay"),
    ("sustain", "Sustain"),
    ("release", "Release"),
    ("level", "Output"),
    ("filter-mode", "Mode"),
    ("cutoff", "Cutoff"),
    ("resonance", "Resonance"),
    ("mod-mode", "Modulation"),
    ("mod-ratio", "Ratio"),
    ("mod-depth", "Depth"),
    ("warp-mode", "Phase warp"),
    ("warp-amount", "Amount"),
    ("voice-mode", "Voice mode"),
    ("glide", "Glide"),
];

const MATRIX_CONTROLS: [(&str, &str); 16] = [
    ("lfo1_wave", "LFO 1 shape"),
    ("lfo1_rate", "LFO 1 rate"),
    ("lfo2_wave", "LFO 2 shape"),
    ("lfo2_rate", "LFO 2 rate"),
    ("route1_source", "Source"),
    ("route1_target", "Destination"),
    ("route1_amount", "Amount"),
    ("route2_source", "Source"),
    ("route2_target", "Destination"),
    ("route2_amount", "Amount"),
    ("route3_source", "Source"),
    ("route3_target", "Destination"),
    ("route3_amount", "Amount"),
    ("route4_source", "Source"),
    ("route4_target", "Destination"),
    ("route4_amount", "Amount"),
];

const EFFECT_CONTROLS: [(&str, &str); 7] = [
    ("fx_chorus-mix", "Mix"),
    ("fx_chorus-rate", "Rate"),
    ("fx_chorus-depth", "Depth"),
    ("fx_delay-mix", "Mix"),
    ("fx_delay-time", "Time"),
    ("fx_delay-feedback", "Feedback"),
    ("fx_delay-mode", "Routing"),
];

fn choices(id: &str) -> Option<i32> {
    match id {
        "filter-mode" => Some(5),
        "mod-mode" | "warp-mode" => Some(4),
        "voice-mode" => Some(3),
        "fx_delay-mode" => Some(2),
        "lfo1_wave" | "lfo2_wave" => Some(4),
        _ if id.starts_with("route") && id.ends_with("_source") => Some(5),
        _ if id.starts_with("route") && id.ends_with("_target") => Some(8),
        _ => None,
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
    fn spawn(&self, parent: ParentWindowHandle, context: Arc<dyn GuiContext>) -> Box<dyn Any + Send> {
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
            ParentWindowHandle::X11Window(window) => Box::new(unix::open(window, scale, view, &self.slot)),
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

const ROUTE_IDS: [[&str; 3]; 4] = [
    ["route1_source", "route1_target", "route1_amount"],
    ["route2_source", "route2_target", "route2_amount"],
    ["route3_source", "route3_target", "route3_amount"],
    ["route4_source", "route4_target", "route4_amount"],
];

struct Stroke {
    frame: usize,
    points: Vec<f32>,
    previous: usize,
}

struct ImportJob {
    done: Arc<AtomicBool>,
    result: Arc<Mutex<Option<Result<(), String>>>>,
    thread: JoinHandle<()>,
}

/// Coordinates are logical pixels, with the same hit regions in native and hosted windows.
pub struct View {
    state: HazeumState,
    vals: Vals,
    drag: Option<Drag>,
    route_drag: Option<RouteDrag>,
    route_edits: Option<[(&'static str, f32); 3]>,
    last_edit: Option<(&'static str, f32)>,
    last_stamp: u64,
    three_d: bool,
    matrix_page: bool,
    effects_page: bool,
    scope_page: bool,
    scope_start: u64,
    scope_generation: u64,
    scope_hop: u64,
    last_scope_revision: u64,
    last_scope_audible: bool,
    spectrogram: visualization::Spectrogram,
    spectra: [visualization::Spectrum; 2],
    scope_wave: [[f32; crate::scope::WINDOW]; 2],
    preset: Option<(usize, u64, u64)>,
    preset_edits: Option<Vec<(String, f32)>>,
    draw_mode: bool,
    stroke: Option<Stroke>,
    table_changed: bool,
    open_requested: bool,
    import: Option<ImportJob>,
    status: String,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl View {
    pub fn new(state: HazeumState, context: Option<Arc<dyn GuiContext>>) -> Self {
        let vals = Vals::new(&*state.params, state.params.live.clone(), context);
        let initial = state.params.table.revision() == 0
            && vals.ptrs.keys().all(|id| (vals.actual(id) - vals.default_norm(id)).abs() < 1e-6);
        let preset = initial.then(|| (0, vals.signature(), state.params.table.revision()));
        Self {
            state,
            vals,
            drag: None,
            route_drag: None,
            route_edits: None,
            last_edit: None,
            last_stamp: 0,
            three_d: false,
            matrix_page: false,
            effects_page: false,
            scope_page: false,
            scope_start: 0,
            scope_generation: 0,
            scope_hop: 0,
            last_scope_revision: 0,
            last_scope_audible: false,
            spectrogram: visualization::Spectrogram::new(64, 32, -80.0, 0.0),
            spectra: std::array::from_fn(|_| visualization::Spectrum::new(crate::scope::WINDOW)),
            scope_wave: [[0.0; crate::scope::WINDOW]; 2],
            preset,
            preset_edits: None,
            draw_mode: false,
            stroke: None,
            table_changed: false,
            open_requested: false,
            import: None,
            status: String::new(),
            wake: Arc::new(|| {
                #[cfg(feature = "linked")]
                plugkit::inline::wake();
            }),
        }
    }

    fn control(i: usize) -> Rect {
        if i < 12 {
            Rect::new(18.0 + (i % 6) as f32 * 104.0, 261.0 + (i / 6) as f32 * 91.0, 100.0, 87.0)
        } else if i < 15 {
            Rect::new(18.0 + (i - 12) as f32 * 104.0, 459.0, 100.0, 87.0)
        } else {
            Rect::new(18.0 + (i - 15) as f32 * 89.0, 571.0, 86.0, 87.0)
        }
    }

    fn matrix_button() -> Rect {
        Rect::new(527.0, 12.0, 115.0, 28.0)
    }

    fn quality_button() -> Rect {
        Rect::new(370.0, 12.0, 147.0, 28.0)
    }

    fn effects_button() -> Rect {
        Rect::new(270.0, 12.0, 91.0, 28.0)
    }

    fn scope_button() -> Rect {
        Rect::new(140.0, 12.0, 120.0, 28.0)
    }

    fn set_scope(&mut self, enabled: bool) {
        if self.scope_page == enabled {
            return;
        }
        self.scope_page = enabled;
        if enabled {
            self.state.scope.subscribe();
            self.scope_start = self.state.scope.position();
            self.scope_generation = self.state.scope.generation();
            self.scope_hop = self.scope_start / crate::scope::HOP;
            self.spectrogram.clear();
        } else {
            self.state.scope.unsubscribe();
        }
    }

    fn analyze_scope(&mut self) {
        if !self.scope_page {
            return;
        }
        // The host wakes on master audio and transport events. Request another
        // frame only when the scope has advanced since the last paint.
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
        let first =
            (self.scope_hop + 1).max(current.saturating_sub(7)).max((self.scope_start + WINDOW as u64).div_ceil(HOP));
        let rate = f32::from_bits(self.state.params.rate.load(Ordering::Relaxed));
        for hop in first..=current {
            if self.state.scope.snapshot(hop * HOP, &mut self.scope_wave) {
                for ch in 0..2 {
                    self.spectra[ch].analyze(&self.scope_wave[ch]);
                }
                self.spectrogram.push(&[&self.spectra[0], &self.spectra[1]], rate);
            }
        }
        self.scope_hop = current;
    }

    fn paint_scope(&mut self, c: &mut Canvas, t: &Palette) {
        self.analyze_scope();
        let small = Font::new(10).bold();
        c.text(small, 20.0, 55.0, t.text_dim, "STEREO SPECTROGRAM");
        self.spectrogram.draw(c, Rect::new(18.0, 77.0, 624.0, 350.0), [t.sunken_dark, t.accent, t.text]);
        c.text(small, 20.0, 440.0, t.text_dim, "SPECTRUM");
        c.text(small, 340.0, 440.0, t.text_dim, "OSCILLOSCOPE");
        let a = Rect::new(18.0, 461.0, 304.0, 179.0);
        let b = Rect::new(338.0, 461.0, 304.0, 179.0);
        c.fill_rect(a, t.sunken_dark);
        c.fill_rect(b, t.sunken_dark);
        let rate = f32::from_bits(self.state.params.rate.load(Ordering::Relaxed));
        let bins: [f32; 192] = std::array::from_fn(|i| {
            let lo = visualization::log_frequency(i as f32 / 192.0, 20.0, (rate * 0.49).min(20000.0));
            let hi = visualization::log_frequency((i + 1) as f32 / 192.0, 20.0, (rate * 0.49).min(20000.0));
            20.0 * self.spectra.iter().map(|s| s.band(lo, hi, rate)).fold(1e-8_f32, f32::max).log10()
        });
        visualization::spectrum_db(c, a.inset(6.0), &bins, -80.0, 0.0, t.accent);
        visualization::oscilloscope(c, b.inset(6.0), &self.scope_wave[0], t.accent);
        visualization::oscilloscope(c, b.inset(6.0), &self.scope_wave[1], t.text_dim.with_alpha(100));
    }

    fn preset_bar() -> Rect {
        Rect::new(230.0, 690.0, 412.0, 29.0)
    }

    fn preset_index(&self) -> Option<usize> {
        self.preset.and_then(|(index, signature, table)| {
            (signature == self.vals.signature() && table == self.state.params.table.revision()).then_some(index)
        })
    }

    fn step_preset(&mut self, backwards: bool) {
        use nih_plug::prelude::Params;
        let count = crate::presets::FACTORY.len();
        let index = match (self.preset_index(), backwards) {
            (Some(i), true) => (i + count - 1) % count,
            (Some(i), false) => (i + 1) % count,
            (None, true) => count - 1,
            (None, false) => 0,
        };
        let preset = &crate::presets::FACTORY[index];
        let mut edits = Vec::new();
        for (id, _, _) in self.state.params.param_map() {
            let value = preset
                .values
                .iter()
                .find(|(key, _)| *key == id)
                .map_or_else(|| self.vals.default_norm(&id), |(_, plain)| self.vals.plain_to_norm(&id, *plain));
            if (self.vals.norm(&id) - value).abs() > 1e-6 {
                self.vals.edit(&id, value);
                edits.push((id, value));
            }
        }
        self.state.params.table.restore_factory();
        self.table_changed = true;
        self.preset_edits = Some(edits);
        self.preset = Some((index, self.vals.signature(), self.state.params.table.revision()));
    }

    fn take_preset_edits(&mut self) -> Option<Vec<(String, f32)>> {
        self.preset_edits.take()
    }

    fn effects_control(i: usize) -> Rect {
        let (column, y) = if i < 3 { (i, 105.0) } else { (i - 3, 345.0) };
        Rect::new(18.0 + column as f32 * 156.0, y, 148.0, 130.0)
    }

    fn source_button(i: usize) -> Rect {
        Rect::new(18.0 + i as f32 * 102.0, 690.0, 94.0, 29.0)
    }

    fn route_target(&self, x: f32, y: f32) -> Option<i32> {
        if self.matrix_page || self.effects_page || self.scope_page {
            return None;
        }
        let (i, _) = CONTROLS.iter().enumerate().find(|(i, _)| Self::control(*i).contains(x, y))?;
        match CONTROLS[i].0 {
            "position" => Some(1),
            "level" => Some(3),
            "cutoff" => Some(5),
            "mod-depth" => Some(6),
            "warp-amount" => Some(7),
            _ => None,
        }
    }

    fn connect(&mut self, drag: RouteDrag) {
        let Some(target) = self.route_target(drag.x, drag.y) else { return };
        let source = drag.source as i32 + 1;
        if ROUTE_IDS
            .iter()
            .any(|ids| self.vals.plain(ids[0]) as i32 == source && self.vals.plain(ids[1]) as i32 == target)
        {
            self.status = "This modulation route already exists".into();
            return;
        }
        let Some(ids) =
            ROUTE_IDS.iter().find(|ids| self.vals.plain(ids[0]) as i32 == 0 || self.vals.plain(ids[1]) as i32 == 0)
        else {
            self.status = "All modulation routes are in use".into();
            return;
        };
        let edits = [(ids[0], source as f32 / 4.0), (ids[1], target as f32 / 7.0), (ids[2], 0.75)];
        for (id, value) in edits {
            self.set(id, value, true);
        }
        self.route_edits = Some(edits);
        self.status = "Modulation route added".into();
    }

    fn take_route_edits(&mut self) -> Option<[(&'static str, f32); 3]> {
        self.route_edits.take()
    }

    fn cancel_route(&mut self) {
        self.route_drag = None;
    }

    fn matrix_control(i: usize) -> Rect {
        if i < 4 {
            Rect::new(18.0 + i as f32 * 156.0, 72.0, 148.0, 91.0)
        } else {
            let row = (i - 4) / 3;
            let col = (i - 4) % 3;
            let (x, w) = [(18.0, 175.0), (201.0, 199.0), (408.0, 234.0)][col];
            Rect::new(x, 324.0 + row as f32 * 81.0, w, 69.0)
        }
    }

    fn active_controls(&self) -> &'static [(&'static str, &'static str)] {
        if self.scope_page {
            &[]
        } else if self.effects_page {
            &EFFECT_CONTROLS
        } else if self.matrix_page {
            &MATRIX_CONTROLS
        } else {
            &CONTROLS
        }
    }

    fn control_rect(&self, i: usize) -> Rect {
        if self.effects_page {
            Self::effects_control(i)
        } else if self.matrix_page {
            Self::matrix_control(i)
        } else {
            Self::control(i)
        }
    }

    fn frame(i: usize) -> Rect {
        Rect::new(485.0 + (i % 2) as f32 * 77.0, 100.0 + (i / 2) as f32 * 39.0, 72.0, 34.0)
    }

    fn plot() -> Rect {
        Rect::new(30.0, 86.0, 428.0, 139.0)
    }

    fn open_button() -> Rect {
        Rect::new(490.0, 209.0, 142.0, 24.0)
    }

    fn size_button() -> Rect {
        Rect::new(490.0, 182.0, 142.0, 23.0)
    }

    fn frame_size(&self) -> usize {
        256usize << (self.vals.plain("frame-size") as usize).min(4)
    }

    fn take_open_request(&mut self) -> bool {
        std::mem::take(&mut self.open_requested)
    }

    fn open_path(&mut self, path: PathBuf) {
        if self.import.is_some() {
            return;
        }
        let state = self.state.clone();
        let size = self.frame_size();
        let revision = state.params.table.revision();
        let done = Arc::new(AtomicBool::new(false));
        let result = Arc::new(Mutex::new(None));
        let (done_worker, result_worker, wake) = (done.clone(), result.clone(), self.wake.clone());
        let thread = std::thread::Builder::new().name("hazeum-import".into()).spawn(move || {
            let result = crate::import::load(&path, size).and_then(|table| {
                if state.params.table.publish_if_revision(table, Some(revision)) {
                    Ok(())
                } else {
                    Err("The wavetable changed during import".into())
                }
            });
            *result_worker.lock().expect("import result poisoned") = Some(result);
            done_worker.store(true, Ordering::Release);
            wake();
        });
        match thread {
            Ok(thread) => {
                self.status = "Importing...".into();
                self.import = Some(ImportJob { done, result, thread });
            }
            Err(e) => self.status = format!("Import failed: {e}"),
        }
    }

    fn poll_import(&mut self) {
        if !self.import.as_ref().is_some_and(|job| job.done.load(Ordering::Acquire)) {
            return;
        }
        let job = self.import.take().unwrap();
        let joined = job.thread.join();
        let result = job.result.lock().expect("import result poisoned").take();
        match (joined, result) {
            (Ok(()), Some(Ok(()))) => {
                self.table_changed = true;
                self.status = "Wavetable imported".into();
            }
            (Ok(()), Some(Err(e))) => self.status = format!("Import failed: {e}"),
            _ => self.status = "Import failed".into(),
        }
    }

    fn draw_button() -> Rect {
        Rect::new(348.0, 62.0, 41.0, 19.0)
    }

    fn frame_index(i: usize, count: usize) -> usize {
        if count <= 1 { 0 } else { i * (count - 1) / (count.min(4) - 1) }
    }

    fn stroke_point(stroke: &mut Stroke, x: f32, y: f32) {
        let plot = Self::plot();
        let index = (((x - plot.x) / plot.w).clamp(0.0, 1.0) * (stroke.points.len() - 1) as f32).round() as usize;
        let value = ((plot.cy() - y) / (plot.h * 0.43)).clamp(-1.0, 1.0);
        let previous = stroke.previous;
        let old = stroke.points[previous];
        let (a, b) = (previous.min(index), previous.max(index));
        for (offset, point) in stroke.points[a..=b].iter_mut().enumerate() {
            let i = a + offset;
            let mix = if a == b { 1.0 } else { (i as f32 - previous as f32) / (index as f32 - previous as f32) };
            *point = old + (value - old) * mix;
        }
        stroke.previous = index;
    }

    fn mode_button(three_d: bool) -> Rect {
        Rect::new(if three_d { 426.0 } else { 393.0 }, 62.0, 29.0, 19.0)
    }

    fn command(&self, x: f32, y: f32) -> Option<usize> {
        if Self::quality_button().contains(x, y) {
            return self.state.params.param_map().iter().position(|(key, _, _)| key == "oversampling");
        }
        let id = self.active_controls().iter().enumerate().find(|(i, _)| self.control_rect(*i).contains(x, y))?.1.0;
        self.vals.ptrs.keys().find(|key| key.as_str() == id)?;
        self.state.params.param_map().iter().position(|(key, _, _)| key == id)
    }

    fn set(&mut self, id: &'static str, value: f32, gesture: bool) {
        let value = value.clamp(0.0, 1.0);
        if gesture {
            self.vals.edit(id, value);
        } else {
            self.vals.set(id, value);
        }
        self.last_edit = Some((id, value));
    }

    pub fn down(&mut self, x: f32, y: f32, right: bool, double: bool, _fine: bool) {
        self.last_edit = None;
        if right {
            return;
        }
        if Self::quality_button().contains(x, y) {
            self.set("oversampling", ((self.vals.plain("oversampling") as i32 + 1) % 3) as f32 / 2.0, true);
            return;
        }
        if Self::scope_button().contains(x, y) {
            self.set_scope(!self.scope_page);
            self.matrix_page = false;
            self.effects_page = false;
            return;
        }
        if Self::matrix_button().contains(x, y) {
            self.set_scope(false);
            self.matrix_page = !self.matrix_page;
            self.effects_page = false;
            return;
        }
        if Self::effects_button().contains(x, y) {
            self.set_scope(false);
            self.effects_page = !self.effects_page;
            self.matrix_page = false;
            return;
        }
        if Self::preset_bar().contains(x, y) {
            self.step_preset(x < Self::preset_bar().x + 38.0);
            return;
        }
        if self.scope_page {
            return;
        }
        if self.matrix_page || self.effects_page {
            self.down_controls(x, y, double);
            return;
        }
        for source in 0..2 {
            if Self::source_button(source).contains(x, y) {
                self.route_drag = Some(RouteDrag { source, x, y });
                return;
            }
        }
        if Self::open_button().contains(x, y) {
            if self.import.is_none() {
                self.open_requested = true;
            }
            return;
        }
        if Self::size_button().contains(x, y) {
            if self.import.is_none() {
                let next = (self.vals.plain("frame-size") as u32 + 1) % 5;
                self.set("frame-size", next as f32 / 4.0, true);
            }
            return;
        }
        if Self::draw_button().contains(x, y) {
            self.draw_mode = !self.draw_mode;
            if self.draw_mode {
                self.three_d = false;
                let count = self.state.params.table.snapshot().len();
                let last = (count - 1).max(1) as f32;
                let position = (self.vals.norm("position") * last).round() / last;
                self.set("position", position, true);
            }
            return;
        }
        if self.draw_mode && Self::plot().contains(x, y) {
            let table = self.state.params.table.snapshot();
            let position = self.vals.norm("position");
            let frame = (position * (table.len() - 1) as f32).round() as usize;
            if let Some(points) = table.frame(frame) {
                let index = (((x - Self::plot().x) / Self::plot().w).clamp(0.0, 1.0) * (points.len() - 1) as f32)
                    .round() as usize;
                let mut stroke = Stroke { frame, points: points.to_vec(), previous: index };
                Self::stroke_point(&mut stroke, x, y);
                self.stroke = Some(stroke);
            }
            return;
        }
        for three_d in [false, true] {
            if Self::mode_button(three_d).contains(x, y) {
                self.three_d = three_d;
                if three_d {
                    self.draw_mode = false;
                }
                return;
            }
        }
        let table = self.state.params.table.snapshot();
        for i in 0..table.len().min(4) {
            if Self::frame(i).contains(x, y) {
                let position = Self::frame_index(i, table.len()) as f32 / (table.len() - 1).max(1) as f32;
                self.set("position", position, true);
                return;
            }
        }
        self.down_controls(x, y, double);
    }

    fn down_controls(&mut self, x: f32, y: f32, double: bool) {
        for (i, &(id, _)) in self.active_controls().iter().enumerate() {
            if self.control_rect(i).contains(x, y) {
                if let Some(count) = choices(id).filter(|_| !double) {
                    let next = (self.vals.plain(id) as i32 + 1) % count;
                    self.set(id, next as f32 / (count - 1) as f32, true);
                } else if double {
                    self.set(id, self.vals.default_norm(id), true);
                } else {
                    self.vals.begin(id);
                    self.drag = Some(Drag { id, y });
                }
                return;
            }
        }
    }

    pub fn move_to(&mut self, x: f32, y: f32, fine: bool) {
        self.last_edit = None;
        if let Some(drag) = self.route_drag.as_mut() {
            drag.x = x;
            drag.y = y;
            return;
        }
        if let Some(stroke) = self.stroke.as_mut() {
            Self::stroke_point(stroke, x, y);
            return;
        }
        if let Some(Drag { id, y: previous }) = self.drag {
            self.set(id, self.vals.norm(id) + (previous - y) / if fine { 1200.0 } else { 220.0 }, false);
            self.drag = Some(Drag { id, y });
        }
    }

    pub fn up(&mut self) {
        self.last_edit = None;
        if let Some(drag) = self.route_drag.take() {
            self.connect(drag);
        }
        if let Some(drag) = self.drag.take() {
            self.vals.end(drag.id);
        }
        if let Some(stroke) = self.stroke.take() {
            self.table_changed |= self.state.params.table.edit_frame(stroke.frame, &stroke.points).is_ok();
        }
    }

    fn take_table_change(&mut self) -> bool {
        std::mem::take(&mut self.table_changed)
    }

    pub fn wheel(&mut self, x: f32, y: f32, delta: f32, fine: bool) {
        self.last_edit = None;
        if Self::quality_button().contains(x, y) {
            let next = (self.vals.plain("oversampling") as i32 + delta.signum() as i32).clamp(0, 2);
            self.set("oversampling", next as f32 / 2.0, true);
            return;
        }
        for (i, &(id, _)) in self.active_controls().iter().enumerate() {
            if self.control_rect(i).contains(x, y) {
                if let Some(count) = choices(id) {
                    let next = (self.vals.plain(id) as i32 + delta.signum() as i32).clamp(0, count - 1);
                    self.set(id, next as f32 / (count - 1) as f32, true);
                } else {
                    self.set(id, self.vals.norm(id) + delta * if fine { 0.001 } else { 0.0125 }, true);
                }
                return;
            }
        }
    }

    fn stamp(&self, palette: &Palette) -> u64 {
        self.vals.signature()
            ^ self.state.params.table.revision()
            ^ u64::from(self.import.as_ref().is_some_and(|j| j.done.load(Ordering::Acquire)))
            ^ (u64::from(self.matrix_page) << 62)
            ^ (u64::from(self.effects_page) << 61)
            ^ self.scope_revision()
            ^ (palette as *const Palette as usize as u64)
    }

    fn scope_revision(&self) -> u64 {
        if self.scope_page {
            (self.state.scope.position() / 2048)
                .wrapping_add(self.state.scope.generation().rotate_left(32))
                .wrapping_add(1 << 60)
        } else {
            0
        }
    }

    fn paint_matrix(&self, c: &mut Canvas, t: &Palette) {
        let small = Font::new(10);
        let text = Font::new(12);
        c.text(small.bold(), 20.0, 53.0, t.text_dim, "PER-VOICE LFOs");
        for (i, &(id, label)) in MATRIX_CONTROLS[..4].iter().enumerate() {
            let r = Self::matrix_control(i);
            c.fill_rrect(r, 7.0, t.sunken_dark);
            if choices(id).is_some() {
                c.fill_rrect(Rect::new(r.x + 8.0, r.y + 7.0, r.w - 16.0, 31.0), 5.0, t.accent_dim);
                c.text_center(text.bold(), Rect::new(r.x, r.y + 7.0, r.w, 31.0), t.text, &self.vals.text(id));
            } else {
                ui::kit::eq::arc_knob(
                    c,
                    r.cx(),
                    r.y + 25.0,
                    17.0,
                    self.vals.norm(id),
                    t.accent,
                    ui::kit::State::default(),
                );
                c.text_center(small, Rect::new(r.x, r.y + 69.0, r.w, 15.0), t.text_dim, &self.vals.text(id));
            }
            c.text_center(small.bold(), Rect::new(r.x, r.y + 45.0, r.w, 16.0), t.text, label);
        }
        for (i, id) in ["lfo1_wave", "lfo2_wave"].iter().enumerate() {
            let r = Rect::new(18.0 + i as f32 * 312.0, 171.0, 304.0, 98.0);
            c.fill_rrect(r, 7.0, t.sunken_dark);
            let plot = r.inset(9.0);
            c.line(plot.x, plot.cy(), plot.right(), plot.cy(), 1.0, t.text_dim.with_alpha(65));
            let wave = crate::matrix::Wave::from_index(self.vals.plain(id) as i32);
            visualization::plot_curve(c, plot, 129, 1.7, t.accent, |p| 0.5 + wave.sample(f64::from(p) % 1.0) * 0.42);
        }
        c.text(small.bold(), 20.0, 286.0, t.text_dim, "MODULATION ROUTES");
        c.text(small, 408.0, 286.0, t.text_dim, "Drag amount vertically or use the wheel");
        for (i, &(id, label)) in MATRIX_CONTROLS.iter().enumerate().skip(4) {
            let r = Self::matrix_control(i);
            c.fill_rrect(r, 6.0, t.sunken_dark);
            c.text(small.bold(), r.x + 9.0, r.y + 6.0, t.text_dim, label);
            if choices(id).is_some() {
                let button = Rect::new(r.x + 7.0, r.y + 24.0, r.w - 14.0, 34.0);
                c.fill_rrect(button, 5.0, t.accent_dim);
                c.text_center(text.bold(), button, t.text, &self.vals.text(id));
            } else {
                let bar = Rect::new(r.x + 9.0, r.y + 32.0, r.w - 18.0, 6.0);
                c.fill_rrect(bar, 3.0, t.window_body);
                let x = bar.x + self.vals.norm(id) * bar.w;
                c.fill_rrect(Rect::new(x - 3.0, bar.y - 3.0, 6.0, 12.0), 3.0, t.accent);
                c.text_center(small, Rect::new(r.x, r.y + 45.0, r.w, 16.0), t.text, &self.vals.text(id));
            }
        }
    }

    fn paint_effects(&self, c: &mut Canvas, t: &Palette) {
        let small = Font::new(10);
        let text = Font::new(12);
        for (title, y) in [("STEREO CHORUS", 69.0), ("FEEDBACK DELAY", 309.0)] {
            c.text(text.bold(), 20.0, y, t.text_dim, title);
        }
        for (i, &(id, label)) in EFFECT_CONTROLS.iter().enumerate() {
            let r = Self::effects_control(i);
            c.fill_rrect(r, 8.0, t.sunken_dark);
            if choices(id).is_some() {
                let button = Rect::new(r.x + 10.0, r.y + 22.0, r.w - 20.0, 38.0);
                c.fill_rrect(button, 5.0, t.accent_dim);
                c.text_center(text.bold(), button, t.text, &self.vals.text(id));
            } else {
                ui::kit::eq::arc_knob(
                    c,
                    r.cx(),
                    r.y + 45.0,
                    27.0,
                    self.vals.norm(id),
                    t.accent,
                    ui::kit::State::default(),
                );
                c.text_center(small, Rect::new(r.x, r.y + 99.0, r.w, 17.0), t.text_dim, &self.vals.text(id));
            }
            c.text_center(text.bold(), Rect::new(r.x, r.y + 76.0, r.w, 18.0), t.text, label);
        }
        c.text(small, 20.0, 519.0, t.text_dim, "Set each mix to zero to bypass its effect.");
    }

    fn filter_response(&self, c: &mut Canvas, t: &Palette) {
        use crate::filter::{magnitude, Mode};
        let r = Rect::new(338.0, 459.0, 304.0, 87.0);
        c.fill_rrect(r, 7.0, t.sunken_dark);
        let plot = r.inset(8.0);
        let rate = f64::from(f32::from_bits(self.state.params.rate.load(Ordering::Relaxed)));
        let mode = Mode::from_index(self.vals.plain("filter-mode") as i32);
        let cutoff = self.vals.plain("cutoff");
        let q = self.vals.plain("resonance");
        let y_of = |db: f64| plot.bottom() - ((db.clamp(-48.0, 30.0) + 48.0) / 78.0) as f32 * plot.h;
        for db in [-48.0, -24.0, 0.0, 24.0] {
            let y = y_of(db);
            c.line(plot.x, y, plot.right(), y, 1.0, t.text_dim.with_alpha(if db == 0.0 { 85 } else { 35 }));
        }
        let high = if rate.is_nan() { 20000.0 } else { (rate * 0.45).clamp(21.0, 20000.0) };
        visualization::plot_curve(c, plot, 193, 1.7, t.accent, |p| {
            let hz = 20.0 * (high / 20.0).powf(f64::from(p));
            let db = 20.0 * magnitude(mode, cutoff, q, rate, hz).max(1e-9).log10();
            ((db.clamp(-48.0, 30.0) + 48.0) / 78.0) as f32
        });
    }

    pub fn paint(&mut self, c: &mut Canvas, t: &Palette) {
        self.poll_import();
        self.vals.expire();
        c.begin_frame(None);
        let small = Font::new(10);
        let text = Font::new(12);
        let well = t.sunken_dark;
        let ink = t.text;
        let dim = t.text_dim;
        let accent = t.accent;
        c.clear(t.window_body.mix(well, 0.3));
        c.text(Font::condensed(30, 0).bold(), 18.0, 10.0, ink, "Hazeum");
        let scope = Self::scope_button();
        c.fill_rrect(scope, 5.0, if self.scope_page { t.accent_dim } else { t.window_body });
        c.text_center(small.bold(), scope, ink, "Scope");
        let effects = Self::effects_button();
        c.fill_rrect(effects, 5.0, if self.effects_page { t.accent_dim } else { t.window_body });
        c.text_center(text.bold(), effects, ink, if self.effects_page { "Oscillator" } else { "Effects" });
        let quality = Self::quality_button();
        c.fill_rrect(quality, 5.0, t.window_body);
        c.text_center(small.bold(), quality, ink, &format!("Quality  {}", self.vals.text("oversampling")));
        let button = Self::matrix_button();
        c.fill_rrect(button, 5.0, if self.matrix_page { t.accent_dim } else { t.window_body });
        c.text_center(text.bold(), button, ink, if self.matrix_page { "Oscillator" } else { "Mod matrix" });
        let preset = Self::preset_bar();
        c.fill_rrect(preset, 5.0, t.window_body);
        c.text_center(text.bold(), Rect::new(preset.x, preset.y, 38.0, preset.h), ink, "<");
        c.text_center(text.bold(), Rect::new(preset.right() - 38.0, preset.y, 38.0, preset.h), ink, ">");
        let name = self.preset_index().map_or("Custom", |i| crate::presets::FACTORY[i].name);
        c.text_center(
            text.bold(),
            Rect::new(preset.x + 38.0, preset.y, preset.w - 76.0, preset.h),
            ink,
            &format!("Preset  /  {name}"),
        );
        if self.scope_page {
            self.paint_scope(c, t);
            return;
        }
        if self.matrix_page {
            self.paint_matrix(c, t);
            return;
        }
        if self.effects_page {
            self.paint_effects(c, t);
            return;
        }
        let wave = Rect::new(18.0, 58.0, 453.0, 182.0);
        c.fill_rrect(wave, 9.0, well);
        c.fill_rrect(Rect::new(481.0, 58.0, 161.0, 182.0), 9.0, well);
        c.text(small.bold(), 29.0, 65.0, dim, "FRAME MORPH");
        let draw = Self::draw_button();
        c.fill_rrect(draw, 4.0, if self.draw_mode { t.accent_dim } else { t.window_body });
        c.text_center(small.bold(), draw, if self.draw_mode { ink } else { dim }, "Draw");
        for three_d in [false, true] {
            let r = Self::mode_button(three_d);
            let selected = self.three_d == three_d;
            c.fill_rrect(r, 4.0, if selected { t.accent_dim } else { t.window_body });
            c.text_center(small.bold(), r, if selected { ink } else { dim }, if three_d { "3D" } else { "2D" });
        }
        c.text(small.bold(), 492.0, 71.0, dim, "FRAME SELECT");
        let plot = Self::plot();
        let table = self.state.params.table.snapshot();
        for k in 1..4 {
            let y = plot.y + plot.h * k as f32 / 4.0;
            c.line(plot.x, y, plot.right(), y, 1.0, dim.with_alpha(40));
        }
        for k in 1..8 {
            let x = plot.x + plot.w * k as f32 / 8.0;
            c.line(x, plot.y, x, plot.bottom(), 1.0, dim.with_alpha(35));
        }
        c.line(plot.x, plot.cy(), plot.right(), plot.cy(), 1.0, dim.with_alpha(90));
        let position = self.vals.norm("position");
        c.push_clip(plot);
        if self.three_d {
            // Project the bank's frames from back to front. The selected morph is drawn last.
            let layers = table.len().clamp(1, 12);
            for layer in (0..=layers).rev() {
                let depth = layer as f32 / layers as f32;
                let p = if layer == 0 { position } else { (layer - 1) as f32 / (layers - 1).max(1) as f32 };
                let reader = table.reader(f64::from(p), 0.0, 48000.0);
                let r = Rect::new(plot.x + 44.0 * depth, plot.y - 22.0 * depth + 22.0, plot.w - 48.0, plot.h - 28.0);
                visualization::plot_curve(
                    c,
                    r,
                    257,
                    if layer == 0 { 1.8 } else { 1.0 },
                    if layer == 0 { accent } else { dim.with_alpha(120) },
                    |p| 0.5 + reader.sample(f64::from(p)) * 0.43,
                );
            }
        } else {
            let reader = table.reader(f64::from(position), 0.0, 48000.0);
            visualization::plot_curve(c, plot, 513, 1.8, accent, |p| {
                let phase = f64::from(p);
                let value = self.stroke.as_ref().map_or_else(
                    || reader.sample(phase),
                    |stroke| stroke.points[(phase * (stroke.points.len() - 1) as f64).round() as usize],
                );
                0.5 + value * 0.43
            });
        }
        c.pop_clip();
        for i in 0..table.len().min(4) {
            let r = Self::frame(i);
            let frame = Self::frame_index(i, table.len());
            let chosen = (position * (table.len() - 1) as f32).round() as usize == frame;
            c.fill_rrect(r, 5.0, if chosen { t.accent_dim } else { t.window_body });
            c.text_center(small.bold(), r, if chosen { ink } else { dim }, &format!("Frame {}", frame + 1));
        }
        let size = Self::size_button();
        c.fill_rrect(size, 5.0, t.window_body);
        c.text_center(small.bold(), size, ink, &format!("Frame size: {}", self.frame_size()));
        let open = Self::open_button();
        c.fill_rrect(open, 5.0, t.accent_dim);
        c.text_center(small.bold(), open, ink, if self.import.is_some() { "Importing..." } else { "Import audio..." });
        c.text(small.bold(), 20.0, 444.0, dim, "VOICE FILTER");
        c.text(small.bold(), 20.0, 556.0, dim, "OSCILLATOR MODULATION / VOICES");
        for (i, &(id, label)) in CONTROLS.iter().enumerate() {
            let r = Self::control(i);
            let value = self.vals.norm(id);
            if choices(id).is_some() {
                c.fill_rrect(Rect::new(r.x + 3.0, r.y + 9.0, r.w - 6.0, 31.0), 6.0, t.accent_dim);
                c.text_center(small.bold(), Rect::new(r.x, r.y + 9.0, r.w, 31.0), ink, &self.vals.text(id));
            } else {
                ui::kit::eq::arc_knob(c, r.cx(), r.y + 24.0, 17.0, value, accent, ui::kit::State::default());
                c.text_center(small, Rect::new(r.x, r.y + 64.0, r.w, 15.0), dim, &self.vals.text(id));
            }
            c.text_center(text.bold(), Rect::new(r.x, r.y + 47.0, r.w, 16.0), ink, label);
        }
        self.filter_response(c, t);
        for source in 0..2 {
            let r = Self::source_button(source);
            c.fill_rrect(
                r,
                5.0,
                if self.route_drag.is_some_and(|d| d.source == source) { t.accent_dim } else { t.window_body },
            );
            c.text_center(text.bold(), r, ink, if source == 0 { "LFO 1" } else { "LFO 2" });
        }
        if let Some(drag) = self.route_drag {
            let target = self.route_target(drag.x, drag.y);
            for (i, _) in CONTROLS.iter().enumerate() {
                let r = Self::control(i);
                if self.route_target(r.cx(), r.cy()).is_some() {
                    c.stroke_rrect(
                        r.inset(2.0),
                        7.0,
                        1.5,
                        if self.route_target(r.cx(), r.cy()) == target { accent } else { dim },
                    );
                }
            }
            let source = Self::source_button(drag.source);
            c.line(source.cx(), source.cy(), drag.x, drag.y, 2.0, accent);
        }
        if !self.status.is_empty() {
            c.text_clip(small, 18.0, 666.0, 624.0, dim, &self.status);
        }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        self.set_scope(false);
        // A plugin host may unload the library immediately after closing the editor.
        if let Some(job) = self.import.take() {
            let _ = job.thread.join();
        }
    }
}

fn pixel_size(scale: f32) -> (u32, u32) {
    ((SIZE.0 as f32 * scale).round() as u32, (SIZE.1 as f32 * scale).round() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_subscribes_only_while_visible_and_analyzes_stereo() {
        let state = HazeumState::new(Arc::default());
        let mut view = View::new(state.clone(), None);
        assert!(!state.scope.active());
        let button = View::scope_button();
        view.down(button.cx(), button.cy(), false, false, false);
        assert!(state.scope.active());
        assert!(!plugkit::inline::Editor::animating(&view));
        let left: Vec<_> = (0..4096).map(|i| (i as f32 * 0.13).sin() * 0.5).collect();
        let right: Vec<_> = (0..4096).map(|i| (i as f32 * 0.27).sin() * 0.3).collect();
        state.scope.write(&left, &right);
        assert!(plugkit::inline::Editor::animating(&view));
        view.analyze_scope();
        assert!(view.scope_hop > 0);
        assert!(view.spectra[0].magnitudes().iter().any(|v| *v > 0.4));
        assert!(view.spectra[1].magnitudes().iter().any(|v| *v > 0.2));
        assert!(!plugkit::inline::Editor::animating(&view));
        state.scope.write(&left, &right);
        assert!(plugkit::inline::Editor::animating(&view));
        view.analyze_scope();
        state.scope.write(&[0.0; 2048], &[0.0; 2048]);
        assert!(plugkit::inline::Editor::animating(&view));
        view.analyze_scope();
        state.scope.write(&[0.0; 2048], &[0.0; 2048]);
        assert!(!plugkit::inline::Editor::animating(&view));
        let mut canvas = Canvas::new(SIZE.0, SIZE.1, 1.0).unwrap();
        view.paint(&mut canvas, &theme::current());
        drop(view);
        assert!(!state.scope.active());
    }

    #[test]
    fn quality_control_changes_the_audio_factor() {
        let state = HazeumState::new(Arc::default());
        let mut view = View::new(state.clone(), None);
        let r = View::quality_button();
        assert_eq!(state.params.oversampling(), crate::oversample::Factor::X1);
        view.down(r.cx(), r.cy(), false, false, false);
        assert_eq!(state.params.oversampling(), crate::oversample::Factor::X2);
        view.wheel(r.cx(), r.cy(), 1.0, false);
        assert_eq!(state.params.oversampling(), crate::oversample::Factor::X4);
        assert!(view.command(r.cx(), r.cy()).is_some());
    }

    #[test]
    fn import_publishes_from_worker_and_reports_completion() {
        let fixture = crate::import::tests::Fixture::new();
        let state = HazeumState::new(Arc::default());
        let mut view = View::new(state.clone(), None);
        // The fixture contains two 256-sample periods.
        view.set("frame-size", 0.0, true);
        view.open_path(fixture.0.clone());
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while view.import.is_some() && std::time::Instant::now() < deadline {
            view.poll_import();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(view.take_table_change());
        assert_eq!(state.params.table.snapshot().len(), 2);
    }

    #[test]
    fn controls_edit_the_same_state_the_audio_reads() {
        let state = HazeumState::new(Arc::default());
        let mut view = View::new(state.clone(), None);
        let frame = View::frame(3);
        view.down(frame.cx(), frame.cy(), false, false, false);
        assert_eq!(state.params.settings().position, 1.0);
        let mode = View::mode_button(true);
        view.down(mode.cx(), mode.cy(), false, false, false);
        assert!(view.three_d);
        let knob = View::control(11);
        view.down(knob.cx(), knob.cy(), false, false, false);
        view.move_to(knob.cx(), knob.cy() - 22.0, false);
        view.up();
        assert!((state.params.settings().level - 0.3).abs() < 1e-5);
        let mode = View::control(12);
        view.down(mode.cx(), mode.cy(), false, false, false);
        assert_eq!(state.params.settings().filter_mode, crate::filter::Mode::LowPass);
        let mode = View::control(15);
        view.down(mode.cx(), mode.cy(), false, false, false);
        assert_eq!(state.params.settings().modulation.mode, crate::modulation::Mode::Frequency);
        let warp = View::control(18);
        view.wheel(warp.cx(), warp.cy(), 1.0, false);
        assert_eq!(state.params.settings().modulation.warp, crate::modulation::Warp::Bend);
        let draw = View::draw_button();
        view.down(draw.cx(), draw.cy(), false, false, false);
        let plot = View::plot();
        view.down(plot.x, plot.cy(), false, false, false);
        view.move_to(plot.right(), plot.cy(), false);
        view.up();
        assert!(view.take_table_change());
        let table = state.params.table.snapshot();
        assert!(table.frame(3).unwrap().iter().all(|v| v.abs() < 1e-5));
        let mut canvas = Canvas::new(SIZE.0, SIZE.1, 1.0).unwrap();
        view.paint(&mut canvas, &theme::current());
    }

    #[test]
    fn matrix_controls_are_registered_and_edit_the_audio_settings() {
        let state = HazeumState::new(Arc::default());
        let mut view = View::new(state.clone(), None);
        for &(id, _) in &MATRIX_CONTROLS {
            assert!(view.vals.ptrs.contains_key(id), "{id}");
        }
        let button = View::matrix_button();
        view.down(button.cx(), button.cy(), false, false, false);
        assert!(view.matrix_page);
        let source = View::matrix_control(4);
        view.down(source.cx(), source.cy(), false, false, false);
        let target = View::matrix_control(5);
        for _ in 0..3 {
            view.down(target.cx(), target.cy(), false, false, false);
        }
        view.set("route1_amount", 1.0, true);
        let route = state.params.settings().matrix.routes[0];
        assert_eq!(route.source, crate::matrix::Source::Lfo1);
        assert_eq!(route.target, crate::matrix::Target::Level);
        assert_eq!(route.amount, 1.0);
        let mut canvas = Canvas::new(SIZE.0, SIZE.1, 1.0).unwrap();
        view.paint(&mut canvas, &theme::current());
    }
}

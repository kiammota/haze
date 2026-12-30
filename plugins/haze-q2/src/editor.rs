// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Interactive parametric response editor shared by native and hosted windows.

use std::any::Any;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use dsp::parametric::{MAX_BANDS, Routing, StereoResponse};
use nih_plug::prelude::*;
use plugkit::vals::Vals;
use theme::Palette;
use ui::{Canvas, Color, Font, Rect};
use ui::visualization::{self, Spectrum};

use crate::{Q2State, params, scope};

mod hosted;
#[cfg(windows)]
mod win;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod unix;

const SIZE: (u32, u32) = (900, 570);
const POINTS: usize = 513;
const COLORS: [Color; 8] = [
    Color::rgb(0xffb74d),
    Color::rgb(0xf07562),
    Color::rgb(0xe580b4),
    Color::rgb(0xa18be7),
    Color::rgb(0x72a9ed),
    Color::rgb(0x56c8c2),
    Color::rgb(0x87c96e),
    Color::rgb(0xd0bd56),
];

pub struct Q2Editor {
    state: Q2State,
    scale: AtomicU32,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    slot: plugkit::gui::Slot,
}

impl Q2Editor {
    pub fn new(state: Q2State) -> Self {
        Self {
            state,
            scale: AtomicU32::new(1.0_f32.to_bits()),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            slot: Default::default(),
        }
    }
}

impl Editor for Q2Editor {
    fn spawn(
        &self,
        parent: ParentWindowHandle,
        context: Arc<dyn GuiContext>,
    ) -> Box<dyn Any + Send> {
        #[cfg(any(windows, target_os = "linux"))]
        let scale = f32::from_bits(self.scale.load(Ordering::Relaxed));
        let view = View::new(self.state.clone(), Some(context));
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

enum Drag {
    Graph {
        x: f32,
        y: f32,
        bands: Vec<(usize, f32, f32, bool)>,
    },
    Control {
        values: Vec<(String, f32)>,
        y: f32,
    },
}

enum NativeAction {
    Menu(usize),
    TypeIn(String),
}

pub struct View {
    state: Q2State,
    vals: Vals,
    drag: Option<Drag>,
    drag_ids: Vec<String>,
    last_edits: Vec<(String, f32)>,
    selected: u32,
    primary: usize,
    hover: Option<(f32, f32)>,
    curves: [[f32; POINTS]; MAX_BANDS],
    combined: [f32; POINTS],
    components: [[f32; POINTS]; 4],
    display: u8,
    spectral_panel: bool,
    dynamic_panel: bool,
    curve_stamp: u64,
    spectra: [Spectrum; 4],
    scope_stamp: u64,
    last_stamp: u64,
}

impl View {
    pub fn new(state: Q2State, context: Option<Arc<dyn GuiContext>>) -> Self {
        let vals = Vals::new(&*state.params, state.params.live.clone(), context);
        state.scope.readers.fetch_add(1, Ordering::Relaxed);
        Self {
            state,
            vals,
            drag: None,
            drag_ids: Vec::new(),
            last_edits: Vec::new(),
            selected: 0,
            primary: 0,
            hover: None,
            curves: [[0.0; POINTS]; MAX_BANDS],
            combined: [0.0; POINTS],
            components: [[0.0; POINTS]; 4],
            display: 0,
            spectral_panel: false,
            dynamic_panel: false,
            curve_stamp: u64::MAX,
            spectra: std::array::from_fn(|_| Spectrum::new(scope::SIZE)),
            scope_stamp: u64::MAX,
            last_stamp: 0,
        }
    }

    fn graph() -> Rect {
        Rect::new(30.0, 72.0, 840.0, 355.0)
    }
    fn control(i: usize) -> Rect {
        Rect::new(20.0 + i as f32 * 78.0, 474.0, 76.0, 72.0)
    }
    fn field(i: usize) -> &'static str {
        params::FIELDS[i]
    }
    fn id(&self, i: usize) -> String {
        if self.spectral_panel {
            return params::SPECTRAL_IDS[i].into();
        }
        if self.dynamic_panel {
            return if i < params::DYNAMIC_FIELDS.len() {
                params::id(self.primary, params::DYNAMIC_FIELDS[i])
            } else {
                "dynamic-sidechain".into()
            };
        }
        match i {
            0..=7 => params::id(self.primary, Self::field(i)),
            8 => "output".into(),
            _ => "auto-gain".into(),
        }
    }
    fn rate(&self) -> f32 {
        f32::from_bits(self.state.scope.rate.load(Ordering::Relaxed))
    }
    fn high(&self) -> f32 {
        let rate = self.rate();
        if rate.is_nan() {
            20000.0
        } else {
            (rate * 0.49).clamp(21.0, 20000.0)
        }
    }
    fn frequency(&self, x: f32) -> f32 {
        let g = Self::graph();
        visualization::log_frequency(((x - g.x) / g.w).clamp(0.0, 1.0), 20.0, self.high())
    }
    fn fx(&self, hz: f32) -> f32 {
        let g = Self::graph();
        g.x + g.w * ((hz.max(20.0) / 20.0).ln() / (self.high() / 20.0).ln()).clamp(0.0, 1.0)
    }
    fn gy(db: f32) -> f32 {
        Self::graph().cy() - db.clamp(-36.0, 36.0) * Self::graph().h / 72.0
    }
    fn db(y: f32) -> f32 {
        ((Self::graph().cy() - y) * 72.0 / Self::graph().h).clamp(-36.0, 36.0)
    }
    fn node(&self, i: usize) -> (f32, f32) {
        let b = self.state.params.band(i);
        let gain = if matches!(
            b.shape,
            dsp::parametric::Shape::Bell
                | dsp::parametric::Shape::LowShelf
                | dsp::parametric::Shape::HighShelf
                | dsp::parametric::Shape::TiltShelf
        ) {
            b.gain_db as f32
        } else {
            0.0
        };
        (self.fx(b.frequency as f32), Self::gy(gain))
    }
    fn hit(&self, x: f32, y: f32) -> Option<usize> {
        (0..MAX_BANDS)
            .filter(|&i| self.state.params.band(i).enabled)
            .map(|i| {
                let (a, b) = self.node(i);
                (i, (a - x).hypot(b - y))
            })
            .filter(|(_, d)| *d <= 13.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }
    fn set(&mut self, id: String, norm: f32, gesture: bool) {
        let norm = norm.clamp(0.0, 1.0);
        if gesture {
            self.vals.edit(&id, norm);
        } else {
            self.vals.set(&id, norm);
        }
        self.last_edits.push((id, norm));
    }
    fn set_plain(&mut self, id: String, plain: f32, gesture: bool) {
        let norm = self.vals.plain_to_norm(&id, plain);
        self.set(id, norm, gesture);
    }
    fn select(&mut self, i: usize, additive: bool) {
        if additive {
            self.selected ^= 1 << i;
        } else {
            self.selected = 1 << i;
        }
        if self.selected != 0 {
            self.primary = if self.selected & (1 << i) != 0 {
                i
            } else {
                self.selected.trailing_zeros() as usize
            };
        }
    }
    fn selected_indices(&self) -> impl Iterator<Item = usize> + '_ {
        (0..MAX_BANDS).filter(|&i| self.selected & (1 << i) != 0)
    }
    fn control_ids(&self, i: usize) -> Vec<String> {
        if self.dynamic_panel && i < params::DYNAMIC_FIELDS.len() && self.selected != 0 {
            return self
                .selected_indices()
                .map(|k| params::id(k, params::DYNAMIC_FIELDS[i]))
                .collect();
        }
        if self.dynamic_panel {
            return vec![self.id(i)];
        }
        if self.spectral_panel || i >= 8 || self.selected == 0 {
            return vec![self.id(i)];
        }
        self.selected_indices()
            .map(|k| params::id(k, Self::field(i)))
            .collect()
    }
    fn begin_drag(&mut self, ids: Vec<String>, drag: Drag) {
        for id in &ids {
            self.vals.begin(id);
        }
        self.drag_ids = ids;
        self.drag = Some(drag);
    }
    pub fn command(&self, x: f32, y: f32) -> Option<usize> {
        let i = (0..self.control_count()).find(|&i| Self::control(i).contains(x, y))?;
        let id = self.id(i);
        self.state
            .params
            .param_map()
            .iter()
            .position(|(name, _, _)| name == &id)
    }

    fn control_count(&self) -> usize {
        if self.spectral_panel {
            11
        } else if self.dynamic_panel {
            7
        } else {
            10
        }
    }

    fn menu_labels(&self, field: usize) -> Option<&'static [&'static str]> {
        if self.dynamic_panel {
            return None;
        }
        if self.spectral_panel {
            return (field == 1).then_some(&params::SPECTRAL_MODES);
        }
        match field {
            3 => Some(&params::SHAPES),
            4 => Some(&params::ROUTES),
            5 => Some(&params::SLOPES),
            _ => None,
        }
    }

    fn native_action(&self, x: f32, y: f32) -> Option<NativeAction> {
        let field = (0..self.control_count()).find(|&i| Self::control(i).contains(x, y))?;
        if self.menu_labels(field).is_some() {
            Some(NativeAction::Menu(field))
        } else if (self.spectral_panel && (2..=9).contains(&field))
            || (self.dynamic_panel && (1..=5).contains(&field))
            || (!self.spectral_panel && !self.dynamic_panel && matches!(field, 0..=2 | 8))
        {
            Some(NativeAction::TypeIn(self.id(field)))
        } else {
            None
        }
    }

    fn menu_def(&self, field: usize) -> plugkit::MenuDef<u32> {
        use ui::kit::menu::{Mark, MenuItem, MenuStyle};
        let mut menu = plugkit::MenuDef::new(MenuStyle::Context);
        let current = self.vals.plain(&self.id(field)) as usize;
        if let Some(labels) = self.menu_labels(field) {
            for (i, label) in labels.iter().enumerate() {
                menu.add(
                    MenuItem::item(label).mark(Mark::Radio(i == current)),
                    1000 + field as u32 * 100 + i as u32,
                );
            }
        }
        menu
    }

    fn picked(&mut self, choice: u32) {
        self.last_edits.clear();
        if !(1000..2100).contains(&choice) {
            return;
        }
        let field = ((choice - 1000) / 100) as usize;
        let value = ((choice - 1000) % 100) as usize;
        if self
            .menu_labels(field)
            .is_none_or(|labels| value >= labels.len())
        {
            return;
        }
        for id in self.control_ids(field) {
            self.set_plain(id, value as f32, true);
        }
    }

    fn typed(&mut self, id: &str, text: &str) {
        if let Some(value) = self.vals.parse(id, text) {
            self.vals.edit(id, value);
        }
    }
    pub fn down(&mut self, x: f32, y: f32, right: bool, double: bool, additive: bool) {
        self.last_edits.clear();
        if right {
            return;
        }
        if Rect::new(280.0, 18.0, 110.0, 26.0).contains(x, y) {
            let value = 1.0 - self.vals.norm("linear-phase");
            self.set("linear-phase".into(), value, true);
            return;
        }
        if Rect::new(400.0, 18.0, 106.0, 26.0).contains(x, y) {
            self.display = (self.display + 1) % 3;
            return;
        }
        if Rect::new(516.0, 18.0, 94.0, 26.0).contains(x, y) {
            self.spectral_panel = !self.spectral_panel;
            self.dynamic_panel = false;
            return;
        }
        if Rect::new(616.0, 18.0, 94.0, 26.0).contains(x, y) {
            self.dynamic_panel = !self.dynamic_panel;
            self.spectral_panel = false;
            return;
        }
        if Self::graph().contains(x, y) {
            self.spectral_panel = false;
            if let Some(i) = self.hit(x, y) {
                self.select(i, additive);
                if self.selected & (1 << i) == 0 {
                    return;
                }
            } else {
                let Some(i) = (0..MAX_BANDS).find(|&i| !self.state.params.band(i).enabled) else {
                    return;
                };
                self.select(i, false);
                self.set_plain(params::id(i, "shape"), 0.0, true);
                self.set_plain(params::id(i, "routing"), 0.0, true);
                self.set_plain(params::id(i, "slope"), 0.0, true);
                self.set_plain(params::id(i, "q"), std::f32::consts::FRAC_1_SQRT_2, true);
                self.set(params::id(i, "solo"), 0.0, true);
                self.set_plain(params::id(i, "frequency"), self.frequency(x), true);
                self.set_plain(params::id(i, "gain"), Self::db(y), true);
                self.set(params::id(i, "enabled"), 1.0, true);
            }
            if self.selected == 0 {
                return;
            }
            let bands: Vec<_> = self
                .selected_indices()
                .map(|i| {
                    let b = self.state.params.band(i);
                    let gain = matches!(
                        b.shape,
                        dsp::parametric::Shape::Bell
                            | dsp::parametric::Shape::LowShelf
                            | dsp::parametric::Shape::HighShelf
                            | dsp::parametric::Shape::TiltShelf
                    );
                    (i, b.frequency as f32, b.gain_db as f32, gain)
                })
                .collect();
            let mut ids = Vec::new();
            for &(i, _, _, gain) in &bands {
                ids.push(params::id(i, "frequency"));
                if gain {
                    ids.push(params::id(i, "gain"));
                }
            }
            self.begin_drag(ids, Drag::Graph { x, y, bands });
            return;
        }
        let Some(i) = (0..self.control_count()).find(|&i| Self::control(i).contains(x, y)) else {
            return;
        };
        let id = self.id(i);
        let ids = self.control_ids(i);
        if self.dynamic_panel {
            match i {
                0 | 6 => {
                    let value = 1.0 - self.vals.norm(&id);
                    for id in ids {
                        self.set(id, value, true);
                    }
                }
                _ if double => {
                    for id in ids {
                        let value = self.vals.default_norm(&id);
                        self.set(id, value, true);
                    }
                }
                _ => {
                    let values = ids
                        .iter()
                        .map(|id| (id.clone(), self.vals.norm(id)))
                        .collect();
                    self.begin_drag(ids, Drag::Control { values, y });
                }
            }
            return;
        }
        if self.spectral_panel {
            match i {
                0 | 10 => {
                    let value = 1.0 - self.vals.norm(&id);
                    self.set(id, value, true);
                }
                1 => {
                    let value = 1.0 - self.vals.norm(&id);
                    self.set(id, value, true);
                }
                _ if double => {
                    let value = self.vals.default_norm(&id);
                    self.set(id, value, true);
                }
                _ => {
                    let value = self.vals.norm(&id);
                    self.begin_drag(
                        vec![id.clone()],
                        Drag::Control {
                            values: vec![(id, value)],
                            y,
                        },
                    );
                }
            }
            return;
        }
        match i {
            3..=5 => {
                let max = [8, 5, 4][i - 3];
                let value = (self.vals.plain(&id) as usize + 1) % max;
                for id in ids {
                    self.set_plain(id, value as f32, true);
                }
            }
            6 | 7 | 9 => {
                let value = 1.0 - self.vals.norm(&id);
                for id in ids {
                    self.set(id, value, true);
                }
            }
            _ if double => {
                for id in ids {
                    let value = self.vals.default_norm(&id);
                    self.set(id, value, true);
                }
            }
            _ => {
                let values = ids
                    .iter()
                    .map(|id| (id.clone(), self.vals.norm(id)))
                    .collect();
                self.begin_drag(ids, Drag::Control { values, y });
            }
        }
    }
    pub fn move_to(&mut self, x: f32, y: f32, fine: bool) {
        self.hover = Some((x, y));
        self.last_edits.clear();
        let Some(drag) = self.drag.take() else {
            return;
        };
        match &drag {
            Drag::Graph {
                x: x0,
                y: y0,
                bands,
            } => {
                let ratio = self.frequency(x) / self.frequency(*x0);
                let dy = Self::db(y) - Self::db(*y0);
                for &(i, hz, gain, has_gain) in bands {
                    self.set_plain(params::id(i, "frequency"), hz * ratio, false);
                    if has_gain {
                        self.set_plain(params::id(i, "gain"), gain + dy, false);
                    }
                }
            }
            Drag::Control { values, y: start } => {
                for (id, value) in values {
                    self.set(
                        id.clone(),
                        value + (start - y) / if fine { 1200.0 } else { 240.0 },
                        false,
                    );
                }
            }
        }
        self.drag = Some(drag);
    }
    pub fn up(&mut self) {
        for id in self.drag_ids.drain(..) {
            self.vals.end(&id);
        }
        self.drag = None;
        self.last_edits.clear();
    }
    pub fn wheel(&mut self, x: f32, y: f32, delta: f32, fine: bool) {
        self.last_edits.clear();
        if Self::graph().contains(x, y) {
            if let Some(i) = self.hit(x, y)
                && self.selected & (1 << i) == 0
            {
                self.select(i, false);
            }
            let ids: Vec<_> = self
                .selected_indices()
                .map(|i| params::id(i, "q"))
                .collect();
            for id in ids {
                let value = self.vals.norm(&id) + delta * if fine { 0.002 } else { 0.02 };
                self.set(id, value, true);
            }
        } else if let Some(i) = (0..self.control_count()).find(|&i| Self::control(i).contains(x, y))
        {
            let ids = self.control_ids(i);
            for id in ids {
                if (self.dynamic_panel && matches!(i, 0 | 6))
                    || (self.spectral_panel && matches!(i, 0 | 1 | 10))
                {
                    self.set(id, if delta > 0.0 { 1.0 } else { 0.0 }, true);
                } else if !self.spectral_panel && !self.dynamic_panel && (3..=5).contains(&i) {
                    let max = [7.0, 4.0, 3.0][i - 3];
                    let value = (self.vals.plain(&id) + delta.signum()).clamp(0.0, max);
                    self.set_plain(id, value, true);
                } else if !self.spectral_panel && !self.dynamic_panel && matches!(i, 6 | 7 | 9) {
                    self.set(id, if delta > 0.0 { 1.0 } else { 0.0 }, true);
                } else {
                    let value = self.vals.norm(&id) + delta * if fine { 0.002 } else { 0.02 };
                    self.set(id, value, true);
                }
            }
        }
    }
    fn stamp(&self, palette: &Palette) -> u64 {
        self.vals.signature()
            ^ (self.state.scope.position.load(Ordering::Acquire) / 512).rotate_left(17)
            ^ u64::from(self.rate().to_bits()).rotate_left(31)
            ^ u64::from(self.display).rotate_left(13)
            ^ u64::from(self.spectral_panel).rotate_left(29)
            ^ u64::from(self.dynamic_panel).rotate_left(30)
            ^ u64::from(self.state.scope.phase.load(Ordering::Relaxed)).rotate_left(37)
            ^ u64::from(self.selected).rotate_left(7)
            ^ (self.primary as u64).rotate_left(41)
            ^ palette as *const Palette as usize as u64
    }
    fn analyze(&mut self) {
        let stamp = self.state.scope.position.load(Ordering::Acquire) / 512;
        if stamp == self.scope_stamp {
            return;
        }
        self.scope_stamp = stamp;
        for (s, wave) in self.spectra.iter_mut().zip(self.state.scope.snapshot()) {
            s.analyze(&wave);
        }
    }
    fn curves(&mut self) {
        let stamp = self.vals.signature() ^ u64::from(self.rate().to_bits());
        if stamp == self.curve_stamp {
            return;
        }
        self.curve_stamp = stamp;
        let bands: Vec<_> = (0..MAX_BANDS).map(|i| self.state.params.band(i)).collect();
        let solo = bands.iter().any(|b| b.enabled && b.solo);
        let mut responses = Vec::new();
        for (i, band) in bands.iter().enumerate() {
            if !band.enabled {
                continue;
            }
            let response = band.response(f64::from(self.rate()));
            for p in 0..POINTS {
                let hz =
                    visualization::log_frequency(p as f32 / (POINTS - 1) as f32, 20.0, self.high());
                let db = response.db(f64::from(hz)) as f32;
                self.curves[i][p] = db;
            }
            if !solo || band.solo {
                responses.push((response, band.routing));
            }
        }
        let output = self.state.params.output_db();
        for p in 0..POINTS {
            let hz =
                visualization::log_frequency(p as f32 / (POINTS - 1) as f32, 20.0, self.high());
            let response = responses
                .iter()
                .fold(StereoResponse::UNITY, |sum, (band, route)| {
                    sum.then(band.stereo(f64::from(hz), *route))
                });
            self.combined[p] = response.db(Routing::Stereo) as f32 + output;
            for (ch, route) in [Routing::Left, Routing::Right, Routing::Mid, Routing::Side]
                .into_iter()
                .enumerate()
            {
                self.components[ch][p] = response.db(route) as f32 + output;
            }
        }
    }
    pub fn paint(&mut self, c: &mut Canvas, t: &Palette) {
        self.vals.expire();
        self.analyze();
        self.curves();
        c.begin_frame(None);
        c.clear(t.window_body.mix(t.sunken_dark, 0.25));
        let small = Font::new(11);
        let text = Font::new(13);
        c.text(Font::condensed(30, 0).bold(), 22.0, 12.0, t.text, "HazeQ2");
        c.text(
            small.bold(),
            150.0,
            27.0,
            t.text_dim,
            "PARAMETRIC EQUALIZER",
        );
        let linear = Rect::new(280.0, 18.0, 110.0, 26.0);
        let linear_enabled = self.state.params.linear_phase();
        c.fill_rrect(
            linear,
            5.0,
            if linear_enabled {
                t.accent_dim
            } else {
                t.window_body
            },
        );
        let linear_label = match (
            linear_enabled,
            self.state.scope.phase.load(Ordering::Relaxed),
        ) {
            (true, 3) => "Unavailable",
            (true, 2) | (false, _) => "Linear phase",
            _ => "Preparing...",
        };
        c.text_center(small.bold(), linear, t.text, linear_label);
        let mode = Rect::new(400.0, 18.0, 106.0, 26.0);
        c.fill_rrect(mode, 5.0, t.window_body);
        c.text_center(
            small.bold(),
            mode,
            t.text,
            ["Stereo", "Left / Right", "Mid / Side"][self.display as usize],
        );
        let spectral = Rect::new(516.0, 18.0, 94.0, 26.0);
        c.fill_rrect(
            spectral,
            5.0,
            if self.spectral_panel {
                t.accent_dim
            } else {
                t.window_body
            },
        );
        c.text_center(small.bold(), spectral, t.text, "Spectral");
        let dynamic = Rect::new(616.0, 18.0, 94.0, 26.0);
        c.fill_rrect(
            dynamic,
            5.0,
            if self.dynamic_panel {
                t.accent_dim
            } else {
                t.window_body
            },
        );
        c.text_center(small.bold(), dynamic, t.text, "Dynamics");
        c.text(small, 718.0, 27.0, t.text_dim, "Shift select · Wheel Q");
        let g = Self::graph();
        c.fill_rrect(g.outset(5.0), 9.0, t.sunken_dark);
        c.push_clip(g);
        for hz in [
            20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10000.0, 20000.0,
        ] {
            let x = self.fx(hz);
            c.line(x, g.y, x, g.bottom(), 1.0, t.text_dim.with_alpha(40));
        }
        for db in [-30.0, -18.0, -6.0, 0.0, 6.0, 18.0, 30.0] {
            let y = Self::gy(db);
            c.line(
                g.x,
                y,
                g.right(),
                y,
                1.0,
                t.text_dim.with_alpha(if db == 0.0 { 105 } else { 35 }),
            );
        }
        let rate = self.rate();
        for ch in 0..2 {
            let db: [f32; 257] = std::array::from_fn(|p| {
                let lo = visualization::log_frequency(p as f32 / 257.0, 20.0, self.high());
                let hi = visualization::log_frequency((p + 1) as f32 / 257.0, 20.0, self.high());
                let a = self.spectra[ch * 2].band(lo, hi, rate);
                let b = self.spectra[ch * 2 + 1].band(lo, hi, rate);
                10.0 * ((a * a + b * b) * 0.5).max(1e-8).log10()
            });
            visualization::spectrum_db(
                c,
                g,
                &db,
                -80.0,
                0.0,
                if ch == 0 {
                    t.text_dim.with_alpha(85)
                } else {
                    t.accent.with_alpha(135)
                },
            );
        }
        for i in 0..MAX_BANDS {
            if self.state.params.band(i).enabled && self.selected & (1 << i) != 0 {
                visualization::plot_series(c, g, POINTS, 1.3, COLORS[i % 8].with_alpha(180), |p| {
                    Some((self.curves[i][p] + 36.0) / 72.0)
                });
            }
        }
        if self.display == 0 {
            visualization::plot_series(c, g, POINTS, 2.4, t.text, |p| {
                Some((self.combined[p] + 36.0) / 72.0)
            });
        } else {
            let first = if self.display == 1 { 0 } else { 2 };
            for (ch, color) in [(first, t.text), (first + 1, t.accent)] {
                visualization::plot_series(c, g, POINTS, 2.0, color, |p| {
                    Some((self.components[ch][p] + 36.0) / 72.0)
                });
            }
        }
        for i in 0..MAX_BANDS {
            if !self.state.params.band(i).enabled {
                continue;
            }
            let (x, y) = self.node(i);
            let color = COLORS[i % 8];
            if self.state.params.dynamics(i).enabled {
                let band = self.state.params.band(i);
                let end = Self::gy((band.gain_db as f32) + self.state.scope.activity(i));
                c.line(x, y, x, end, 3.0, color.with_alpha(180));
                c.fill_circle(x, end, 3.0, color);
            }
            c.fill_circle(
                x,
                y,
                if self.selected & (1 << i) != 0 {
                    9.0
                } else {
                    7.0
                },
                color,
            );
            c.stroke_circle(x, y, 10.0, 1.0, t.sunken_dark);
            c.text_center(
                small.bold(),
                Rect::new(x - 7.0, y - 7.0, 14.0, 14.0),
                Color::rgb(0x171717),
                &(i + 1).to_string(),
            );
        }
        c.pop_clip();
        for (hz, label) in [
            (20.0, "20"),
            (50.0, "50"),
            (100.0, "100"),
            (200.0, "200"),
            (500.0, "500"),
            (1000.0, "1k"),
            (2000.0, "2k"),
            (5000.0, "5k"),
            (10000.0, "10k"),
            (20000.0, "20k"),
        ] {
            if hz <= self.high() {
                let x = self.fx(hz);
                c.text_center(
                    small,
                    Rect::new(x - 15.0, 431.0, 30.0, 16.0),
                    t.text_dim,
                    label,
                );
            }
        }
        let caption = if self.spectral_panel {
            "SPECTRAL DYNAMICS".into()
        } else if self.dynamic_panel {
            format!("DYNAMICS  /  BAND {}", self.primary + 1)
        } else {
            format!("BAND {}  /  SELECTED", self.primary + 1)
        };
        c.text(small.bold(), 22.0, 454.0, t.text_dim, &caption);
        let labels: &[&str] = if self.spectral_panel {
            &[
                "Enabled",
                "Mode",
                "Threshold",
                "Range",
                "Ratio",
                "Attack",
                "Release",
                "Low Hz",
                "High Hz",
                "Smoothing",
                "Sidechain",
            ]
        } else if self.dynamic_panel {
            &[
                "Enabled",
                "Threshold",
                "Range",
                "Ratio",
                "Attack",
                "Release",
                "Sidechain",
            ]
        } else {
            &[
                "Frequency",
                "Gain",
                "Q",
                "Shape",
                "Routing",
                "Slope",
                "Enabled",
                "Solo",
                "Output",
                "Auto gain",
            ]
        };
        for (i, label) in labels.iter().enumerate() {
            let r = Self::control(i);
            c.fill_rrect(r, 6.0, t.sunken_dark);
            c.text_center(
                small.bold(),
                Rect::new(r.x, r.y + 6.0, r.w, 16.0),
                t.text_dim,
                label,
            );
            let id = self.id(i);
            let value = self.vals.text(&id);
            c.fill_rrect(
                Rect::new(r.x + 5.0, r.y + 28.0, r.w - 10.0, 33.0),
                4.0,
                t.window_body,
            );
            c.text_center(
                text,
                Rect::new(r.x + 5.0, r.y + 28.0, r.w - 10.0, 33.0),
                t.text,
                &value,
            );
        }
        if let Some((x, y)) = self.hover
            && linear.contains(x, y)
        {
            let rate = f64::from(self.rate());
            let seconds = dsp::parametric::LinearPhase::latency_at(rate) as f64 / rate;
            let label = format!("Linear phase adds {seconds:.2} s latency");
            let r = Rect::new(280.0, 46.0, 195.0, 22.0);
            c.fill_rrect(r, 4.0, t.window_body);
            c.text_center(small, r, t.text, &label);
        }
        if let Some((x, y)) = self.hover
            && Self::graph().contains(x, y)
            && let Some(i) = self.hit(x, y)
        {
            let b = self.state.params.band(i);
            let label = if self.state.params.dynamics(i).enabled {
                format!(
                    "{} Hz  {:+.1} dB  Δ {:+.1}",
                    b.frequency.round(),
                    b.gain_db,
                    self.state.scope.activity(i)
                )
            } else {
                format!(
                    "{} Hz  {:+.1} dB  Q {:.2}",
                    b.frequency.round(),
                    b.gain_db,
                    b.q
                )
            };
            let r = Rect::new(
                (x + 14.0).min(680.0),
                (y - 26.0).max(g.y + 2.0),
                184.0,
                22.0,
            );
            c.fill_rrect(r, 4.0, t.window_body);
            c.text_center(small, r, t.text, &label);
        }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        self.up();
        self.state.scope.readers.fetch_sub(1, Ordering::Relaxed);
    }
}

fn pixel_size(scale: f32) -> (u32, u32) {
    (
        (SIZE.0 as f32 * scale).round() as u32,
        (SIZE.1 as f32 * scale).round() as u32,
    )
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The native and hosted editors share the same controls and rendering.

use std::any::Any;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use nih_plug::prelude::*;
use plugkit::vals::Vals;
use theme::Palette;
use ui::{Canvas, Font, Rect};
use ui::visualization::{self, Spectrum};

use crate::{SaturationState, SCOPE_SIZE};
use crate::dsp::{Mode, transfer};

mod hosted;
#[cfg(windows)]
mod win;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod unix;

const SIZE: (u32, u32) = (720, 560);
const CONTROLS: [(&str, &str); 6] = [
    ("mode", "Model"),
    ("oversampling", "Quality"),
    ("drive", "Drive"),
    ("mix", "Dry / wet"),
    ("output", "Output"),
    ("auto-gain", "Auto gain"),
];
const POINTS: [&str; 9] = [
    "point-0", "point-1", "point-2", "point-3", "point-4", "point-5", "point-6", "point-7",
    "point-8",
];

pub struct SaturateEditor {
    state: SaturationState,
    scale: AtomicU32,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    slot: plugkit::gui::Slot,
}

impl SaturateEditor {
    pub fn new(state: SaturationState) -> Self {
        Self {
            state,
            scale: AtomicU32::new(1.0f32.to_bits()),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            slot: Default::default(),
        }
    }
}

impl Editor for SaturateEditor {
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

#[derive(Clone, Copy)]
enum Drag {
    Knob(&'static str, f32),
    Point(usize),
}

pub struct View {
    state: SaturationState,
    vals: Vals,
    drag: Option<Drag>,
    last_edit: Option<(&'static str, f32)>,
    wave: [[f32; SCOPE_SIZE]; 2],
    spectrum: [Spectrum; 2],
    scope_stamp: u64,
    last_stamp: u64,
}

impl View {
    pub fn new(state: SaturationState, context: Option<Arc<dyn GuiContext>>) -> Self {
        let vals = Vals::new(&*state.params, state.params.live.clone(), context);
        state.scope.readers.fetch_add(1, Ordering::Relaxed);
        Self {
            state,
            vals,
            drag: None,
            last_edit: None,
            wave: [[0.0; SCOPE_SIZE]; 2],
            spectrum: std::array::from_fn(|_| Spectrum::new(SCOPE_SIZE)),
            scope_stamp: u64::MAX,
            last_stamp: 0,
        }
    }

    fn control(i: usize) -> Rect {
        match i {
            0 => Rect::new(20.0, 64.0, 150.0, 100.0),
            1 => Rect::new(178.0, 64.0, 125.0, 100.0),
            2..=4 => Rect::new(310.0 + (i - 2) as f32 * 96.0, 64.0, 92.0, 100.0),
            _ => Rect::new(602.0, 64.0, 98.0, 100.0),
        }
    }
    fn graph() -> Rect {
        Rect::new(33.0, 211.0, 310.0, 167.0)
    }
    fn point(i: usize, value: f32) -> (f32, f32) {
        let r = Self::graph();
        (r.x + r.w * i as f32 / 8.0, r.cy() - value * r.h * 0.5)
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
    fn command(&self, x: f32, y: f32) -> Option<usize> {
        let id = CONTROLS
            .iter()
            .enumerate()
            .find(|(i, _)| Self::control(*i).contains(x, y))?
            .1
            .0;
        self.state
            .params
            .param_map()
            .iter()
            .position(|(key, _, _)| key == id)
    }
    pub fn down(&mut self, x: f32, y: f32, right: bool, double: bool, _: bool) {
        self.last_edit = None;
        if right {
            return;
        }
        if self.vals.plain("mode") as i32 == Mode::Curve as i32 && Self::graph().contains(x, y) {
            let r = Self::graph();
            let i = (((x - r.x) / r.w).clamp(0.0, 1.0) * 8.0).round() as usize;
            if double {
                self.set(POINTS[i], self.vals.default_norm(POINTS[i]), true);
            } else {
                self.vals.begin(POINTS[i]);
                self.drag = Some(Drag::Point(i));
            }
            return;
        }
        for (i, &(id, _)) in CONTROLS.iter().enumerate() {
            if !Self::control(i).contains(x, y) {
                continue;
            }
            match i {
                0 => self.set(
                    id,
                    ((self.vals.plain(id) as i32 + 1) % 6) as f32 / 5.0,
                    true,
                ),
                1 => self.set(
                    id,
                    ((self.vals.plain(id) as i32 + 1) % 3) as f32 / 2.0,
                    true,
                ),
                5 => self.set(id, 1.0 - self.vals.norm(id), true),
                _ if double => self.set(id, self.vals.default_norm(id), true),
                _ => {
                    self.vals.begin(id);
                    self.drag = Some(Drag::Knob(id, y));
                }
            }
            return;
        }
    }
    pub fn move_to(&mut self, _: f32, y: f32, fine: bool) {
        self.last_edit = None;
        match self.drag {
            Some(Drag::Knob(id, prev)) => {
                self.set(
                    id,
                    self.vals.norm(id) + (prev - y) / if fine { 1000.0 } else { 200.0 },
                    false,
                );
                self.drag = Some(Drag::Knob(id, y));
            }
            Some(Drag::Point(i)) => {
                let r = Self::graph();
                self.set(POINTS[i], (r.bottom() - y) / r.h, false);
            }
            None => {}
        }
    }
    fn drag_id(&self) -> Option<&'static str> {
        match self.drag {
            Some(Drag::Knob(id, _)) => Some(id),
            Some(Drag::Point(i)) => Some(POINTS[i]),
            None => None,
        }
    }
    pub fn up(&mut self) {
        self.last_edit = None;
        if let Some(id) = self.drag_id() {
            self.vals.end(id);
        }
        self.drag = None;
    }
    pub fn wheel(&mut self, x: f32, y: f32, delta: f32, fine: bool) {
        self.last_edit = None;
        for (i, &(id, _)) in CONTROLS.iter().enumerate() {
            if !Self::control(i).contains(x, y) {
                continue;
            }
            let value = match i {
                0 => (self.vals.plain(id) + delta.signum()).clamp(0.0, 5.0) / 5.0,
                1 => (self.vals.plain(id) + delta.signum()).clamp(0.0, 2.0) / 2.0,
                5 => {
                    if delta > 0.0 {
                        1.0
                    } else {
                        0.0
                    }
                }
                _ => self.vals.norm(id) + delta * if fine { 0.001 } else { 0.01 },
            };
            self.set(id, value, true);
            return;
        }
    }
    fn stamp(&self, palette: &Palette) -> u64 {
        self.vals.signature()
            ^ (self.state.scope.position.load(Ordering::Acquire) / 512).rotate_left(17)
            ^ palette as *const Palette as usize as u64
    }
    fn analyze(&mut self) {
        let stamp = self.state.scope.position.load(Ordering::Acquire) / 512;
        if stamp == self.scope_stamp {
            return;
        }
        self.scope_stamp = stamp;
        self.wave = self.state.scope.snapshot();
        for (spectrum, wave) in self.spectrum.iter_mut().zip(&self.wave) {
            spectrum.analyze(wave);
        }
    }
    pub fn paint(&mut self, c: &mut Canvas, t: &Palette) {
        self.vals.expire();
        self.analyze();
        c.begin_frame(None);
        c.clear(t.window_body.mix(t.sunken_dark, 0.3));
        let small = Font::new(10);
        let text = Font::new(12);
        c.text(
            Font::condensed(30, 0).bold(),
            20.0,
            10.0,
            t.text,
            "HazeSaturate",
        );
        c.text(
            small.bold(),
            230.0,
            23.0,
            t.text_dim,
            "SATURATION / WAVESHAPING",
        );
        for (i, &(id, label)) in CONTROLS.iter().enumerate() {
            let r = Self::control(i);
            c.fill_rrect(r, 7.0, t.sunken_dark);
            if i == 0 || i == 1 || i == 5 {
                let b = Rect::new(r.x + 7.0, r.y + 15.0, r.w - 14.0, 36.0);
                c.fill_rrect(
                    b,
                    5.0,
                    if i == 5 && self.vals.norm(id) < 0.5 {
                        t.window_body
                    } else {
                        t.accent_dim
                    },
                );
                c.text_center(text.bold(), b, t.text, &self.vals.text(id));
            } else {
                ui::kit::eq::arc_knob(
                    c,
                    r.cx(),
                    r.y + 33.0,
                    23.0,
                    self.vals.norm(id),
                    t.accent,
                    ui::kit::State::default(),
                );
                c.text_center(
                    small,
                    Rect::new(r.x, r.y + 78.0, r.w, 15.0),
                    t.text_dim,
                    &self.vals.text(id),
                );
            }
            c.text_center(
                text.bold(),
                Rect::new(r.x, r.y + 58.0, r.w, 16.0),
                t.text,
                label,
            );
        }
        c.text(small.bold(), 20.0, 181.0, t.text_dim, "TRANSFER CURVE");
        c.text(
            small.bold(),
            367.0,
            181.0,
            t.text_dim,
            "INPUT / OUTPUT SPECTRUM",
        );
        c.fill_rrect(Rect::new(20.0, 199.0, 336.0, 193.0), 8.0, t.sunken_dark);
        c.fill_rrect(Rect::new(367.0, 199.0, 333.0, 193.0), 8.0, t.sunken_dark);
        let r = Self::graph();
        for i in 0..=4 {
            let x = r.x + r.w * i as f32 / 4.0;
            let y = r.y + r.h * i as f32 / 4.0;
            c.line(x, r.y, x, r.bottom(), 1.0, t.text_dim.with_alpha(45));
            c.line(r.x, y, r.right(), y, 1.0, t.text_dim.with_alpha(45));
        }
        let settings = self.state.params.settings();
        visualization::plot_curve(c, r, 257, 2.0, t.accent, |position| {
            let x = 2.0 * position - 1.0;
            (transfer(settings.mode, x, &settings.curve) + 1.0) * 0.5
        });
        if settings.mode == Mode::Curve {
            for (i, v) in settings.curve.iter().enumerate() {
                let (x, y) = Self::point(i, *v);
                c.fill_rrect(Rect::new(x - 3.0, y - 3.0, 6.0, 6.0), 3.0, t.text);
            }
        }
        let spectrum = Rect::new(379.0, 211.0, 308.0, 167.0);
        let rate = self.state.scope.rate();
        let high = if rate.is_nan() {
            20000.0
        } else {
            (rate * 0.49).clamp(21.0, 20000.0)
        };
        for (ch, channel) in self.spectrum.iter().enumerate() {
            let db: [f32; 257] = std::array::from_fn(|i| {
                let f0 = visualization::log_frequency(i as f32 / 257.0, 20.0, high);
                let f1 = visualization::log_frequency((i + 1) as f32 / 257.0, 20.0, high);
                20.0 * channel.band(f0, f1, rate).max(1e-5).log10()
            });
            visualization::spectrum_db(
                c,
                spectrum,
                &db,
                -80.0,
                0.0,
                if ch == 0 { t.text_dim } else { t.accent },
            );
        }
        c.text(
            small.bold(),
            20.0,
            410.0,
            t.text_dim,
            "INPUT / OUTPUT WAVEFORM",
        );
        let wave = Rect::new(20.0, 428.0, 680.0, 113.0);
        c.fill_rrect(wave, 8.0, t.sunken_dark);
        c.push_clip(wave);
        c.line(
            wave.x,
            wave.cy(),
            wave.right(),
            wave.cy(),
            1.0,
            t.text_dim.with_alpha(65),
        );
        let inner = Rect::new(wave.x, wave.y + wave.h * 0.06, wave.w, wave.h * 0.88);
        for (ch, wave) in self.wave.iter().enumerate() {
            visualization::oscilloscope(
                c,
                inner,
                wave,
                if ch == 0 { t.text_dim } else { t.accent },
            );
        }
        c.pop_clip();
    }
}

impl Drop for View {
    fn drop(&mut self) {
        self.state.scope.readers.fetch_sub(1, Ordering::Relaxed);
    }
}

fn pixel_size(scale: f32) -> (u32, u32) {
    (
        (SIZE.0 as f32 * scale).round() as u32,
        (SIZE.1 as f32 * scale).round() as u32,
    )
}

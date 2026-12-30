// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::any::Any;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use nih_plug::prelude::*;
use plugkit::vals::Vals;
use theme::Palette;
use ui::{Canvas, Font, Rect};
use ui::visualization;

use crate::dsp::note_mask;
use crate::params::{GRAPH_HZ, NOTE_IDS, NOTES, TuneParams};
use crate::{NO_POSITION, Scope};

#[cfg(windows)]
mod win;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod unix;
#[cfg(feature = "linked")]
mod hosted;
#[cfg(feature = "linked")]
pub(crate) use hosted::factory;

const SIZE: (u32, u32) = (824, 596);
const GRAPH: Rect = Rect {
    x: 55.0,
    y: 159.0,
    w: 746.0,
    h: 216.0,
};
const SPAN: u32 = 150;
const SELECTORS: [(&str, &str); 6] = [
    ("key", "Key"),
    ("scale", "Scale"),
    ("input", "Input Type"),
    ("midi", "MIDI Target"),
    ("channel", "MIDI Channel"),
    ("port", "MIDI Port"),
];
const KNOBS: [(&str, &str); 10] = [
    ("speed", "Retune Speed"),
    ("humanize", "Humanize"),
    ("flex", "Flex-Tune"),
    ("formant", "Formant"),
    ("transpose", "Transpose"),
    ("tracking", "Tracking"),
    ("vibrato", "Natural Vibrato"),
    ("mix", "Mix"),
    ("reference", "Reference"),
    ("min-hz", "Minimum F0"),
];

pub struct TuneEditor {
    params: Arc<TuneParams>,
    scope: Arc<Scope>,
    scale: AtomicU32,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    slot: plugkit::gui::Slot,
}

impl TuneEditor {
    pub fn new(params: Arc<TuneParams>, scope: Arc<Scope>) -> Self {
        Self {
            params,
            scope,
            scale: AtomicU32::new(1.0f32.to_bits()),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            slot: Default::default(),
        }
    }
}

impl Editor for TuneEditor {
    fn spawn(
        &self,
        parent: ParentWindowHandle,
        context: Arc<dyn GuiContext>,
    ) -> Box<dyn Any + Send> {
        #[cfg(any(windows, target_os = "linux"))]
        let scale = f32::from_bits(self.scale.load(Ordering::Relaxed));
        let view = View::new(self.params.clone(), self.scope.clone(), Some(context));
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
    Graph { previous: (u32, f32), erase: bool },
}

struct View {
    params: Arc<TuneParams>,
    scope: Arc<Scope>,
    vals: Vals,
    fields: Vec<String>,
    drag: Option<Drag>,
    frozen: bool,
    start: u32,
    low: f32,
    levels: [f32; 2],
    cents: f32,
    graph_change: bool,
    last_stamp: (u32, u64, u64, usize),
    animating: bool,
}

impl View {
    fn new(
        params: Arc<TuneParams>,
        scope: Arc<Scope>,
        context: Option<Arc<dyn GuiContext>>,
    ) -> Self {
        let fields = params
            .param_map()
            .into_iter()
            .map(|(id, _, _)| id)
            .collect();
        let vals = Vals::new(&*params, Default::default(), context);
        Self {
            params,
            scope,
            vals,
            fields,
            drag: None,
            frozen: false,
            start: 0,
            low: 48.0,
            levels: [0.0; 2],
            cents: 0.0,
            graph_change: false,
            last_stamp: (0, 0, 0, 0),
            animating: false,
        }
    }

    fn take_graph_change(&mut self) -> bool {
        if self.drag.is_some() {
            return false;
        }
        std::mem::take(&mut self.graph_change)
    }

    fn in_rect(r: Rect, x: f32, y: f32) -> bool {
        x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
    }

    fn field(i: usize) -> Rect {
        Rect::new(23.0 + i as f32 * 131.0, 99.0, 123.0, 32.0)
    }
    fn knob(i: usize) -> Rect {
        Rect::new(23.0 + i as f32 * 78.0, 476.0, 76.0, 82.0)
    }
    fn graph_mode(&self) -> bool {
        self.vals.norm("graph-mode") >= 0.5
    }
    fn key_rect(semi: usize) -> (Rect, bool) {
        let position: f32 = [
            0.0, 0.72, 1.0, 1.72, 2.0, 3.0, 3.72, 4.0, 4.72, 5.0, 5.72, 6.0,
        ][semi];
        let black = position.fract() != 0.0;
        (
            Rect::new(
                23.0 + position * 111.5,
                406.0,
                if black { 63.0 } else { 109.5 },
                if black { 27.0 } else { 53.0 },
            ),
            black,
        )
    }

    fn command(&self, x: f32, y: f32) -> Option<usize> {
        if Self::in_rect(Self::correction_mode_button(), x, y) {
            return self
                .fields
                .iter()
                .position(|field| field == "correction-mode");
        }
        let id = KNOBS
            .iter()
            .enumerate()
            .find(|(i, _)| Self::in_rect(Self::knob(*i), x, y))?
            .1
            .0;
        self.fields.iter().position(|field| field == id)
    }

    fn correction_mode_button() -> Rect {
        Rect::new(208.0, 563.0, 161.0, 24.0)
    }

    fn graph_cell(&self, x: f32, y: f32, fine: bool) -> (u32, f32) {
        let bin = self.start
            + (((x - GRAPH.x) / GRAPH.w).clamp(0.0, 0.9999) * SPAN as f32).floor() as u32;
        let note = self.low + 24.0 * (1.0 - ((y - GRAPH.y) / GRAPH.h).clamp(0.0, 1.0));
        (bin, if fine { note } else { note.round() })
    }

    fn down(&mut self, x: f32, y: f32, right: bool, double: bool, fine: bool) {
        if Self::in_rect(Self::correction_mode_button(), x, y) && !right {
            self.vals
                .edit_plain("correction-mode", 1.0 - self.vals.plain("correction-mode"));
            return;
        }
        for (id, rect) in [
            ("auto", Rect::new(608.0, 18.0, 88.0, 30.0)),
            ("graph-mode", Rect::new(699.0, 18.0, 102.0, 30.0)),
            ("preserve", Rect::new(23.0, 563.0, 178.0, 24.0)),
        ] {
            if Self::in_rect(rect, x, y) && !right {
                self.vals.edit(
                    if id == "auto" { "graph-mode" } else { id },
                    if id == "auto" {
                        0.0
                    } else if id == "graph-mode" {
                        1.0
                    } else {
                        1.0 - self.vals.norm(id)
                    },
                );
                return;
            }
        }
        if (136.0..157.0).contains(&y) && self.graph_mode() && !right {
            if (636.0..720.0).contains(&x) {
                self.frozen = !self.frozen;
            }
            if (726.0..801.0).contains(&x) && double {
                self.params.graph.clear();
                self.graph_change = true;
            }
            return;
        }
        if self.graph_mode() && Self::in_rect(GRAPH, x, y) {
            self.frozen = true;
            let cell = self.graph_cell(x, y, fine);
            self.drag = Some(Drag::Graph {
                previous: cell,
                erase: right,
            });
            self.move_to(x, y, fine);
            return;
        }
        if right {
            return;
        }
        for (i, (id, _)) in SELECTORS.iter().enumerate() {
            if Self::in_rect(Self::field(i), x, y) {
                let top = self
                    .vals
                    .ptrs
                    .get(*id)
                    .map_or(0, |p| unsafe { p.preview_plain(1.0) } as i32);
                if i < 4 {
                    self.vals
                        .edit_plain(id, ((self.vals.plain(id) as i32 + 1) % (top + 1)) as f32);
                } else if double {
                    self.vals.edit(id, self.vals.default_norm(id));
                } else {
                    self.vals.begin(id);
                    self.drag = Some(Drag::Knob(id, y));
                }
                return;
            }
        }
        for black in [true, false] {
            for (n, id) in NOTE_IDS.iter().enumerate() {
                let (rect, is_black) = Self::key_rect(n);
                if black == is_black && Self::in_rect(rect, x, y) {
                    let enabled = self.mask() & (1 << n) != 0;
                    // A manually included note outside the selected scale becomes part of a Custom mask.
                    if !enabled
                        && note_mask(
                            self.vals.plain("key") as i32,
                            self.vals.plain("scale") as i32,
                            0xfff,
                        ) & (1 << n)
                            == 0
                    {
                        let mask = self.mask();
                        for (k, id) in NOTE_IDS.iter().enumerate() {
                            self.vals.edit(id, f32::from((mask & (1 << k) != 0) as u8));
                        }
                        self.vals.edit_plain("scale", 7.0);
                    }
                    self.vals.edit(id, if enabled { 0.0 } else { 1.0 });
                    return;
                }
            }
        }
        for (i, (id, _)) in KNOBS.iter().enumerate() {
            if Self::in_rect(Self::knob(i), x, y) {
                if double {
                    self.vals.edit(id, self.vals.default_norm(id));
                } else {
                    self.vals.begin(id);
                    self.drag = Some(Drag::Knob(id, y));
                }
                return;
            }
        }
    }

    fn move_to(&mut self, x: f32, y: f32, fine: bool) {
        match self.drag {
            Some(Drag::Knob(id, previous)) => {
                let step = if fine { 1200.0 } else { 220.0 };
                self.vals
                    .set(id, self.vals.norm(id) + (previous - y) / step);
                self.drag = Some(Drag::Knob(id, y));
            }
            Some(Drag::Graph { previous, erase }) => {
                let current = self.graph_cell(x, y, fine);
                let (first, last) = if previous.0 <= current.0 {
                    (previous, current)
                } else {
                    (current, previous)
                };
                for bin in first.0..=last.0 {
                    let t = (bin - first.0) as f32 / (last.0 - first.0).max(1) as f32;
                    let note = if first.0 == last.0 {
                        current.1
                    } else {
                        first.1 + t * (last.1 - first.1)
                    };
                    self.graph_change |= self.params.graph.edit(bin, (!erase).then_some(note));
                }
                self.drag = Some(Drag::Graph {
                    previous: current,
                    erase,
                });
            }
            None => {}
        }
    }

    fn up(&mut self) {
        if let Some(Drag::Knob(id, _)) = self.drag.take() {
            self.vals.end(id);
        }
    }

    fn wheel(&mut self, x: f32, y: f32, notches: f32, fine: bool) {
        if Self::in_rect(GRAPH, x, y) {
            self.frozen = true;
            if fine {
                self.low = (self.low + notches.round()).clamp(12.0, 96.0);
            } else {
                self.start = self
                    .start
                    .saturating_add_signed((notches * 15.0).round() as i32)
                    .min(1_000_000_000);
            }
        }
        for (i, (id, _)) in SELECTORS.iter().enumerate() {
            if Self::in_rect(Self::field(i), x, y) {
                self.vals
                    .edit_plain(id, self.vals.plain(id) + notches.signum());
            }
        }
        for (i, (id, _)) in KNOBS.iter().enumerate() {
            if Self::in_rect(Self::knob(i), x, y) {
                self.vals.edit(
                    id,
                    self.vals.norm(id) + notches * if fine { 0.001 } else { 0.0125 },
                );
            }
        }
    }

    fn mask(&self) -> u16 {
        let enabled = NOTE_IDS.iter().enumerate().fold(0, |b, (i, id)| {
            b | (u16::from(self.vals.norm(id) >= 0.5) << i)
        });
        note_mask(
            self.vals.plain("key") as i32,
            self.vals.plain("scale") as i32,
            enabled,
        )
    }

    fn note(note: f32) -> String {
        let n = note.round() as i32;
        if n <= 0 {
            return "–".into();
        }
        format!(
            "{}{}",
            NOTES[n.rem_euclid(12) as usize],
            n.div_euclid(12) - 1
        )
    }

    fn stamp(&self, theme: &Arc<Palette>) -> (u32, u64, u64, usize) {
        (
            self.scope.revision.load(Ordering::Relaxed),
            self.scope.levels.load(Ordering::Relaxed),
            self.fields.iter().fold(1469598103934665603, |sum, id| {
                (sum ^ u64::from(self.vals.actual(id).to_bits())).wrapping_mul(1099511628211)
            }),
            Arc::as_ptr(theme) as usize,
        )
    }

    fn paint(&mut self, c: &mut Canvas, t: &Palette) {
        self.vals.expire();
        let text = Font::new(12);
        let small = Font::new(10);
        let dark = t.window_body.mix(t.sunken_dark, 0.45);
        let well = t.sunken_dark;
        let ink = t.text;
        let dim = t.text_dim;
        let accent = t.accent;
        let original = t.cat_plugin_db;
        let target = t.pill;
        let position = self.scope.position.load(Ordering::Relaxed);
        let latest = (position != NO_POSITION)
            .then(|| self.scope.get(position))
            .flatten();
        let snapped = f32::from_bits(self.scope.target.load(Ordering::Relaxed));
        if !self.frozen && position != NO_POSITION {
            self.start = position.saturating_sub(SPAN - 5);
            if let Some((input, _)) = latest
                && (input < self.low + 2.0 || input > self.low + 22.0)
            {
                self.low = (input / 12.0).floor() * 12.0 - 12.0;
            }
        }
        c.clear(dark);
        c.text(Font::condensed(30, 0).bold(), 23.0, 13.0, ink, "HazeTune");
        let current = latest.unwrap_or((0.0, 0.0));
        c.text(
            Font::new(19).bold(),
            178.0,
            14.0,
            original,
            &Self::note(current.0),
        );
        c.text(
            Font::new(19).bold(),
            250.0,
            14.0,
            accent,
            &Self::note(current.1),
        );
        c.text(small, 178.0, 40.0, dim, "INPUT");
        c.text(small, 250.0, 40.0, dim, "OUTPUT");
        let cents = latest.map_or(0.0, |(input, _)| (input - snapped) * 100.0);
        self.animating = (cents - self.cents).abs() > 0.1;
        self.cents += (cents - self.cents) * 0.30;
        c.text(text, 326.0, 22.0, ink, &format!("{:+.0} cents", self.cents));
        c.fill_rrect(Rect::new(326.0, 42.0, 135.0, 3.0), 1.5, t.button_hi);
        c.fill_circle(
            393.5 + self.cents.clamp(-100.0, 100.0) * 0.67,
            43.5,
            3.3,
            target,
        );
        let confidence =
            f32::from_bits(self.scope.confidence.load(Ordering::Relaxed)).clamp(0.0, 1.0);
        c.text(
            small,
            326.0,
            52.0,
            dim,
            &format!("F0 confidence  {:.0}%", confidence * 100.0),
        );
        c.fill_rrect(Rect::new(326.0, 67.0, 135.0, 3.0), 1.5, t.button_hi);
        c.fill_rrect(Rect::new(326.0, 67.0, 135.0 * confidence, 3.0), 1.5, accent);

        let level = self.scope.levels.load(Ordering::Relaxed);
        for (i, (label, bits)) in [("IN", (level >> 32) as u32), ("OUT", level as u32)]
            .into_iter()
            .enumerate()
        {
            let db = 20.0 * f32::from_bits(bits).max(1e-6).log10();
            let value = (1.0 + db / 54.0).clamp(0.0, 1.0);
            self.animating |= (value - self.levels[i]).abs() > 0.004;
            self.levels[i] += (value - self.levels[i]) * 0.35;
            let y = 20.0 + i as f32 * 17.0;
            c.text(small, 482.0, y - 3.0, dim, label);
            c.fill_rrect(Rect::new(513.0, y, 69.0, 4.0), 2.0, well);
            c.fill_rrect(
                Rect::new(513.0, y, 69.0 * self.levels[i], 4.0),
                2.0,
                if db > -0.1 { t.record } else { accent },
            );
        }
        let graph_mode = self.graph_mode();
        for (label, rect, selected) in [
            ("Automatic", Rect::new(608.0, 18.0, 88.0, 30.0), !graph_mode),
            ("Graph", Rect::new(699.0, 18.0, 102.0, 30.0), graph_mode),
        ] {
            c.fill_rrect(
                rect,
                8.0,
                if selected {
                    t.accent_dim.mix(well, 0.3)
                } else {
                    well
                },
            );
            c.text_center(text.bold(), rect, if selected { ink } else { dim }, label);
        }
        for (i, (id, label)) in SELECTORS.iter().enumerate() {
            let r = Self::field(i);
            c.text(text, r.x + 2.0, r.y - 19.0, dim, label);
            c.fill_rrect(r, 7.0, well);
            c.text_mid(text.bold(), r.x + 9.0, r.cy(), ink, &self.vals.text(id));
            c.text_mid(
                small,
                r.x + r.w - 16.0,
                r.cy(),
                dim,
                if i < 4 { "›" } else { "↕" },
            );
        }

        c.fill_rrect(Rect::new(23.0, 154.0, 778.0, 230.0), 9.0, well);
        c.text(small, 23.0, 137.0, original, "Original");
        c.text(small, 77.0, 137.0, accent, "Corrected");
        if graph_mode {
            c.text(
                small,
                143.0,
                137.0,
                target,
                "Draw target · Right-drag erases · Wheel pans · Shift fine",
            );
            c.text(
                small.bold(),
                648.0,
                137.0,
                ink,
                if self.frozen { "Resume" } else { "Freeze" },
            );
            c.text(small, 735.0, 137.0, dim, "Clear (2×)");
        }
        let y_of = |n: f32| GRAPH.y + GRAPH.h * (1.0 - (n - self.low) / 24.0);
        let x_of = |bin: u32| GRAPH.x + GRAPH.w * (bin - self.start) as f32 / SPAN as f32;
        for i in 0..=24 {
            let y = y_of(self.low + i as f32);
            let octave = (self.low as i32 + i) % 12 == 0;
            c.line(
                GRAPH.x,
                y,
                GRAPH.x + GRAPH.w,
                y,
                1.0,
                t.text_dim.with_alpha(if octave { 80 } else { 29 }),
            );
            if octave {
                c.text(small, 31.0, y - 6.0, dim, &Self::note(self.low + i as f32));
            }
        }
        for bin in self.start..self.start + SPAN {
            if bin % (GRAPH_HZ / 2) == 0 {
                let x = x_of(bin);
                c.line(
                    x,
                    GRAPH.y,
                    x,
                    GRAPH.y + GRAPH.h,
                    1.0,
                    t.text_dim.with_alpha(42),
                );
                c.text(
                    small,
                    x + 3.0,
                    385.0,
                    dim,
                    &format!("{:.1}s", bin as f32 / GRAPH_HZ as f32),
                );
            }
        }
        c.push_clip(GRAPH);
        let pitches: [Option<(f32, f32)>; SPAN as usize] =
            std::array::from_fn(|i| self.scope.get(self.start + i as u32));
        let series = Rect::new(
            GRAPH.x,
            GRAPH.y,
            GRAPH.w * (SPAN - 1) as f32 / SPAN as f32,
            GRAPH.h,
        );
        let low = self.low;
        visualization::plot_series(c, series, SPAN as usize, 1.2, original, |i| {
            pitches[i].map(|(input, _)| (input - low) / 24.0)
        });
        visualization::plot_series(c, series, SPAN as usize, 2.0, accent, |i| {
            pitches[i].map(|(_, output)| (output - low) / 24.0)
        });
        if graph_mode {
            for bin in self.start..self.start + SPAN {
                if let Some(note) = self.params.graph.pitch(bin) {
                    let x = x_of(bin);
                    c.line(
                        x,
                        y_of(note),
                        x + GRAPH.w / SPAN as f32,
                        y_of(note),
                        2.5,
                        target,
                    );
                }
            }
        }
        c.pop_clip();
        let mask = self.mask();
        for black in [false, true] {
            for (i, name) in NOTES.iter().enumerate() {
                let (r, is_black) = Self::key_rect(i);
                if black != is_black {
                    continue;
                }
                let on = mask & (1 << i) != 0;
                let active =
                    latest.is_some() && (current.1.round() as i32).rem_euclid(12) == i as i32;
                let base = if black { t.sunken_dark } else { t.button_hi };
                let fill = if active {
                    accent
                } else if on {
                    base.mix(t.accent_dim, 0.65)
                } else {
                    base
                };
                c.fill_rrect(r, 5.0, fill);
                c.text_center(
                    small.bold(),
                    Rect::new(r.x, r.y + r.h - 19.0, r.w, 16.0),
                    if active {
                        well
                    } else if on {
                        ink
                    } else {
                        dim
                    },
                    name,
                );
            }
        }

        for (i, (id, label)) in KNOBS.iter().enumerate() {
            let r = Self::knob(i);
            let value = self.vals.norm(id);
            ui::kit::eq::arc_knob(
                c,
                r.cx(),
                r.y + 23.0,
                16.0,
                value,
                accent,
                ui::kit::State::default(),
            );
            c.text_center(
                small.bold(),
                Rect::new(r.x, r.y + 44.0, r.w, 15.0),
                ink,
                label,
            );
            c.text_center(
                small,
                Rect::new(r.x, r.y + 60.0, r.w, 15.0),
                dim,
                &self.vals.text(id),
            );
        }
        let preserve = self.vals.norm("preserve") >= 0.5;
        c.fill_circle(30.0, 575.0, 3.0, if preserve { accent } else { dim });
        c.text_mid(text, 40.0, 575.0, ink, "Preserve Formants");
        let mode = Self::correction_mode_button();
        c.fill_rrect(
            mode,
            6.0,
            if self.vals.plain("correction-mode") > 0.0 {
                t.accent_dim
            } else {
                well
            },
        );
        c.text_center(text.bold(), mode, ink, &self.vals.text("correction-mode"));
        c.text_right(
            small,
            800.0,
            568.0,
            dim,
            "Shift-drag for fine control · Double-click to reset",
        );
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
    use crate::dsp::Pitch;

    #[test]
    fn editor_draws_contours_and_writes_graph_targets_and_notes() {
        let params = Arc::<TuneParams>::default();
        let scope = Arc::<Scope>::default();
        for bin in 0..SPAN * 2 {
            let input = 59.6 + ((bin as f32) / 11.0).sin() * 0.46 + (bin / 34 % 4) as f32 * 2.1;
            scope.push(
                bin,
                Pitch {
                    input,
                    output: input.round(),
                    target: input.round(),
                    confidence: 0.98,
                },
            );
        }
        scope.levels.store(
            (u64::from(0.35f32.to_bits()) << 32) | u64::from(0.49f32.to_bits()),
            Ordering::Relaxed,
        );
        let mut view = View::new(params.clone(), scope, None);
        let mut canvas = Canvas::new(SIZE.0, SIZE.1, 1.0).unwrap();
        let palette = theme::current();
        view.down(718.0, 26.0, false, false, false);
        view.paint(&mut canvas, &palette);
        assert!(view.graph_mode());
        let a = (GRAPH.x + 100.0, GRAPH.y + 70.0);
        let b = (GRAPH.x + 165.0, GRAPH.y + 65.0);
        view.down(a.0, a.1, false, false, false);
        view.move_to(b.0, b.1, true);
        view.up();
        assert!(view.take_graph_change());
        assert!(
            params
                .graph
                .pitch(view.graph_cell(b.0, b.1, true).0)
                .is_some()
        );
        view.down(b.0, b.1, true, false, false);
        view.up();
        assert!(
            params
                .graph
                .pitch(view.graph_cell(b.0, b.1, true).0)
                .is_none()
        );

        let (key, _) = View::key_rect(1);
        view.down(key.cx(), key.cy(), false, false, false);
        assert_eq!(view.mask() & (1 << 1), 0);
        let knob = View::knob(0);
        let before = view.vals.norm("speed");
        view.down(knob.cx(), knob.cy(), false, false, false);
        view.move_to(knob.cx(), knob.cy() + 12.0, true);
        view.up();
        assert!((view.vals.norm("speed") - before + 0.01).abs() < 0.001);

        view.paint(&mut canvas, &palette);
        if let Some(path) = std::env::var_os("HAZE_TUNE_EDITOR_SNAPSHOT") {
            canvas.pixmap.save_png(path).unwrap();
        }
    }
}

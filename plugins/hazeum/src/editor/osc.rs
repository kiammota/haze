// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Oscillator and filter panels. Controls use the same parameter IDs as the host.

use plugkit::vals::Vals;
use theme::Palette;
use ui::{Canvas, Font, Rect};
use ui::visualization;

use super::{Control, ControlKind};
use crate::filter::{magnitude, Mode};

const TABLES: &[&str] = &["Legacy", "Table 1", "Table 2", "Table 3"];
const FILTER_MODES: &[&str] = crate::filter::MODE_NAMES;
const FILTER_ROUTING: &[&str] = &["Serial", "Parallel"];
const SOURCE_ROUTING: &[&str] = &["Filter 1", "Filter 2", "Direct", "Both"];

#[derive(Clone, Copy)]
enum Widget {
    Knob,
    Toggle,
    Choice(&'static [&'static str]),
}

#[derive(Clone, Copy)]
struct Spec {
    id: &'static str,
    label: &'static str,
    widget: Widget,
}

const fn knob(id: &'static str, label: &'static str) -> Spec {
    Spec {
        id,
        label,
        widget: Widget::Knob,
    }
}

const fn toggle(id: &'static str, label: &'static str) -> Spec {
    Spec {
        id,
        label,
        widget: Widget::Toggle,
    }
}

const fn choice(id: &'static str, label: &'static str, values: &'static [&'static str]) -> Spec {
    Spec {
        id,
        label,
        widget: Widget::Choice(values),
    }
}

impl Spec {
    fn control(self, rect: Rect) -> Control {
        let kind = match self.widget {
            Widget::Knob => ControlKind::Knob,
            Widget::Toggle => ControlKind::Toggle,
            Widget::Choice(labels) => ControlKind::Choice(labels),
        };
        Control {
            id: self.id,
            label: self.label,
            rect,
            kind,
        }
    }
}

// The legacy A parameters remain in use for existing projects and automation.
const OSC_A: &[Spec] = &[
    toggle("oa_on", "Enabled"),
    choice("oa_table", "Wavetable", TABLES),
    knob("position", "Frame position"),
    knob("oa_rand", "Random phase"),
    knob("oa_oct", "Octave"),
    knob("oa_semi", "Semitone"),
    knob("oa_fine", "Fine tune"),
    knob("phase", "Start phase"),
    knob("voices", "Unison"),
    knob("detune", "Detune"),
    knob("spread", "Stereo spread"),
    knob("oa_blend", "Unison blend"),
    knob("oa_lvl", "Level"),
    knob("oa_pan", "Pan"),
];

const OSC_B: &[Spec] = &[
    toggle("ob_on", "Enabled"),
    toggle("ob_follow-table", "Follow A table"),
    choice("ob_table", "Wavetable", TABLES),
    toggle("ob_follow", "Follow A"),
    knob("ob_pos", "Frame position"),
    knob("ob_rand", "Random phase"),
    knob("ob_oct", "Octave"),
    knob("ob_semi", "Semitone"),
    knob("ob_fine", "Fine tune"),
    knob("ob_ph", "Start phase"),
    knob("ob_uni", "Unison"),
    knob("ob_det", "Detune"),
    knob("ob_spr", "Stereo spread"),
    knob("ob_blend", "Unison blend"),
    knob("ob_lvl", "Level"),
    knob("ob_pan", "Pan"),
];

const OSC_C: &[Spec] = &[
    toggle("oc_on", "Enabled"),
    toggle("oc_follow-table", "Follow A table"),
    choice("oc_table", "Wavetable", TABLES),
    toggle("oc_follow", "Follow A"),
    knob("oc_pos", "Frame position"),
    knob("oc_rand", "Random phase"),
    knob("oc_oct", "Octave"),
    knob("oc_semi", "Semitone"),
    knob("oc_fine", "Fine tune"),
    knob("oc_ph", "Start phase"),
    knob("oc_uni", "Unison"),
    knob("oc_det", "Detune"),
    knob("oc_spr", "Stereo spread"),
    knob("oc_blend", "Unison blend"),
    knob("oc_lvl", "Level"),
    knob("oc_pan", "Pan"),
];

const FILTER_1: &[Spec] = &[
    choice("filter-mode", "Mode", FILTER_MODES),
    knob("cutoff", "Cutoff"),
    knob("resonance", "Resonance"),
];

const FILTER_2: &[Spec] = &[
    choice("f2_mode", "Mode", FILTER_MODES),
    knob("f2_cutoff", "Cutoff"),
    knob("f2_resonance", "Resonance"),
];

const ROUTING: &[Spec] = &[
    choice("routing_mode", "Filter chain", FILTER_ROUTING),
    choice("routing_oa", "Oscillator A", SOURCE_ROUTING),
    choice("routing_ob", "Oscillator B", SOURCE_ROUTING),
    choice("routing_oc", "Oscillator C", SOURCE_ROUTING),
    choice("routing_sub", "Sub", SOURCE_ROUTING),
    choice("routing_noise", "Noise", SOURCE_ROUTING),
];

/// Selection state is local to the editor and never changes a host parameter.
#[derive(Default)]
pub(super) struct OscUi {
    selected: usize,
}

impl OscUi {
    pub(super) fn select(&mut self, index: usize) {
        self.selected = index.min(2);
    }

    #[cfg(test)]
    pub(super) fn index(&self) -> usize {
        self.selected
    }

    fn specs(&self) -> &'static [Spec] {
        match self.selected {
            1 => OSC_B,
            2 => OSC_C,
            _ => OSC_A,
        }
    }

    pub(super) fn follows_a(&self, vals: &Vals) -> bool {
        match self.selected {
            1 => vals.plain("ob_follow") >= 0.5,
            2 => vals.plain("oc_follow") >= 0.5,
            _ => false,
        }
    }

    pub(super) fn follows_table_a(&self, vals: &Vals) -> bool {
        match self.selected {
            1 => vals.plain("ob_follow-table") >= 0.5,
            2 => vals.plain("oc_follow-table") >= 0.5,
            _ => false,
        }
    }

    /// The waveform editor reads the position used by the selected oscillator.
    pub(super) fn position_id(&self, vals: &Vals) -> &'static str {
        if self.follows_a(vals) {
            return "position";
        }
        match self.selected {
            1 => "ob_pos",
            2 => "oc_pos",
            _ => "position",
        }
    }

    /// Each oscillator can select any of the four shared wavetable slots.
    pub(super) fn table_slot(&self, vals: &Vals) -> usize {
        let id = match (self.selected, self.follows_table_a(vals)) {
            (_, true) => "oa_table",
            (1, false) => "ob_table",
            (2, false) => "oc_table",
            _ => "oa_table",
        };
        (vals.plain(id) as usize).min(3)
    }

    #[cfg(test)]
    pub(super) fn all_ids() -> Vec<&'static str> {
        OSC_A
            .iter()
            .chain(OSC_B)
            .chain(OSC_C)
            .map(|spec| spec.id)
            .collect()
    }

    fn tab(bounds: Rect, index: usize) -> Rect {
        let w = bounds.w / 3.0;
        Rect::new(bounds.x + index as f32 * w, bounds.y, w - 5.0, 30.0)
    }

    /// The waveform view owns the entire area returned here.
    pub(super) fn wave_bounds(&self, bounds: Rect) -> Rect {
        Rect::new(bounds.x, bounds.y + 38.0, bounds.w, 240.0)
    }

    pub(super) fn click(&mut self, x: f32, y: f32, bounds: Rect) -> bool {
        for i in 0..3 {
            if Self::tab(bounds, i).contains(x, y) {
                self.selected = i;
                return true;
            }
        }
        false
    }

    pub(super) fn controls(&self, bounds: Rect, vals: &Vals) -> Vec<Control> {
        let specs: Vec<Spec> = self
            .specs()
            .iter()
            .copied()
            .filter(|spec| {
                !(self.follows_a(vals) && matches!(spec.id, "ob_pos" | "oc_pos"))
                    && !(self.follows_table_a(vals) && matches!(spec.id, "ob_table" | "oc_table"))
            })
            .collect();
        let cols = specs.len().div_ceil(2).max(1);
        let pad = 6.0;
        let inner_x = bounds.x + pad;
        let inner_w = bounds.w - pad * 2.0;
        let top = bounds.y + 314.0;
        let inner_h = (bounds.bottom() - top - pad).max(40.0);
        let w = inner_w / cols as f32;
        let h = inner_h / 2.0;
        specs
            .into_iter()
            .enumerate()
            .map(|(i, spec)| {
                let rect = Rect::new(
                    inner_x + (i % cols) as f32 * w + 2.0,
                    top + (i / cols) as f32 * h + 2.0,
                    w - 4.0,
                    h - 4.0,
                );
                spec.control(rect)
            })
            .collect()
    }

    /// Draws the tabs and section heading. The waveform and controls are painted separately.
    pub(super) fn paint(&self, c: &mut Canvas, t: &Palette, vals: &Vals, bounds: Rect) {
        let font = Font::new(11).bold();
        for (i, name) in ["OSCILLATOR A", "OSCILLATOR B", "OSCILLATOR C"]
            .iter()
            .enumerate()
        {
            let r = Self::tab(bounds, i);
            let active = i == self.selected;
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
            c.text_center(font, r, if active { t.text } else { t.text_dim }, name);
        }
        let panel = Rect::new(
            bounds.x,
            bounds.y + 286.0,
            bounds.w,
            bounds.bottom() - (bounds.y + 286.0),
        );
        c.fill_rrect(panel, 2.0, t.sunken_dark.mix(t.window_body, 0.42));
        c.fill_rect(
            Rect::new(panel.x + 1.0, panel.y + 1.0, panel.w - 2.0, 24.0),
            t.sunken_dark.mix(t.window_body, 0.22),
        );
        c.fill_rect(Rect::new(panel.x + 1.0, panel.y + 1.0, 3.0, 24.0), t.accent);
        c.line(
            panel.x + 1.0,
            panel.y + 25.0,
            panel.right() - 1.0,
            panel.y + 25.0,
            1.0,
            t.text.with_alpha(26),
        );
        c.stroke_rrect(panel, 2.0, 1.0, t.text.with_alpha(34));
        c.text(
            Font::new(10).bold(),
            panel.x + 10.0,
            panel.y + 7.0,
            t.text,
            "OSCILLATOR CONTROLS",
        );
        if self.follows_a(vals) || self.follows_table_a(vals) {
            let note = match (self.follows_a(vals), self.follows_table_a(vals)) {
                (true, true) => "Table & position follow A",
                (true, false) => "Frame position follows A",
                (false, true) => "Wavetable follows A",
                (false, false) => unreachable!(),
            };
            c.text(
                Font::new(10),
                panel.x + 184.0,
                panel.y + 7.0,
                t.accent,
                note,
            );
        }
    }
}

/// Both filter responses and every source's destination remain visible together.
#[derive(Default)]
pub(super) struct FilterUi;

impl FilterUi {
    #[cfg(test)]
    pub(super) fn all_ids() -> Vec<&'static str> {
        FILTER_1
            .iter()
            .chain(FILTER_2)
            .chain(ROUTING)
            .map(|spec| spec.id)
            .collect()
    }

    fn panel(bounds: Rect, index: usize) -> Rect {
        let w = (bounds.w - 8.0) / 2.0;
        Rect::new(bounds.x + index as f32 * (w + 8.0), bounds.y, w, 286.0)
    }

    fn graph(panel: Rect) -> Rect {
        Rect::new(panel.x + 10.0, panel.y + 39.0, panel.w - 20.0, 112.0)
    }

    pub(super) fn controls(&self, bounds: Rect, _vals: &Vals) -> Vec<Control> {
        let mut controls = Vec::with_capacity(12);
        for (i, specs) in [FILTER_1, FILTER_2].into_iter().enumerate() {
            let panel = Self::panel(bounds, i);
            let w = (panel.w - 12.0) / 3.0;
            for (j, spec) in specs.iter().copied().enumerate() {
                let r = Rect::new(
                    panel.x + 6.0 + j as f32 * w,
                    panel.y + 163.0,
                    w - 2.0,
                    110.0,
                );
                controls.push(spec.control(r));
            }
        }
        let w = bounds.w / 3.0;
        let top = bounds.y + 330.0;
        let h = (bounds.bottom() - top) / 2.0;
        for (i, spec) in ROUTING.iter().copied().enumerate() {
            let r = Rect::new(
                bounds.x + (i % 3) as f32 * w + 2.0,
                top + (i / 3) as f32 * h + 2.0,
                w - 4.0,
                h - 4.0,
            );
            controls.push(spec.control(r));
        }
        controls
    }

    pub(super) fn paint(&self, c: &mut Canvas, t: &Palette, vals: &Vals, bounds: Rect, rate: f64) {
        let rate = if rate.is_finite() && rate >= 8000.0 {
            rate
        } else {
            48000.0
        };
        for (i, (mode_id, cutoff_id, q_id)) in [
            ("filter-mode", "cutoff", "resonance"),
            ("f2_mode", "f2_cutoff", "f2_resonance"),
        ]
        .into_iter()
        .enumerate()
        {
            let panel = Self::panel(bounds, i);
            c.fill_rrect(panel, 8.0, t.window_body);
            c.text(
                Font::new(13).bold(),
                panel.x + 10.0,
                panel.y + 10.0,
                t.text,
                if i == 0 { "Filter 1" } else { "Filter 2" },
            );
            let graph = Self::graph(panel);
            c.fill_rrect(graph, 5.0, t.sunken_dark);
            let plot = graph.inset(7.0);
            for k in 1..4 {
                let y = plot.y + plot.h * k as f32 / 4.0;
                c.line(plot.x, y, plot.right(), y, 1.0, t.text_dim.with_alpha(40));
            }
            for k in 1..5 {
                let x = plot.x + plot.w * k as f32 / 5.0;
                c.line(x, plot.y, x, plot.bottom(), 1.0, t.text_dim.with_alpha(35));
            }
            let mode = Mode::from_index(vals.plain(mode_id) as i32);
            let cutoff = vals.plain(cutoff_id);
            let q = vals.plain(q_id);
            let high = (rate * 0.45).clamp(21.0, 20000.0);
            visualization::plot_curve(c, plot, 129, 1.6, t.accent, |p| {
                let hz = 20.0 * (high / 20.0).powf(f64::from(p));
                let db = 20.0 * magnitude(mode, cutoff, q, rate, hz).max(1e-9).log10();
                ((db.clamp(-48.0, 30.0) + 48.0) / 78.0) as f32
            });
        }
        c.text(
            Font::new(12).bold(),
            bounds.x + 2.0,
            bounds.y + 300.0,
            t.text_dim,
            "SIGNAL ROUTING",
        );
        c.text(
            Font::new(10),
            bounds.x + 2.0,
            bounds.y + 316.0,
            t.text_dim,
            "Both sends to both filters in the selected chain mode",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::WaveParams;

    fn bounds() -> Rect {
        Rect::new(18.0, 58.0, 624.0, 620.0)
    }

    #[test]
    fn tabs_select_independent_controls_and_follow_position() {
        let params = WaveParams::default();
        let mut vals = Vals::new(&params, params.live.clone(), None);
        let mut ui = OscUi::default();
        assert!(ui.click(bounds().x + bounds().w * 0.5, bounds().y + 15.0, bounds()));
        assert_eq!(ui.index(), 1);
        assert!(ui.follows_a(&vals));
        assert_eq!(ui.position_id(&vals), "position");
        assert!(
            !ui.controls(bounds(), &vals)
                .iter()
                .any(|c| c.id == "ob_pos")
        );
        vals.edit_plain("ob_follow", 0.0);
        assert_eq!(ui.position_id(&vals), "ob_pos");
        assert!(
            ui.controls(bounds(), &vals)
                .iter()
                .any(|c| c.id == "ob_pos")
        );
        assert!(ui.click(bounds().right() - 15.0, bounds().y + 15.0, bounds()));
        assert_eq!(ui.index(), 2);
        assert!(ui.controls(bounds(), &vals).iter().any(|c| c.id == "oc_on"));
        vals.edit_plain("oa_table", 2.0);
        vals.edit_plain("oc_table", 3.0);
        assert_eq!(ui.table_slot(&vals), 2);
        assert!(
            !ui.controls(bounds(), &vals)
                .iter()
                .any(|c| c.id == "oc_table")
        );
        vals.edit_plain("oc_follow-table", 0.0);
        assert_eq!(ui.table_slot(&vals), 3);
        assert!(
            ui.controls(bounds(), &vals)
                .iter()
                .any(|c| c.id == "oc_table")
        );
    }

    #[test]
    fn all_panel_ids_are_host_parameters_and_layouts_fit() {
        let params = WaveParams::default();
        let vals = Vals::new(&params, params.live.clone(), None);
        let ids = OscUi::all_ids().into_iter().chain(FilterUi::all_ids());
        for id in ids {
            assert!(vals.ptrs.contains_key(id), "missing host parameter {id}");
        }
        let b = bounds();
        let mut osc = OscUi::default();
        for i in 0..3 {
            assert!(osc.click(b.x + (i as f32 + 0.5) * b.w / 3.0, b.y + 15.0, b));
            for c in osc.controls(b, &vals) {
                assert!(c.rect.x >= b.x && c.rect.right() <= b.right());
                assert!(c.rect.y >= osc.wave_bounds(b).bottom() && c.rect.bottom() <= b.bottom());
            }
        }
        for c in FilterUi.controls(b, &vals) {
            assert!(c.rect.x >= b.x && c.rect.right() <= b.right());
            assert!(c.rect.y >= b.y && c.rect.bottom() <= b.bottom());
        }
    }

    #[test]
    fn routing_and_filter_controls_edit_audio_parameters() {
        let params = WaveParams::default();
        let mut vals = Vals::new(&params, params.live.clone(), None);
        vals.edit_plain("f2_cutoff", 800.0);
        vals.edit_plain("routing_oa", 2.0);
        assert!((vals.plain("f2_cutoff") - 800.0).abs() < 0.01);
        assert_eq!(vals.plain("routing_oa"), 2.0);
    }

    #[test]
    fn choices_match_the_host_parameter_ranges() {
        let params = WaveParams::default();
        let mut vals = Vals::new(&params, params.live.clone(), None);
        for spec in OSC_A
            .iter()
            .chain(OSC_B)
            .chain(OSC_C)
            .chain(FILTER_1)
            .chain(FILTER_2)
            .chain(ROUTING)
        {
            let Widget::Choice(labels) = spec.widget else {
                continue;
            };
            for i in 0..labels.len() {
                vals.edit_plain(spec.id, i as f32);
                assert_eq!(vals.plain(spec.id), i as f32, "{}", spec.id);
            }
        }
    }
}

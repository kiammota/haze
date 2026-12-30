// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Compact overview of the instrument. Every control edits a host parameter;
//! larger editors remain available from each panel's heading.

use dsp::wavetable::Wavetable;
use plugkit::vals::Vals;
use theme::Palette;
use ui::{visualization, Canvas, Font, Rect};

use super::{Control, ControlKind, Page};
use crate::{effects, filter, matrix, shapes::ShapeBank, table::TableSnapshot};

const OSC_X: [f32; 3] = [18.0, 278.0, 538.0];
const FILTER: Rect = Rect::new(798.0, 94.0, 264.0, 287.0);
const ENV: Rect = Rect::new(18.0, 389.0, 337.0, 207.0);
const LFO: Rect = Rect::new(363.0, 389.0, 337.0, 207.0);
const FX: Rect = Rect::new(708.0, 389.0, 354.0, 207.0);
const MACROS: Rect = Rect::new(18.0, 604.0, 516.0, 74.0);
const VOICE: Rect = Rect::new(542.0, 604.0, 520.0, 74.0);
const TABLES: &[&str] = &["Legacy", "Table 1", "Table 2", "Table 3"];
const FILTER_MODES: &[&str] = crate::filter::MODE_NAMES;
const WAVES: &[&str] = &["Sine", "Triangle", "Ramp", "Square"];

#[derive(Clone, Copy)]
struct Osc {
    on: &'static str,
    table: &'static str,
    position: &'static str,
    random: &'static str,
    octave: &'static str,
    semitone: &'static str,
    fine: &'static str,
    phase: &'static str,
    unison: &'static str,
    detune: &'static str,
    spread: &'static str,
    blend: &'static str,
    level: &'static str,
    pan: &'static str,
    follow: Option<&'static str>,
    follow_table: Option<&'static str>,
}

const OSC: [Osc; 3] = [
    Osc {
        on: "oa_on",
        table: "oa_table",
        position: "position",
        random: "oa_rand",
        octave: "oa_oct",
        semitone: "oa_semi",
        fine: "oa_fine",
        phase: "phase",
        unison: "voices",
        detune: "detune",
        spread: "spread",
        blend: "oa_blend",
        level: "oa_lvl",
        pan: "oa_pan",
        follow: None,
        follow_table: None,
    },
    Osc {
        on: "ob_on",
        table: "ob_table",
        position: "ob_pos",
        random: "ob_rand",
        octave: "ob_oct",
        semitone: "ob_semi",
        fine: "ob_fine",
        phase: "ob_ph",
        unison: "ob_uni",
        detune: "ob_det",
        spread: "ob_spr",
        blend: "ob_blend",
        level: "ob_lvl",
        pan: "ob_pan",
        follow: Some("ob_follow"),
        follow_table: Some("ob_follow-table"),
    },
    Osc {
        on: "oc_on",
        table: "oc_table",
        position: "oc_pos",
        random: "oc_rand",
        octave: "oc_oct",
        semitone: "oc_semi",
        fine: "oc_fine",
        phase: "oc_ph",
        unison: "oc_uni",
        detune: "oc_det",
        spread: "oc_spr",
        blend: "oc_blend",
        level: "oc_lvl",
        pan: "oc_pan",
        follow: Some("oc_follow"),
        follow_table: Some("oc_follow-table"),
    },
];

#[derive(Default)]
pub(super) struct State {
    env: usize,
    lfo: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Osc(usize),
    Page(Page),
    Envelope,
    Lfo(usize),
    Select,
}

fn panel(x: f32) -> Rect {
    Rect::new(x, 94.0, 254.0, 287.0)
}
fn ctrl(id: &'static str, label: &'static str, rect: Rect, kind: ControlKind) -> Control {
    Control {
        id,
        label,
        rect,
        kind,
    }
}
fn grid(b: Rect, index: usize, cols: usize, height: f32) -> Rect {
    let w = b.w / cols as f32;
    Rect::new(
        b.x + (index % cols) as f32 * w + 1.0,
        b.y + (index / cols) as f32 * height + 1.0,
        w - 2.0,
        height - 2.0,
    )
}
fn osc_fields(osc: Osc, vals: &Vals) -> Vec<(&'static str, &'static str, ControlKind)> {
    use ControlKind::{Knob, Toggle};
    let mut fields = vec![
        (osc.position, "Frame", Knob),
        (osc.random, "Random", Knob),
        (osc.octave, "Octave", Knob),
        (osc.semitone, "Semi", Knob),
        (osc.fine, "Fine", Knob),
        (osc.phase, "Phase", Knob),
        (osc.unison, "Unison", Knob),
        (osc.detune, "Detune", Knob),
        (osc.spread, "Spread", Knob),
        (osc.blend, "Blend", Knob),
        (osc.level, "Level", Knob),
        (osc.pan, "Pan", Knob),
    ];
    // Show a link switch for shared parameters. Followed values are not editable.
    if let Some(follow) = osc.follow {
        if vals.plain(follow) >= 0.5 {
            fields[0] = (follow, "Follow A", Toggle);
        } else {
            fields.push((follow, "Follow A", Toggle));
        }
    }
    if let Some(follow) = osc.follow_table {
        fields.push((follow, "A table", Toggle));
    }
    fields
}

impl State {
    pub(super) fn controls(&self, vals: &Vals) -> Vec<Control> {
        use ControlKind::{Choice, Knob, Toggle};
        let mut out = Vec::with_capacity(85);
        for (i, osc) in OSC.into_iter().enumerate() {
            let b = panel(OSC_X[i]);
            out.push(ctrl(
                osc.on,
                "On",
                Rect::new(b.right() - 43.0, b.y + 3.0, 39.0, 22.0),
                Toggle,
            ));
            if !osc.follow_table.is_some_and(|id| vals.plain(id) >= 0.5) {
                out.push(ctrl(
                    osc.table,
                    "Table",
                    Rect::new(b.right() - 127.0, b.y + 3.0, 80.0, 22.0),
                    Choice(TABLES),
                ));
            }
            let area = Rect::new(b.x + 4.0, b.y + 102.0, b.w - 8.0, 0.0);
            for (j, (id, label, kind)) in osc_fields(osc, vals).into_iter().enumerate() {
                out.push(ctrl(id, label, grid(area, j, 5, 60.0), kind));
            }
        }
        for (i, (mode, cutoff, q)) in [
            ("filter-mode", "cutoff", "resonance"),
            ("f2_mode", "f2_cutoff", "f2_resonance"),
        ]
        .into_iter()
        .enumerate()
        {
            let area = Rect::new(
                FILTER.x + 5.0,
                FILTER.y + 74.0 + i as f32 * 119.0,
                FILTER.w - 10.0,
                0.0,
            );
            for (j, (id, label, kind)) in [
                (mode, "Mode", Choice(FILTER_MODES)),
                (cutoff, "Cutoff", Knob),
                (q, "Resonance", Knob),
            ]
            .into_iter()
            .enumerate()
            {
                out.push(ctrl(id, label, grid(area, j, 3, 54.0), kind));
            }
        }
        out.push(ctrl(
            "routing_mode",
            "Routing",
            Rect::new(FILTER.x + 6.0, 353.0, FILTER.w - 12.0, 23.0),
            Choice(&["Serial", "Parallel"]),
        ));
        let env_area = Rect::new(ENV.x + 4.0, 500.0, ENV.w - 8.0, 0.0);
        for (i, (&id, label)) in super::mod_page::ENVELOPES[self.env][..4]
            .iter()
            .zip(["Attack", "Decay", "Sustain", "Release"])
            .enumerate()
        {
            out.push(ctrl(id, label, grid(env_area, i, 4, 92.0), Knob));
        }
        let lfo_area = Rect::new(LFO.x + 4.0, 500.0, LFO.w - 8.0, 0.0);
        let ids = super::mod_page::LFOS[self.lfo];
        let sync = vals.plain(ids[3]) >= 0.5;
        let custom = vals.plain(ids[6]) >= 0.5;
        let fields = [
            if custom {
                (ids[6], "Custom", Toggle)
            } else {
                (ids[0], "Shape", Choice(WAVES))
            },
            if sync {
                (ids[4], "Division", Choice(crate::params::DIVISIONS))
            } else {
                (ids[1], "Rate", Knob)
            },
            (ids[2], "Depth", Knob),
            (ids[3], "Sync", Toggle),
        ];
        for (i, (id, label, kind)) in fields.into_iter().enumerate() {
            out.push(ctrl(id, label, grid(lfo_area, i, 4, 92.0), kind));
        }
        let order = effects::order_from_index(vals.plain("fx_order") as i32);
        let fx_area = Rect::new(FX.x + 4.0, 420.0, FX.w - 8.0, 0.0);
        for (i, kind) in order.into_iter().enumerate() {
            let (id, _, _) = super::fx_page::knobs(kind)[0];
            out.push(ctrl(
                id,
                super::fx_page::name(kind),
                grid(fx_area, i, 4, 85.0),
                Knob,
            ));
        }
        let macro_area = Rect::new(MACROS.x + 4.0, 624.0, MACROS.w - 8.0, 0.0);
        for (i, id) in ["macro1", "macro2", "macro3", "macro4"]
            .into_iter()
            .enumerate()
        {
            out.push(ctrl(
                id,
                ["Macro 1", "Macro 2", "Macro 3", "Macro 4"][i],
                grid(macro_area, i, 4, 53.0),
                Knob,
            ));
        }
        let voice_area = Rect::new(VOICE.x + 4.0, 624.0, VOICE.w - 8.0, 0.0);
        for (i, (id, label, kind)) in [
            ("voice-mode", "Voice", Choice(&["Poly", "Mono", "Legato"])),
            ("glide", "Glide", Knob),
            ("level", "Output", Knob),
            ("oversampling", "Quality", Choice(&["1×", "2×", "4×"])),
        ]
        .into_iter()
        .enumerate()
        {
            out.push(ctrl(id, label, grid(voice_area, i, 4, 53.0), kind));
        }
        out
    }

    fn tab(b: Rect, i: usize, count: usize) -> Rect {
        Rect::new(
            b.right() - 6.0 - (count - i) as f32 * 27.0,
            b.y + 3.0,
            24.0,
            21.0,
        )
    }

    pub(super) fn click(&mut self, x: f32, y: f32) -> Option<Action> {
        for (i, xpos) in OSC_X.into_iter().enumerate() {
            if Rect::new(xpos + 4.0, 96.0, 120.0, 99.0).contains(x, y) {
                return Some(Action::Osc(i));
            }
        }
        if Rect::new(FILTER.x, FILTER.y, FILTER.w, 27.0).contains(x, y) {
            return Some(Action::Page(Page::Mix));
        }
        for i in 0..3 {
            if Self::tab(ENV, i, 3).contains(x, y) {
                self.env = i;
                return Some(Action::Select);
            }
        }
        for i in 0..4 {
            if Self::tab(LFO, i, 4).contains(x, y) {
                self.lfo = i;
                return Some(Action::Select);
            }
        }
        if Rect::new(ENV.x, ENV.y, 130.0, 27.0).contains(x, y) {
            return Some(Action::Envelope);
        }
        if Rect::new(LFO.x, LFO.y, 120.0, 27.0).contains(x, y) {
            return Some(Action::Lfo(self.lfo));
        }
        if Rect::new(FX.x, FX.y, FX.w, 27.0).contains(x, y) {
            return Some(Action::Page(Page::Fx));
        }
        if Rect::new(MACROS.x, MACROS.y, MACROS.w, 19.0).contains(x, y) {
            return Some(Action::Page(Page::Matrix));
        }
        if Rect::new(VOICE.x, VOICE.y, VOICE.w, 19.0).contains(x, y) {
            return Some(Action::Page(Page::Global));
        }
        None
    }

    pub(super) fn paint(
        &self,
        c: &mut Canvas,
        t: &Palette,
        vals: &Vals,
        tables: &TableSnapshot,
        shapes: &ShapeBank,
        rate: f64,
    ) {
        for (i, osc) in OSC.into_iter().enumerate() {
            let b = panel(OSC_X[i]);
            frame(c, t, b, ["OSCILLATOR A", "OSCILLATOR B", "OSCILLATOR C"][i]);
            let table_id = if osc.follow_table.is_some_and(|id| vals.plain(id) >= 0.5) {
                "oa_table"
            } else {
                osc.table
            };
            let position = if osc.follow.is_some_and(|id| vals.plain(id) >= 0.5) {
                "position"
            } else {
                osc.position
            };
            let slot = (vals.plain(table_id) as usize).min(crate::table::TABLE_SLOTS - 1);
            let graph = Rect::new(b.x + 6.0, b.y + 30.0, b.w - 12.0, 67.0);
            graph_grid(c, t, graph);
            if let Some(table) = tables.table(slot) {
                table_plot(c, t, graph.inset(4.0), table, vals.norm(position));
            }
        }
        frame(c, t, FILTER, "FILTERS");
        for (i, (mode_id, cutoff_id, q_id)) in [
            ("filter-mode", "cutoff", "resonance"),
            ("f2_mode", "f2_cutoff", "f2_resonance"),
        ]
        .into_iter()
        .enumerate()
        {
            let plot = Rect::new(
                FILTER.x + 6.0,
                FILTER.y + 29.0 + i as f32 * 119.0,
                FILTER.w - 12.0,
                41.0,
            );
            graph_grid(c, t, plot);
            let mode = filter::Mode::from_index(vals.plain(mode_id) as i32);
            let rate = if rate.is_finite() && rate >= 8000.0 {
                rate
            } else {
                48000.0
            };
            let high = (rate * 0.45).clamp(21.0, 20000.0);
            plot_filled_curve(c, t, plot.inset(3.0), 81, 0.0, |p| {
                let hz = 20.0 * (high / 20.0).powf(f64::from(p));
                let db = 20.0
                    * filter::magnitude(mode, vals.plain(cutoff_id), vals.plain(q_id), rate, hz)
                        .max(1e-9)
                        .log10();
                ((db.clamp(-48.0, 30.0) + 48.0) / 78.0) as f32
            });
        }
        frame(c, t, ENV, "ENVELOPE");
        frame(c, t, LFO, "LFO");
        for (b, count, selected) in [(ENV, 3, self.env), (LFO, 4, self.lfo)] {
            for i in 0..count {
                let r = Self::tab(b, i, count);
                let active = i == selected;
                c.fill_rrect(
                    r,
                    4.0,
                    if active {
                        t.accent.with_alpha(44)
                    } else {
                        t.sunken_dark
                    },
                );
                c.stroke_rrect(
                    r,
                    4.0,
                    1.0,
                    if active {
                        t.accent.with_alpha(190)
                    } else {
                        t.text.with_alpha(26)
                    },
                );
                c.text_center(
                    Font::new(10).bold(),
                    r,
                    if active { t.text } else { t.text_dim },
                    &(i + 1).to_string(),
                );
            }
        }
        let env_plot = Rect::new(ENV.x + 6.0, 420.0, ENV.w - 12.0, 74.0);
        graph_grid(c, t, env_plot);
        let e = super::mod_page::ENVELOPES[self.env];
        let a = 0.07 + vals.norm(e[0]) * 0.20;
        let d = 0.06 + vals.norm(e[1]) * 0.20;
        let r = 0.07 + vals.norm(e[3]) * 0.20;
        let sustain = vals.plain(e[2]).clamp(0.0, 1.0);
        plot_filled_curve(c, t, env_plot.inset(4.0), 129, 0.0, |p| {
            if p < a {
                matrix::curve(p / a, vals.plain(e[4]))
            } else if p < a + d {
                1.0 + (sustain - 1.0) * matrix::curve((p - a) / d, vals.plain(e[5]))
            } else if p < 1.0 - r {
                sustain
            } else {
                sustain * (1.0 - matrix::curve((p - (1.0 - r)) / r, vals.plain(e[6])))
            }
        });
        let lfo_plot = Rect::new(LFO.x + 6.0, 420.0, LFO.w - 12.0, 74.0);
        graph_grid(c, t, lfo_plot);
        let ids = super::mod_page::LFOS[self.lfo];
        let custom = vals.plain(ids[6]) >= 0.5;
        let wave = matrix::Wave::from_index(vals.plain(ids[0]) as i32);
        plot_filled_curve(c, t, lfo_plot.inset(4.0), 129, 0.5, |p| {
            let v = if custom {
                shapes.lfos[self.lfo].sample(f64::from(p).min(1.0 - f64::EPSILON))
            } else {
                wave.sample(f64::from(p))
            };
            0.5 + 0.43 * v
        });
        frame(c, t, FX, "EFFECT CHAIN");
        frame(c, t, MACROS, "MACROS");
        frame(c, t, VOICE, "VOICE / OUTPUT");
    }
}

fn frame(c: &mut Canvas, t: &Palette, b: Rect, label: &str) {
    let surface = t.sunken_dark.mix(t.window_body, 0.44);
    let header = t.sunken_dark.mix(t.window_body, 0.22);
    c.fill_rrect(b, 2.0, surface);
    c.fill_rect(Rect::new(b.x + 1.0, b.y + 1.0, b.w - 2.0, 24.0), header);
    c.line(
        b.x + 1.0,
        b.y + 25.0,
        b.right() - 1.0,
        b.y + 25.0,
        1.0,
        t.text.with_alpha(28),
    );
    // Sharp industrial hardware accent stripe.
    c.fill_rect(Rect::new(b.x + 1.0, b.y + 1.0, 3.0, 24.0), t.accent);
    c.stroke_rrect(b, 2.0, 1.0, t.text.with_alpha(36));
    c.text(Font::new(10).bold(), b.x + 10.0, b.y + 7.0, t.text, label);
}

fn graph_grid(c: &mut Canvas, t: &Palette, b: Rect) {
    c.fill_rrect(b, 1.5, t.sunken_dark);
    for i in 1..8 {
        let x = b.x + b.w * i as f32 / 8.0;
        c.line(
            x,
            b.y + 1.0,
            x,
            b.bottom() - 1.0,
            1.0,
            t.text_dim.with_alpha(20),
        );
    }
    for i in 1..4 {
        let y = b.y + b.h * i as f32 / 4.0;
        let alpha = if i == 2 { 42 } else { 20 };
        c.line(
            b.x + 1.0,
            y,
            b.right() - 1.0,
            y,
            1.0,
            t.text_dim.with_alpha(alpha),
        );
    }
    c.stroke_rrect(b, 1.5, 1.0, t.text.with_alpha(30));
}

/// Oscilloscope-style curve with translucent area fill, subtle glow, and crisp trace.
fn plot_filled_curve(
    c: &mut Canvas,
    t: &Palette,
    r: Rect,
    steps: usize,
    baseline: f32,
    f: impl Fn(f32) -> f32,
) {
    if r.is_empty() || steps < 2 {
        return;
    }
    let fill_cols = (r.w * 0.5).clamp(24.0, 140.0) as usize;
    let step_w = (r.w / fill_cols as f32) + 0.6;
    let base_y = r.bottom() - r.h * baseline.clamp(0.0, 1.0);
    let fill_color = t.accent.with_alpha(30);
    c.push_clip(r);
    for i in 0..fill_cols {
        let p = (i as f32 + 0.5) / fill_cols as f32;
        let v = f(p).clamp(0.0, 1.0);
        let x = r.x + r.w * p;
        let y = r.bottom() - r.h * v;
        c.line(x, y, x, base_y, step_w, fill_color);
    }
    c.pop_clip();
    visualization::plot_curve(c, r, steps, 3.0, t.accent.with_alpha(48), &f);
    visualization::plot_curve(c, r, steps, 1.65, t.accent.mix(t.text, 0.24), f);
}

fn table_plot(c: &mut Canvas, t: &Palette, b: Rect, table: &Wavetable, position: f32) {
    let p = position.clamp(0.0, 1.0) * table.len().saturating_sub(1) as f32;
    let a = p as usize;
    let next = (a + 1).min(table.len().saturating_sub(1));
    let Some(first) = table.frame(a) else { return };
    let second = table.frame(next).unwrap_or(first);
    let fraction = p - a as f32;
    plot_filled_curve(c, t, b, 193, 0.5, |phase| {
        let at = |frame: &[f32]| {
            let index = (phase * frame.len() as f32) as usize % frame.len();
            frame[index]
        };
        let v = at(first) * (1.0 - fraction) + at(second) * fraction;
        0.5 + 0.43 * v.clamp(-1.0, 1.0)
    });
}

/// Dense controls used only by the overview. The larger detail pages retain
/// their own layout and value formatting.
pub(super) fn paint_controls(c: &mut Canvas, t: &Palette, vals: &Vals, controls: &[Control]) {
    let label = Font::new(10).bold();
    let value = Font::new(10);
    for control in controls {
        if !vals.ptrs.contains_key(control.id) {
            continue;
        }
        let r = control.rect;
        if r.h <= 24.0 {
            let active = vals.norm(control.id) >= 0.5;
            match control.kind {
                ControlKind::Toggle => {
                    c.fill_rrect(
                        r,
                        4.0,
                        if active {
                            t.accent.with_alpha(30)
                        } else {
                            t.sunken_dark
                        },
                    );
                    c.stroke_rrect(
                        r,
                        4.0,
                        1.0,
                        if active {
                            t.accent.with_alpha(150)
                        } else {
                            t.text.with_alpha(26)
                        },
                    );
                    let led = Rect::new(r.x + 5.0, r.cy() - 3.0, 6.0, 6.0);
                    c.fill_rrect(
                        led,
                        3.0,
                        if active {
                            t.accent
                        } else {
                            t.text_dim.with_alpha(120)
                        },
                    );
                    c.text_center(
                        label,
                        Rect::new(r.x + 9.0, r.y, r.w - 9.0, r.h),
                        if active { t.text } else { t.text_dim },
                        if active { "On" } else { "Off" },
                    );
                }
                ControlKind::Choice(labels) => {
                    c.fill_rrect(r, 4.0, t.sunken_dark);
                    c.stroke_rrect(r, 4.0, 1.0, t.text.with_alpha(28));
                    let index = vals.plain(control.id).round().max(0.0) as usize;
                    c.text_center(label, r, t.text, labels.get(index).copied().unwrap_or("—"));
                }
                ControlKind::Knob => {}
            }
            continue;
        }
        // Clean studio face: no boxy spreadsheet tiles behind knobs.
        match control.kind {
            ControlKind::Knob => {
                let radius = (r.h * 0.21).min(r.w * 0.24).clamp(9.0, 15.0);
                let cx = r.cx();
                let cy = r.y + radius + 2.0;
                c.fill_circle(cx, cy, radius + 2.0, t.sunken_dark);
                c.stroke_circle(cx, cy, radius + 2.0, 1.0, t.text.with_alpha(28));
                ui::kit::eq::arc_knob(
                    c,
                    cx,
                    cy,
                    radius,
                    vals.norm(control.id),
                    t.accent,
                    ui::kit::State::default(),
                );
                c.text_center(
                    label,
                    Rect::new(r.x, r.bottom() - 25.0, r.w, 12.0),
                    t.text,
                    control.label,
                );
                c.text_center(
                    value,
                    Rect::new(r.x, r.bottom() - 13.0, r.w, 11.0),
                    t.text_dim,
                    &compact_value_text(vals, control.id),
                );
            }
            ControlKind::Toggle => {
                let button = Rect::new(r.x + 3.0, r.y + 5.0, r.w - 6.0, 23.0);
                let on = vals.norm(control.id) >= 0.5;
                c.fill_rrect(
                    button,
                    4.0,
                    if on {
                        t.accent.with_alpha(38)
                    } else {
                        t.sunken_dark
                    },
                );
                c.stroke_rrect(
                    button,
                    4.0,
                    1.0,
                    if on {
                        t.accent.with_alpha(170)
                    } else {
                        t.text.with_alpha(26)
                    },
                );
                c.text_center(
                    label,
                    button,
                    if on { t.text } else { t.text_dim },
                    control.label,
                );
                c.text_center(
                    value,
                    Rect::new(r.x, r.bottom() - 18.0, r.w, 15.0),
                    if on { t.accent } else { t.text_dim },
                    if on { "On" } else { "Off" },
                );
            }
            ControlKind::Choice(labels) => {
                let button = Rect::new(r.x + 3.0, r.y + 5.0, r.w - 6.0, 23.0);
                c.fill_rrect(button, 4.0, t.sunken_dark);
                c.stroke_rrect(button, 4.0, 1.0, t.text.with_alpha(30));
                let index = vals.plain(control.id).round().max(0.0) as usize;
                c.text_center(
                    label,
                    button,
                    t.text,
                    labels.get(index).copied().unwrap_or("—"),
                );
                c.text_center(
                    value,
                    Rect::new(r.x, r.bottom() - 18.0, r.w, 15.0),
                    t.text_dim,
                    control.label,
                );
            }
        }
    }
}

fn compact_value_text(vals: &Vals, id: &str) -> String {
    if matches!(id, "lfo1_rate" | "lfo2_rate" | "lfo3_rate" | "lfo4_rate") {
        return format!("{:.2} Hz", vals.plain(id));
    }
    super::value_text(vals, id)
}

#[cfg(test)]
mod tests;

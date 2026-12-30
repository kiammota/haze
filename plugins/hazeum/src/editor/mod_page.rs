// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Envelope, LFO, macro and modulation-matrix views shared by both editors.

use plugkit::vals::Vals;
use theme::Palette;
use ui::{visualization, Canvas, Font, Rect};

mod envelope;

use super::{Control, ControlKind};
use crate::matrix::{self, LfoPoints, Point};
use crate::params::{DIVISIONS, POLARITIES, RETRIGGERS, SOURCE_V2, TARGET_V2};
use crate::shapes::{ShapeBank, ShapeStore};

const W: f32 = 624.0;
const H: f32 = 584.0;
const WAVES: &[&str] = &["Sine", "Triangle", "Ramp", "Square"];
const LEGACY_SOURCES: &[&str] = &[
    "Legacy",
    "Off",
    "LFO 1",
    "LFO 2",
    "Velocity",
    "Key",
    "LFO 3",
    "LFO 4",
    "Envelope 1",
    "Envelope 2",
    "Envelope 3",
    "Wheel",
    "Macro 1",
    "Macro 2",
    "Macro 3",
    "Macro 4",
    "Aftertouch",
    "Random",
];
const LEGACY_TARGETS: &[&str] = &[
    "Legacy",
    "Off",
    "Frame",
    "Pitch",
    "Level",
    "Pan",
    "Cutoff",
    "Modulation depth",
    "Warp",
    "Osc A pitch",
    "Osc A fine",
    "Osc A gain",
    "Osc A pan",
    "Osc A detune",
    "Osc A spread",
    "Osc A blend",
    "Osc B frame",
    "Osc B pitch",
    "Osc B fine",
    "Osc B gain",
    "Osc B pan",
    "Osc B detune",
    "Osc B spread",
    "Osc B blend",
    "Osc C frame",
    "Osc C pitch",
    "Osc C fine",
    "Osc C gain",
    "Osc C pan",
    "Osc C detune",
    "Osc C spread",
    "Osc C blend",
    "Modulator ratio",
    "Warp 2",
    "Filter 1 resonance",
    "Filter 2 cutoff",
    "Filter 2 resonance",
    "Sub level",
    "Sub pan",
    "Noise level",
    "Noise pan",
];

pub(super) const ENVELOPES: [[&str; 7]; 3] = [
    [
        "attack",
        "decay",
        "sustain",
        "release",
        "env1_attack-curve",
        "env1_decay-curve",
        "env1_release-curve",
    ],
    [
        "env2_attack",
        "env2_decay",
        "env2_sustain",
        "env2_release",
        "env2_attack-curve",
        "env2_decay-curve",
        "env2_release-curve",
    ],
    [
        "env3_attack",
        "env3_decay",
        "env3_sustain",
        "env3_release",
        "env3_attack-curve",
        "env3_decay-curve",
        "env3_release-curve",
    ],
];
const ENV_LABELS: [&str; 7] = [
    "Attack", "Decay", "Sustain", "Release", "A curve", "D curve", "R curve",
];

macro_rules! lfo_ids {
    ($n:literal) => {
        [
            concat!("lfo", stringify!($n), "_wave"),
            concat!("lfo", stringify!($n), "_rate"),
            concat!("lfo", stringify!($n), "_depth"),
            concat!("lfo", stringify!($n), "_sync"),
            concat!("lfo", stringify!($n), "_division"),
            concat!("lfo", stringify!($n), "_retrigger"),
            concat!("lfo", stringify!($n), "_custom"),
        ]
    };
}
pub(super) const LFOS: [[&str; 7]; 4] = [lfo_ids!(1), lfo_ids!(2), lfo_ids!(3), lfo_ids!(4)];
const LFO_LABELS: [&str; 7] = [
    "Shape",
    "Rate",
    "Depth",
    "Sync",
    "Division",
    "Retrigger",
    "Custom",
];
const MACROS: [&str; 4] = ["macro1", "macro2", "macro3", "macro4"];
macro_rules! old_route {
    ($n:literal) => {
        [
            concat!("route", stringify!($n), "_source-v2"),
            concat!("route", stringify!($n), "_target-v2"),
            concat!("route", stringify!($n), "_amount"),
            concat!("route", stringify!($n), "_polarity"),
        ]
    };
}
macro_rules! route {
    ($n:literal) => {
        [
            concat!("route", stringify!($n), "_source"),
            concat!("route", stringify!($n), "_target"),
            concat!("route", stringify!($n), "_amount"),
            concat!("route", stringify!($n), "_polarity"),
        ]
    };
}
const ROUTES: [[&str; 4]; 16] = [
    old_route!(1),
    old_route!(2),
    old_route!(3),
    old_route!(4),
    route!(5),
    route!(6),
    route!(7),
    route!(8),
    route!(9),
    route!(10),
    route!(11),
    route!(12),
    route!(13),
    route!(14),
    route!(15),
    route!(16),
];
const DRAG_ROUTES: [[&str; 3]; 16] = [
    [ROUTES[0][0], ROUTES[0][1], ROUTES[0][2]],
    [ROUTES[1][0], ROUTES[1][1], ROUTES[1][2]],
    [ROUTES[2][0], ROUTES[2][1], ROUTES[2][2]],
    [ROUTES[3][0], ROUTES[3][1], ROUTES[3][2]],
    [ROUTES[4][0], ROUTES[4][1], ROUTES[4][2]],
    [ROUTES[5][0], ROUTES[5][1], ROUTES[5][2]],
    [ROUTES[6][0], ROUTES[6][1], ROUTES[6][2]],
    [ROUTES[7][0], ROUTES[7][1], ROUTES[7][2]],
    [ROUTES[8][0], ROUTES[8][1], ROUTES[8][2]],
    [ROUTES[9][0], ROUTES[9][1], ROUTES[9][2]],
    [ROUTES[10][0], ROUTES[10][1], ROUTES[10][2]],
    [ROUTES[11][0], ROUTES[11][1], ROUTES[11][2]],
    [ROUTES[12][0], ROUTES[12][1], ROUTES[12][2]],
    [ROUTES[13][0], ROUTES[13][1], ROUTES[13][2]],
    [ROUTES[14][0], ROUTES[14][1], ROUTES[14][2]],
    [ROUTES[15][0], ROUTES[15][1], ROUTES[15][2]],
];

pub(super) fn source_items() -> &'static [&'static str] {
    SOURCE_V2
}
pub(super) fn route_ids() -> &'static [[&'static str; 3]; 16] {
    &DRAG_ROUTES
}

/// Maps controls to the modulation target ordinals shared with the DSP.
pub(super) fn target_for(id: &str) -> Option<i32> {
    Some(match id {
        "position" | "oa_pos" => 1,
        "level" => 3,
        "cutoff" => 5,
        "mod-depth" => 6,
        "warp-amount" => 7,
        "oa_oct" | "oa_semi" => 8,
        "oa_fine" => 9,
        "oa_lvl" => 10,
        "oa_pan" => 11,
        "detune" => 12,
        "spread" => 13,
        "oa_blend" => 14,
        "ob_pos" => 15,
        "ob_oct" | "ob_semi" => 16,
        "ob_fine" => 17,
        "ob_lvl" => 18,
        "ob_pan" => 19,
        "ob_det" => 20,
        "ob_spr" => 21,
        "ob_blend" => 22,
        "oc_pos" => 23,
        "oc_oct" | "oc_semi" => 24,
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
        _ => return None,
    })
}

#[cfg(test)]
pub(super) fn all_ids() -> impl Iterator<Item = &'static str> {
    ENVELOPES
        .into_iter()
        .flatten()
        .chain(LFOS.into_iter().flatten())
        .chain(MACROS)
        .chain(ROUTES.into_iter().flatten())
}

fn rect(b: Rect, x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(
        b.x + x * b.w / W,
        b.y + y * b.h / H,
        w * b.w / W,
        h * b.h / H,
    )
}

fn control(id: &'static str, label: &'static str, r: Rect, kind: ControlKind) -> Control {
    Control {
        id,
        label,
        rect: r,
        kind,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Envelopes,
    Lfos,
    Macros,
    Matrix,
}

const PAGES: [Page; 4] = [Page::Envelopes, Page::Lfos, Page::Macros, Page::Matrix];
const PAGE_NAMES: [&str; 4] = ["Envelopes", "LFOs", "Macros", "Matrix"];

#[derive(Clone)]
struct PointDrag {
    bank: ShapeBank,
    index: usize,
}

#[derive(Default)]
pub(super) struct State {
    page: Page,
    lfo: usize,
    bank: usize,
    drag: Option<PointDrag>,
    envelope_drag: Option<envelope::Handle>,
}

impl State {
    pub(super) fn show_envelopes(&mut self) {
        self.page = Page::Envelopes;
        self.drag = None;
    }

    pub(super) fn show_lfo(&mut self, index: usize) {
        self.page = Page::Lfos;
        self.lfo = index.min(3);
        self.drag = None;
    }

    fn tab(i: usize, b: Rect) -> Rect {
        rect(b, i as f32 * 158.0, 0.0, 150.0, 31.0)
    }
    fn subtab(i: usize, b: Rect) -> Rect {
        rect(b, i as f32 * 158.0, 42.0, 150.0, 28.0)
    }
    fn plot(b: Rect) -> Rect {
        rect(b, 12.0, 88.0, 600.0, 219.0)
    }

    pub(super) fn controls(&self, b: Rect, vals: &Vals) -> Vec<Control> {
        match self.page {
            Page::Envelopes => {
                let mut out = Vec::with_capacity(21);
                for (env, ids) in ENVELOPES.iter().enumerate() {
                    let y = 42.0 + env as f32 * 180.0;
                    for (i, &id) in ids.iter().enumerate() {
                        let x = 207.0 + (i % 4) as f32 * 104.0;
                        let row = y + 22.0 + (i / 4) as f32 * 72.0;
                        out.push(control(
                            id,
                            ENV_LABELS[i],
                            rect(b, x, row, 98.0, 67.0),
                            ControlKind::Knob,
                        ));
                    }
                }
                out
            }
            Page::Lfos => {
                let ids = LFOS[self.lfo];
                let custom = vals.plain(ids[6]) >= 0.5;
                let sync = vals.plain(ids[3]) >= 0.5;
                // The selected shape and rate mode decide which controls reach
                // the DSP. Do not show an editable control that is bypassed.
                let mut fields = Vec::with_capacity(6);
                if !custom {
                    fields.push((0, ControlKind::Choice(WAVES)));
                }
                if sync {
                    fields.push((4, ControlKind::Choice(DIVISIONS)));
                } else {
                    fields.push((1, ControlKind::Knob));
                }
                fields.extend([
                    (2, ControlKind::Knob),
                    (3, ControlKind::Toggle),
                    (5, ControlKind::Choice(RETRIGGERS)),
                    (6, ControlKind::Toggle),
                ]);
                fields
                    .into_iter()
                    .enumerate()
                    .map(|(slot, (i, kind))| {
                        let r = rect(
                            b,
                            (slot % 4) as f32 * 158.0,
                            324.0 + (slot / 4) as f32 * 121.0,
                            149.0,
                            111.0,
                        );
                        control(ids[i], LFO_LABELS[i], r, kind)
                    })
                    .collect()
            }
            Page::Macros => MACROS
                .iter()
                .enumerate()
                .map(|(i, &id)| {
                    let r = rect(
                        b,
                        12.0 + (i % 2) as f32 * 306.0,
                        57.0 + (i / 2) as f32 * 231.0,
                        294.0,
                        208.0,
                    );
                    control(
                        id,
                        ["Macro 1", "Macro 2", "Macro 3", "Macro 4"][i],
                        r,
                        ControlKind::Knob,
                    )
                })
                .collect(),
            Page::Matrix => {
                let mut out = Vec::with_capacity(16);
                for row in 0..4 {
                    let route = self.bank * 4 + row;
                    let y = 91.0 + row as f32 * 121.0;
                    let widths = [(38.0, 159.0), (203.0, 207.0), (416.0, 95.0), (517.0, 105.0)];
                    let kinds = [
                        ControlKind::Choice(if route < 4 { LEGACY_SOURCES } else { SOURCE_V2 }),
                        ControlKind::Choice(if route < 4 { LEGACY_TARGETS } else { TARGET_V2 }),
                        ControlKind::Knob,
                        ControlKind::Choice(POLARITIES),
                    ];
                    for i in 0..4 {
                        let (x, w) = widths[i];
                        out.push(control(
                            ROUTES[route][i],
                            ["Source", "Destination", "Amount", "Polarity"][i],
                            rect(b, x, y + 18.0, w, 90.0),
                            kinds[i],
                        ));
                    }
                }
                out
            }
        }
    }

    pub(super) fn click(&mut self, x: f32, y: f32, b: Rect) -> bool {
        for (i, page) in PAGES.into_iter().enumerate() {
            if Self::tab(i, b).contains(x, y) {
                self.page = page;
                self.drag = None;
                return true;
            }
        }
        if matches!(self.page, Page::Lfos | Page::Matrix) {
            for i in 0..4 {
                if Self::subtab(i, b).contains(x, y) {
                    if self.page == Page::Lfos {
                        self.lfo = i;
                    } else {
                        self.bank = i;
                    }
                    self.drag = None;
                    return true;
                }
            }
        }
        false
    }

    pub(super) fn paint(
        &self,
        c: &mut Canvas,
        t: &Palette,
        vals: &Vals,
        b: Rect,
        shapes: &ShapeStore,
    ) {
        let small = Font::new(10);
        let text = Font::new(12).bold();
        for (i, page) in PAGES.iter().enumerate() {
            let r = Self::tab(i, b);
            let active = self.page == *page;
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
            c.text_center(text, r, t.text, PAGE_NAMES[i]);
        }
        match self.page {
            Page::Envelopes => {
                for (i, ids) in ENVELOPES.iter().enumerate() {
                    let y = 42.0 + i as f32 * 180.0;
                    c.fill_rrect(rect(b, 0.0, y, W, 174.0), 7.0, t.sunken_dark);
                    c.text(
                        small.bold(),
                        rect(b, 10.0, y + 5.0, 1.0, 1.0).x,
                        rect(b, 0.0, y + 5.0, 1.0, 1.0).y,
                        t.text_dim,
                        ["ENVELOPE 1  /  AMPLITUDE", "ENVELOPE 2", "ENVELOPE 3"][i],
                    );
                    let plot = envelope::plot(b, i);
                    graph_grid(c, t, plot);
                    let shape = envelope::Shape::read(*ids, vals);
                    let inner = plot.inset(7.0);
                    visualization::plot_curve(c, inner, 193, 1.8, t.accent, |p| shape.sample(p));
                    for (x, y) in shape.handles(inner) {
                        c.fill_rrect(Rect::new(x - 3.5, y - 3.5, 7.0, 7.0), 3.5, t.accent);
                    }
                }
            }
            Page::Lfos => {
                self.paint_subtabs(c, t, b, self.lfo, ["LFO 1", "LFO 2", "LFO 3", "LFO 4"]);
                let plot = Self::plot(b);
                graph_grid(c, t, plot);
                let ids = LFOS[self.lfo];
                let bank = self
                    .drag
                    .as_ref()
                    .map_or_else(|| shapes.snapshot(), |d| d.bank);
                let points = &bank.lfos[self.lfo];
                let custom = vals.plain(ids[6]) >= 0.5;
                let wave = matrix::Wave::from_index(vals.plain(ids[0]) as i32);
                visualization::plot_curve(c, plot.inset(7.0), 257, 1.8, t.accent, |p| {
                    let v = if custom {
                        points.sample(f64::from(p).min(1.0 - f64::EPSILON))
                    } else {
                        wave.sample(f64::from(p))
                    };
                    0.5 + 0.43 * v
                });
                if custom {
                    for p in &points.points[..usize::from(points.len).min(matrix::MAX_POINTS)] {
                        let (x, y) = point_to_screen(*p, plot);
                        c.fill_rrect(Rect::new(x - 4.0, y - 4.0, 8.0, 8.0), 4.0, t.accent);
                    }
                }
                c.text(
                    small,
                    plot.x + 2.0,
                    plot.bottom() + 4.0,
                    t.text_dim,
                    if custom {
                        "Click to add, drag to move, right-click a point to remove"
                    } else {
                        "Enable Custom to edit the LFO curve"
                    },
                );
            }
            Page::Macros => {
                c.text(
                    small.bold(),
                    b.x + 8.0,
                    b.y + 37.0,
                    t.text_dim,
                    "PERFORMANCE CONTROLS",
                );
                c.text(
                    small,
                    b.x + 8.0,
                    b.y + b.h - 21.0,
                    t.text_dim,
                    "Assign a macro as a source in the modulation matrix.",
                );
            }
            Page::Matrix => {
                self.paint_subtabs(c, t, b, self.bank, ["1–4", "5–8", "9–12", "13–16"]);
                for row in 0..4 {
                    let n = self.bank * 4 + row;
                    let y = 91.0 + row as f32 * 121.0;
                    c.fill_rrect(rect(b, 0.0, y, W, 117.0), 7.0, t.sunken_dark);
                    let caption = if n < 4
                        && (vals.plain(ROUTES[n][0]) < 0.5 || vals.plain(ROUTES[n][1]) < 0.5)
                    {
                        let source = format!("route{}_source", n + 1);
                        let target = format!("route{}_target", n + 1);
                        format!(
                            "{:02}  /  Legacy {} → {}",
                            n + 1,
                            vals.text(&source),
                            vals.text(&target)
                        )
                    } else {
                        format!("{:02}  /  ROUTE", n + 1)
                    };
                    let r = rect(b, 10.0, y + 3.0, 1.0, 1.0);
                    c.text(small.bold(), r.x, r.y, t.text_dim, &caption);
                }
            }
        }
    }

    fn paint_subtabs(
        &self,
        c: &mut Canvas,
        t: &Palette,
        b: Rect,
        selected: usize,
        names: [&str; 4],
    ) {
        for (i, name) in names.into_iter().enumerate() {
            let r = Self::subtab(i, b);
            let active = i == selected;
            c.fill_rrect(
                r,
                2.0,
                if active {
                    t.accent.with_alpha(30)
                } else {
                    t.sunken_dark
                },
            );
            c.stroke_rrect(
                r,
                2.0,
                1.0,
                if active {
                    t.accent
                } else {
                    t.text.with_alpha(26)
                },
            );
            c.text_center(Font::new(11).bold(), r, t.text, name);
        }
    }

    pub(super) fn envelope_down(
        &mut self,
        x: f32,
        y: f32,
        bounds: Rect,
        vals: &Vals,
    ) -> Option<[Option<&'static str>; 2]> {
        if self.page != Page::Envelopes {
            return None;
        }
        let handle = envelope::hit(bounds, x, y, vals)?;
        self.envelope_drag = Some(handle);
        Some(handle.ids())
    }

    pub(super) fn envelope_move(
        &self,
        x: f32,
        y: f32,
        bounds: Rect,
        vals: &Vals,
    ) -> Option<[Option<(&'static str, f32)>; 2]> {
        self.envelope_drag
            .map(|handle| handle.values(bounds, x, y, vals))
    }

    pub(super) fn envelope_up(&mut self) -> Option<[Option<&'static str>; 2]> {
        self.envelope_drag.take().map(envelope::Handle::ids)
    }

    pub(super) fn pointer_down(
        &mut self,
        x: f32,
        y: f32,
        b: Rect,
        shapes: &ShapeStore,
        vals: &Vals,
    ) -> bool {
        let plot = Self::plot(b);
        if self.page != Page::Lfos || vals.plain(LFOS[self.lfo][6]) < 0.5 || !plot.contains(x, y) {
            return false;
        }
        let mut bank = shapes.snapshot();
        let points = &mut bank.lfos[self.lfo];
        let index = if let Some(i) = nearest(points, plot, x, y) {
            i
        } else {
            let n = usize::from(points.len);
            if n >= matrix::MAX_POINTS {
                return false;
            }
            let p = screen_to_point(x, y, plot);
            let i = points.points[..n].partition_point(|q| q.x < p.x);
            if i == 0
                || i >= n
                || p.x - points.points[i - 1].x < 0.005
                || points.points[i].x - p.x < 0.005
            {
                return false;
            }
            points.points.copy_within(i..n, i + 1);
            points.points[i] = p;
            points.len += 1;
            i
        };
        self.drag = Some(PointDrag { bank, index });
        true
    }

    pub(super) fn pointer_move(&mut self, x: f32, y: f32, b: Rect) {
        let plot = Self::plot(b);
        if let Some(drag) = &mut self.drag {
            let p = screen_to_point(x, y, plot);
            let points = &mut drag.bank.lfos[self.lfo];
            let i = drag.index;
            let n = usize::from(points.len);
            if i > 0 && i + 1 < n {
                let low = points.points[i - 1].x + 0.001;
                let high = points.points[i + 1].x - 0.001;
                if low <= high {
                    points.points[i].x = p.x.clamp(low, high);
                }
            }
            points.points[i].y = p.y;
        }
    }

    pub(super) fn pointer_up(&mut self, shapes: &ShapeStore) -> bool {
        self.drag.take().is_some_and(|drag| {
            // Keep edits to the other LFOs made while this gesture was open.
            let mut bank = shapes.snapshot();
            bank.lfos[self.lfo] = drag.bank.lfos[self.lfo];
            shapes.publish(bank).is_ok()
        })
    }

    pub(super) fn capturing(&self) -> bool {
        self.drag.is_some()
    }
    pub(super) fn cancel(&mut self) {
        self.drag = None;
        self.envelope_drag = None;
    }

    pub(super) fn remove_point(
        &mut self,
        x: f32,
        y: f32,
        b: Rect,
        shapes: &ShapeStore,
        vals: &Vals,
    ) -> bool {
        let plot = Self::plot(b);
        if self.page != Page::Lfos || vals.plain(LFOS[self.lfo][6]) < 0.5 || !plot.contains(x, y) {
            return false;
        }
        let mut bank = shapes.snapshot();
        let points = &mut bank.lfos[self.lfo];
        let Some(i) = nearest(points, plot, x, y) else {
            return false;
        };
        let n = usize::from(points.len);
        if i == 0 || i + 1 >= n {
            return false;
        }
        points.points.copy_within(i + 1..n, i);
        points.points[n - 1] = Point::default();
        points.len -= 1;
        shapes.publish(bank).is_ok()
    }
}

fn graph_grid(c: &mut Canvas, t: &Palette, r: Rect) {
    c.fill_rrect(r, 5.0, t.window_body.mix(t.sunken_dark, 0.6));
    for i in 1..4 {
        let x = r.x + r.w * i as f32 / 4.0;
        let y = r.y + r.h * i as f32 / 4.0;
        c.line(x, r.y, x, r.bottom(), 1.0, t.text_dim.with_alpha(35));
        c.line(r.x, y, r.right(), y, 1.0, t.text_dim.with_alpha(35));
    }
}

fn point_to_screen(p: Point, r: Rect) -> (f32, f32) {
    (
        r.x + 7.0 + p.x * (r.w - 14.0),
        r.cy() - p.y * (r.h - 14.0) * 0.43,
    )
}
fn screen_to_point(x: f32, y: f32, r: Rect) -> Point {
    Point {
        x: ((x - r.x - 7.0) / (r.w - 14.0)).clamp(0.0, 1.0),
        y: ((r.cy() - y) / ((r.h - 14.0) * 0.43)).clamp(-1.0, 1.0),
        curve: 0.0,
    }
}
fn nearest(points: &LfoPoints, r: Rect, x: f32, y: f32) -> Option<usize> {
    points.points[..usize::from(points.len).min(matrix::MAX_POINTS)]
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let (px, py) = point_to_screen(*p, r);
            (i, (px - x).hypot(py - y))
        })
        .filter(|(_, d)| *d <= 10.0)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_match_dsp_and_every_target_is_addressable() {
        assert_eq!(&LEGACY_SOURCES[1..], SOURCE_V2);
        assert_eq!(&LEGACY_TARGETS[1..], TARGET_V2);
        let ids = [
            "position",
            "level",
            "cutoff",
            "mod-depth",
            "warp-amount",
            "oa_semi",
            "oa_fine",
            "oa_lvl",
            "oa_pan",
            "detune",
            "spread",
            "oa_blend",
            "ob_pos",
            "ob_semi",
            "ob_fine",
            "ob_lvl",
            "ob_pan",
            "ob_det",
            "ob_spr",
            "ob_blend",
            "oc_pos",
            "oc_semi",
            "oc_fine",
            "oc_lvl",
            "oc_pan",
            "oc_det",
            "oc_spr",
            "oc_blend",
            "mod-ratio",
            "warp2-amount",
            "resonance",
            "f2_cutoff",
            "f2_resonance",
            "sub",
            "sub_pan",
            "noise",
            "noise_pan",
        ];
        for id in ids {
            assert!(target_for(id).is_some(), "{id}");
        }
        assert_eq!(target_for("not-a-parameter"), None);
    }

    #[test]
    fn all_pages_have_distinct_controls_inside_bounds() {
        let b = Rect::new(18.0, 94.0, W, H);
        let mut state = State::default();
        let params = crate::params::WaveParams::default();
        let vals = Vals::new(&params, params.live.clone(), None);
        for page in PAGES {
            state.page = page;
            for i in 0..4 {
                state.lfo = i;
                state.bank = i;
                let controls = state.controls(b, &vals);
                for (n, control) in controls.iter().enumerate() {
                    let r = control.rect;
                    assert!(
                        r.x >= b.x - 0.01
                            && r.y >= b.y - 0.01
                            && r.right() <= b.right() + 0.01
                            && r.bottom() <= b.bottom() + 0.01,
                        "{}",
                        control.id
                    );
                    assert!(controls[..n].iter().all(|other| other.id != control.id));
                    assert!(
                        controls[..n]
                            .iter()
                            .all(|other| other.rect.intersect(&control.rect).is_empty())
                    );
                }
            }
        }
    }

    #[test]
    fn points_map_to_screen_and_back() {
        let r = State::plot(Rect::new(18.0, 94.0, W, H));
        let p = Point {
            x: 0.35,
            y: -0.7,
            curve: 0.0,
        };
        let (x, y) = point_to_screen(p, r);
        let q = screen_to_point(x, y, r);
        assert!((p.x - q.x).abs() < 1e-5 && (p.y - q.y).abs() < 1e-5);
        let points = LfoPoints::default();
        assert_eq!(nearest(&points, r, x, y), None);
    }

    #[test]
    fn all_controls_are_registered_with_the_host() {
        use nih_plug::prelude::Params;
        let params = crate::params::WaveParams::default();
        let registered: std::collections::HashSet<_> = params
            .param_map()
            .into_iter()
            .map(|(id, _, _)| id)
            .collect();
        for id in all_ids() {
            assert!(registered.contains(id), "{id}");
        }
    }

    #[test]
    fn custom_lfo_edits_publish_only_on_release_and_preserve_other_curves() {
        let params = crate::params::WaveParams::default();
        let mut vals = Vals::new(&params, params.live.clone(), None);
        let mut state = State {
            page: Page::Lfos,
            ..State::default()
        };
        let bounds = Rect::new(18.0, 94.0, W, H);
        let plot = State::plot(bounds);
        assert!(!state.pointer_down(plot.cx(), plot.cy(), bounds, &params.shapes, &vals));
        vals.edit("lfo1_custom", 1.0);
        let original = params.shapes.snapshot();
        let (x, y) = point_to_screen(original.lfos[0].points[1], plot);
        assert!(state.pointer_down(x, y, bounds, &params.shapes, &vals));
        let (x, y) = point_to_screen(
            Point {
                x: 0.31,
                y: 0.4,
                curve: 0.0,
            },
            plot,
        );
        state.pointer_move(x, y, bounds);
        assert_eq!(params.shapes.snapshot(), original);
        let mut other_edit = original;
        other_edit.lfos[2].points[1].y = 0.25;
        params.shapes.publish(other_edit).unwrap();
        assert!(state.pointer_up(&params.shapes));
        let changed = params.shapes.snapshot();
        assert!((changed.lfos[0].points[1].x - 0.31).abs() < 1e-5);
        assert!((changed.lfos[0].points[1].y - 0.4).abs() < 1e-5);
        assert_eq!(changed.lfos[2], other_edit.lfos[2]);
        assert!(state.remove_point(x, y, bounds, &params.shapes, &vals));
        assert_eq!(
            params.shapes.snapshot().lfos[0].len,
            original.lfos[0].len - 1
        );
    }

    #[test]
    fn lfo_controls_follow_sync_and_custom_modes() {
        let params = crate::params::WaveParams::default();
        let mut vals = Vals::new(&params, params.live.clone(), None);
        let state = State {
            page: Page::Lfos,
            ..State::default()
        };
        let bounds = Rect::new(18.0, 94.0, W, H);
        let ids = |vals: &Vals| {
            state
                .controls(bounds, vals)
                .into_iter()
                .map(|c| c.id)
                .collect::<Vec<_>>()
        };
        assert!(ids(&vals).contains(&"lfo1_wave"));
        assert!(ids(&vals).contains(&"lfo1_rate"));
        assert!(!ids(&vals).contains(&"lfo1_division"));
        vals.edit("lfo1_sync", 1.0);
        vals.edit("lfo1_custom", 1.0);
        assert!(ids(&vals).contains(&"lfo1_division"));
        assert!(!ids(&vals).contains(&"lfo1_rate"));
        assert!(!ids(&vals).contains(&"lfo1_wave"));
    }
}

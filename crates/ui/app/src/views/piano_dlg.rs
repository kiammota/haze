// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The piano roll's small tool dialogs, laid out as FL's: Flam ("Piano roll - flamer", 198 × 241), Flip ("Piano roll -
//! score flipper", 162 × 160), Scale levels ("Piano roll - level scaling", 172 × 277), Limit ("Piano roll - limiter /
//! transposer", 432 × 295), Claw machine ("Piano roll - claw machine", 172 × 245), LFO ("Piano roll - LFO",
//! 212 × 323), Quantize ("Piano roll - quantizer", 281 × 309), Chop ("Piano roll - chopper", 281 × 296) and Randomize
//! ("Piano roll - randomizer", 281 × 439). One window shows whichever is open (`piano_dlg::Ui::tool`).
// spec: ui/piano-flam.md §1, ui/piano-flip.md §1, ui/piano-level-scaling.md §1, ui/piano-limit.md §1, ui/piano-claw.md §1,
// ui/piano-lfo.md §1, ui/piano-quantize.md §1, ui/piano-chop.md §1, ui/piano-randomize.md §1

use crate::piano_dlg::DlgKnob;
use ui::kit::{self, Dir};
use ui::{Font, Glyph, Rect};

use super::strum::{label, led, led_r};
use super::{FrameInfo, Look};
use crate::app::{Action, State, Ui, Win};
use crate::icons::{self, Icon};
use crate::knobs::KnobId;
use crate::piano_dlg::{self as dlg, Act, Knob, Tool};

mod limit;
pub use limit::{kb_handle, kb_key, kb_scroll_per_px};

/// Each dialog's size, by `Tool::index`; Limit's with both sections open.
const SIZES: [(f32, f32); Tool::COUNT] = [
    (198.0, 241.0),
    (162.0, 160.0),
    (172.0, 277.0),
    (432.0, 295.0),
    (172.0, 245.0),
    (212.0, 323.0),
    (281.0, 309.0),
    (281.0, 296.0),
    (281.0, 439.0),
];

/// The panel heights under Limit's two section headers (piano-limit.md §1): a collapsed section's comes off the window.
const PANELS: [f32; 2] = [67.0, 110.0];

pub fn size(d: &dlg::Ui, tool: Tool) -> (f32, f32) {
    let (w, h) = SIZES[tool.index()];
    match tool {
        Tool::Limit => (
            w,
            h - (0..2)
                .filter(|&i| d.collapsed[i])
                .map(|i| PANELS[i])
                .sum::<f32>(),
        ),
        _ => (w, h),
    }
}

pub fn rect(s: &State) -> Rect {
    let d = &s.piano_dlg;
    let (pos, (w, h)) = (d.pos[d.tool.index()], size(d, d.tool));
    Rect::new(pos.0, pos.1, w, h)
}

pub fn bounds(s: &State) -> Rect {
    rect(s).outset(1.0)
}

/// The level faders' zero line (window-relative): Center's travel ends there, Multiply's and Offset's centre on it.
const ZERO_Y: f32 = 135.0;

pub fn paint(ui: &mut Ui, s: &State, _f: &FrameInfo) {
    let t = ui.t;
    let win = rect(s);
    let (x0, y0) = (win.x, win.y);
    let at = |x: f32, y: f32, w: f32, h: f32| Rect::new(x0 + x, y0 + y, w, h);
    let d = &s.piano_dlg;
    let (w, h) = size(d, d.tool);
    let (bg, line, panel) = (t.s(0x2f3335), t.s(0x16191a), t.s(0x272b2d));
    ui.c.fill_rect(win, line);
    ui.c.fill_rect(win.inset(1.0), bg);
    ui.hit(win, Action::Swallow, "");
    ui.hit(
        at(1.0, 1.0, w - 30.0, 26.0),
        Action::WinDrag(Win::PianoDlg),
        "",
    );
    // FL's narrow dialogs: the title condensed to end before ×.
    let name = if d.on_events {
        d.tool.events_title()
    } else {
        d.tool.title_on(s.piano.lane)
    };
    let title = ui.c.fit_font(Font::new(17), name, w - 31.0);
    label(ui, title, x0 + 7.0, y0 + 15.0, -1, t.text, name);
    let close = at(w - 20.0, 10.0, 10.0, 10.0);
    let hov = ui.hit(
        close.outset(4.0),
        Action::CloseWin(Win::PianoDlg),
        "Close (puts the notes back)",
    );
    icons::draw(
        ui.c,
        Icon::Close,
        close.outset(1.0),
        if hov { t.tx(0xffffff) } else { t.glyph },
    );

    // Limit, LFO, Quantize, Chop and Randomize draw their own panels.
    let body = at(7.0, 28.0, w - 14.0, h - 71.0);
    if !matches!(
        d.tool,
        Tool::Limit | Tool::Lfo | Tool::Quantize | Tool::Chop | Tool::Randomize
    ) {
        ui.c.fill_rect(body, line);
        ui.c.fill_rect(body.inset(1.0), panel);
    }
    match d.tool {
        Tool::Flam => flam(ui, s, x0, y0),
        Tool::Flip => flip(ui, s, x0, y0),
        Tool::Levels => levels(ui, s, x0, y0),
        Tool::Limit => limit::limit(ui, s, x0, y0),
        Tool::Claw => claw(ui, s, x0, y0),
        Tool::Lfo => lfo(ui, s, x0, y0),
        Tool::Quantize => quant(ui, s, x0, y0),
        Tool::Chop => chop(ui, s, x0, y0),
        Tool::Randomize => rand(ui, s, x0, y0),
    }

    // Reset, Accept.
    let lf = Font::new(15);
    for (r, act, name, hint) in [
        (
            at(7.0, h - 35.0, 60.0, 28.0),
            Act::Reset,
            "Reset",
            "Reset every control",
        ),
        (
            at(w - 67.0, h - 35.0, 60.0, 28.0),
            Act::Accept,
            "Accept",
            "Accept the change",
        ),
    ] {
        let hov = ui.hit(r, Action::PianoDlg(act), hint);
        super::button_face(ui, r, if hov { Look::Hover } else { Look::Off });
        label(
            ui,
            lf,
            r.cx(),
            r.cy(),
            0,
            if hov { t.tx(0xffffff) } else { t.text },
            name,
        );
    }
}

/// A round switch with its label right of it (`x`, `cy`: the switch's centre, window-relative).
#[allow(clippy::too_many_arguments)]
fn switch(
    ui: &mut Ui,
    s: &State,
    x0: f32,
    y0: f32,
    x: f32,
    cy: f32,
    act: Act,
    name: &str,
    hint: &'static str,
    f: Font,
    off: bool,
) {
    let t = ui.t;
    let w = ui.c.text_width(f, name) + 22.0;
    let hov = !off
        && ui.hit(
            Rect::new(x0 + x - 9.0, y0 + cy - 9.0, w, 18.0),
            Action::PianoDlg(act),
            hint,
        );
    led(ui, x0 + x, y0 + cy, s.piano_dlg.on(act), hov, off);
    label(
        ui,
        f,
        x0 + x + 11.0,
        y0 + cy,
        -1,
        if off {
            t.text_faint
        } else if hov {
            t.tx(0xffffff)
        } else {
            t.text
        },
        name,
    );
}

/// A knob with its hint (`cx`, `cy` window-relative).
fn knob(ui: &mut Ui, s: &State, origin: (f32, f32), cx: f32, cy: f32, k: Knob, bipolar: bool) {
    let (x0, y0) = origin;
    let id = KnobId::PianoDlg(k);
    let (cx, cy) = (x0 + cx, y0 + cy);
    ui.hit(
        Rect::new(cx - 17.0, cy - 17.0, 34.0, 34.0),
        Action::Knob(id),
        s.knob_text(id),
    );
    super::knob(ui, cx, cy, 15.0, s.knob_at(id, cx, cy, 17.0), bipolar);
}

/// Flam (piano-flam.md §1): Options ▸, Time, Absolute, Before, Velocity, Group notes.
fn flam(ui: &mut Ui, s: &State, x0: f32, y0: f32) {
    let t = ui.t;
    let lf = Font::new(15);
    // The Options tab: a slanted right edge, ▸ and its name.
    let r = Rect::new(x0 + 8.0, y0 + 29.0, 68.0, 18.0);
    let hov = ui.hit(r, Action::PianoDlg(Act::Options), "Presets");
    let mut g = Glyph::new();
    g.polygon(&[
        (r.x, r.y),
        (r.right(), r.y),
        (r.right() - 6.0, r.bottom()),
        (r.x, r.bottom()),
    ]);
    ui.c.glyph(if hov { t.s(0x3a3e41) } else { t.s(0x33373a) }, &g);
    let ink = if hov { t.tx(0xffffff) } else { t.text };
    let mut g = Glyph::new();
    g.polygon(&[
        (r.x + 5.0, r.cy() - 3.5),
        (r.x + 9.0, r.cy()),
        (r.x + 5.0, r.cy() + 3.5),
    ]);
    ui.c.glyph(ink, &g);
    label(ui, lf, r.x + 14.0, r.cy(), -1, ink, "Options");

    label(ui, lf, x0 + 60.0, y0 + 73.0, 1, t.text, "Time");
    knob(ui, s, (x0, y0), 82.0, 73.0, Knob::FlamTime, true);
    label(ui, lf, x0 + 60.0, y0 + 127.0, 1, t.text, "Velocity");
    knob(ui, s, (x0, y0), 82.0, 127.0, Knob::FlamVel, false);
    switch(
        ui,
        s,
        x0,
        y0,
        122.0,
        64.0,
        Act::Absolute,
        "Absolute",
        "Absolute / relative time",
        lf,
        false,
    );
    switch(
        ui,
        s,
        x0,
        y0,
        122.0,
        84.0,
        Act::Before,
        "Before",
        "Insert flam before original drum",
        lf,
        false,
    );
    switch(
        ui,
        s,
        x0,
        y0,
        20.0,
        183.0,
        Act::Group,
        "Group notes",
        "Group notes",
        Font::new(13),
        false,
    );
}

/// Flip (piano-flip.md §1): Flip horizontally, Preserve start times (greyed while that is off), Flip vertically.
fn flip(ui: &mut Ui, s: &State, x0: f32, y0: f32) {
    let t = ui.t;
    let lf = Font::new(15);
    let set = &s.piano_dlg.flip;
    switch(
        ui,
        s,
        x0,
        y0,
        21.0,
        45.0,
        Act::Horizontal,
        "Flip horizontally",
        "Mirror the notes in time",
        lf,
        false,
    );
    switch(
        ui,
        s,
        x0,
        y0,
        21.0,
        100.0,
        Act::Vertical,
        "Flip vertically",
        "Mirror the notes in pitch",
        lf,
        false,
    );
    // Preserve start times: right-aligned, its switch after the label.
    let (f, off) = (Font::new(13), !set.horizontal);
    let w = ui.c.text_width(f, "Preserve start times");
    let hov = !off
        && ui.hit(
            Rect::new(x0 + 117.0 - w, y0 + 52.0, w + 19.0, 18.0),
            Action::PianoDlg(Act::Preserve),
            "Keep the spacing of the note starts",
        );
    label(
        ui,
        f,
        x0 + 117.0,
        y0 + 61.0,
        1,
        if off {
            t.text_faint
        } else if hov {
            t.tx(0xffffff)
        } else {
            t.text
        },
        "Preserve start times",
    );
    led(ui, x0 + 126.0, y0 + 61.0, set.preserve, hov, off);
}

/// Scale levels (piano-level-scaling.md §1): the Center, Multiply and Offset faders and the Tension knob.
fn levels(ui: &mut Ui, s: &State, x0: f32, y0: f32) {
    let t = ui.t;
    let lf = Font::new(15);
    let orange = t.h(0xf0a030);
    // (centre x, track top and bottom, its value, its name)
    for (cx, top, bottom, k, name) in [
        (38.0, 57.0, 157.0, Knob::Center, "Center"),
        (87.0, 57.0, 213.0, Knob::Mult, "Multiply"),
        (134.0, 57.0, 213.0, Knob::Offset, "Offset"),
    ] {
        let (cx, top, bottom) = (x0 + cx, y0 + top, y0 + bottom);
        label(ui, lf, cx, y0 + 40.0, 0, t.text, name);
        let travel = k.travel().unwrap_or(72.0);
        let zero = y0 + ZERO_Y;
        // Marks every 9 px of the travel, on both sides of the track; the zero mark longer.
        let (lo, hi) = if k == Knob::Center {
            (zero - travel, zero)
        } else {
            (zero - travel / 2.0, zero + travel / 2.0)
        };
        let mut y = lo;
        while y <= hi + 0.5 {
            let len = if (y - zero).abs() < 0.5 { 18.0 } else { 14.0 };
            ui.c.fill_rect(
                Rect::new(cx - 6.0 - len, y.round(), len, 1.0),
                t.s(0x202325),
            );
            ui.c.fill_rect(Rect::new(cx + 6.0, y.round(), len, 1.0), t.s(0x202325));
            y += 9.0;
        }
        ui.c.fill_rect(Rect::new(cx - 1.5, top, 3.0, bottom - top), t.s(0x141618));
        let id = KnobId::PianoDlg(k);
        let v = s.knob_in(
            id,
            Rect::new(cx - 21.0, top - 12.0, 42.0, bottom - top + 24.0),
        );
        let hy = if k == Knob::Center {
            zero - v * travel
        } else {
            zero - (v - 0.5) * travel
        };
        // Multiply and Offset: an orange bar from zero to the handle and a line through it (FL's look).
        if k != Knob::Center {
            let (a, b) = if hy < zero { (hy, zero) } else { (zero, hy) };
            ui.c.fill_rect(Rect::new(cx - 1.0, a, 2.0, b - a), orange);
        }
        let hov = ui.hit(
            Rect::new(cx - 11.0, top - 5.0, 22.0, bottom - top + 10.0),
            Action::Knob(id),
            s.knob_text(id),
        );
        kit::fader_handle(ui.c, t, cx, hy, false, kit::State::hover(hov));
        if k != Knob::Center {
            ui.c.fill_rect(Rect::new(cx - 20.0, hy.round(), 40.0, 1.0), orange);
        }
    }
    knob(ui, s, (x0, y0), 38.0, 190.0, Knob::Tension, true);
    label(ui, lf, x0 + 38.0, y0 + 221.0, 0, t.text, "Tension");
}

/// Claw machine (piano-claw.md §1): the Period and Trash every boxes, the Time dist knob and its centre mark, the
/// two switches.
fn claw(ui: &mut Ui, s: &State, x0: f32, y0: f32) {
    let t = ui.t;
    let lf = Font::new(15);
    let set = &s.piano_dlg.claw;
    for (y, act, name, text, hint) in [
        (
            39.0,
            Act::PeriodMenu,
            "Period",
            set.period_name(),
            "Period: the stretch of time each cut repeats over",
        ),
        (
            70.0,
            Act::TrashMenu,
            "Trash every",
            set.trash_name(),
            "Trash every: the part of each period cut out",
        ),
    ] {
        label(ui, lf, x0 + 75.0, y0 + y + 11.5, 1, t.text, name);
        let r = Rect::new(x0 + 81.0, y0 + y, 74.0, 23.0);
        let hov = ui.hit(r, Action::PianoDlg(act), hint);
        crate::views::menu_combo(ui, r, text, lf, kit::State::hover(hov));
    }
    label(ui, lf, x0 + 75.0, y0 + 124.0, 1, t.text, "Time dist");
    let mark = t.h(0xc8872e);
    ui.c.fill_rect(Rect::new(x0 + 95.0, y0 + 103.0, 2.0, 4.0), mark);
    knob(ui, s, (x0, y0), 96.0, 124.0, Knob::ClawTime, true);
    // FL's switch names are narrower than our 15 px: a size down keeps them inside the panel.
    switch(
        ui,
        s,
        x0,
        y0,
        21.0,
        164.0,
        Act::Stretch,
        "Stretch to compensate",
        "Stretch the rest of each period over the cut",
        Font::new(14),
        false,
    );
    switch(
        ui,
        s,
        x0,
        y0,
        22.0,
        186.0,
        Act::Short,
        "Remove short notes",
        "Remove notes left shorter than a 24th of a beat",
        Font::new(12),
        false,
    );
}

/// LFO (piano-lfo.md §1): the Start and End panels of Value, Range and Speed knobs (End's grey while its switch is off,
/// Speed's log switch under it), and the Shape panel with the shape box and the Phase knob.
fn lfo(ui: &mut Ui, s: &State, x0: f32, y0: f32) {
    let t = ui.t;
    let (lf, nf) = (Font::new(15), Font::new(13));
    let set = &s.piano_dlg.lfo;
    let off = !set.end_on;
    let (line, panel) = (t.s(0x16191a), t.s(0x272b2d));
    for (x, y, w, h) in [
        (8.0, 29.0, 93.0, 167.0),
        (110.0, 29.0, 93.0, 167.0),
        (8.0, 205.0, 195.0, 74.0),
    ] {
        let r = Rect::new(x0 + x, y0 + y, w, h);
        ui.c.fill_rect(r, line);
        ui.c.fill_rect(r.inset(1.0), panel);
    }
    label(ui, lf, x0 + 15.0, y0 + 40.0, -1, t.text, "Start");
    switch(
        ui,
        s,
        x0,
        y0,
        121.0,
        40.0,
        Act::LfoEnd,
        "End",
        "End: the values reached at the end of the pattern",
        lf,
        false,
    );
    let columns = [
        (
            70.0,
            [Knob::LfoValue, Knob::LfoRange, Knob::LfoSpeed],
            false,
        ),
        (
            159.0,
            [Knob::LfoEndValue, Knob::LfoEndRange, Knob::LfoEndSpeed],
            off,
        ),
    ];
    for (cx, knobs, dim) in columns {
        for (cy, k, name) in [
            (72.0, knobs[0], "Value"),
            (120.0, knobs[1], "Range"),
            (165.0, knobs[2], "Speed"),
        ] {
            let ink = if dim { t.text_faint } else { t.text };
            label(ui, nf, x0 + cx - 19.0, y0 + cy, 1, ink, name);
            // Value's arc from the bottom left, Range's from the top; Speed has a pointer only.
            let look = if name == "Speed" {
                kit::KnobLook::Ball
            } else {
                kit::KnobLook::Ring
            };
            lfo_knob(ui, s, x0 + cx, y0 + cy, 15.0, k, name == "Range", look, dim);
        }
    }
    // log, small, under End's Speed, its name left of it.
    let hov = !off
        && ui.hit(
            Rect::new(x0 + 120.0, y0 + 176.0, 30.0, 12.0),
            Action::PianoDlg(Act::LfoLog),
            "log: End's speed reached along an exponential curve",
        );
    label(
        ui,
        Font::new(12),
        x0 + 137.0,
        y0 + 182.0,
        1,
        if off {
            t.text_faint
        } else if hov {
            t.tx(0xffffff)
        } else {
            t.text
        },
        "log",
    );
    led_r(ui, x0 + 144.0, y0 + 182.0, 5.0, set.log, hov, off);

    // The shape box: the wave's picture and ▸, a menu.
    label(ui, lf, x0 + 15.0, y0 + 216.0, -1, t.text, "Shape");
    let r = Rect::new(x0 + 17.0, y0 + 238.0, 51.0, 24.0);
    let hov = ui.hit(r, Action::PianoDlg(Act::ShapeMenu), "Shape");
    crate::views::menu_combo(ui, r, "", lf, kit::State::hover(hov));
    wave(
        ui,
        Rect::new(r.x + 6.0, r.y + 6.0, 24.0, 12.0),
        set.shape,
        if hov { t.tx(0xffffff) } else { t.text },
    );
    label(ui, lf, x0 + 132.0, y0 + 245.0, 1, t.text, "Phase");
    lfo_knob(
        ui,
        s,
        x0 + 155.0,
        y0 + 245.0,
        19.0,
        Knob::LfoPhase,
        false,
        kit::KnobLook::Ball,
        false,
    );
}

/// Quantize (piano-quantize.md §1): the Template box (its name, the folder button, the ▸ menu) and the Strength panel
/// with the Start time, Sensitivity and Duration knobs, the duration mode box and the six Levels knobs.
fn quant(ui: &mut Ui, s: &State, x0: f32, y0: f32) {
    let t = ui.t;
    let lf = Font::new(15);
    let (line, panel) = (t.s(0x16191a), t.s(0x272b2d));
    let d = &s.piano_dlg;
    for (x, y, w, h) in [(7.0, 28.0, 267.0, 28.0), (7.0, 63.0, 266.0, 204.0)] {
        let r = Rect::new(x0 + x, y0 + y, w, h);
        ui.c.fill_rect(r, line);
        ui.c.fill_rect(r.inset(1.0), panel);
    }
    score_box(
        ui,
        x0,
        y0,
        "Template",
        70.0,
        &d.quant_tpl.0.name,
        ["Load a quantize template", "Pick a template"],
    );

    // Strength: Start time, Sensitivity, Duration and its mode box.
    label(ui, lf, x0 + 12.0, y0 + 73.0, -1, t.text, "Strength");
    label(ui, lf, x0 + 69.0, y0 + 105.0, 1, t.text, "Start time");
    lfo_knob(
        ui,
        s,
        x0 + 90.0,
        y0 + 105.0,
        14.0,
        Knob::QStart,
        false,
        kit::KnobLook::Ring,
        false,
    );
    label(ui, lf, x0 + 206.0, y0 + 108.0, 1, t.text, "Sensitivity");
    lfo_knob(
        ui,
        s,
        x0 + 232.0,
        y0 + 108.0,
        10.0,
        Knob::QSens,
        false,
        kit::KnobLook::Ball,
        false,
    );
    label(ui, lf, x0 + 69.0, y0 + 155.0, 1, t.text, "Duration");
    lfo_knob(
        ui,
        s,
        x0 + 90.0,
        y0 + 155.0,
        14.0,
        Knob::QDur,
        false,
        kit::KnobLook::Ring,
        false,
    );
    let r = Rect::new(x0 + 117.0, y0 + 146.0, 119.0, 19.0);
    let hov = ui.hit(
        r,
        Action::PianoDlg(Act::DurMenu),
        "What happens to the note lengths",
    );
    crate::views::menu_combo(
        ui,
        r,
        d.quant.mode.name(),
        Font::new(13),
        kit::State::hover(hov),
    );

    label(ui, lf, x0 + 46.0, y0 + 218.0, 1, t.text, "Levels");
    level_knobs(ui, s, x0, y0, 218.0, Knob::QLevel, false, false);
}

/// Quantize's Template box and Chop's Pattern box: the title, the file's name (from `name_x`, or past a wider title),
/// the folder button (a file dialog) and ▸ (the folder's menu).
fn score_box(
    ui: &mut Ui,
    x0: f32,
    y0: f32,
    title: &str,
    name_x: f32,
    name: &str,
    hints: [&'static str; 2],
) {
    let t = ui.t;
    let lf = Font::new(15);
    label(ui, lf, x0 + 16.0, y0 + 42.0, -1, t.text_dim, title);
    let name_x = name_x.max(22.0 + ui.c.text_width(lf, title));
    let f = ui.c.fit_font(lf, name, 210.0 - name_x);
    label(ui, f, x0 + name_x, y0 + 42.0, -1, t.text, name);
    for (r, act, hint) in [
        (
            Rect::new(x0 + 220.0, y0 + 31.0, 29.0, 22.0),
            Act::TemplateFolder,
            hints[0],
        ),
        (
            Rect::new(x0 + 251.0, y0 + 31.0, 19.0, 22.0),
            Act::TemplateMenu,
            hints[1],
        ),
    ] {
        let hov = ui.hit(r, Action::PianoDlg(act), hint);
        super::button_face(ui, r, if hov { Look::Hover } else { Look::Off });
        let ink = if hov { t.tx(0xffffff) } else { t.glyph };
        if act == Act::TemplateFolder {
            icons::draw(
                ui.c,
                Icon::Folder,
                Rect::new(r.cx() - 8.0, r.cy() - 8.0, 16.0, 16.0),
                ink,
            );
        } else {
            let open = ui.menu_open_at(r);
            ui.menu_caret(
                Rect::new(r.cx() - 6.0, r.cy() - 6.0, 12.0, 12.0),
                r,
                hov,
                open,
                ink,
            );
        }
    }
}

/// The six Levels knobs of Quantize, Chop and Randomize, their centres at window-relative `cy`: ringed in FL's colours,
/// their names under them; Randomize's are centred (`bipolar`) and greyed with their section (`dim`).
#[allow(clippy::too_many_arguments)]
fn level_knobs(
    ui: &mut Ui,
    s: &State,
    x0: f32,
    y0: f32,
    cy: f32,
    knob: fn(u8) -> Knob,
    bipolar: bool,
    dim: bool,
) {
    let t = ui.t;
    for (i, (&cx, &(name, _))) in [68.0, 103.0, 137.0, 175.0, 211.0, 249.0]
        .iter()
        .zip(crate::quantize::LEVELS.iter())
        .enumerate()
    {
        let id = KnobId::PianoDlg(knob(i as u8));
        let (cx, cy) = (x0 + cx, y0 + cy);
        if !dim {
            ui.hit(
                Rect::new(cx - 15.0, cy - 15.0, 30.0, 30.0),
                Action::Knob(id),
                s.knob_text(id),
            );
        }
        if dim {
            kit::knob(
                ui.c,
                t,
                cx,
                cy,
                13.0,
                s.knob_at(id, cx, cy, 16.0),
                bipolar,
                kit::KnobLook::Ring,
                kit::State::hover(false).with_disabled(true),
            );
        } else {
            super::knob(ui, cx, cy, 13.0, s.knob_at(id, cx, cy, 16.0), bipolar);
        }
        ui.c.stroke_circle(
            cx,
            cy,
            14.5,
            1.5,
            if dim {
                t.text_faint
            } else {
                t.h(super::arpeggiate::LEVEL_COLOURS[i])
            },
        );
        label(
            ui,
            Font::new(9),
            cx,
            cy + 23.0,
            0,
            if dim { t.text_faint } else { t.text_dim },
            name,
        );
    }
}

/// Chop (piano-chop.md §1): the Pattern box and the Options panel with the Time mul knob (a step per tick), the six
/// Levels knobs and the Absolute pattern and Group notes switches.
fn chop(ui: &mut Ui, s: &State, x0: f32, y0: f32) {
    let t = ui.t;
    let lf = Font::new(15);
    let (line, panel) = (t.s(0x16191a), t.s(0x272b2d));
    for (x, y, w, h) in [(7.0, 28.0, 267.0, 28.0), (7.0, 63.0, 267.0, 191.0)] {
        let r = Rect::new(x0 + x, y0 + y, w, h);
        ui.c.fill_rect(r, line);
        ui.c.fill_rect(r.inset(1.0), panel);
    }
    score_box(
        ui,
        x0,
        y0,
        "Pattern",
        59.0,
        &s.piano_dlg.chop_pat.0.name,
        ["Load a chopping pattern", "Pick a pattern"],
    );

    // The Options header: a tab with a slanted right edge.
    let f = Font::new(14).bold();
    let head = Rect::new(x0 + 8.0, y0 + 64.0, 265.0, 19.0);
    ui.c.fill_rect(head, t.s(0x232427));
    let right = head.x + ui.c.text_width(f, "Options") + 16.0;
    let mut g = Glyph::new();
    g.polygon(&[
        (head.x, head.y),
        (right, head.y),
        (right - 6.0, head.bottom()),
        (head.x, head.bottom()),
    ]);
    ui.c.glyph(t.s(0x1e2023), &g);
    label(ui, f, head.x + 5.0, head.cy(), -1, t.text, "Options");

    // Time mul: a ticked knob, one tick per step.
    label(ui, lf, x0 + 16.0, y0 + 103.0, -1, t.text, "Time mul");
    let (cx, cy) = (x0 + 88.0, y0 + 103.0);
    for i in 0..7 {
        let a = (-135.0 + 45.0 * i as f32).to_radians();
        let (sx, sy) = (a.sin(), -a.cos());
        ui.c.line(
            cx + sx * 17.0,
            cy + sy * 17.0,
            cx + sx * 20.0,
            cy + sy * 20.0,
            1.0,
            t.text_dim,
        );
    }
    lfo_knob(
        ui,
        s,
        cx,
        cy,
        14.0,
        Knob::ChopTimeMul,
        false,
        kit::KnobLook::Ball,
        false,
    );

    label(ui, lf, x0 + 16.0, y0 + 160.0, -1, t.text, "Levels");
    level_knobs(ui, s, x0, y0, 160.0, Knob::ChopLevel, false, false);
    switch(
        ui,
        s,
        x0,
        y0,
        21.0,
        214.0,
        Act::Absolute,
        "Absolute pattern",
        "Repeat the pattern from the song's start (off: from each note's start)",
        lf,
        false,
    );
    switch(
        ui,
        s,
        x0,
        y0,
        23.0,
        238.0,
        Act::Group,
        "Group notes",
        "Group the pieces of each note",
        Font::new(13),
        false,
    );
}

/// Randomize (piano-randomize.md §1): the Pattern section (Octave, Range, Key / scale, Length, Variation, Population,
/// Stack, Random portamento, Glue same notes, Seed) and the Levels section (six centred knobs, Reset before processing,
/// Bipolar, Seed), each switched in its heading; a section switched off is greyed and takes no clicks.
fn rand(ui: &mut Ui, s: &State, x0: f32, y0: f32) {
    let t = ui.t;
    let (lf, sf) = (Font::new(15), Font::new(13));
    let set = &s.piano_dlg.rand;
    let (p_off, l_off) = (!set.pattern, !set.levels);
    let ink = |off: bool| if off { t.text_faint } else { t.text };
    rand_section(
        ui,
        s,
        x0,
        y0,
        28.0,
        240.0,
        Act::RandPattern,
        "Pattern",
        "Pattern: write new notes over the pattern",
    );
    rand_section(
        ui,
        s,
        x0,
        y0,
        276.0,
        121.0,
        Act::RandLevels,
        "Levels",
        "Levels: randomize the notes' levels",
    );

    label(ui, lf, x0 + 72.0, y0 + 65.0, 1, ink(p_off), "Octave");
    spin(
        ui,
        s,
        x0 + 90.0,
        y0 + 65.0,
        Knob::RandOctave,
        set.octave,
        p_off,
    );
    label(ui, lf, x0 + 193.0, y0 + 65.0, 1, ink(p_off), "Range");
    spin(
        ui,
        s,
        x0 + 211.0,
        y0 + 65.0,
        Knob::RandRange,
        set.range,
        p_off,
    );
    label(ui, lf, x0 + 16.0, y0 + 95.0, -1, ink(p_off), "Key / scale");
    for (x, w, act, text, hint) in [
        (
            78.0,
            34.0,
            Act::KeyMenu,
            crate::limit::KEYS[usize::from(set.key % 12)],
            "Key: the lowest key's name",
        ),
        (
            114.0,
            121.0,
            Act::ScaleMenu,
            set.scale_name(),
            "Scale: the keys the new notes take",
        ),
    ] {
        let r = Rect::new(x0 + x, y0 + 86.0, w, 19.0);
        let hov = !p_off && ui.hit(r, Action::PianoDlg(act), hint);
        crate::views::menu_combo(ui, r, text, sf, kit::State::hover(hov).with_disabled(p_off));
    }
    label(ui, lf, x0 + 72.0, y0 + 141.0, 1, ink(p_off), "Length");
    lfo_knob(
        ui,
        s,
        x0 + 93.0,
        y0 + 141.0,
        13.0,
        Knob::RandLength,
        false,
        kit::KnobLook::Ball,
        p_off,
    );
    label(ui, lf, x0 + 193.0, y0 + 141.0, 1, ink(p_off), "Variation");
    lfo_knob(
        ui,
        s,
        x0 + 216.0,
        y0 + 141.0,
        13.0,
        Knob::RandVariation,
        true,
        kit::KnobLook::Ball,
        p_off,
    );
    label(ui, lf, x0 + 72.0, y0 + 187.0, 1, ink(p_off), "Population");
    lfo_knob(
        ui,
        s,
        x0 + 93.0,
        y0 + 187.0,
        14.0,
        Knob::RandPopulation,
        false,
        kit::KnobLook::Ring,
        p_off,
    );
    label(ui, lf, x0 + 193.0, y0 + 187.0, 1, ink(p_off), "Stack");
    spin(
        ui,
        s,
        x0 + 211.0,
        y0 + 187.0,
        Knob::RandStack,
        set.stack,
        p_off,
    );
    switch(
        ui,
        s,
        x0,
        y0,
        21.0,
        230.0,
        Act::Porta,
        "Random portamento",
        "Random portamento: some new notes get their portamento switch",
        sf,
        p_off,
    );
    switch(
        ui,
        s,
        x0,
        y0,
        21.0,
        248.0,
        Act::Glue,
        "Glue same notes",
        "Glue same notes: touching notes of one key become one",
        sf,
        p_off,
    );
    seeds(ui, x0, y0, 240.0, false, set.pattern_seed, p_off);

    label(ui, lf, x0 + 16.0, y0 + 322.0, -1, ink(l_off), "Levels");
    level_knobs(ui, s, x0, y0, 322.0, Knob::RandLevel, true, l_off);
    switch(
        ui,
        s,
        x0,
        y0,
        21.0,
        362.0,
        Act::ResetBefore,
        "Reset before processing",
        "Reset before processing: start from a new note's levels",
        sf,
        l_off,
    );
    switch(
        ui,
        s,
        x0,
        y0,
        21.0,
        381.0,
        Act::Bipolar,
        "Bipolar",
        "Bipolar: move the levels both ways (off: one way, the knob's)",
        sf,
        l_off,
    );
    seeds(ui, x0, y0, 371.0, true, set.levels_seed, l_off);
}

/// One of Randomize's sections: its panel from window-relative `y`, `h` high, and its heading band with the section's
/// switch and name, and FL's ^ (drawn only: the sections do not collapse, piano-randomize.md §6).
#[allow(clippy::too_many_arguments)]
fn rand_section(
    ui: &mut Ui,
    s: &State,
    x0: f32,
    y0: f32,
    y: f32,
    h: f32,
    act: Act,
    name: &str,
    hint: &'static str,
) {
    let t = ui.t;
    let full = Rect::new(x0 + 7.0, y0 + y, 267.0, h);
    let head = Rect::new(full.x, full.y, full.w, 20.0);
    ui.c.fill_rect(full, t.s(0x25272a));
    ui.c.fill_rect(head, t.s(0x232427));
    let f = Font::new(14).bold();
    let w = ui.c.text_width(f, name) + 30.0;
    let hov = ui.hit(
        Rect::new(head.x, head.y, w, head.h),
        Action::PianoDlg(act),
        hint,
    );
    led(ui, x0 + 16.0, head.cy(), s.piano_dlg.on(act), hov, false);
    label(
        ui,
        f,
        x0 + 27.0,
        head.cy(),
        -1,
        if hov { t.tx(0xffffff) } else { t.text },
        name,
    );
    kit::chevron(
        ui.c,
        head.right() - 10.0,
        head.cy(),
        4.5,
        Dir::Up,
        t.text_faint,
    );
}

/// One of Randomize's number boxes (Octave, Range, Stack) centred at screen (`cx`, `cy`): it turns like a knob, by the
/// wheel or a drag.
fn spin(ui: &mut Ui, s: &State, cx: f32, cy: f32, k: Knob, value: u8, dim: bool) {
    let t = ui.t;
    let id = KnobId::PianoDlg(k);
    let r = Rect::new(cx - 11.0, cy - 10.0, 22.0, 20.0);
    let hov = !dim && ui.hit(r, Action::Knob(id), s.knob_text(id));
    let (line, face) = (
        t.s(0x161819),
        if hov { t.s(0x2a2e31) } else { t.s(0x1e2022) },
    );
    ui.c.fill_rect(r, line);
    ui.c.fill_rect(r.inset(1.0), face);
    let ink = if dim {
        t.text_faint
    } else if hov {
        t.tx(0xffffff)
    } else {
        t.text
    };
    label(
        ui,
        Font::new(15),
        r.x + 8.0,
        r.cy(),
        0,
        ink,
        &value.to_string(),
    );
    kit::chevron(ui.c, r.right() - 5.0, r.cy() - 3.5, 2.5, Dir::Up, ink);
    kit::chevron(ui.c, r.right() - 5.0, r.cy() + 3.5, 2.5, Dir::Down, ink);
}

/// A Randomize section's Seed label and ‹ › buttons, centred on window-relative `cy`.
#[allow(clippy::too_many_arguments)]
fn seeds(ui: &mut Ui, x0: f32, y0: f32, cy: f32, levels: bool, seed: u32, dim: bool) {
    let t = ui.t;
    label(
        ui,
        Font::new(15),
        x0 + 224.0,
        y0 + cy,
        1,
        if dim { t.text_faint } else { t.text },
        "Seed",
    );
    for (x, up) in [(228.0, false), (249.0, true)] {
        let r = Rect::new(x0 + x, y0 + cy - 11.0, 19.0, 22.0);
        let hint = format!("{} seed (now {seed})", if up { "Next" } else { "Previous" });
        let hov = !dim && ui.hit(r, Action::PianoDlg(Act::Seed { levels, up }), hint);
        super::button_face(ui, r, if hov { Look::Hover } else { Look::Off });
        let ink = if dim {
            t.text_faint
        } else if hov {
            t.tx(0xffffff)
        } else {
            t.glyph
        };
        kit::chevron(
            ui.c,
            r.cx(),
            r.cy(),
            4.0,
            if up { Dir::Right } else { Dir::Left },
            ink,
        );
    }
}

/// One of LFO's or Quantize's knobs at screen (`cx`, `cy`); a grey one takes no clicks.
#[allow(clippy::too_many_arguments)]
fn lfo_knob(
    ui: &mut Ui,
    s: &State,
    cx: f32,
    cy: f32,
    r: f32,
    k: Knob,
    bipolar: bool,
    look: kit::KnobLook,
    dim: bool,
) {
    let id = KnobId::PianoDlg(k);
    let area = Rect::new(cx - r - 2.0, cy - r - 2.0, 2.0 * r + 4.0, 2.0 * r + 4.0);
    let hov = !dim && ui.hit(area, Action::Knob(id), s.knob_text(id));
    kit::knob(
        ui.c,
        ui.t,
        cx,
        cy,
        r,
        s.knob_at(id, cx, cy, r + 2.0),
        bipolar,
        look,
        kit::State::hover(hov).with_disabled(dim),
    );
}

/// One cycle of `shape` drawn into `r`.
fn wave(ui: &mut Ui, r: Rect, shape: crate::lfo::Shape, ink: ui::Color) {
    let pts: Vec<(f32, f32)> = match shape {
        crate::lfo::Shape::Square => vec![
            (0.0, 0.0),
            (0.0, 1.0),
            (0.5, 1.0),
            (0.5, -1.0),
            (1.0, -1.0),
            (1.0, 0.0),
        ],
        crate::lfo::Shape::Triangle => vec![(0.0, 0.0), (0.25, 1.0), (0.75, -1.0), (1.0, 0.0)],
        crate::lfo::Shape::Sine => (0..=24)
            .map(|i| i as f32 / 24.0)
            .map(|f| (f, (std::f32::consts::TAU * f).sin()))
            .collect(),
    };
    let pts: Vec<(f32, f32)> = pts
        .into_iter()
        .map(|(f, y)| (r.x + f * r.w, r.cy() - y * r.h / 2.0))
        .collect();
    ui.c.polyline(&pts, 1.5, ink);
}

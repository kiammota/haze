// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// The hint name of a control: its label, else its group's title.
fn name_of(label: &'static str, group: &'static str) -> &'static str {
    if !label.is_empty() {
        label
    } else if !group.is_empty() {
        group
    } else {
        "This option"
    }
}

pub(super) fn paint_row(
    ui: &mut Ui,
    s: &State,
    group: &'static str,
    row: &Row,
    g: Rect,
    y: f32,
    h: f32,
) {
    paint_row_at(ui, s, group, row, g, y, h, 0.0)
}

#[allow(clippy::too_many_arguments)]
fn paint_row_at(
    ui: &mut Ui,
    s: &State,
    group: &'static str,
    row: &Row,
    g: Rect,
    y: f32,
    h: f32,
    dx: f32,
) {
    let t = ui.t;
    let f = LABEL;
    let x0 = g.x + 12.0 + dx;
    let cy = y + h / 2.0;
    let lh = ui.c.line_height(f);
    let ty = (cy - lh / 2.0).round();
    match row {
        // Project ▸ Data folder's rows.
        _ if crate::views::data_folder::shows(group) => {
            crate::views::data_folder::paint_row(ui, s, row, g, x0, y, h)
        }
        // General ▸ Display's Thick lines works from 200 % scaling: below, greyed out, it says so.
        Row::Check(k, _)
            if *k == crate::prefs::THICK_LINES.label && !thick_lines_live(ui.c.scale) =>
        {
            check_greyed(ui, k, x0 + 10.0, cy, "Thick lines: from 200 % scaling")
        }
        // General ▸ System's association: the system's own "Open with" settings decide on macOS and Linux (spec:
        // ui/settings-choices.md "System: Associate project files with application").
        #[cfg(not(windows))]
        Row::Check(k, _) if *k == ASSOCIATE_CHECK => {
            check_greyed(ui, k, x0 + 10.0, cy, ASSOCIATE_ELSEWHERE)
        }
        // A check that is not available yet shows its default, greyed out.
        Row::Check(k, d) => check(ui, k, *d, x0 + 10.0, cy, live(k)),
        Row::Off(k, d) => check(ui, k, *d, x0 + 10.0, cy, false),
        Row::Check2(a, da, b, db) => {
            if g.w < layout::STACK_THRESHOLD {
                check(ui, a, *da, g.x + 22.0, y + 10.5, live(a));
                check(ui, b, *db, g.x + 22.0, y + 31.5, live(b));
            } else {
                let col2_x = g.x + (g.w * 0.52).clamp(210.0, 324.0);
                check(ui, a, *da, g.x + 22.0, cy, live(a));
                check(ui, b, *db, col2_x, cy, live(b));
            }
        }
        // The Audio page's device, rate and buffer combos and General's Animations open their menus.
        // An ASIO driver has no Windows mode: the Mode combo shows the one kept, greyed, and its hint says why.
        Row::Combo(v, w, label) if *label == MODE && s.settings.audio.asio_driver().is_some() => {
            let avail = (g.right() - 12.0 - x0).max(80.0);
            let bw = w.min((avail - 72.0).max(avail * 0.62)).max(70.0);
            let b = Rect::new(x0, y + 3.0, bw, 21.0);
            ui.hit(b, Action::Settings(SAct::Body), MODE_ASIO);
            crate::views::menu_combo(ui, b, v, f, kit::State::NORMAL);
            let lx = b.right() + 8.0;
            let max_lw = (g.right() - 12.0 - lx).max(0.0);
            let lw = ui.c.text_width(f, label).min(max_lw);
            ui.c.text_clip(f, lx, ty, max_lw, t.text, label);
            grey(ui, Rect::new(b.x, b.y, b.w + 8.0 + lw, b.h));
        }
        Row::Combo(v, w, label)
            if live_combo(label) || crate::prefs::find_combo(label).is_some() =>
        {
            // A combo declared in `crate::prefs` shows its choice.
            let v = match crate::prefs::find_combo(label) {
                Some(c) => crate::prefs::choice(c),
                None => v,
            };
            let avail = (g.right() - 12.0 - x0).max(80.0);
            let bw = if *label == SET_AS {
                w.min(avail)
            } else {
                w.min((avail - 72.0).max(avail * 0.62)).max(70.0)
            };
            let b = Rect::new(x0, y + 3.0, bw, 21.0);
            let hov = ui.hit(b, Action::Settings(SAct::Combo(label, b.x, b.bottom())), "");
            crate::views::menu_combo(ui, b, v, f, kit::State::hover(hov));
            // Project's "Set as" combo has no label beside it.
            if *label != SET_AS {
                let lx = b.right() + 8.0;
                let max_lw = (g.right() - 12.0 - lx).max(0.0);
                ui.c.text_clip(f, lx, ty, max_lw, if hov { t.glyph } else { t.text }, label);
            }
        }
        // Other combos and value boxes do not work yet. A combo keeps showing its value, greyed out.
        Row::Combo(v, w, label) => {
            let avail = (g.right() - 12.0 - x0).max(80.0);
            let bw = w.min((avail - 72.0).max(avail * 0.62)).max(70.0);
            let b = Rect::new(x0, y + 3.0, bw, 21.0);
            ui.off(b, name_of(label, group));
            crate::views::menu_combo(ui, b, v, f, kit::State::NORMAL);
            let lx = b.right() + 8.0;
            let max_lw = (g.right() - 12.0 - lx).max(0.0);
            let lw = ui.c.text_width(f, label).min(max_lw);
            ui.c.text_clip(f, lx, ty, max_lw, t.text, label);
            grey(ui, Rect::new(b.x, b.y, b.w + 8.0 + lw, b.h));
        }
        // Project ▸ Time settings as a time division, General ▸ Undo history ▸ Maximum undo levels: the wheel changes
        // the value (`App::settings_number`).
        Row::Value(v, label) if number_range(label).is_some() => {
            let b = Rect::new(x0, y + 3.0, 38.0, 21.0);
            let hov = ui.hit(b, Action::Settings(SAct::Number(label)), "");
            value_red(ui, b, v);
            ui.c.text(
                f,
                b.right() + 8.0,
                ty,
                if hov { t.glyph } else { t.text },
                label,
            );
        }
        Row::Value(v, label) => {
            let b = Rect::new(x0, y + 3.0, 38.0, 21.0);
            ui.off(b, name_of(label, group));
            value_red(ui, b, v);
            let lw = ui.c.text(f, b.right() + 8.0, ty, t.text, label);
            grey(ui, Rect::new(b.x, b.y, b.w + 8.0 + lw, b.h));
        }
        Row::ValueR(label, v) if number_range(label).is_some() => {
            let b = Rect::new(g.right() - 52.0, y + 3.0, 42.0, 21.0);
            let hov = ui.hit(b, Action::Settings(SAct::Number(label)), "");
            value_red(ui, b, v);
            ui.c.text_right(f, b.x - 8.0, ty, if hov { t.glyph } else { t.text }, label);
        }
        Row::ValueR(label, v) => {
            let b = Rect::new(g.right() - 52.0, y + 3.0, 42.0, 21.0);
            ui.off(b, name_of(label, group));
            value_red(ui, b, v);
            ui.c.text_right(f, b.x - 8.0, ty, t.text, label);
            let lw = ui.c.text_width(f, label);
            grey(ui, Rect::span(b.x - 8.0 - lw, b.right(), b.y, b.bottom()));
        }
        Row::Buttons(bs) => {
            let avail = (g.right() - 12.0 - x0).max(120.0);
            let mut x = x0;
            let mut by = y + 4.0;
            for &(label, w) in bs {
                let bw = w.min(avail);
                if x > x0 && (x - x0) + bw > avail + 0.5 {
                    x = x0;
                    by += 34.0;
                }
                let b = Rect::new(x, by, bw, 28.0);
                // Show ASIO panel works while an ASIO driver is open.
                let waits = label == SHOW_ASIO_PANEL && !s.settings.asio_open;
                let on = live(label) && !waits;
                let hov = on && ui.hit(b, Action::Settings(SAct::Button(label)), "");
                if waits {
                    ui.hit(b, Action::Settings(SAct::Body), PANEL_WAITS);
                } else if label == UPDATE_SCRIPTS {
                    ui.hit(b, Action::Settings(SAct::Body), NO_SCRIPTS);
                } else if !on {
                    ui.off(b, label);
                }
                if t.style.borderless {
                    ui.c.fill_rrect(b, 3.0, kit::face(t.s(0x313438), kit::State::hover(hov)));
                } else {
                    kit::bordered(
                        ui.c,
                        b,
                        2.0,
                        t.s(0x4d545a),
                        kit::face(t.s(0x2a2d30), kit::State::hover(hov)),
                    );
                }
                ui.c.text_center(Font::new(13), b, if hov { t.glyph } else { t.text }, label);
                if !on {
                    grey(ui, b);
                }
                x += bw + 8.0;
            }
        }
        // A slider declared in `crate::prefs` (General ▸ Display's Smoothing, Input's scrolling speeds): its handle is
        // at its value (no number shows); a click or a drag sets it (`App::pref_slider_press`), the wheel steps it.
        Row::Slider(label, _) if crate::prefs::find_slider(label).is_some() => {
            let Some(sl) = crate::prefs::find_slider(label) else {
                return;
            };
            let v = f32::from(crate::prefs::slider(sl)) / f32::from(sl.max.max(1));
            let tr = Rect::new(x0, cy - 2.0, 150.0, 4.0);
            let hov = ui.hit(
                Rect::span(tr.x - 9.0, tr.right() + 9.0, cy - 9.0, cy + 9.0),
                Action::Settings(SAct::Slider(label, tr.x, tr.w)),
                "",
            );
            slider_track(ui, tr, cy, v);
            ui.c.text(
                f,
                tr.right() + 12.0,
                ty,
                if hov { t.glyph } else { t.text },
                label,
            );
        }
        Row::Slider(label, v) => {
            let tr = Rect::new(x0, cy - 2.0, 150.0, 4.0);
            slider_track(ui, tr, cy, *v);
            let lw = ui.c.text(f, tr.right() + 12.0, ty, t.text, label);
            let r = Rect::span(tr.x - 9.0, tr.right() + 14.0 + lw, cy - 9.0, cy + 9.0);
            ui.off(r, name_of(label, group));
            grey(ui, r);
        }
        Row::List(cols, rows, n) => {
            let b = Rect::new(x0 - 4.0, y + 2.0, g.w - 16.0, h - 6.0);
            let edge = t.window_border.mix(t.window_body, 0.45);
            ui.c.fill_rrect(b, 4.0, edge);
            ui.c.fill_rrect(b.inset(1.0), 3.0, t.sunken_dark);
            let mut ry = b.y + 3.0;
            if cols.iter().any(|c| !c.0.is_empty()) {
                for (c, cx) in cols {
                    let max_w = (b.right() - 8.0 - (b.x + 8.0 + cx)).max(0.0);
                    ui.c.text_clip(Font::new(12), b.x + 8.0 + cx, ry, max_w, t.text_dim, c);
                }
                ry += 18.0;
            }
            for (i, cells) in rows.iter().take(*n).enumerate() {
                let rr = Rect::new(b.x + 3.0, ry + i as f32 * 17.0, b.w - 6.0, 17.0);
                if i % 2 == 1 {
                    ui.c.fill_rrect(rr, 2.0, t.window_body.with_alpha(70));
                }
                for (c, (_, cx)) in cells.iter().zip(cols.iter()) {
                    let max_w = (rr.w - cx - 10.0).max(0.0);
                    ui.c.text_clip(Font::new(13), rr.x + 5.0 + cx, rr.y + 1.0, max_w, t.text, c);
                }
            }
        }
        Row::Text(v, dim) => {
            let font = if *dim { Font::new(13) } else { f };
            let col = if *dim { t.text_dim } else { t.text };
            let max_w = (g.right() - 12.0 - x0).max(40.0);
            let per = if *dim { 16.0 } else { 18.0 };
            let spans = wrap(ui, font, v, max_w);
            let chars: Vec<char> = v.chars().collect();
            let mut ly = y + 2.0;
            for (start, len) in spans {
                if ly + per * 0.5 > y + h + 2.0 {
                    break;
                }
                let line: String = chars[start..start + len].iter().collect();
                ui.c.text_clip(font, x0, ly, max_w, col, line.trim_end());
                ly += per;
            }
        }
        Row::Big(v) => {
            let b = Rect::new(x0 - 4.0, y + 2.0, g.w - 16.0, 24.0);
            ui.c.fill_rect(b, t.s(0x1d1f21));
            let lh = ui.c.line_height(Font::new(14));
            ui.c.text_clip(
                Font::new(14),
                b.x + 6.0,
                (b.cy() - lh / 2.0).round(),
                b.w - 12.0,
                t.text,
                v,
            );
        }
        Row::Tiles(kind, names, sel) => {
            let previews = match kind {
                TileList::Themes => &s.settings.theme_previews,
            };
            let per_row = tiles_per_row(g.w);
            for (i, name) in names.iter().enumerate() {
                let (col, rowi) = ((i % per_row) as f32, (i / per_row) as f32);
                let b = Rect::new(
                    x0 + col * TILE_PITCH_X,
                    y + 4.0 + rowi * TILE_PITCH_Y,
                    TILE_W,
                    TILE_H,
                );
                let (act, hint) = if i >= s.settings.user_from {
                    (
                        SAct::Preset(i),
                        "Use your theme (right-click to rename, duplicate, delete or show it in its folder)",
                    )
                } else {
                    (
                        SAct::Preset(i),
                        "Use this theme's colours (right-click to duplicate)",
                    )
                };
                let hov = ui.hit(b, Action::Settings(act), hint);
                let inner = if t.style.borderless {
                    b
                } else {
                    let frame = if i == *sel {
                        t.a(0x2d7cd0)
                    } else if hov {
                        t.s(0x6e757c)
                    } else {
                        t.s(0x454b51)
                    };
                    ui.c.fill_rect(b, frame);
                    b.inset(1.5)
                };
                let pr = Rect::new(inner.x, inner.y, inner.w, TILE_PREVIEW_H);
                match previews.get(i) {
                    Some(p) => crate::views::theme_preview::paint(ui.c, p, pr),
                    None => ui.c.fill_rect(pr, t.s(0x1d1e1f)),
                }
                let nr = Rect::new(inner.x, pr.bottom(), inner.w, inner.h - pr.h);
                let name_bg = if t.style.borderless {
                    if i == *sel {
                        t.s(0x26292d)
                    } else if hov {
                        t.s(0x222528)
                    } else {
                        t.s(0x1d1e1f)
                    }
                } else {
                    t.s(0x1d1e1f)
                };
                ui.c.fill_rect(nr, name_bg);
                if t.style.borderless && i == *sel {
                    ui.c.fill_rect(Rect::new(nr.x, nr.bottom() - 2.0, nr.w, 2.0), t.a(0x2d7cd0));
                }
                let f = ui.c.fit_font(Font::new(13).bold(), name, nr.w - 6.0);
                ui.c.text_center(
                    f,
                    nr,
                    if t.style.borderless && i == *sel {
                        t.tx(0xffffff)
                    } else {
                        t.text
                    },
                    name,
                );
            }
        }
        // The applied theme's text is hard to read on some of its surfaces (`crate::theme_library::readability`).
        Row::ThemeWarn => {
            let b = Rect::new(x0, y + 4.0, 80.0, 28.0);
            let hov = ui.hit(
                b,
                Action::Settings(SAct::Button(FIX_TEXT)),
                "Change the text colour so it reads on every surface",
            );
            if t.style.borderless {
                ui.c.fill_rrect(b, 3.0, kit::face(t.s(0x313438), kit::State::hover(hov)));
            } else {
                kit::bordered(
                    ui.c,
                    b,
                    2.0,
                    t.s(0x4d545a),
                    kit::face(t.s(0x2a2d30), kit::State::hover(hov)),
                );
            }
            ui.c.text_center(
                Font::new(13),
                b,
                if hov { t.glyph } else { t.text },
                FIX_TEXT,
            );
            let warn = Color::rgb(0xffb020);
            let (cx, cy) = (b.right() + 20.0, cy);
            ui.c.fill_circle(cx, cy, 8.0, warn);
            ui.c.text_center(
                Font::new(13).bold(),
                Rect::new(cx - 8.0, cy - 8.0, 16.0, 16.0),
                Color::rgb(0x1a1a1a),
                "!",
            );
            ui.c.text_clip(
                f,
                cx + 14.0,
                ty,
                g.right() - 12.0 - (cx + 14.0),
                t.text,
                "Text is hard to read on some surfaces with these colours.",
            );
        }
        Row::WaveGradient => {
            use crate::theme_adjust as adj;
            let stops = adj::wave_stops(&adj::applied_text(s));
            let label_font = Font::new(12);
            let track = Rect::new(
                x0 + 6.0,
                y + 23.0,
                (g.right() - 18.0 - x0 - 6.0).max(12.0),
                16.0,
            );
            ui.c.text(label_font, track.x, y + 2.0, t.text_dim, "Bass  50 Hz");
            let high = "Treble  10 kHz";
            let high_x = track.right() - ui.c.text_width(label_font, high);
            ui.c.text(label_font, high_x, y + 2.0, t.text_dim, high);
            let mut gradient: Vec<_> = stops.iter().map(|&(_, pos, color)| (pos, color)).collect();
            gradient.sort_by(|a, b| a.0.total_cmp(&b.0));
            let columns = track.w.ceil() as usize;
            for x in 0..columns {
                let pos = x as f32 / (columns - 1).max(1) as f32;
                let color = theme::waves::gradient_at(&gradient, pos);
                ui.c.fill_rect(Rect::new(track.x + x as f32, track.y, 1.0, track.h), color);
            }
            ui.c.stroke_rrect(track, 0.0, 1.0, t.window_border);
            for (i, &(_, pos, color)) in stops.iter().enumerate() {
                let x = track.x + pos * track.w;
                let handle = Rect::new(x - 5.0, track.bottom(), 10.0, 12.0);
                let hov = ui.hit(
                    handle,
                    Action::Settings(SAct::WaveStop(i as u8, track.x, track.w)),
                    format!(
                        "{} - drag to change frequency",
                        adj::wave_frequency_label(pos)
                    ),
                );
                ui.c.fill_rect(handle, if hov { t.accent } else { color });
                ui.c.stroke_rrect(handle, 0.0, 1.0, t.window_border);
                ui.c.fill_rect(
                    Rect::new(x - 1.0, track.y, 2.0, track.h + 4.0),
                    t.window_border,
                );
            }
            let columns = layout::wave_columns(g.w);
            let width = (g.right() - 12.0 - x0 - 6.0 * (columns - 1) as f32) / columns as f32;
            let mut ordered: Vec<_> = stops.iter().enumerate().collect();
            ordered.sort_by(|a, b| a.1.1.total_cmp(&b.1.1));
            for (cell, (i, &(_, pos, color))) in ordered.into_iter().enumerate() {
                let b = Rect::new(
                    x0 + (cell % columns) as f32 * (width + 6.0),
                    y + 57.0 + (cell / columns) as f32 * 28.0,
                    width,
                    24.0,
                );
                let label = adj::wave_frequency_label(pos);
                let hov = ui.hit(
                    b,
                    Action::Settings(SAct::Swatch(adj::WAVES as u8, i as u8)),
                    format!("Edit the colour at {label}"),
                );
                let selected = s
                    .settings
                    .picker
                    .as_ref()
                    .is_some_and(|p| p.swatch == adj::WAVES && p.part == i);
                ui.c.fill_rrect(
                    b,
                    3.0,
                    if selected || hov {
                        t.button_hi
                    } else {
                        t.button
                    },
                );
                ui.c.stroke_rrect(
                    b,
                    3.0,
                    1.0,
                    if selected || hov {
                        t.accent
                    } else {
                        t.window_border
                    },
                );
                ui.c.fill_rrect(Rect::new(b.x + 4.0, b.y + 4.0, 18.0, 16.0), 2.0, color);
                ui.c.text_clip(
                    label_font,
                    b.x + 26.0,
                    b.y + 4.0,
                    (b.w - 28.0).max(0.0),
                    t.text,
                    &label,
                );
            }
        }
        Row::WaveBands => {
            for (i, (color, label)) in [
                (theme::waves::LOW, "Bass  below 250 Hz"),
                (theme::waves::MID, "Mids  250 Hz to 4 kHz"),
                (theme::waves::HIGH, "Treble  above 4 kHz"),
            ]
            .into_iter()
            .enumerate()
            {
                let top = y + 3.0 + i as f32 * 24.0;
                ui.c.fill_rrect(Rect::new(x0, top + 2.0, 22.0, 16.0), 2.0, color);
                ui.c.text(Font::new(12), x0 + 30.0, top + 1.0, t.text, label);
            }
        }
        // The applied theme's values and colours, edited live (spec: ui/theme-presets.md §C, `crate::theme_adjust`).
        Row::ThemeKnobs => {
            use crate::theme_adjust::{self as adj, KNOBS, SWATCHES};
            let text = adj::applied_text(s);
            let th = theme::FlTheme::parse(&text);
            for (i, k) in KNOBS.iter().enumerate() {
                let cx = x0 + 28.0 + i as f32 * 61.0;
                let v = adj::knob_value(&th, i);
                let act = Action::Settings(SAct::ThemeKnob(i as u8));
                let held = ui.held(&act);
                let hint = format!(
                    "{} (drag or scroll; middle click: the theme's own value)",
                    k.text(v)
                );
                let hov = ui.hit(Rect::new(cx - 28.0, y + 4.0, 56.0, 58.0), act, hint);
                kit::knob(
                    ui.c,
                    t,
                    cx,
                    y + 24.0,
                    14.0,
                    k.pos(v),
                    true,
                    kit::KnobLook::Ring,
                    kit::State::hover(hov || held),
                );
                ui.c.text_center(
                    Font::new(13),
                    Rect::new(cx - 30.0, y + 42.0, 60.0, 18.0),
                    t.text,
                    k.label,
                );
            }
            let open = s.settings.picker.as_ref().map(|p| p.swatch);
            for (i, k) in SWATCHES.iter().enumerate() {
                let (cx, cy) = (x0 + 28.0 + i as f32 * 61.0, y + 92.0);
                let parts = adj::parts(&text, i);
                let cr = Rect::new(cx - 16.0, cy - 16.0, 32.0, 32.0);
                let hint = format!("{k} colour: click to pick");
                let hov = if i == adj::STEPS {
                    let l = ui.hit(
                        Rect::new(cr.x, cr.y, 16.0, 32.0),
                        Action::Settings(SAct::Swatch(i as u8, 0)),
                        format!("{k} colour (even groups): click to pick"),
                    );
                    let r = ui.hit(
                        Rect::new(cx, cr.y, 16.0, 32.0),
                        Action::Settings(SAct::Swatch(i as u8, 1)),
                        format!("{k} colour (odd groups): click to pick"),
                    );
                    l || r
                } else {
                    ui.hit(cr, Action::Settings(SAct::Swatch(i as u8, 0)), hint)
                };
                let ring = if open == Some(i) {
                    t.a(0x2d7cd0)
                } else if hov {
                    t.s(0x8a8c8e)
                } else {
                    t.s(0x111213)
                };
                ui.c.fill_circle(cx, cy, 16.0, ring);
                pie(
                    ui.c,
                    cx,
                    cy,
                    14.5,
                    &parts.iter().map(|p| p.colour).collect::<Vec<_>>(),
                );
                ui.c.text_center(
                    Font::new(13),
                    Rect::new(cx - 30.0, y + 110.0, 60.0, 18.0),
                    t.text,
                    k,
                );
            }
        }
        Row::Gap(_) => {}
        Row::Pair(a, b) => {
            if g.w < layout::STACK_THRESHOLD {
                let ha = row_h(a, g.w);
                let hb = row_h(b, g.w);
                paint_row_at(ui, s, group, a, g, y, ha, 0.0);
                paint_row_at(ui, s, group, b, g, y + ha, hb, 0.0);
            } else {
                let col2 = (g.w * 0.5).clamp(200.0, 304.0);
                paint_row_at(ui, s, group, a, g, y, h, 0.0);
                paint_row_at(ui, s, group, b, g, y, h, col2);
            }
        }
        Row::Folders(list) => folders(ui, list, Rect::new(x0 - 4.0, y + 2.0, g.w - 16.0, h - 6.0)),
        Row::Ppi => ppi_ruler(ui, s, x0, cy),
        Row::SearchFolders(_) => {
            search_folders(ui, s, Rect::new(x0 - 4.0, y + 2.0, g.w - 16.0, h - 6.0))
        }
        Row::Prefer(cur) => prefer(ui, *cur, x0, y, ty),
        Row::ScanProgress => {
            let track = Rect::new(x0, y + 3.0, g.w - 24.0, 16.0);
            kit::sunken(ui.c, t, track, t.s(0x161819));
            let label = if let Some(p) = &s.plugdb.progress {
                if p.total > 0 {
                    let frac = (p.done as f32 / p.total as f32).clamp(0.0, 1.0);
                    let fill_w = ((track.w - 2.0) * frac).max(4.0);
                    ui.c.fill_rrect(
                        Rect::new(track.x + 1.0, track.y + 1.0, fill_w, track.h - 2.0),
                        2.0,
                        t.accent,
                    );
                } else {
                    let fill_w = (track.w * 0.25).max(12.0);
                    ui.c.fill_rrect(
                        Rect::new(track.x + 1.0, track.y + 1.0, fill_w, track.h - 2.0),
                        2.0,
                        t.accent.with_alpha(160),
                    );
                }
                s.plugdb.status_line()
            } else {
                String::new()
            };
            let lh12 = ui.c.line_height(Font::new(12));
            ui.c.text_clip(
                Font::new(12),
                track.x + 6.0,
                (track.cy() - lh12 / 2.0).round(),
                track.w - 12.0,
                t.text,
                &label,
            );
        }
        Row::Table => table(ui, s, Rect::new(x0 - 4.0, y + 2.0, g.w - 16.0, h - 4.0)),
        Row::Dim(name, r) => {
            paint_row_at(ui, s, group, r, g, y, h, dx);
            let b = Rect::span(x0 - 4.0, g.right() - 8.0, y, y + h);
            ui.off(b, name);
            grey(ui, b);
        }
        Row::Edit(field, w) => {
            let w = if *w > 0.0 {
                *w
            } else {
                g.right() - 8.0 - (x0 - 4.0)
            };
            let b = Rect::new(x0 - 4.0, y + 2.0, w, h - 4.0);
            info_box(ui, s, *field, b);
            // The genre button (▸ at the box's right end) opens the genre menu (spec: ui/settings-choices.md "Info").
            if *field == InfoField::Genre {
                let a = Rect::new(b.right() + 4.0, b.y, 22.0, b.h);
                let hov = ui.hit(
                    a,
                    Action::Settings(SAct::Genres(a.x, a.bottom())),
                    "MP3 music genres",
                );
                crate::views::menu_combo(ui, a, "", f, kit::State::hover(hov));
            }
        }
        // Four lines of small grey text at the bottom left, beside the Reset working time button (spec:
        // ui/settings-choices.md "Info"), which sits at the bottom right and is drawn as a `Row::Buttons` there.
        Row::InfoFooter(lines) => {
            let bx = g.right() - 8.0 - 150.0;
            let by = y + h - 36.0;
            for (i, line) in lines.iter().enumerate() {
                let ly = y + 4.0 + i as f32 * FOOTER_LINE_H;
                let right = if ly + FOOTER_LINE_H > by + 4.0 {
                    bx - 12.0
                } else {
                    g.right() - 8.0
                };
                ui.c.text_clip(Font::new(13), x0, ly, right - x0, t.text_dim, line);
            }
            paint_row_at(
                ui,
                s,
                group,
                &Row::Buttons(vec![(RESET_WORK_TIME, 150.0)]),
                g,
                by,
                36.0,
                bx - g.x - 12.0,
            );
        }
        Row::DataFolder => crate::views::data_folder::paint_row(ui, s, row, g, x0, y, h),
        Row::FactoryFolder => crate::views::factory_folder::paint_row(ui, g, x0, y, h),
        Row::Midi(m) => crate::views::midi_page::paint_row(ui, s, *m, g, x0, y, h),
        // As Steinberg provides it, with the notice beside it in the page's own font (its usage guidelines §14).
        Row::AsioLogo => {
            let Some((iw, ih, px)) = asio_logo() else {
                return;
            };
            let r = Rect::new(
                x0,
                y + 2.0,
                (ASIO_LOGO_H * *iw as f32 / *ih as f32).round(),
                ASIO_LOGO_H,
            );
            ui.c.image(r, *iw, *ih, px);
            let small = Font::new(13);
            let lh = ui.c.line_height(small);
            let ty = (r.cy() - lh).round();
            ui.c.text(
                small,
                r.right() + 8.0,
                ty,
                t.text_dim,
                "ASIO is a registered trademark of",
            );
            ui.c.text(
                small,
                r.right() + 8.0,
                ty + lh,
                t.text_dim,
                "Steinberg Media Technologies GmbH.",
            );
        }
        Row::ShortcutItem(idx) => {
            if let Some(combo) = crate::shortcuts::ROWS.get(*idx) {
                let b = Rect::new(x0, y + 4.0, 118.0, 21.0);
                let val = crate::prefs::choice(combo);
                let hov = ui.hit(
                    b,
                    Action::Settings(SAct::ShortcutCombo(*idx, b.x, b.bottom())),
                    combo.label,
                );
                crate::views::menu_combo(ui, b, val, f, kit::State::hover(hov));
                ui.c.text_clip(
                    f,
                    b.right() + 10.0,
                    ty,
                    g.right() - 12.0 - (b.right() + 10.0),
                    if hov { t.glyph } else { t.text },
                    combo.label,
                );
            }
        }
        Row::ShortcutRef(action, chord) => {
            let bw = (ui.c.text_width(Font::new(12), chord) + 14.0).max(52.0);
            let pill = Rect::new(g.right() - 14.0 - bw, y + 3.0, bw, 18.0);
            ui.c.fill_rrect(pill, 3.0, t.sunken_dark);
            ui.c.stroke_rrect(pill, 3.0, 1.0, t.window_border.mix(t.window_body, 0.4));
            ui.c.text_center(Font::new(12), pill, t.text, chord);
            ui.c.text_clip(f, x0, ty, pill.x - 10.0 - x0, t.text_dim, action);
        }
        Row::Binding(slot, chord) => {
            use crate::shortcuts::bindings::COMMANDS;
            let command = &COMMANDS[slot.command];
            let recording = s.settings.bindings.recording == Some(*slot);
            let conflict = s.settings.bindings.conflicting(*slot).is_some();
            let reset = Rect::new(g.right() - 61.0, y + 4.0, 49.0, 21.0);
            let key = Rect::new(reset.x - 132.0, y + 4.0, 124.0, 21.0);
            let hov = ui.hit(
                key,
                Action::Settings(SAct::RecordBinding(*slot)),
                "Record shortcut",
            );
            kit::combo(
                ui.c,
                t,
                key,
                if recording {
                    "Recording..."
                } else if chord.is_empty() {
                    "Add shortcut"
                } else {
                    chord
                },
                Font::new(12),
                kit::State::hover(hov),
            );
            if conflict {
                ui.c.stroke_rrect(key, 3.0, 1.0, t.h(0xd64b50));
            }
            let rh = ui.hit(
                reset,
                Action::Settings(SAct::ResetBinding(*slot)),
                "Restore default shortcut",
            );
            kit::button(ui.c, t, reset, kit::State::hover(rh));
            ui.c.text_center(
                Font::new(12),
                reset,
                if rh { t.glyph } else { t.text },
                "Reset",
            );
            let label = if slot.index == 0 {
                command.label
            } else {
                "Additional shortcut"
            };
            ui.c.text_clip(
                f,
                x0,
                ty,
                key.x - x0 - 8.0,
                if conflict { t.h(0xe05b60) } else { t.text },
                label,
            );
        }
        Row::BindingConflict => {
            if let Some((_, _, other)) = &s.settings.bindings.pending {
                let label = crate::shortcuts::bindings::COMMANDS[other.command].label;
                let cancel = Rect::new(g.right() - 70.0, y + 5.0, 58.0, 25.0);
                let replace = Rect::new(cancel.x - 72.0, y + 5.0, 64.0, 25.0);
                for (r, title, accept) in [(replace, "Replace", true), (cancel, "Cancel", false)] {
                    let hov = ui.hit(r, Action::Settings(SAct::ResolveBinding(accept)), "");
                    kit::button(ui.c, t, r, kit::State::hover(hov));
                    ui.c.text_center(Font::new(12), r, t.text, title);
                }
                ui.c.text_clip(
                    Font::new(12),
                    x0,
                    ty,
                    replace.x - x0 - 8.0,
                    t.h(0xe05b60),
                    &format!("Used by {label}"),
                );
            }
        }
        Row::MotionTuning => {
            let compact = g.w < 450.0;
            let per_row = if compact { 46.0 } else { 28.0 };
            let header_h = 22.0;
            let table_w = (g.right() - 12.0 - x0).max(160.0);
            let table_h = header_h + crate::motion::TUNING_PARAMS.len() as f32 * per_row + 4.0;
            let box_r = Rect::new(x0, y + 2.0, table_w, table_h);
            let edge = t.window_border.mix(t.window_body, 0.35);
            ui.c.fill_rrect(box_r, 4.0, t.sunken_dark);
            ui.c.stroke_rrect(box_r, 4.0, 1.0, edge);

            // Header bar
            let hdr = Rect::new(
                box_r.x + 1.0,
                box_r.y + 1.0,
                (box_r.w - 2.0).max(0.0),
                header_h - 1.0,
            );
            ui.c.fill_rect(hdr, t.window_body.mix(t.sunken_dark, 0.35));
            ui.c.fill_rect(
                Rect::new(
                    box_r.x + 1.0,
                    box_r.y + header_h,
                    (box_r.w - 2.0).max(0.0),
                    1.0,
                ),
                edge,
            );
            let hf = Font::new(11);
            let hty = (hdr.cy() - ui.c.line_height(hf) / 2.0).round();
            let ctrl_w = 128.0_f32.min(table_w * 0.48);
            let label_w = if compact {
                (table_w - ctrl_w - 20.0).max(70.0)
            } else {
                (table_w * 0.30).clamp(108.0, 156.0)
            };
            ui.c.text(hf, box_r.x + 8.0, hty, t.text_dim, "Parameter");
            if !compact {
                ui.c.text(
                    hf,
                    box_r.x + 10.0 + label_w,
                    hty,
                    t.text_dim,
                    "Live response",
                );
            }
            ui.c.text_right(
                hf,
                box_r.right() - 8.0,
                hty,
                t.text_dim,
                "Value (click to type)",
            );

            let val_f = Font::new(12);
            let val_lh = ui.c.line_height(val_f);
            let btn_w = 18.0;
            let unit_w = 24.0;
            let input_w = (ctrl_w - btn_w * 2.0 - unit_w - 8.0).clamp(44.0, 68.0);

            for (i, p) in crate::motion::TUNING_PARAMS.iter().enumerate() {
                let ry = box_r.y + header_h + 2.0 + i as f32 * per_row;
                let row_r = Rect::new(box_r.x + 1.0, ry, (box_r.w - 2.0).max(0.0), per_row);
                if i % 2 == 1 {
                    ui.c.fill_rect(row_r, t.window_body.with_alpha(28));
                }
                let val = crate::motion::tuning_get(i);
                let norm = ((val - p.min) / (p.max - p.min).max(1e-6)).clamp(0.0, 1.0);
                let modified = (val - p.default).abs() > p.step * 0.05;

                // Right-aligned controls: [-] [input] [+] unit
                let unit_r = Rect::new(box_r.right() - 6.0 - unit_w, ry + 3.0, unit_w, 20.0);
                let plus_r = Rect::new(unit_r.x - 2.0 - btn_w, ry + 3.0, btn_w, 20.0);
                let inp_r = Rect::new(plus_r.x - 3.0 - input_w, ry + 3.0, input_w, 20.0);
                let minus_r = Rect::new(inp_r.x - 3.0 - btn_w, ry + 3.0, btn_w, 20.0);

                // Parameter label
                let l_y = (ry + 13.0 - ui.c.line_height(f) / 2.0).round();
                let l_max = (if compact {
                    minus_r.x - 6.0
                } else {
                    box_r.x + 8.0 + label_w
                } - (box_r.x + 8.0))
                    .max(24.0);
                let l_col = if modified { t.accent } else { t.text };
                ui.c.text_clip(f, box_r.x + 8.0, l_y, l_max, l_col, p.label);

                // Responsive slider track
                let tr = if compact {
                    Rect::new(box_r.x + 10.0, ry + 26.0, (box_r.w - 20.0).max(40.0), 16.0)
                } else {
                    let sx = box_r.x + 12.0 + label_w;
                    let sw = (minus_r.x - 10.0 - sx).max(36.0);
                    Rect::new(sx, ry + 4.0, sw, 18.0)
                };
                let tip = format!(
                    "{} ({}) — {}..{} {} (default {}, wheel/drag/type)",
                    p.label,
                    p.key,
                    crate::motion::tuning_format_num(i, p.min),
                    crate::motion::tuning_format_num(i, p.max),
                    p.unit,
                    crate::motion::tuning_format_num(i, p.default),
                );
                let _shov = ui.hit(
                    tr,
                    Action::Settings(SAct::MotionSlider(i, tr.x, tr.w)),
                    tip.clone(),
                );
                slider_track(ui, tr, tr.cy(), norm);

                // Step - button (same kit button style)
                let mhov = ui.hit(
                    minus_r,
                    Action::Settings(SAct::MotionStep(i, -1)),
                    format!("Decrease {}", p.label),
                );
                if t.style.borderless {
                    ui.c.fill_rrect(
                        minus_r,
                        3.0,
                        kit::face(t.s(0x313438), kit::State::hover(mhov)),
                    );
                } else {
                    kit::bordered(
                        ui.c,
                        minus_r,
                        2.0,
                        t.s(0x4d545a),
                        kit::face(t.s(0x2a2d30), kit::State::hover(mhov)),
                    );
                }
                ui.c.text_center(val_f, minus_r, if mhov { t.glyph } else { t.text }, "-");

                // Controlled numeric/alphanumeric input box
                let editing = matches!(s.settings.motion_edit, Some((ei, ..)) if ei == i);
                let ihov = ui.hit(inp_r, Action::Settings(SAct::MotionEdit(i)), tip);
                ui.c.fill_rrect(inp_r, 3.0, t.window_body.mix(t.sunken_dark, 0.65));
                let iedge = if editing {
                    t.accent
                } else if ihov {
                    t.window_border
                } else {
                    edge
                };
                ui.c.stroke_rrect(inp_r, 3.0, if editing { 1.5 } else { 1.0 }, iedge);
                let iy = (inp_r.cy() - val_lh / 2.0).round();
                let inner = Rect::new(
                    inp_r.x + 4.0,
                    inp_r.y + 1.0,
                    (inp_r.w - 8.0).max(0.0),
                    inp_r.h - 2.0,
                );
                if let Some((ei, ref buf, cur, anc)) = s.settings.motion_edit
                    && ei == i
                {
                    let style = crate::line_edit::Style {
                        font: val_f,
                        text: t.text,
                        sel_bg: t.accent.with_alpha(95),
                        sel_text: Some(t.text),
                        caret: t.accent,
                        caret_w: 1.5,
                        sel_pad_x: 1.0,
                        sel_inset_y: 1.0,
                        caret_inset_y: 1.0,
                    };
                    let anchor = anc.filter(|&a| a != cur);
                    crate::line_edit::draw(ui, style, inner, iy, buf, cur, anchor, true, None);
                } else {
                    let num = crate::motion::tuning_format_num(i, val);
                    ui.c.text_right(
                        val_f,
                        inner.right(),
                        iy,
                        if modified { t.accent } else { t.text },
                        &num,
                    );
                }

                // Step + button (same kit button style)
                let phov = ui.hit(
                    plus_r,
                    Action::Settings(SAct::MotionStep(i, 1)),
                    format!("Increase {}", p.label),
                );
                if t.style.borderless {
                    ui.c.fill_rrect(
                        plus_r,
                        3.0,
                        kit::face(t.s(0x313438), kit::State::hover(phov)),
                    );
                } else {
                    kit::bordered(
                        ui.c,
                        plus_r,
                        2.0,
                        t.s(0x4d545a),
                        kit::face(t.s(0x2a2d30), kit::State::hover(phov)),
                    );
                }
                ui.c.text_center(val_f, plus_r, if phov { t.glyph } else { t.text }, "+");

                // Unit
                let uy = (unit_r.cy() - ui.c.line_height(hf) / 2.0).round();
                ui.c.text_right(hf, unit_r.right(), uy, t.text_dim, p.unit);
            }
        }
    }
}

/// The ASIO Compatible Logo from the ASIO SDK (`asiosdk/logo`, unchanged), decoded once.
#[cfg(windows)]
pub fn asio_logo() -> Option<&'static (usize, usize, Vec<u32>)> {
    static LOGO: std::sync::OnceLock<Option<(usize, usize, Vec<u32>)>> = std::sync::OnceLock::new();
    LOGO.get_or_init(|| {
        ui::Canvas::decode_png(include_bytes!(
            "../../../asiosdk/logo/ASIO-compatible-logo-Steinberg-TM-BW.png"
        ))
    })
    .as_ref()
}

/// Builds without ASIO show no logo.
#[cfg(not(windows))]
pub fn asio_logo() -> Option<&'static (usize, usize, Vec<u32>)> {
    None
}

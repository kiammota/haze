// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

pub(super) fn slot_panel(ui: &mut Ui, s: &State, r: Rect) {
    let t = ui.t;
    ui.c.fill_rect(r, ui.t.s(0x2e3133));
    ui.c.fill_rect(Rect::new(r.x - 1.0, r.y, 1.0, r.h), ui.t.s(0x1b1e20));
    ui.hit(r, Action::Swallow, "");
    let n = s.selected_mixer;
    let track = s.session.project.mixer.iter().find(|m| m.index == n);
    let title = match track.and_then(|m| m.name.clone()) {
        Some(nm) => format!("Mixer - {nm}"),
        None if n == 0 => "Mixer - Master".into(),
        None => format!("Mixer - Bus {n}"),
    };
    ui.c.fill_rect(Rect::new(r.x, r.y, r.w, 23.0), t.window_title);
    ui.c.text_clip(Font::new(17), r.x + 1.0, r.y + 2.0, r.w - 70.0, ui.t.tx(0xd4dade), &title);
    ui.hit(Rect::new(r.x, r.y, r.w, 23.0), Action::WinDrag(Win::Mixer), "Drag to move");
    window_buttons(ui, s, Win::Mixer, r.right() - 58.0, r.y, ui.t.tx(0xd4dade), ui.t.tx(0xffffff));
    if r.h < 2.0 * TITLE_H {
        return;
    }
    // Squish: the slot rows and the equalizer graph shrink with the height (the knob rows under
    // the graph are dropped when they no longer fit); the top and bottom rows keep their size.
    let room = r.h - 125.0;
    let kp = ((room - 15.0) / 503.0).clamp(0.3, 1.0);
    let knobs = room >= 579.0;
    let q = kp.max(0.55);
    // Input row: the record-source icon with its label, the input combo, the input latency clock (not available yet:
    // greyed out). Spec: audio/track-io.md §1.1, §2.3.
    let input_bg = ui.t.s(0x2b2e30);
    ui.c.fill_rect(Rect::new(r.x, r.y + 23.0, r.w, 36.0), input_bg);
    let io = track.map_or((-1, model::REC_POST_EQ), |m| (m.audio_in, m.rec_source));
    let icon = Rect::new(r.x + 3.0, r.y + 28.0, 21.0, 23.0);
    let hov = ui.hit(icon, Action::Mix(MHit::RecSource), "Select what is included when recording audio");
    // Grey while no input is chosen, orange once one is.
    let ink = ui.hover_ink(hov, icon, if io.0 >= 0 { ui.t.h(0xf09a28) } else { ui.t.s(0x5a6266) }, ui.t.tx(0xffffff));
    let mut g = Glyph::new();
    g.polygon(&[
        (r.x + 7.0, r.y + 32.0),
        (r.x + 13.0, r.y + 32.0),
        (r.x + 18.0, r.y + 37.5),
        (r.x + 13.0, r.y + 43.0),
        (r.x + 7.0, r.y + 43.0),
    ]);
    ui.c.glyph(ink, &g);
    let label = mx::REC_SOURCES.get(usize::from(io.1)).map_or("", |s| s.1);
    let lf = Font::new(9).bold();
    let lw = ui.c.text_width(lf, label);
    ui.c.text(lf, r.x + 12.5 - lw / 2.0, r.y + 43.0, ink, label);
    let (text, any) = mx::input_label(&s.session, n);
    let combo = Rect::new(r.x + 27.0, r.y + 28.0, 159.0, 23.0);
    if any {
        let hov = ui.hit(combo, Action::Mix(MHit::Input), "Audio input source");
        ui::kit::combo(ui.c, ui.t, combo, &text, Font::new(17), ui::kit::State::hover(hov));
    } else {
        off_combo(ui, combo, "Audio input source", &text, input_bg);
    }
    let clock = Rect::new(r.x + 192.0, r.y + 29.0, 21.0, 21.0);
    let lat = mx::track(&s.session, n).map_or(0.0, |m| m.latency_in);
    let hov = ui.hit(clock, Action::Mix(MHit::InLatency), format!("Input latency  {}", mx::latency_text(lat)));
    let mut g = Glyph::new();
    g.ring(r.x + 202.0, r.y + 39.5, 8.5, 1.8).rect(r.x + 201.2, r.y + 34.0, 1.6, 6.5).rect(
        r.x + 201.2,
        r.y + 38.9,
        5.0,
        1.6,
    );
    let ink =
        ui.hover_ink(hov, clock, if lat != 0.0 { ui.t.h(0xf09a28) } else { ui.t.tx(0xd4dade) }, ui.t.tx(0xffffff));
    ui.c.glyph(ink, &g);

    // Independently scrollable effect slot chain (initially 30 slots, dynamically extensible via "+").
    let slots_y = r.y + 61.0;
    let slots_h = 330.0 * kp;
    let slots_rect = Rect::new(r.x, slots_y, r.w, slots_h);
    let row_h = 28.0 * kp;
    let pitch = 33.0 * kp;
    let sb_w = 8.0;
    let row_w = r.w - sb_w - 3.0;
    let n_slots = track.map_or(model::DEFAULT_MIXER_SLOTS, |m| m.slots.len());
    let compact = crate::prefs::check(&mx::view_opts::COMPACT);
    let occupied = |i: usize| track.is_some_and(|m| m.slots.get(i).is_some_and(Option::is_some));
    // Keep the first empty slot available for inserting a plugin.
    let first_empty = compact.then(|| (0..n_slots).find(|&i| !occupied(i))).flatten();
    let visible = |i: &usize| !compact || occupied(*i) || Some(*i) == first_empty;
    let visible_count = (0..n_slots).filter(visible).count();
    let can_add = n_slots < model::MAX_MIXER_SLOTS && (!compact || first_empty.is_none());
    let content_h =
        if can_add { pitch * visible_count as f32 + row_h + 4.0 * kp } else { pitch * visible_count as f32 };
    let max_scroll = (content_h - slots_rect.h).max(0.0);
    let scroll = s.mixer.slot_scroll(n).clamp(0.0, max_scroll);
    let hit_clip = |ui: &mut Ui, rect: Rect, act: Action, hint: String| -> bool {
        let vis = rect.intersect(&slots_rect);
        if vis.w > 0.0 && vis.h > 0.0 { ui.hit(vis, act, hint) } else { false }
    };

    ui.hit(slots_rect, Action::Mix(MHit::SlotsArea), "");
    ui.c.push_clip(slots_rect);
    for (row_index, i) in (0..n_slots).filter(visible).enumerate() {
        let row = Rect::new(r.x + 1.0, slots_rect.y + pitch * row_index as f32 - scroll, row_w, row_h);
        if row.bottom() <= slots_rect.y || row.y >= slots_rect.bottom() {
            continue;
        }
        let k = i as u8;
        let plugin = mx::slot_name(&s.session, n, k);
        let fs = (18.0 * kp.max(0.62)).round() as u16;
        let hint = format!("FX slot {} options", i + 1);
        let ha = hit_clip(ui, Rect::new(row.x, row.y, 19.0, row.h), Action::Mix(MHit::SlotArrow(k)), hint.clone());
        let hn =
            hit_clip(ui, Rect::new(row.x + 19.0, row.y, row.w - 64.0, row.h), Action::Mix(MHit::SlotName(k)), hint);
        let grabbed = s.mixer.wheel_grab.is_some_and(|(gt, g, _)| gt == n && g == k);
        let hov = ha || hn || grabbed;
        // The row lights by fading and its arrow brightens; an empty slot's arrow turns to point down, a filled slot's
        // name shifts a little from Polished up (spec: ui/animations.md §4.6).
        let lit = ui.hover_fade(crate::motion::key(("slot", n, k)), hov, row, crate::motion::SLOT_HOVER);
        let arrow = ui.hover_fade(
            crate::motion::key(("slot arrow", n, k)),
            ha,
            Rect::new(row.x, row.y, 19.0, row.h),
            crate::motion::SLOT_HOVER,
        );
        let turn = ui.hover_linear(
            crate::motion::key(("slot turn", n, k)),
            hov && plugin.is_none(),
            Rect::new(row.x, row.y, 19.0, row.h),
            crate::motion::button_hover(),
        );
        let shift = if crate::anim::level() >= crate::anim::Level::Polished {
            2.0 * ui.hover_fade(
                crate::motion::key(("slot name", n, k)),
                hov && plugin.is_some(),
                row,
                crate::motion::NAME_SHIFT,
            )
        } else {
            0.0
        };
        let face = ui.t.s(0x2a2d2f).mix(ui.t.s(0x2f3335), lit);
        if t.style.borderless {
            ui.c.fill_rect(row.inset(0.5), face);
        } else {
            ui.c.fill_rect(row, ui.t.s(0x1f2224));
            ui.c.fill_rect(row.inset(1.0), face);
        }
        if grabbed {
            ui.c.stroke_rrect(row.inset(0.5), 0.0, 1.0, t.accent.with_alpha(180));
        }
        let slot_active = track.is_none_or(|m| m.slot_on(i));
        // Active processing bar: custom slot colour if set, otherwise theme accent while enabled.
        if let Some(c) = mx::slot_color(&s.session, n, k) {
            let col = if slot_active { crate::views::rgb(c) } else { crate::views::rgb(c).mix(ui.t.s(0x2a2d2f), 0.65) };
            ui.c.fill_rect(Rect::new(row.x + 3.0, row.y + 4.0 * kp, 3.0, row.h - 8.0 * kp), col);
        } else if plugin.is_some() && slot_active {
            ui.c.fill_rect(Rect::new(row.x + 3.0, row.y + 4.0 * kp, 2.5, row.h - 8.0 * kp), t.accent);
        }
        turned_chevron(ui, row.x + 10.0, row.cy(), turn * PI / 2.0, ui.t.tx(0xc4ccd0).mix(ui.t.tx(0xffffff), arrow));
        let (f, name, ink) = match &plugin {
            Some(p) if slot_active => (Font::new(fs), p.to_string(), ui.t.tx(0xdde3e7)),
            Some(p) => (Font::new(fs), p.to_string(), ui.t.s(0x6b7276)),
            None => (Font::new(fs).italic(), format!("Slot {}", i + 1), ui.t.s(0x50575b)),
        };
        // Lemon centres the name's capitals on the row, level with the chevron, knob and LED: the baseline sits half a
        // cap height (the face's is about 0.72 of its size) under the middle, measured on the face drawn (the italic
        // one has its own ascent). Classic keeps FL's place.
        let ty = row.y + 4.0 * kp;
        // Change icon... (Haze's design): the icon before the name.
        let icon = crate::playlist::window_icon(&s.session.project, crate::plugins::fx_key(n, k));
        if let Some(ic) = icon {
            let sz = (12.0 * kp.max(0.62)).round();
            icons::draw(ui.c, ic, Rect::new(row.x + 19.0 + shift, row.cy() - sz / 2.0, sz, sz), ink);
        }
        let lead = if icon.is_some() { (16.0 * kp.max(0.62)).round() } else { 0.0 };
        ui.c.text_clip(f, row.x + 19.0 + lead + shift, ty, (row.w - 66.0 - lead).max(0.0), ink, &name);
        let mix = KnobId::SlotMix(n, k);
        hit_clip(ui, Rect::new(row.right() - 46.0, row.y, 26.0, row.h), Action::Knob(mix), s.knob_text(mix));
        mixer_knob(
            ui,
            row.right() - 33.0,
            row.cy(),
            10.5 * q,
            12.0 * q,
            s.knob_at(mix, row.right() - 33.0, row.cy(), 13.0 * q),
            Some(false),
        );
        ui.c.stroke_circle(row.right() - 33.0, row.cy(), 11.8 * q, 1.5, ui.t.s(0x55595c));
        hit_clip(
            ui,
            Rect::new(row.right() - 20.0, row.y, 20.0, row.h),
            Action::Mix(MHit::SlotLed(k)),
            "Mute / solo  (ctrl)0..9".into(),
        );
        led(ui, row.right() - 10.0, row.cy(), slot_active);
    }
    if can_add {
        let add_row = Rect::new(r.x + 1.0, slots_rect.y + pitch * visible_count as f32 - scroll, row_w, row_h);
        if add_row.bottom() > slots_rect.y && add_row.y < slots_rect.bottom() {
            let act = Action::Mix(MHit::AddSlot);
            let hov = hit_clip(ui, add_row, act.clone(), "Add effect slot".into());
            let pressed = ui.down(add_row, &act);
            let face = ui.t.s(0x25282a);
            if t.style.borderless {
                ui.c.fill_rect(add_row.inset(0.5), face);
            } else {
                ui.c.fill_rect(add_row, ui.t.s(0x1f2224));
                ui.c.fill_rect(add_row.inset(1.0), face);
            }
            let hover_t = ui.hover_fade(crate::motion::key(("plus_slot", n)), hov, add_row, crate::motion::SLOT_HOVER);
            ui::kit::plus_button(ui.c, t, add_row.inset(1.0), ui::kit::State::new(hov, pressed, false), hover_t);
        }
    }
    ui.c.pop_clip();
    let sb = Rect::new(r.right() - sb_w - 1.0, slots_rect.y, sb_w - 1.0, (slots_rect.h - 4.0).max(12.0));
    crate::views::scrollbar(ui, sb, true, scroll, slots_rect.h, content_h, crate::app::Scroll::MixerSlots);
    let sep = slots_y + slots_h;
    ui.c.fill_rect(Rect::new(r.x, sep, r.w, 1.0), ui.t.s(0x1f2224));

    // Equalizer: response graph, three band gain faders (±18 dB), band frequency and width knobs (spec: ui/mixer.md §8).
    let eq = Rect::new(r.x + 4.0, sep + 11.0, 146.0, 173.0 * kp);
    let settings = track.map_or(model::EQ_DEFAULT, |m| m.eq);
    // Its hint follows the cursor (App::mouse_move).
    let hint = if eq.contains(ui.mouse.0, ui.mouse.1) { mx::eq_graph_hint(s, eq, ui.mouse.0) } else { String::new() };
    ui.hit(eq, Action::Mix(MHit::EqGraph), hint);
    if t.style.borderless {
        ui.c.fill_rect(eq, ui.t.s(0x272a2c));
    } else {
        ui.c.fill_rect(eq, ui.t.s(0x1f2224));
        ui.c.fill_rect(eq.inset(1.0), ui.t.s(0x272a2c));
    }
    let half = eq.h / 2.0 - 4.0;
    // Horizontal dB reference lines (+18, +9, 0, -9, -18 dB).
    for db in [18.0f32, 9.0, 0.0, -9.0, -18.0] {
        let y = (eq.cy() - (db / 18.0) * half).round();
        let col = if db == 0.0 { ui.t.s(0x454b50) } else { ui.t.s(0x2f3336) };
        ui.c.fill_rect(Rect::new(eq.x + 1.0, y, eq.w - 2.0, 1.0), col);
    }
    // Logarithmic frequency grid aligned with `dsp::mixer::eq_frequency`.
    for (hz, lbl) in [(20.0f32, "20"), (200.0, "200"), (1000.0, "1k"), (5000.0, "5k"), (10000.0, "10k")] {
        let x = (eq.x + 1.0 + eq_freq_pos(hz) * (eq.w - 2.0)).round();
        ui.c.fill_rect(Rect::new(x, eq.y + 1.0, 1.0, eq.h - 2.0), ui.t.s(0x2f3336));
        if eq.h >= 70.0 {
            ui.c.text(Font::new(9), (x - 6.0).max(eq.x + 2.0), eq.bottom() - 12.0, ui.t.s(0x6c7479), lbl);
        }
    }
    if eq.h >= 70.0 {
        ui.c.text(Font::new(9), eq.x + 3.0, eq.y + 2.0, ui.t.s(0x6c7479), "+18");
        ui.c.text(Font::new(9), eq.x + 3.0, eq.cy() - 10.0, ui.t.s(0x889298), "0");
        ui.c.text(Font::new(9), eq.x + 3.0, eq.bottom() - 22.0, ui.t.s(0x6c7479), "-18");
    }
    // The response curve: the three bands' summed gain over the graph's width, which spans the frequency knob's
    // 10 Hz .. 16 kHz law; ±18 dB fills the graph's half-height.
    let steps = (eq.w - 2.0) as usize;
    let pts: Vec<(f32, f32)> = (0..=steps)
        .map(|i| {
            let p = i as f32 / steps as f32;
            let hz = dsp::mixer::eq_frequency((p * 65536.0).round() as i32);
            let db = dsp::mixer::eq_response_db(settings, 44100, f64::from(hz)) as f32;
            (eq.x + 1.0 + p * (eq.w - 2.0), eq.cy() - (db / 18.0).clamp(-1.0, 1.0) * half) // as mx::eq_graph_db
        })
        .collect();
    ui.c.push_clip(eq.inset(1.0));
    ui.c.polyline(&pts, 3.0, t.accent.with_alpha(95));
    ui.c.polyline(&pts, 1.6, ui.t.tx(0xe4eaee));
    ui.c.pop_clip();
    for k in 0..3 {
        let fx = r.x + 162.0 + 22.0 * k as f32;
        if eq.h >= 60.0 {
            let band_lbl = ["L", "M", "H"][k];
            ui.c.text_center(Font::new(9), Rect::new(fx - 8.0, eq.y - 10.0, 16.0, 10.0), ui.t.s(0x889298), band_lbl);
        }
        ui.c.fill_rect(Rect::new(fx - 2.0, eq.y + 1.0, 4.0, eq.h - 2.0), ui.t.s(0x17191b));
        ui.c.fill_rect(Rect::new(fx - 9.0, eq.y + 36.0 * kp, 18.0, 1.0), ui.t.s(0x3a3e41));
        ui.c.fill_rect(Rect::new(fx - 9.0, eq.y + 136.0 * kp, 18.0, 1.0), ui.t.s(0x3a3e41));
        ui.c.fill_rect(Rect::new(fx - 9.0, eq.cy(), 18.0, 1.0), ui.t.s(0x111315));
        let id = KnobId::Eq(n, k as u8, 0);
        let hov = ui.hit(Rect::new(fx - 9.0, eq.y, 18.0, eq.h), Action::Knob(id), s.knob_text(id));
        // The handle travels ±(half-height − 8) for ±18 dB.
        let hy = eq.cy() - (s.knob_in(id, Rect::new(fx - 9.0, eq.y, 18.0, eq.h)) * 2.0 - 1.0) * (eq.h / 2.0 - 8.0);
        let h = Rect::new(fx - 6.0, hy - 6.0, 12.0, 13.0);
        ui.c.fill_rrect(h.outset(1.0), 2.0, ui.t.s(0x121416));
        ui.c.fill_rect_gradient(h, ui.t.s(if hov { 0x6c7073 } else { 0x5e6265 }), ui.t.s(0x2a2d30), 2.0);
        ui.c.fill_rect(Rect::new(fx - 5.0, hy, 10.0, 1.0), ui.t.s(0x111315));
    }
    let ly = eq.bottom() + 8.0;
    if knobs {
        ui.c.text(Font::new(17), r.x + 4.0, ly, ui.t.tx(0xa9b2b7), "Equalizer");
    }
    for row in 0..2 {
        if !knobs {
            break;
        }
        for k in 0..3 {
            let (kx, ky) = (r.x + 162.0 + 22.0 * k as f32, ly + 20.0 + 20.0 * row as f32);
            let id = KnobId::Eq(n, k as u8, 1 + row as u8);
            ui.hit(Rect::new(kx - 9.0, ky - 9.0, 18.0, 18.0), Action::Knob(id), s.knob_text(id));
            mixer_knob(ui, kx, ky, 7.0, 8.0, s.knob_at(id, kx, ky, 9.0), Some(false));
        }
    }
    let mut g = Glyph::new();
    for k in 0..3 {
        g.rect(r.x + 141.0 + 3.0 * k as f32, ly + 16.0, 1.4, 6.0);
    }
    g.rect(r.x + 141.0, ly + 21.0, 8.0, 1.4);
    let ay = ly + 40.0;
    g.line(r.x + 137.0, ay, r.x + 149.0, ay, 1.2);
    g.polygon(&[(r.x + 135.0, ay), (r.x + 139.0, ay - 3.0), (r.x + 139.0, ay + 3.0)]).polygon(&[
        (r.x + 151.0, ay),
        (r.x + 147.0, ay - 3.0),
        (r.x + 147.0, ay + 3.0),
    ]);
    if knobs {
        ui.c.glyph(ui.t.tx(0x8c969c), &g);
    }
    let b = r.bottom();

    // Output rows at the bottom: the track latency combo, then the output combo.
    ui.c.fill_rect(Rect::new(r.x, b - 66.0, r.w, 1.0), ui.t.s(0x1f2224));
    ui.c.fill_rect(Rect::new(r.x, b - 33.0, r.w, 1.0), ui.t.s(0x1f2224));
    let lat = mx::track(&s.session, n).map_or(0.0, |m| m.latency_out);
    let hov = ui.hit(
        Rect::new(r.x + 3.0, b - 60.0, r.w - 6.0, 22.0),
        Action::Mix(MHit::OutLatency),
        format!("Track latency  {}", mx::latency_text(lat)),
    );
    let mut g = Glyph::new();
    g.ring(r.x + 14.0, b - 48.5, 8.0, 1.5).rect(r.x + 13.3, b - 53.0, 1.4, 5.0).rect(r.x + 13.3, b - 49.2, 4.0, 1.4);
    ui.c.glyph(if lat != 0.0 { ui.t.h(0xf09a28) } else { ui.t.tx(0xc4ccd0) }, &g);
    ui.c.text(
        Font::new(17),
        r.x + 30.0,
        b - 59.0,
        if hov { ui.t.tx(0xffffff) } else { ui.t.tx(0xd4dade) },
        &mx::latency_text(lat),
    );
    chevron(ui, r.right() - 11.0, b - 48.5, true, if hov { ui.t.tx(0xffffff) } else { ui.t.tx(0x8c969c) });
    let mut g = Glyph::new();
    g.ring(r.x + 13.0, b - 16.0, 8.0, 1.6);
    g.erase(true).rect(r.x + 13.0, b - 26.0, 10.0, 20.0);
    g.erase(false).polygon(&[
        (r.x + 11.0, b - 20.5),
        (r.x + 16.0, b - 20.5),
        (r.x + 21.0, b - 16.0),
        (r.x + 16.0, b - 11.5),
        (r.x + 11.0, b - 11.5),
    ]);
    ui.c.glyph(ui.t.tx(0xc4ccd0), &g);
    let out = Rect::new(r.x + 26.0, b - 28.0, 189.0, 24.0);
    let hov = ui.hit(out, Action::Mix(MHit::Output), "Audio output target");
    ui::kit::combo(ui.c, ui.t, out, &mx::output_label(&s.session, n), Font::new(17), ui::kit::State::hover(hov));
}

/// An input combo with nothing to choose (no device inputs): drawn greyed out with `text`, its hit only says so.
fn off_combo(ui: &mut Ui, r: Rect, name: &'static str, text: &str, bg: Color) {
    ui.off(r, name);
    let st = ui::kit::State::NORMAL.with_disabled(true);
    ui::kit::combo(ui.c, ui.t, r, text, Font::new(17), st);
    ui.veil(r, bg);
}

/// A chevron pointing right, turned clockwise by `angle` about (`x`, `y`).
fn turned_chevron(ui: &mut Ui, x: f32, y: f32, angle: f32, c: Color) {
    let (sin, cos) = angle.sin_cos();
    let at = |dx: f32, dy: f32| (x + dx * cos - dy * sin, y + dx * sin + dy * cos);
    let mut g = Glyph::new();
    g.polygon(&[at(-2.5, -4.5), at(2.5, 0.0), at(-2.5, 4.5)]);
    ui.c.glyph(c, &g);
}

// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// One strip; `left` is its left edge, `w` its width (44 px at Wide). Columns, from `left` plus `inset(w)`: knobs at
/// +22, meter / fader at +32, name and small controls at +12 (spec §7).
#[allow(clippy::too_many_arguments)]
pub(super) fn strip(ui: &mut Ui, s: &State, n: u16, left: f32, w: f32, bottom: f32, f: &FrameInfo, ly: &Ly) {
    let t = ui.t;
    let track = s.session.project.mixer.iter().find(|m| m.index == n);
    let selected = s.selected_mixer == n;
    let also = !selected && mx::is_selected(s, n);
    let c0 = left + inset(w);
    let (kx, mx, sx) = (c0 + 22.0, c0 + 32.0, c0 + 12.0);
    let _ = f;

    // Body and the strip divider.
    // The current strip's body is a shade lighter (measured: 0x26292b vs 0x232527); an armed one is tinted (0x312236 vs
    // 0x2d1f31; spec: audio/track-io.md §1.5).
    let armed = track.is_some_and(|m| m.armed);
    let body = match (armed, selected) {
        (true, true) => ui.t.s(0x312236),
        (true, false) => ui.t.s(0x2d1f31),
        (false, true) => ui.t.s(0x26292b),
        (false, false) => ui.t.s(0x232527),
    };
    // View ▸ Colorful mixer (spec: ui/mixer.md §6.2.1): a coloured track's body takes some of its colour; at Off only
    // its header band does.
    let tint = track.and_then(|m| m.color).map(crate::views::rgb);
    let body = tint.map_or(body, |c| body.mix(c, mx::view_opts::body_tint()));
    let lemon = crate::views::lemon(ui);
    if lemon {
        // Lemon (spec: ui/lemon-design.md §8): each strip is a rounded card on the dark gap colour.
        let card = Rect::new(left, ly.y(HEAD_Y1) + 1.0, w, bottom - ly.y(HEAD_Y1) - 1.0);
        ui.c.fill_rect(card, ui.t.s(0x131517));
        ui.c.fill_rrect(Rect::new(card.x + 1.5, card.y + 1.0, card.w - 3.0, card.h - 4.0), lk::r_panel(t), body);
    } else {
        ui.c.fill_rect(Rect::new(left, ly.y(HEAD_Y1) + 1.0, w, bottom - ly.y(HEAD_Y1) - 1.0), body);
        ui.c.fill_rect(
            Rect::new(left + w - 1.0, ly.y(HEAD_Y1) + 1.0, 1.0, bottom - ly.y(HEAD_Y1) - 1.0),
            ui.t.s(0x1c1f21),
        );
    }
    // View ▸ Lines between tracks: a light dividing line.
    if mx::view_opts::lines() {
        ui.c.fill_rect(
            Rect::new(left + w - 1.0, ly.y(HEAD_Y1) + 1.0, 1.0, bottom - ly.y(HEAD_Y1) - 1.0),
            ui.t.s(0x41474a),
        );
    }
    // The whole strip selects (Ctrl adds, Shift renames); controls register on top of it (spec: ui/mixer.md §2).
    // Only its part inside the strips area (a middle strip scrolled part way out) takes the pointer.
    let view = ui.c.clip_rect();
    ui.hit_in(
        view,
        Rect::new(left, ly.y(HEAD_Y0), w, bottom - ly.y(HEAD_Y0)),
        Action::Mix(MHit::Strip(n)),
        mx::name(&s.session, n),
    );
    let hov = ui.hovering(Rect::new(left, ly.y(HEAD_Y0), w, ly.y(PANEL_Y1) - ly.y(HEAD_Y0)));

    // Header number (insert strips only; the master's "M" sits in the fixed header band).
    if n != 0 {
        let hr = Rect::new(left, ly.y(HEAD_Y0), w, ly.y(HEAD_Y1) - ly.y(HEAD_Y0) + 1.0);
        ui.c.fill_rect(hr, tint.map_or(ui.t.s(0x2b2e30), |c| ui.t.s(0x2b2e30).mix(c, mx::view_opts::HEADER_TINT)));
        if let Some(c) = tint {
            ui.c.fill_rect(Rect::new(hr.x, hr.y, hr.w, 2.0), c);
        }
        if selected && lemon {
            lk::lit_in(ui.c, ui.t, Rect::new(hr.x + 3.0, hr.y + 2.0, hr.w - 6.0, hr.h - 4.0), lk::r_btn(t), false);
        } else if selected {
            // Hatched header for the selected strip.
            ui.c.push_clip(hr);
            for k in 0..14 {
                let x = hr.x - 20.0 + 5.0 * k as f32;
                ui.c.line(x, hr.bottom(), x + 21.0, hr.y, 1.0, ui.t.s(0x34383a));
            }
            ui.c.pop_clip();
        }
        let number = Rect::new(left, ly.y(HEAD_Y0), w, 21.0);
        let c = if selected && lemon {
            lk::ink_on_lit(ui.t)
        } else if selected {
            ui.t.tx(0x9aa1a5)
        } else {
            let lit = ui.hover_fade(crate::motion::key(("strip", n)), hov, number, crate::motion::SLOT_HOVER);
            ui.t.s(0x6d7275).mix(ui.t.tx(0x9aa1a5), lit)
        };
        ui.c.text_center(Font::new(17), number, c, &n.to_string());
    }

    if selected {
        ui.c.fill_rect(
            Rect::new(left, ly.y(HEAD_Y1) + 1.0, 1.0, bottom - ly.y(HEAD_Y1) - 1.0),
            t.accent.with_alpha(95),
        );
        ui.c.fill_rect(
            Rect::new(left + w - 1.0, ly.y(HEAD_Y1) + 1.0, 1.0, bottom - ly.y(HEAD_Y1) - 1.0),
            t.accent.with_alpha(95),
        );
    }

    // Dark head panel (name, LED, pan, dB readout) softly tinted with the channel colour.
    let head_panel_bg = tint.map_or(ui.t.s(0x1d1f21), |c| ui.t.s(0x1d1f21).mix(c, mx::view_opts::body_tint() * 0.55));
    ui.c.fill_rrect(
        Rect::new(left + 1.0, ly.y(PANEL_Y0), w - 2.0, ly.y(PANEL_Y1) - ly.y(PANEL_Y0) + 16.0),
        9.0,
        head_panel_bg,
    );
    ui.c.fill_rect(Rect::new(left + 1.0, ly.y(PANEL_Y0), w - 2.0, 12.0), head_panel_bg);

    // Meter slot with its tick marks; the selected strip gets a green frame. An "alt" layout shortens it by the
    // name's row under it.
    let names_under = names_under(s.mixer.layout);
    let meter_y1 = if names_under { METER_Y1 - NAME_ROW } else { METER_Y1 };
    let meter = Rect::new(mx - 7.5, ly.y(METER_Y0), 16.0, ly.y(meter_y1) - ly.y(METER_Y0));
    if lemon {
        ui.c.fill_rrect(meter, lk::r_small(t), ui.t.s(0x191d1e));
        ui.c.fill_rrect(Rect::new(meter.x + 2.0, meter.y + 2.0, 12.0, meter.h - 4.0), 2.5, ui.t.s(0x232729));
    } else {
        ui.c.fill_rrect(meter, 2.0, ui.t.s(0x191d1e));
        ui.c.fill_rect(Rect::new(meter.x + 2.0, meter.y + 2.0, 11.0, meter.h - 4.0), ui.t.s(0x232729));
    }
    for y in [181.0, 230.0, 278.0, 327.0, 375.0, 423.0] {
        ui.c.fill_rect(Rect::new(meter.x + 3.0, ly.y(y), 9.0, 1.0), ui.t.s(0x111315));
    }
    // Per-track peak meter (spec: ui/mixer.md §9): two 6 px bars on the same scale as the "C" column.
    ui.live(Live::Meter, meter);
    if s.mixer.waveforms {
        wave(ui, s, n, Rect::new(meter.x + 2.0, meter.y + 2.0, 12.0, meter.h - 4.0));
    } else if let Some(m) = s.mixer.meters.get(usize::from(n)) {
        let cfg = &s.mixer.meter_cfg;
        let (top, bot) = (meter.y + 2.0, meter.bottom() - 2.0);
        let floor = cfg.v[meters::k::FLOOR_DB];
        let alt = crate::prefs::check(&crate::prefs::ALTERNATE_METER_SCALE);
        let ys = |db: f32| bot - meters::frac(db, floor, alt) * (bot - top);
        let y0 = ys(0.0);
        if y0 > top && y0 < bot {
            ui.c.fill_rect(Rect::new(meter.x + 2.0, y0, 12.0, 1.0), ui.t.s(0x4f565b));
        }
        let hold_h = if n == 0 { 2.0 } else { 1.0 };
        for i in 0..2 {
            meter_bar(ui, (meter.x + 2.0 + 6.0 * i as f32, 6.0, bot), m.db[i], m.hold[i], cfg, hold_h, &ys);
        }
    }
    if selected {
        ui.c.stroke_rrect(
            Rect::new(meter.x - 1.0, meter.y - 2.0, meter.w + 2.0, meter.h + 4.0),
            if lemon { lk::r_btn(t) } else { 1.0 },
            2.0,
            t.accent,
        );
    } else if also {
        // The other selected strips (Ctrl+click, Shift+click, Select ▸ ...) get a thinner, dimmer frame, so every
        // strip a command will act on shows, not only the current one (issue #490).
        ui.c.stroke_rrect(
            Rect::new(meter.x - 0.5, meter.y - 1.5, meter.w + 1.0, meter.h + 3.0),
            if lemon { lk::r_btn(t) } else { 1.0 },
            1.0,
            t.accent.with_alpha(150),
        );
    }

    // Name, rotated, reading upward from the bottom of the meter.
    let name =
        track.and_then(|m| m.name.clone()).unwrap_or_else(|| if n == 0 { "Master".into() } else { format!("Bus {n}") });
    let name_c = track.and_then(|m| m.color).map(crate::views::rgb).map_or(
        if selected {
            ui.t.tx(0xaab2b7)
        } else if also {
            ui.t.tx(0xe4e8ea)
        } else {
            ui.t.s(0x7f868a)
        },
        |c| {
            if also { c.mix(ui.t.tx(0xffffff), 0.5) } else { c.mix(ui.t.s(0x7f868a), 0.4) }
        },
    );
    // Change icon... (Haze's design): the icon at the bottom of the name's column, the name above it.
    let icon = crate::playlist::window_icon(&s.session.project, crate::playlist::TRACK_ICON_KEY + usize::from(n));
    if names_under {
        // "alt" layouts (spec: ui/mixer.md §6.4): the name in a row under the peak meter, across the strip, clipped;
        // the icon (if any) leads it. Haze's drawing: FL's alt views were not measured.
        let row = name_row(left, w, ly.y(meter_y1), ly.y(METER_Y1));
        ui.c.push_clip(row);
        let mut x = row.x + 1.0;
        if let Some(ic) = icon {
            icons::draw(ui.c, ic, Rect::new(x, row.y + (row.h - 12.0) / 2.0, 12.0, 12.0), name_c);
            x += 14.0;
        }
        ui.c.text_mid(Font::new(13), x, row.y + row.h / 2.0, name_c, &name);
        ui.c.pop_clip();
    } else {
        if let Some(ic) = icon {
            icons::draw(ui.c, ic, Rect::new(sx - 9.0, meter.bottom() - 12.0, 12.0, 12.0), name_c);
        }
        let lead = if icon.is_some() { 15.0 } else { 0.0 };
        ui.c.push_clip(Rect::new(c0 + 2.0, ly.y(PANEL_Y0), 20.0, ly.y(METER_Y1) - ly.y(PANEL_Y0)));
        // View ▸ Names at top: the name ends at the column's top instead of starting above the LED.
        let mut y0 = meter.bottom() - 1.0 - lead;
        if mx::view_opts::names_top() {
            y0 = y0.min(ly.y(PANEL_Y0) + 4.0 + ui.c.text_width(Font::new(15), &name));
        }
        ui.c.text_vertical(Font::new(15), sx - 7.0, y0, name_c, &name);
        ui.c.pop_clip();
    }

    let enabled = track.is_none_or(|m| m.enabled);
    ui.hit(Rect::new(kx - 7.0, ly.y(LED_Y) - 7.0, 14.0, 14.0), Action::Mix(MHit::Led(n)), "Mute / solo");
    if track.is_some_and(|m| m.mute_lock) {
        // The mute lock (spec: ui/mixer-selection.md §4): a padlock in the LED's place, green on, grey muted.
        let col = if enabled { ui.t.led(0xa0dd48) } else { ui.t.s(0x7f868a) };
        icons::draw(ui.c, Icon::Lock, Rect::new(kx - 6.0, ly.y(LED_Y) - 6.0, 12.0, 12.0), col);
    } else {
        led(ui, kx, ly.y(LED_Y), enabled);
    }
    let pan = KnobId::MixPan(n);
    let pan_y = ly.y(PAN_Y);
    ui.c.fill_rect(Rect::new(kx - 0.5, pan_y - 13.5, 1.0, 2.0), ui.t.s(0x7c848a));
    ui.c.text_center(Font::new(9), Rect::new(kx - 19.0, pan_y + 4.0, 8.0, 9.0), ui.t.s(0x6d757a), "L");
    ui.c.text_center(Font::new(9), Rect::new(kx + 11.0, pan_y + 4.0, 8.0, 9.0), ui.t.s(0x6d757a), "R");
    ui.hit(Rect::new(kx - 14.0, pan_y - 14.0, 28.0, 28.0), Action::Knob(pan), s.knob_text(pan));
    mixer_knob(ui, kx, pan_y, 10.5, 15.0, s.knob_at(pan, kx, pan_y, 16.0), Some(true));
    // Compact real dB readout right below Pan (adjacent to the fader); hidden at 0.0 dB for a cleaner strip.
    let v_read = track.and_then(|m| m.volume).unwrap_or(0.8);
    if let Some(db_text) = fader_db_compact(v_read) {
        let db_rect = Rect::new(left + 3.0, pan_y + 13.0, w - 6.0, 12.0);
        if selected {
            ui.c.fill_rrect(db_rect, 2.5, t.accent.with_alpha(45));
        }
        let db_col = if selected { ui.t.tx(0xeaf0f3) } else { ui.t.s(0xa3acb2) };
        ui.c.text_center(Font::new(10), db_rect, db_col, &db_text);
    }

    // Reverse polarity (⇕) and swap left / right (⇔) buttons, lit when on, then the separation knob (§4).
    // They keep their size and spacing below the fader's top at any mixer height (FL's short mixer stacks them the
    // same way), so they are placed from the fader's top, not scaled with it.
    // View ▸ Extra properties off hides them (Haze's design).
    if s.mixer.extra {
        let (pol, swp) = (track.is_some_and(|m| m.polarity), track.is_some_and(|m| m.swap));
        let top = ly.y(TRACK_Y0);
        let (sep_y, swap_y, ring_y) = (top + SEP_Y - TRACK_Y0, top + SWAP_Y - TRACK_Y0, top + RING_Y - TRACK_Y0);
        let pr = Rect::new(sx - 8.0, sep_y - 8.0, 16.0, 16.0);
        let hp = ui.hit(pr, Action::Mix(MHit::Polarity(n)), "Reverse polarity");
        let mut g = Glyph::new();
        g.polygon(&[(sx - 5.0, sep_y - 1.5), (sx, sep_y - 6.0), (sx + 5.0, sep_y - 1.5)]);
        g.polygon(&[(sx - 5.0, sep_y + 1.5), (sx, sep_y + 6.0), (sx + 5.0, sep_y + 1.5)]);
        ui.c.glyph(
            if pol {
                ui.t.h(0xf3b234)
            } else if hp {
                ui.t.tx(0xffffff)
            } else {
                ui.t.tx(0xb7c3ca)
            },
            &g,
        );
        let wr = Rect::new(sx - 8.0, swap_y - 8.0, 16.0, 16.0);
        let hw = ui.hit(wr, Action::Mix(MHit::Swap(n)), "Swap left & right channels");
        let mut g = Glyph::new();
        g.polygon(&[(sx - 1.0, swap_y - 6.0), (sx - 7.0, swap_y), (sx - 1.0, swap_y + 6.0)]);
        g.polygon(&[(sx + 1.5, swap_y - 6.0), (sx + 7.5, swap_y), (sx + 1.5, swap_y + 6.0)]);
        ui.c.glyph(
            if swp {
                Color::rgb(0x5fb6f0)
            } else if hw {
                ui.t.tx(0xffffff)
            } else {
                ui.t.tx(0xb7c3ca)
            },
            &g,
        );
        ui.c.fill_rect(Rect::new(sx - 0.5, swap_y - 6.0, 1.0, 12.0), ui.t.s(0x5a6266));
        let sep = KnobId::MixSep(n);
        ui.hit(Rect::new(sx - 9.0, ring_y - 9.0, 18.0, 18.0), Action::Knob(sep), s.knob_text(sep));
        mixer_knob(ui, sx, ring_y, 6.0, 9.5, s.knob_at(sep, sx, ring_y, 10.0), Some(true));
    }

    // Fader: track, gain marks, handle (green on the selected strip, with the track lit below it).
    let track_y1 = bottom - 99.0;
    if lemon {
        ui.c.fill_rrect(Rect::new(mx - 2.0, ly.y(TRACK_Y0), 4.0, track_y1 - ly.y(TRACK_Y0)), 2.0, ui.t.s(0x141618));
    } else {
        ui.c.fill_rect(Rect::new(mx - 1.5, ly.y(TRACK_Y0), 3.0, track_y1 - ly.y(TRACK_Y0)), ui.t.s(0x141618));
    }
    fader_marks(ui, mx, track_y1, ly, n == 0);
    let v = track.and_then(|m| m.volume).unwrap_or(0.8) as f32;
    // max/min, not clamp: a very short window gives track_y1 < ly.y(TRACK_Y0) (clamp would panic).
    // The handle glides to a new value (spec: ui/animations.md §4.5); it reaches 12 px around its place.
    let travel = Rect::new(mx - 11.0, ly.y(TRACK_Y0) - 8.0, 22.0, track_y1 - ly.y(TRACK_Y0) + 16.0);
    let drawn = s.motion.borrow_mut().value(crate::motion::key(("fader", n)), v, travel);
    let hy = (ly.y(HANDLE_0DB + (0.8 - drawn) * 440.0)).min(track_y1 - 5.0).max(ly.y(TRACK_Y0) + 5.0);
    if selected {
        if lemon {
            ui.c.fill_rrect(Rect::new(mx - 1.5, hy, 3.0, track_y1 - hy), 1.5, t.accent);
        } else {
            ui.c.fill_rect(Rect::new(mx - 1.0, hy, 2.0, track_y1 - hy), ui.t.a(0x8ec63a));
        }
    }
    let hov = ui.hit(
        Rect::new(mx - 11.0, ly.y(TRACK_Y0) - 5.0, 22.0, track_y1 - ly.y(TRACK_Y0) + 10.0),
        Action::Fader(n),
        mx::level_text("Volume", f64::from(v)),
    );
    fader_handle(ui, mx, hy, selected, hov);

    // Input pin: not available yet, greyed out. The latency clock under it sets the track latency (right click); the
    // disk-record button below them arms the track.
    let master = n == 0;
    let by = bottom;
    let pin_c = if master { ui.t.h(0xf09a28) } else { ui.t.s(0x4d5357) };
    let mut g = Glyph::new();
    g.rrect(Rect::new(sx - 4.0, by - 146.0, 8.0, 9.0), 3.0);
    g.polygon(&[(sx - 2.5, by - 138.0), (sx + 2.5, by - 138.0), (sx, by - 133.0)]);
    ui.c.glyph(pin_c, &g);
    ui.c.fill_rect(Rect::new(sx - 1.0, by - 145.0, 2.0, 9.0), if master { ui.t.h(0x7a3c08) } else { ui.t.s(0x23272a) });
    ui.off(Rect::new(sx - 8.0, by - 148.0, 16.0, 18.0), "Track audio input");
    ui.veil(Rect::new(sx - 9.0, by - 149.0, 18.0, 20.0), body);
    // Orange on the master and on a track with a latency setting (spec: ui/mixer.md §4).
    let lat = track.map_or(0.0, |m| m.latency_out);
    let clock = Rect::new(sx - 8.0, by - 125.0, 16.0, 16.0);
    let hov = ui.hit(clock, Action::Mix(MHit::Latency(n)), format!("Track latency  {}", mx::latency_text(lat)));
    let clk = ui.hover_ink(
        hov,
        clock,
        if master || lat != 0.0 { ui.t.h(0xf09a28) } else { ui.t.tx(0xc4d4e0) },
        ui.t.tx(0xffffff),
    );
    let mut g = Glyph::new();
    g.ring(sx, by - 117.0, 6.0, 1.6).rect(sx - 0.7, by - 121.0, 1.4, 4.5).rect(sx - 0.7, by - 117.7, 3.5, 1.4);
    ui.c.glyph(clk, &g);
    let hint = if armed {
        format!("Record to: {}", crate::track_rec_ui::armed_file(s, n))
    } else {
        "Arm disk recording".into()
    };
    let arm = Rect::new(sx - 7.0, by - 107.0, 14.0, 14.0);
    let hov = ui.hit(arm, Action::Mix(MHit::Arm(n)), hint);
    if armed {
        // An orange-red ring about 8 px across with a 3 px hole.
        ui.c.stroke_circle(sx, by - 100.0, 2.75, 2.5, ui.t.h(0xff633f));
    } else {
        let ink = ui.hover_ink(hov, arm, ui.t.tx(0xd8e0e6), ui.t.tx(0xffffff));
        ui.c.fill_circle(sx, by - 100.0, 2.6, ink);
    }

    // Routing (spec: ui/mixer.md §5): the current track's green ⬇ (its cables are drawn over all strips: `cables`),
    // a send knob where the current track sends, else the ▲ "route to this track" button; an orange "^" marks tracks that receive a route.
    let ay = by - 38.0;
    let cur = s.selected_mixer;
    let cur_name = mx::name(&s.session, cur);
    if selected {
        down_arrow(ui, kx, ay);
    } else if let Some(level) = mx::send(&s.session, cur, n) {
        // Send knob (fader law) with its arc, the green "^" that removes the route; its cable is drawn with the others.
        let ky = by - 40.0;
        let id = KnobId::Send(cur, n);
        ui.hit(Rect::new(kx - 13.0, ky - 13.0, 26.0, 26.0), Action::Knob(id), s.knob_text(id));
        send_knob(ui, s, n, kx, ky, level);
        let ur = Rect::new(kx - 6.0, by - 61.0, 12.0, 8.0);
        let hov = ui.hit(
            ur,
            Action::Mix(MHit::Unroute(n)),
            format!("Remove the send from {cur_name} to {}", mx::name(&s.session, n)),
        );
        let ink = ui.hover_ink(hov, ur, t.accent, ui.t.tx(0xffffff));
        ui.c.fill_polygon(&[(kx - 4.0, by - 55.0), (kx, by - 59.0), (kx + 4.0, by - 55.0)], ink);
    } else if !(master && cur == 0) {
        let hint = format!("Enable send from {cur_name} to {}  Ctrl/Shift", mx::name(&s.session, n));
        let route = Rect::new(kx - 8.0, ay - 8.0, 16.0, 14.0);
        let hov = ui.hit(route, Action::Mix(MHit::Route(n)), hint);
        let mut g = Glyph::new();
        g.polygon(&[(kx - 6.5, ay + 3.0), (kx, ay - 3.5), (kx + 6.5, ay + 3.0)]);
        let ink = ui.hover_ink(hov, route, ui.t.tx(0xd8e0e6), t.accent);
        ui.c.glyph(ink, &g);
        if !master && mx::receives(&s.session, n) {
            ui.c.fill_polygon(&[(kx - 3.5, ay - 9.0), (kx, ay - 12.5), (kx + 3.5, ay - 9.0)], ui.t.h(0xf09a28));
        }
    }
    if !enabled {
        // Dim the strip while keeping its meter and controls visible.
        ui.c.fill_rect(Rect::new(left, ly.y(HEAD_Y1) + 1.0, w, bottom - ly.y(HEAD_Y1) - 1.0), body.with_alpha(105));
    }
}

// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Title bar contents (§2, §7). Left items follow the name column; the right group follows the right edge.
pub(super) fn title_bar(ui: &mut Ui, s: &State, win: Rect, c: Cols, f: &FrameInfo) {
    let t = ui.t;
    let lemon = super::super::lemon(ui);
    let (x, y, r) = (win.x, win.y, win.right());
    let ohov = ui.hit(Rect::new(x + 8.0, y + 6.0, 16.0, 17.0), Action::RackOptions, "Channel options");
    ui.c.fill_polygon(
        &[(x + 14.0, y + 10.5), (x + 18.5, y + 14.0), (x + 14.0, y + 17.5)],
        if ohov { ui.t.tx(0xffffff) } else { ui.t.tx(0xc2c8cc) },
    );
    // Loop starter: not available yet, greyed out.
    let sw = Rect::new(x + 34.0, y + 6.0, 16.0, 16.0);
    ui.off(sw, "Loop starter");
    icons::draw(ui.c, Icon::Countdown, sw, ui::kit::ink(t, ui::kit::State::NORMAL.with_disabled(true)));
    // Display filter combo (§7, §21).
    let combo = Rect::span(x + c.name_x - 1.0, x + c.name_x + c.name_w, y + 4.0, y + 27.0);
    let chov = ui.hit(combo, Action::RackFilter, "Channel display filter (PgUp/PgDn)");
    if lemon {
        lk::well(ui.c, t, combo, if chov { t.sunken.mix(t.button_hi, 0.5) } else { t.sunken });
    } else {
        ui.c.fill_rect(combo, ui.t.s(0x192227));
        let cf = combo.inset(1.0);
        ui.c.fill_rect(Rect::new(cf.x, cf.y, cf.w, 1.0), ui.t.s(0x303132));
        ui.c.fill_rect(Rect::new(cf.x, cf.y + 1.0, cf.w, cf.h / 2.0), ui.t.s(0x202122));
        ui.c.fill_rect(Rect::span(cf.x, cf.right(), cf.y + 1.0 + cf.h / 2.0, cf.bottom()), ui.t.s(0x1b1c1d));
    }
    let label = match rk::filter(&s.session.project) {
        rk::Filter::All => "All".to_string(),
        rk::Filter::Group(g) => rk::groups(&s.session.project).get(g).map_or("All".to_string(), |g| g.name.clone()),
        rk::Filter::Unsorted => "Unsorted".to_string(),
    };
    let lf = Font::new(17);
    let label = shorten(ui, lf, &label, combo.w - 18.0);
    ui.c.text(lf, combo.x + 6.0, y + 5.0, if chov { t.glyph.shade(0.1) } else { t.glyph }, &label);
    let ax = combo.right() - 9.0;
    ui.c.fill_polygon(&[(ax, y + 11.5), (ax + 4.0, y + 15.0), (ax, y + 18.5)], ui.t.s(0x686c6e));
    // Dots: drag to resize the channel buttons (§7).
    let dots = Rect::new(x + 200.0 + c.dx, y + 5.0, 10.0, 20.0);
    let dhov = ui.hit(dots, Action::RackDots, "Drag to resize channel buttons");
    for k in 0..4 {
        ui.c.fill_rect(
            Rect::new(x + 204.0 + c.dx, y + 8.0 + 4.0 * k as f32, 2.0, 2.0),
            if dhov { ui.t.tx(0xa0a4a6) } else { ui.t.s(0x4c4b47) },
        );
    }
    // Speaker: play / pause the pattern; orange while the pattern plays (§7).
    let spk = Rect::new(x + 213.0 + c.dx, y + 5.0, 19.0, 19.0);
    let shov = ui.hit(spk, Action::RackSpeaker, "Play / pause pattern");
    let pat_playing = f.playing && !f.paused && !f.song;
    let sc = if pat_playing {
        ui.t.h(0xffa53a)
    } else if shov {
        ui.t.tx(0xffffff)
    } else {
        t.glyph
    };
    icons::draw(ui.c, Icon::Speaker, Rect::new(x + 215.0 + c.dx, y + 7.0, 15.0, 15.0), sc);
    ui.c.push_clip(Rect::span(x + 236.0 + c.dx, r - 165.0, y, y + 29.0));
    // The window's name; "Instruments" where the full one does not fit before the swing knob.
    let (tf, tx) = (Font::new(17), x + 236.0 + c.dx);
    let name = if tx + ui.c.text_width(tf, "Instrument rack") <= r - 165.0 { "Instrument rack" } else { "Instruments" };
    ui.c.text(tf, tx, y + 5.0, t.text, name);
    ui.c.pop_clip();
    // Swing knob with its halo (§7); a non-zero swing draws an orange arc.
    let kx = r - 149.5;
    let swing = s.knob_at(KnobId::Swing, kx, y + 14.5, 14.0);
    ui.hit(Rect::new(kx - 12.0, y + 3.0, 24.0, 24.0), Action::Knob(KnobId::Swing), s.knob_text(KnobId::Swing));
    ui.c.fill_circle(kx, y + 14.5, 12.0, ui.t.s(0x212225));
    if swing > 0.0 {
        let start = 0.75 * std::f32::consts::PI;
        ui.c.arc(kx, y + 14.5, 10.5, start, 1.5 * std::f32::consts::PI * swing, 2.0, ui.t.h(0xffa53a));
    } else {
        ui.c.fill_circle(kx, y + 14.5, 10.5, ui.t.s(0x2b2d2f));
    }
    super::super::ball_knob(ui, kx, y + 14.5, 9.0, swing);
    // Pattern length box (§7): "···" = Auto, else the length in steps.
    let bx = Rect::span(r - 132.0, r - 100.0, y + 4.0, y + 26.0);
    let bhov = ui.hit(bx, Action::RackLen, "Pattern length");
    if lemon {
        lk::small_box(ui.c, t, bx, ui.t.s(0x35393b), bhov);
    } else {
        ui.c.fill_rrect(bx, 3.5, ui.t.s(0x191d1f));
        ui.c.fill_rect_gradient(bx.inset(1.0), ui.t.s(0x35393b), ui.t.s(0x2f3335), 3.0);
    }
    let lc = if bhov { ui.t.tx(0xffffff) } else { ui.t.tx(0xa7adb0) };
    match rk::explicit_len(&s.session) {
        None => {
            for k in 0..3 {
                ui.c.fill_rect(Rect::new(r - 116.0 + 3.0 * k as f32, y + 14.0, 2.0, 1.0), lc);
            }
        }
        Some(n) => ui.c.text_right(Font::new(14), r - 106.0, y + 6.0, lc, &n.to_string()),
    }
    spin_mark(ui, r - 104.0, y + 15.0, ui.t.s(0x6f7476));
    // Loop mode (§7, §15): green outline when on.
    let lr = Rect::new(r - 90.5, y + 5.0, 19.0, 19.0);
    let lhov = ui.hit(lr, Action::RackLoop, "Loop mode");
    let green = ui.t.a(0x8fd14a);
    if lemon {
        // Lemon: toggles are lit rounded squares with dark glyphs.
        if rk::loop_mode(&s.session) {
            lk::lit_in(ui.c, ui.t, lr, lk::r_btn(t), lhov);
        } else if lhov {
            ui.c.fill_rrect(lr, lk::r_btn(t), t.button_hi);
        }
        ui.c.icon(
            &ui::tabler::REPEAT,
            lr.inset(2.5),
            if rk::loop_mode(&s.session) { lk::ink_on_lit(ui.t) } else { t.glyph },
        );
    } else {
        if rk::loop_mode(&s.session) || lhov {
            ui.c.stroke_rrect(lr, 3.0, 1.0, if rk::loop_mode(&s.session) { green } else { t.glyph.shade(-0.3) });
        }
        ui.c.icon(
            &ui::tabler::REPEAT,
            lr.inset(2.5),
            if rk::loop_mode(&s.session) {
                green
            } else if lhov {
                ui.t.tx(0xffffff)
            } else {
                t.glyph
            },
        );
    }
    // Graph editor (§7, §14): blue outline when on.
    let gx = r - 58.0;
    let gr = Rect::new(gx - 9.5, y + 5.0, 19.0, 19.0);
    let ghov = ui.hit(gr, Action::RackGraph, "Step parameters (Ctrl+K)");
    let blue = ui.t.a(0x40a8e0);
    let gc = if lemon {
        if s.rack.graph_open {
            lk::lit_in(ui.c, ui.t, gr, lk::r_btn(t), ghov);
        } else if ghov {
            ui.c.fill_rrect(gr, lk::r_btn(t), t.button_hi);
        }
        if s.rack.graph_open { lk::ink_on_lit(ui.t) } else { t.glyph }
    } else {
        if s.rack.graph_open || ghov {
            ui.c.stroke_rrect(gr, 3.0, 1.0, if s.rack.graph_open { blue } else { t.glyph.shade(-0.3) });
        }
        if s.rack.graph_open {
            blue
        } else if ghov {
            ui.t.tx(0xffffff)
        } else {
            t.glyph
        }
    };
    for (i, hgt) in [5.0, 9.0, 6.0, 11.0, 4.0].into_iter().enumerate() {
        ui.c.fill_rect(Rect::new(gx - 7.0 + 3.0 * i as f32, y + 20.0 - hgt, 2.0, hgt), gc);
    }
    ui.c.fill_rect(Rect::new(gx - 8.0, y + 20.0, 16.0, 1.0), gc.shade(-0.3));
    // Step sequencer / piano roll overview (§6).
    let roll_view = s.rack_roll_view;
    let sxc = r - 35.0;
    let br = Rect::new(sxc - 10.0, y + 5.0, 20.0, 20.0);
    let hov = ui.hit(br, Action::RackRollView, "Interactive step sequencer / piano roll overview");
    // On (§6): orange outline with a dark orange fill; hover draws the outline. Off under High visibility: always the
    // hover look, in the Classic look the measured 2 px orange outline (spec: ui/settings-choices.md "Display: PPI
    // ruler, Force refreshes, Thick lines, High visibility").
    let hv = crate::high_visibility::on();
    if lemon {
        if roll_view {
            lk::lit_in(ui.c, ui.t, br, lk::r_btn(t), hov);
        } else if hov || hv {
            ui.c.fill_rrect(br, lk::r_btn(t), t.button_hi);
        }
        let oc = if roll_view { lk::ink_on_lit(ui.t) } else { t.accent };
        for i in 0..3 {
            ui.c.fill_rrect(Rect::new(sxc - 7.5 + 5.5 * i as f32, y + 9.0, 4.0, 11.0), 1.0, oc);
        }
    } else {
        if roll_view {
            ui.c.fill_rrect(br, 3.0, ui.t.h(0xc1923a));
            ui.c.fill_rrect(br.inset(1.0), 2.5, ui.t.h(0x574b30));
        } else if hv {
            ui.c.stroke_rrect(br, 3.0, 2.0, ui.t.h(0xf9b83f));
        } else if hov {
            ui.c.stroke_rrect(br, 3.0, 1.0, ui.t.h(0xc1923a));
        }
        let oc = if hov { ui.t.h(0xffd77a) } else { ui.t.h(0xffc642) };
        for i in 0..3 {
            let b = Rect::new(sxc - 8.0 + 5.5 * i as f32, y + 9.0, 4.5, 11.0);
            ui.c.fill_rect(b, oc);
            ui.c.fill_rect(Rect::new(b.x + 0.5, b.y + 2.0, b.w - 1.0, 1.0), Color::rgb(0x71292b));
        }
    }
    let close = Rect::new(r - 22.0, y + 6.0, 16.0, 16.0);
    let hov = super::super::close_button(ui, close, close, Action::CloseWin(Win::ChannelRack), "Close");
    icons::draw(ui.c, Icon::Close, close.inset(1.5), if hov { ui.t.tx(0xffffff) } else { t.glyph });
}

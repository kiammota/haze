// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Title bar contents (§2, §7). Left items follow the name column; the right group follows the right edge.
pub(super) fn title_bar(ui: &mut Ui, s: &State, win: Rect, c: Cols, f: &FrameInfo) {
    let t = ui.t;
    // The shared frame reserves the rightmost space for window buttons.
    let (x, y, r) = (win.x, win.y - 4.0, win.right() - 64.0);
    let options = Rect::new(x + 98.0, y + 6.0, 16.0, 17.0);
    let ohov = ui.hit(options, Action::RackOptions, "Channel options");
    let open = ui.menu_open_at(options);
    ui.menu_arrow(
        options.cx(),
        options.cy(),
        ui::kit::MenuIndicator::triangle(4.0),
        options,
        ohov,
        open,
        if ohov { t.text } else { t.glyph },
    );

    // Keep the title and window buttons clear even when the channel name column is narrow.
    let dots_x = (x + 200.0 + c.dx).max(x + 166.0);
    let combo = Rect::span(x + 118.0, dots_x - 2.0, y + 4.0, y + 27.0);
    let chov = ui.hit(
        combo,
        Action::RackFilter,
        "Channel display filter (PgUp/PgDn)",
    );
    let label = match rk::filter(&s.session.project) {
        rk::Filter::All => "All".to_string(),
        rk::Filter::Group(g) => rk::groups(&s.session.project)
            .get(g)
            .map_or("All".to_string(), |g| g.name.clone()),
        rk::Filter::Unsorted => "Unsorted".to_string(),
    };
    crate::views::menu_combo(
        ui,
        combo,
        &label,
        Font::new(17),
        ui::kit::State::hover(chov),
    );

    let dots = Rect::new(dots_x, y + 5.0, 10.0, 20.0);
    let dhov = ui.hit(dots, Action::RackDots, "Drag to resize channel buttons");
    for k in 0..4 {
        ui.c.fill_rect(
            Rect::new(dots_x + 4.0, y + 8.0 + 4.0 * k as f32, 2.0, 2.0),
            if dhov { t.text } else { t.text_dim },
        );
    }
    let spk = Rect::new(dots_x + 13.0, y + 5.0, 19.0, 19.0);
    let shov = ui.hit(spk, Action::RackSpeaker, "Play / pause pattern");
    let pat_playing = f.playing && !f.paused && !f.song;
    let look = if pat_playing {
        super::super::Look::On
    } else if shov {
        super::super::Look::Hover
    } else {
        super::super::Look::Off
    };
    let ink = super::super::toolbar_face(ui, spk, look);
    icons::draw(ui.c, Icon::Speaker, spk.inset(2.0), ink);

    // The unavailable loop starter is shown when there is room before the swing control.
    let starter = Rect::new(dots_x + 34.0, y + 6.0, 16.0, 16.0);
    if starter.right() < r - 162.0 {
        ui.off(starter, "Loop starter");
        icons::draw(
            ui.c,
            Icon::Countdown,
            starter,
            ui::kit::ink(t, ui::kit::State::NORMAL.with_disabled(true)),
        );
    }
    let kx = r - 149.5;
    let swing = s.knob_at(KnobId::Swing, kx, y + 14.5, 9.0);
    ui.hit(
        Rect::new(kx - 10.0, y + 4.5, 20.0, 20.0),
        Action::Knob(KnobId::Swing),
        s.knob_text(KnobId::Swing),
    );
    super::super::knob(ui, kx, y + 14.5, 9.0, swing, false);
    // Pattern length box (§7): "···" = Auto, else the length in steps.
    let bx = Rect::span(r - 132.0, r - 100.0, y + 4.0, y + 26.0);
    let bhov = ui.hit(bx, Action::RackLen, "Pattern length");
    let length = rk::explicit_len(&s.session).map_or_else(|| "···".to_string(), |n| n.to_string());
    ui::kit::value_box(
        ui.c,
        t,
        bx,
        &length,
        Font::new(14),
        ui::kit::State::hover(bhov),
    );
    let lr = Rect::new(r - 90.5, y + 5.0, 19.0, 19.0);
    let lhov = ui.hit(lr, Action::RackLoop, "Loop mode");
    let look = if rk::loop_mode(&s.session) {
        super::super::Look::On
    } else if lhov {
        super::super::Look::Hover
    } else {
        super::super::Look::Off
    };
    let ink = super::super::toolbar_face(ui, lr, look);
    ui.c.icon(&ui::tabler::REPEAT, lr.inset(2.5), ink);
    let gx = r - 58.0;
    let gr = Rect::new(gx - 9.5, y + 5.0, 19.0, 19.0);
    let ghov = ui.hit(gr, Action::RackGraph, "Step parameters (Ctrl+K)");
    let look = if s.rack.graph_open {
        super::super::Look::On
    } else if ghov {
        super::super::Look::Hover
    } else {
        super::super::Look::Off
    };
    let ink = super::super::toolbar_face(ui, gr, look);
    for (i, hgt) in [5.0, 9.0, 6.0, 11.0, 4.0].into_iter().enumerate() {
        ui.c.fill_rect(
            Rect::new(gx - 7.0 + 3.0 * i as f32, y + 20.0 - hgt, 2.0, hgt),
            ink,
        );
    }
    ui.c.fill_rect(Rect::new(gx - 8.0, y + 20.0, 16.0, 1.0), ink);
    // Step sequencer / piano roll overview (§6).
    let roll_view = s.rack_roll_view;
    let sxc = r - 35.0;
    let br = Rect::new(sxc - 10.0, y + 5.0, 20.0, 20.0);
    let hov = ui.hit(
        br,
        Action::RackRollView,
        "Interactive step sequencer / piano roll overview",
    );
    let look = if roll_view {
        super::super::Look::On
    } else if hov {
        super::super::Look::Hover
    } else {
        super::super::Look::Off
    };
    let ink = super::super::toolbar_face(ui, br, look);
    for i in 0..3 {
        ui.c.fill_rect(
            Rect::new(sxc - 8.0 + 5.5 * i as f32, y + 9.0, 4.5, 11.0),
            ink,
        );
    }
}

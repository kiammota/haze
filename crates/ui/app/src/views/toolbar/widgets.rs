// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Caption buttons anchored vertically to the toolbar row centre.
pub(super) fn caption(ui: &mut Ui, c: &Ctx) {
    let (t, a) = (ui.t, c.a);
    let slot = a.span(0.0, 68.0, 0.0, ROW_H);
    let btn_s = 19.0;
    let gap = 2.0;
    let total_w = btn_s * 3.0 + gap * 2.0;
    let start_x = (slot.cx() - total_w * 0.5).round();
    let y = (slot.cy() - btn_s * 0.5).round();
    for (i, (icon, action, hint)) in [
        (Icon::Minimize, Action::Minimize, "Minimize"),
        (Icon::Restore, Action::Maximize, "Restore / maximize"),
        (Icon::Close, Action::Close, "Exit Haze"),
    ]
    .into_iter()
    .enumerate()
    {
        let r = Rect::new(start_x + i as f32 * (btn_s + gap), y, btn_s, btn_s);
        let down = ui.down(r, &action);
        let hov = ui.hit(r, action, hint);
        let close = i == 2;
        ui::kit::title_button_back(ui.c, t, r, close, hov || down, down);
        let icon_r = Rect::new((r.cx() - 6.5).round(), (r.cy() - 6.5).round(), 13.0, 13.0);
        let ink =
            ui::kit::title_button_ink(t, close, hov || down, down, t.text_dim.mix(t.glyph, 0.6));
        icons::draw(ui.c, icon, icon_r, ink);
    }
}

/// Hint panel: project title + hint / message, anchored to `hp` bounds so text never overflows.
pub(super) fn hint_panel(ui: &mut Ui, c: &Ctx) {
    let (t, a, s, f) = (ui.t, c.a, c.s, c.f);
    let hp = a.span(72.0, 376.0, 4.0, 36.0);
    sunken(ui, hp, t.sunken);
    ui.hit(hp, Action::DragWindow, "Status bar");
    let icon_r = Rect::new(hp.right() - 18.0, hp.bottom() - 17.0, 14.0, 14.0);
    let text_x = hp.x + 6.0;
    let max_text_w = (icon_r.x - 4.0 - text_x).max(0.0);
    ui.c.text_clip(
        Font::new(13),
        text_x,
        hp.y + 2.0,
        max_text_w,
        t.text_dim.shade(-0.05),
        &f.title,
    );
    let hint: &str = if !f.hint.is_empty() {
        &f.hint
    } else {
        s.message.as_deref().unwrap_or("")
    };
    // The detected chord at the panel's right, the hint giving way to it.
    let chord = chord_shown(s);
    let cw = chord.map_or(0.0, |c| ui.c.text_width(Font::new(14), c) + 8.0);
    if let Some(c) = chord {
        ui.c.text_right(Font::new(14), icon_r.x - 4.0, hp.y + 15.0, t.accent, c);
    }
    ui.c.text_clip(
        Font::new(14),
        text_x,
        hp.y + 15.0,
        (max_text_w - cw).max(0.0),
        t.text,
        hint,
    );
    icons::draw(ui.c, Icon::MidiControl, icon_r, ui.t.s(0x515457));
}

/// Transport group: PAT / SONG, play, stop, record and the tempo (to the tempo box's right edge, x 570).
pub(super) fn transport(ui: &mut Ui, c: &Ctx) {
    let (t, a, s, f) = (ui.t, c.a, c.s, c.f);
    let capsule = a.span(383.0, 483.0, 4.0, 36.0);
    ui::kit::bordered(
        ui.c,
        capsule,
        ui::kit::METRICS.radius,
        t.toolbar_line,
        t.button,
    );
    ui.c.fill_rect(a.r(Rect::new(418.0, 6.0, 1.0, 29.0)), t.toolbar_line);
    ui.c.fill_rect(a.r(Rect::new(449.0, 6.0, 1.0, 29.0)), t.toolbar_line);
    // PAT / SONG fill the whole top / bottom half of the capsule's left section.
    let pat = a.span(384.0, 418.0, 5.0, 20.0);
    let song = a.span(384.0, 418.0, 20.0, 35.0);
    ui.hit(
        pat,
        Action::PatSong(false),
        "Pattern: play the current pattern",
    );
    ui.hit(song, Action::PatSong(true), "Song: play the arrangement");
    for (r, label, active) in [(pat, "PAT", !s.song_mode()), (song, "SONG", s.song_mode())] {
        if active {
            ui.c.push_clip(r);
            super::super::toolbar_face(ui, capsule, super::super::Look::On);
            ui.c.pop_clip();
        }
        ui.c.text_center(
            Font::condensed(10, 5),
            r,
            if active { t.accent } else { t.glyph_dim },
            label,
        );
    }
    // Lit while playing, with a pause glyph (Play pauses); unlit with the play glyph when paused.
    let play_on = f.playing && !f.paused;
    for (r, icon, on, action, hint) in [
        (
            a.span(419.0, 449.0, 5.0, 35.0),
            Icon::Play,
            play_on,
            Action::Play,
            "Play / pause (Space plays / stops)",
        ),
        (
            a.span(450.0, 482.0, 5.0, 35.0),
            Icon::Stop,
            false,
            Action::Stop,
            "Stop (Space)",
        ),
    ] {
        let hov = ui.hit(r, action.clone(), hint);
        let on = on || ui.down(r, &action);
        // Lit sections fill their whole slot of the capsule (clipped to its round end); hovered ones too, by fading.
        let glow = super::super::button_glow(ui, r, hov && !on);
        if on {
            ui.c.push_clip(r);
            super::super::toolbar_face(ui, capsule, super::super::Look::On);
            ui.c.pop_clip();
        } else if glow > 0.0 {
            let l = ui.c.begin_layer(r, false);
            ui.c.push_clip(r);
            ui.c.fill_rrect(capsule.inset(1.0), ui::kit::METRICS.radius, t.button_hi);
            ui.c.pop_clip();
            ui.c.end_layer(l, glow);
        }
        let gs = (r.w.min(r.h) - 14.0).clamp(12.0, 16.0);
        let g = Rect::new(
            (r.cx() - gs * 0.5).round(),
            (r.cy() - gs * 0.5).round(),
            gs,
            gs,
        );
        let c = if on { t.accent } else { t.glyph };
        if icon == Icon::Play && s.session.rec.waiting {
            // Waiting for input (spec: ui/recording.md §3): three dots.
            for k in [-1.0, 0.0, 1.0] {
                ui.c.fill_circle(g.cx() + k * g.w * 0.32, g.cy(), (g.w * 0.1).max(1.5), c);
            }
        } else if icon == Icon::Play && on {
            // Pause: two bars.
            let (w, h) = (g.w * 0.22, g.h * 0.7);
            let y = g.cy() - h / 2.0;
            ui.c.fill_rrect(Rect::new(g.cx() - w * 1.6, y, w, h), 1.0, c);
            ui.c.fill_rrect(Rect::new(g.cx() + w * 0.6, y, w, h), 1.0, c);
        } else {
            icons::draw(ui.c, icon, g, c);
        }
    }
    // Record (spec: ui/recording.md §2): armed, the whole round face fills with the record colour, a lighter rim and a
    // dark dot in the middle; disarmed, a small dimmed dot. The record colour is white under High visibility
    // (`crate::high_visibility`).
    let rec = a.span(486.0, 513.0, 7.0, 33.0);
    let hov = ui.hit(
        rec,
        Action::Record,
        crate::record::hint(&crate::settings_file::store()),
    );
    let armed = s.session.rec.armed;
    let down = ui.down(rec, &Action::Record);
    let dot = crate::high_visibility::record_dot(t, crate::high_visibility::on());
    let paint = |ui: &mut Ui, hov: bool| {
        let bg = if hov { t.button_hi } else { t.button };
        ui.c.fill_circle(rec.cx(), rec.cy(), 14.0, t.toolbar_line);
        ui.c.fill_circle(
            rec.cx(),
            rec.cy(),
            13.0,
            if armed { bg.mix(dot, 0.18) } else { bg },
        );
        ui.c.fill_circle(
            rec.cx(),
            rec.cy(),
            5.6,
            if armed || hov { dot } else { dot.mix(bg, 0.35) },
        );
    };
    // Its hover look comes and goes over that.
    let face = Rect::new(rec.cx() - 14.0, rec.cy() - 14.0, 28.0, 28.0);
    let glow = super::super::button_glow(ui, face, hov && !down);
    paint(ui, down);
    if glow > 0.0 && !down {
        let l = ui.c.begin_layer(face.outset(1.0), false);
        paint(ui, true);
        ui.c.end_layer(l, glow);
    }
}

pub(super) fn bpm(ui: &mut Ui, c: &Ctx) {
    let (t, a, s, f) = (ui.t, c.a, c.s, c.f);
    // Tempo, metronome and Playlist grid share a group that can be moved independently.
    let tb = a.span(517.0, 570.0, 6.0, 34.0);
    if s.playlist.tempo_grid {
        ui.hit(
            tb,
            Action::Tempo,
            "Tempo (drag up/down: the whole number, or the decimal place the drag starts on)",
        );
    } else {
        ui.off(tb, "BPM editing while tempo is disabled");
    }
    value_field(ui, tb, false);
    let digits = t.glyph;
    // While playing, the tempo playback is at: tempo automation moves it (spec: audio/timing.md "Tempo that changes").
    let whole = format!("{}", f.tempo.trunc() as i64);
    let frac = format!(".{:03}", ((f.tempo.fract()) * 1000.0).round() as i64 % 1000);
    let ww = ui.c.text_width(Font::condensed(19, 6), &whole);
    let fw = ui.c.text_width(Font::condensed(13, 5), &frac);
    let x0 = (tb.right() - 11.0 - ww - fw).max(tb.x + 2.0);
    // Where each decimal digit starts (band px), for the drag's step (the point counts as the whole number).
    if !c.preview {
        let mut small = |n: usize| x0 + ww + ui.c.text_width(Font::condensed(13, 5), &frac[..n]);
        s.tempo_digits.set([small(1), small(2), small(3)]);
    }
    ui.c.push_clip(tb.inset(1.0));
    ui.c.text(Font::condensed(19, 6), x0, a.y(9.0), digits, &whole);
    ui.c.text(
        Font::condensed(13, 5),
        x0 + ww,
        a.y(16.0),
        t.glyph_dim.shade(0.3),
        &frac,
    );
    ui.c.pop_clip();
    let (rx, cy) = (tb.right() - 6.0, tb.cy());
    ui.c.fill_polygon(
        &[(rx - 3.0, cy - 2.5), (rx, cy - 6.5), (rx + 3.0, cy - 2.5)],
        t.glyph_dim,
    );
    ui.c.fill_polygon(
        &[(rx - 3.0, cy + 2.5), (rx, cy + 6.5), (rx + 3.0, cy + 2.5)],
        t.glyph_dim,
    );
    if !s.playlist.tempo_grid {
        ui.veil(tb, t.sunken_dark);
    }
    let metronome = a.r(btn(575.0, 4.0));
    if s.playlist.tempo_grid {
        tool_button(
            ui,
            metronome,
            Icon::Metronome,
            crate::metronome::on(),
            Action::Metronome,
            "Metronome (Ctrl+M) - right-click for the sound and volume",
        );
    } else {
        tool_button(
            ui,
            metronome,
            Icon::Metronome,
            false,
            Action::Placeholder("Metronome requires the tempo grid"),
            "Metronome requires the tempo grid",
        );
    }
    let grid_button = a.span(611.0, 627.0, 11.0, 29.0);
    let hover = ui.hit(
        grid_button,
        Action::PlaylistTempoGrid,
        "Playlist tempo grid",
    );
    let grid_on = s.playlist.tempo_grid;
    let status = if grid_on {
        ui::kit::LedStatus::Enabled
    } else {
        ui::kit::LedStatus::Muted
    };
    ui::kit::led_status(
        ui.c,
        t,
        (grid_button.cx(), grid_button.cy()),
        7.0,
        status,
        1.0,
        hover && grid_on,
    );
    let ink = if grid_on { t.sunken_dark } else { t.text_dim };
    icons::draw(ui.c, Icon::Countdown, grid_button.inset(4.0), ink);
}

pub(super) fn search(ui: &mut Ui, c: &Ctx) {
    tool_button(
        ui,
        c.a.r(btn(1441.0, 4.0)),
        Icon::Search,
        false,
        Action::CommandPalette,
        "Search commands and items",
    );
}

/// Recording options. The metronome works (spec: ui/metronome.md); the others wait for recording.
pub(super) fn recording(ui: &mut Ui, c: &Ctx) -> bool {
    let a = c.a;
    // Start on input, Recording precount, Blend, Loop record (spec: ui/recording.md §3-4).
    use crate::record::Opt;
    let opts = [
        (Icon::WaitInput, Opt::Wait),
        (Icon::Countdown, Opt::Precount),
        (Icon::Blend, Opt::Blend),
        (Icon::LoopRecord, Opt::Loop),
    ];
    for (i, (icon, opt)) in opts.into_iter().enumerate() {
        let r = a.r(btn(580.0 + 33.0 * i as f32, 4.0));
        if r.right() > c.fit {
            return false;
        }
        tool_button(
            ui,
            r,
            icon,
            opt.on(&crate::settings_file::store()),
            Action::RecOpt(opt),
            crate::record::option_hint(opt),
        );
    }
    true
}

/// Song position (B:S:T, or M:S:CS: a click toggles, right-click opens the mode menu).
pub(super) fn time(ui: &mut Ui, c: &Ctx) {
    let (t, a, s, f) = (ui.t, c.a, c.s, c.f);
    let tp = a.span(745.0, 873.0, 4.0, 36.0);
    ui.c.fill_rect(tp, ui.t.s(0x212829));
    ui.c.fill_rect(tp.inset(1.0), t.time_panel);
    // spec: ui/time-display.md §2-3 (the bar's signature is the project's).
    ui.hit(tp, Action::Clock, s.clock.hint());
    ui.live(Live::Clock, tp);
    let ppq = f64::from(s.session.project.ppq.max(1));
    // A bar that makes no signature (3 steps per beat) counts its beats as quarters.
    let sig = s
        .session
        .project
        .signature()
        .unwrap_or((s.session.project.bar().0, 4));
    let secs = f.tick / ppq * 60.0 / s.session.project.tick_tempo(s.tempo().max(1.0));
    let ticks96 = f.tick * 96.0 / ppq;
    // The bars count from the Start marker's bar (spec: ui/playlist.md §7a, ui/performance-mode.md §1).
    let start = crate::playlist::start_marker(&s.session)
        .filter(|_| f.song && s.clock.mode == crate::clock::Mode::Bar);
    let (bar, step, tick) = match start {
        Some(z) => s.clock.bars_from(
            ticks96,
            (f64::from(z) * 96.0 / ppq / 384.0).floor() * 384.0,
            sig,
        ),
        None => {
            let (b, st, t) = s.clock.reading(secs, ticks96, sig);
            (i64::from(b), st, t)
        }
    };
    // Light digits drawn piece by piece (measured: big 36 px condensed to 14, small 24 to 9),
    // right-aligned so long bar numbers grow to the left and never leave the panel.
    let (big, small) = (Font::light(32, 13), Font::light(22, 8));
    let bar_s = bar.to_string();
    let step_s = format!("{step:02}");
    let tick_s = format!("{tick:02}");
    let (bw, sw, kw) = (
        ui.c.text_width(big, &bar_s),
        ui.c.text_width(big, &step_s),
        ui.c.text_width(small, &tick_s),
    );
    let right = a.x(863.0);
    let tick_x = right - kw;
    let step_x = tick_x - 8.0 - sw;
    let bar_x = (step_x - 8.0 - bw).max(tp.x + 2.0);
    ui.c.push_clip(tp.inset(1.0));
    let g = t.glyph;
    if let Some(c) = s.session.rec.count.filter(|c| c.left() > 0) {
        // A recording count-in (spec: ui/recording.md §3): the beats left.
        ui.c.text_center(
            Font::light(22, 8),
            Rect::new(tp.x, tp.y + 2.0, tp.w, tp.h - 2.0),
            g,
            &format!("REC IN {}", c.left()),
        );
    } else {
        ui.c.text(big, bar_x, a.y(-3.0), g, &bar_s);
        // Centered on the big digits (which span y 9..31), not on the small ones like the colon below.
        ui.c.fill_rect(Rect::new(step_x - 5.5, a.y(14.0), 2.0, 2.5), g);
        ui.c.fill_rect(Rect::new(step_x - 5.5, a.y(24.0), 2.0, 2.5), g);
        ui.c.text(big, step_x, a.y(-3.0), g, &step_s);
        ui.c.fill_rect(Rect::new(tick_x - 5.0, a.y(21.0), 2.0, 2.0), g);
        ui.c.fill_rect(Rect::new(tick_x - 5.0, a.y(29.5), 2.0, 2.0), g);
        ui.c.text(small, tick_x, a.y(9.0), g, &tick_s);
    }
    ui.c.pop_clip();
    let label = s.clock.label();
    ui.c.text_right(
        Font::condensed(7, 3).bold(),
        a.x(871.0),
        a.y(5.0),
        t.glyph.shade(-0.1),
        label,
    );
}

/// The output monitor (spec ui/monitor.md): a scope / analyzer panel at x 882..968 and two peak bars at x 970..1047.
pub(super) fn monitor(ui: &mut Ui, c: &Ctx) {
    use crate::monitor::{Mode, COLS};
    let (a, s) = (c.a, c.s);
    let (fill, ink) = (ui.t.sunken_dark, ui.t.glyph);
    let m = &s.monitor;
    // Left panel: border, then 84 x 31 px of picture, bottom edge at y 36. Pictures are drawn as cells, which tile at
    // any scale (spec ui/ui-scaling.md §4).
    let scope = a.r(Rect::new(880.0, 4.0, 86.0, 33.0));
    sunken(ui, scope, fill);
    let (x0, bottom) = (a.x(881.0), a.y(36.0));
    match m.mode {
        Mode::Spectrum => {
            for col in 0..COLS {
                let h = m.bar(col) * 31.0;
                let whole = h.floor();
                let x = x0 + col as f32;
                if whole > 0.0 {
                    ui.c.fill_cell(Rect::new(x, bottom - whole, 1.0, whole), ink);
                }
                let part = h - whole;
                if part > 0.05 && whole < 31.0 {
                    ui.c.fill_cell(
                        Rect::new(x, bottom - whole - 1.0, 1.0, 1.0),
                        ink.with_alpha((part * 255.0) as u8),
                    );
                }
            }
        }
        Mode::Scope => {
            let cy = a.y(20.0);
            let inner = Rect::new(x0, a.y(5.0), COLS as f32, 31.0);
            ui.c.push_clip(inner);
            let mut pts = Vec::with_capacity(COLS);
            for (col, &(lo, hi)) in m.wave.iter().enumerate().take(COLS) {
                let mid = (lo + hi) * 0.5;
                pts.push((x0 + col as f32 + 0.5, cy - mid * 14.0));
            }
            ui.c.polyline_smooth(&pts, 1.8, ink);
            ui.c.pop_clip();
        }
    }
    ui.hit(
        scope,
        Action::Monitor,
        "Oscilloscope / spectrum analyzer (click to switch)",
    );

    // Right panel: two peak bars and their held peaks.
    let peaks = a.r(Rect::new(968.0, 4.0, 77.0, 23.0));
    sunken(ui, peaks, fill);
    let hi = ui.t.glyph;
    let x0 = a.x(969.0);
    for i in 0..2 {
        let y = a.y(5.0 + 11.0 * i as f32);
        let hold = (m.meter_pos(m.hold[i].0) * 75.0).round();
        if m.hold[i].1.is_some() && hold >= 1.0 {
            ui.c.fill_rect(Rect::new(x0 + hold - 1.0, y, 1.0, 10.0), hi);
        }
        let len = (m.meter_pos(m.meter_db[i]) * 75.0).round();
        if len < 1.0 {
            continue;
        }
        ui.c.fill_rect(Rect::new(x0, y + 1.0, len, 8.0), ui.t.glyph_dim);
        if m.clipped(i) {
            ui.c.fill_rect(Rect::new(x0 + 72.0, y, 3.0, 10.0), ui.t.meter_clip);
        }
    }
    ui.hit(peaks, Action::Swallow, "Output level (peak L / R)");
}

/// CPU panel (spec: ui/main-window.md §13): audio load (bar, percent, recent history or the Misc counts), memory,
/// voices (or frames per second), dropouts. The hint is the reading in words (`App::tick`).
pub(super) fn cpu(ui: &mut Ui, c: &Ctx) {
    let (t, a, s) = (ui.t, c.a, c.s);
    let cpu = a.r(crate::app::CPU_RECT);
    sunken(ui, cpu, t.sunken_dark);
    ui.hit(cpu, Action::CpuPanel, "");
    let r = &s.cpu.now;
    let level = |load: u32| match load {
        0..75 => t.glyph,
        75..100 => t.meter_high,
        _ => t.meter_clip,
    };
    let k = (r.load as f32 / 100.0).min(1.0);
    ui.c.fill_rect(
        a.r(Rect::new(1055.0, 6.0, 1.5, 12.0)),
        t.glyph.with_alpha(60),
    );
    if k > 0.0 {
        ui.c.fill_cell(
            a.r(Rect::new(1055.0, 6.0 + 12.0 * (1.0 - k), 1.5, 12.0 * k)),
            level(r.load),
        );
    }
    ui.c.text(Font::new(10), a.x(1060.0), a.y(6.0), t.text_dim, "CPU");
    let load_ink = if r.load >= 75 { level(r.load) } else { t.glyph };
    ui.c.text_right(
        Font::new(17),
        a.x(1134.0),
        a.y(3.0),
        load_ink,
        &format!("{}%", r.load),
    );
    if let Some(m) = r.misc {
        // Misc: handles, threads, fonts in the history's place.
        ui.c.text(
            Font::new(13),
            a.x(1058.0),
            a.y(20.0),
            t.glyph,
            &format!("{} H  {} T  {} F", m.handles, m.threads, m.fonts),
        );
    } else {
        // One 2 px column per reading, newest on the right, full height at 100 %.
        for (i, &h) in s.cpu.history.iter().rev().enumerate() {
            let hh = (11.0 * h as f32 / 100.0).min(11.0).round();
            if hh > 0.0 {
                ui.c.fill_cell(
                    a.r(Rect::new(1128.0 - 2.0 * i as f32, 32.0 - hh, 2.0, hh)),
                    level(h).with_alpha(170),
                );
            }
        }
        ui.c.line(
            a.x(1055.0),
            a.y(32.0),
            a.x(1130.0),
            a.y(32.0),
            1.0,
            t.glyph.with_alpha(160),
        );
    }
    let mem = r.mem_mb.map_or("- MB".to_string(), |m| format!("{m} MB"));
    ui.c.text_right(Font::condensed(18, 6), a.x(1195.0), a.y(3.0), t.glyph, &mem);
    if s.cpu.fps_view {
        let unit = Font::new(13);
        let uw = ui.c.text_width(unit, "fps");
        ui.c.text_right(unit, a.x(1166.0), a.y(21.0), t.text_dim, "fps");
        ui.c.text_right(
            Font::condensed(18, 6),
            a.x(1166.0) - uw - 2.0,
            a.y(17.0),
            t.text_dim,
            &r.fps.to_string(),
        );
    } else {
        ui.c.text_right(
            Font::condensed(18, 6),
            a.x(1166.0),
            a.y(17.0),
            t.text_dim,
            &r.voices.to_string(),
        );
    }
    if r.dropouts > 0 {
        ui.c.text_right(
            Font::condensed(18, 6),
            a.x(1195.0),
            a.y(17.0),
            if r.lit { t.meter_clip } else { t.text_dim },
            &s.cpu.dropout_text(),
        );
    }
}

/// The build's version and distribution channel, as shown in the toolbar.
fn version_label(version: &str, channel: Option<&str>) -> String {
    let build = match channel {
        Some("nightly") => "Official build, Nightly",
        Some("stable") if version.starts_with("0.") => "Official build, Alpha",
        Some("stable") => "Official build",
        _ => "Source build",
    };
    format!("HAZE v{version} ({build})")
}

/// The version occupies the utility panel's former slot and has no mouse action.
pub(super) fn version(ui: &mut Ui, c: &Ctx) -> bool {
    if c.a.x(1435.0) > c.fit {
        return false;
    }
    let r = c.a.span(1204.0, 1440.0, 2.0, 39.0);
    static LABEL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let label =
        LABEL.get_or_init(|| version_label(crate::version::VERSION, crate::version::CHANNEL));
    let mut font = Font::new(14);
    if ui.c.text_width(font, label) > r.w - 8.0 {
        font = Font::new(12);
    }
    let width = ui.c.text_width(font, label);
    if width > r.w - 8.0
        && let Some(split) = label.rfind(" (")
    {
        let half = r.h / 2.0;
        ui.c.text_center(
            font,
            Rect::new(r.x, r.y, r.w, half),
            ui.t.text_dim,
            &label[..split],
        );
        ui.c.text_center(
            font,
            Rect::new(r.x, r.y + half, r.w, half),
            ui.t.text_dim,
            &label[split + 1..],
        );
        return true;
    }
    let x = (r.cx() - width / 2.0).max(r.x + 4.0);
    let y = r.cy() - ui.c.line_height(font) / 2.0;
    ui.c.text_clip(
        font,
        x,
        y,
        (r.right() - 4.0 - x).max(0.0),
        ui.t.text_dim,
        label,
    );
    true
}

/// Menu bar: items are anchored symmetrically inside `mb` and centred within their button bounds.
pub(super) fn menu_bar(ui: &mut Ui, c: &Ctx) {
    let (t, a, s) = (ui.t, c.a, c.s);
    let mb = a.r(menus::MENU_BAR_HOME);
    let dmg = super::super::scale_rect(mb, super::super::band_k(s));
    ui.c.fill_rect_gradient(mb, t.menu_panel.shade(-0.04), t.menu_panel.shade(0.02), 3.0);
    ui.c.stroke_rrect(mb, 3.0, 1.0, t.toolbar_line.shade(-0.1));
    let layout = menus::bar_layout_in(ui.c, mb);
    let mut items = Vec::with_capacity(menus::MENUS.len());
    let mut glide_target = None;
    for (i, (m, (r, size))) in menus::MENUS.iter().zip(layout).enumerate() {
        let title = m.title;
        let hov = ui.hit(r, Action::Menu(i), title);
        let open = s.menu_open == Some(i) && !c.preview;
        if open {
            glide_target = Some((r, true));
        } else if hov && glide_target.is_none() {
            glide_target = Some((r, false));
        }
        items.push((i, title, size, r, hov, open));
    }

    if let Some(pill) = s.motion.borrow_mut().glide(
        crate::motion::Slot::MenuBar,
        crate::motion::key("menubar_pill"),
        glide_target.map(|g| g.0),
        dmg,
    ) {
        let is_open = glide_target.is_some_and(|g| g.1);
        let alpha = if is_open { 235 } else { 155 };
        ui.c.fill_rrect(pill, 3.0, t.menu_drop_hi.with_alpha(alpha));
        if is_open {
            ui.c.fill_rect(
                Rect::new(pill.x + 3.0, pill.bottom() - 2.0, pill.w - 6.0, 2.0),
                t.accent,
            );
        }
    }

    for (i, title, size, r, hov, open) in items {
        let hfade = if c.preview {
            0.0
        } else {
            s.motion.borrow_mut().hover_timed(
                crate::motion::key(("menubar_hov", i)),
                hov && !open,
                dmg,
                (0.075, 0.145),
            )
        };
        if !open && hfade > 0.01 && glide_target.is_some_and(|g| g.1) {
            ui.c.fill_rrect(
                r,
                3.0,
                t.menu_drop_hi.with_alpha((125.0 * hfade).round() as u8),
            );
        }
        let font = Font::new(size as u16);
        let fg = if open || hov {
            t.text
        } else if hfade > 0.01 {
            t.menu_text.mix(t.text, hfade)
        } else {
            t.menu_text
        };
        ui.c.text_center(font, r, fg, title);
    }
}

#[cfg(test)]
mod version_tests {
    use super::*;

    #[test]
    fn labels_distinguish_source_and_release_builds() {
        assert_eq!(version_label("0.1.0", None), "HAZE v0.1.0 (Source build)");
        assert_eq!(
            version_label("0.1.0", Some("stable")),
            "HAZE v0.1.0 (Official build, Alpha)"
        );
        assert_eq!(
            version_label("1.0.0", Some("stable")),
            "HAZE v1.0.0 (Official build)"
        );
        assert_eq!(
            version_label("2026.12.28.1", Some("nightly")),
            "HAZE v2026.12.28.1 (Official build, Nightly)"
        );
    }
}

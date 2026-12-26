// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

/// A track header (§6, §6a): a rectangular row with the name, activity indicator and mute control. A group is one block
/// in its group track's colour: the group track spans the width with a collapse arrow, its members are indented;
/// a collapsed group's members are bare strips. `heads` is the header column: a row scrolled part way out of it takes
/// clicks only inside it (issue #411: a tall track's header took the title bar's).
/// Compact title-bar toolbar: Options | Snap | 9 editing tools | Stretch, with consistent 18x18 buttons.
pub(super) fn paint_toolbar(ui: &mut Ui, s: &State, r: Rect) {
    let t = ui.t;
    let ty = r.y + 2.0;
    let sep = |ui: &mut Ui, x: f32| {
        ui.c.fill_rect(Rect::new(x, ty + 3.0, 1.0, 12.0), t.text_faint.with_alpha(75));
    };

    let b = Rect::new(r.x + 6.0, ty, 18.0, 18.0);
    let hov = ui.hit(b, Action::PlOptions, "Arranger options");
    let ink = tool_face(ui, b, false, hov);
    icons::draw(ui.c, Icon::ArrowRight, b, ink);

    let b = Rect::new(r.x + 26.0, ty, 18.0, 18.0);
    let snap_on = pl::grid_snap(s) != pl::Snap::None;
    let hov = ui.hit(b, Action::PlSnap, format!("Snap: {}", s.playlist.snap.label()));
    let ink = tool_face(ui, b, snap_on, hov);
    icons::draw(ui.c, Icon::Magnet, b, ink);

    sep(ui, r.x + 48.0);

    let tools_x = r.x + 54.0;
    for (idx, (tool, icon)) in PlTool::ALL.into_iter().zip(TOOL_ICONS).enumerate() {
        let b = Rect::new(tools_x + idx as f32 * 20.0, ty, 18.0, 18.0);
        let on = s.playlist.tool == tool;
        let hov = ui.hit(b, Action::PlTool(tool), tool.hint(s.toggles.contains(&"typing")));
        let ink = tool_face(ui, b, on, hov);
        icons::draw(ui.c, icon, b, ink);
    }

    sep(ui, tools_x + PlTool::ALL.len() as f32 * 20.0 + 3.0);

    let sb = Rect::new(tools_x + PlTool::ALL.len() as f32 * 20.0 + 9.0, ty, 18.0, 18.0);
    let hov = ui.hit(
        sb,
        Action::PlStretch,
        if s.playlist.stretch { "Stretch mode: on (Shift+M)" } else { "Stretch mode: off (Shift+M)" },
    );
    let col = tool_face(ui, sb, s.playlist.stretch, hov);
    let (cx, cy) = (sb.cx(), sb.cy());
    ui.c.fill_rect(Rect::new(cx - 6.5, cy - 4.5, 1.2, 9.0), col);
    ui.c.fill_rect(Rect::new(cx + 5.3, cy - 4.5, 1.2, 9.0), col);
    ui.c.line(cx - 4.5, cy, cx + 3.5, cy, 1.2, col);
    ui.c.fill_polygon(&[(cx - 5.0, cy), (cx - 2.2, cy - 2.3), (cx - 2.2, cy + 2.3)], col);
    ui.c.fill_polygon(&[(cx + 4.0, cy), (cx + 1.2, cy - 2.3), (cx + 1.2, cy + 2.3)], col);
}

/// Top-left strip above track headers: Add source (+) and interactive NOTE / CHAN / PAT picker focus tabs.
pub(super) fn paint_header_strip(ui: &mut Ui, s: &State, strip: Rect) {
    let t = ui.t;
    ui.c.fill_rect(strip, t.track_header);
    ui.c.fill_rect(Rect::new(strip.x, strip.bottom() - 1.0, strip.w, 1.0), t.grid_gap.with_alpha(180));

    let add = Rect::new(strip.x + 5.0, strip.y + (strip.h - 22.0) * 0.5, 22.0, 22.0);
    crate::views::plus_button(ui, add, Action::PlPickAdd, "Add pattern / source");

    ui.c.fill_rect(Rect::new(add.right() + 4.0, strip.y + 6.0, 1.0, strip.h - 12.0), t.text_faint.with_alpha(70));

    let tabs = [
        (Icon::Wave, "NOTE", PickKind::Automation, "Focus automation clips"),
        (Icon::Slide, "CHAN", PickKind::Audio, "Focus audio clips"),
        (Icon::PianoRoll, "PAT", PickKind::Pattern, "Focus patterns"),
    ];
    let tabs_x = add.right() + 7.0;
    let tab_w = ((strip.right() - 3.0 - tabs_x) / 3.0).floor();
    for (i, (icon, label, kind, hint)) in tabs.into_iter().enumerate() {
        let b = Rect::new(tabs_x + i as f32 * tab_w, strip.y + 2.0, tab_w - 1.0, strip.h - 4.0);
        let on = s.playlist.picker == kind;
        let hov = ui.hit(b, Action::PlPickTab(kind), hint);
        if on {
            ui.c.fill_rrect(b, 2.5, t.button_hi.with_alpha(110));
            ui.c.fill_rect(Rect::new(b.x + 4.0, strip.bottom() - 2.0, b.w - 8.0, 2.0), t.glyph);
        } else if hov {
            ui.c.fill_rrect(b, 2.5, t.button_hi.with_alpha(65));
        }
        let col = if on {
            t.glyph
        } else if hov {
            t.text
        } else {
            t.text_faint
        };
        icons::draw(ui.c, icon, Rect::new(b.cx() - 7.0, b.y + 2.0, 14.0, 14.0), col);
        ui.c.text_center(Font::condensed(8, 4).bold(), Rect::new(b.x, b.bottom() - 12.0, b.w, 10.0), col, label);
    }
}

pub(super) fn header(
    ui: &mut Ui,
    s: &State,
    g: &PGeom,
    row: u16,
    heads: Rect,
    has_audio_clip: bool,
    audio_level: f32,
    peak_level: f32,
) {
    let (x, w) = (heads.x, heads.w);
    const INDENT: f32 = 6.0;
    let t = ui.t;
    let (y, h) = (g.y_of(row), g.rows.height(row));
    let strip = g.rows.strip(row);
    let leader = pl::group_track(&s.session, row);
    let lead = pl::is_group_track(&s.session, row);
    let member = leader.is_some();
    let on = pl::track_on(&s.session, row);
    let selected = pl::is_track_selected(s, row);
    // A member takes its group track's colour, so the block reads as one.
    let colored = pl::track_info(&s.session, leader.unwrap_or(row)).and_then(|i| i.color).map(rgb);
    let opacity = pl::track_info(&s.session, leader.unwrap_or(row)).map_or(100, |track| track.opacity);
    let base = colored.unwrap_or(t.track_header);
    let base = if selected { base.shade(0.1) } else { base };
    let base = if on { base } else { base.mix(t.grid_gap, 0.4) };
    let (bx, bw) = if member { (x + INDENT, w - INDENT) } else { (x, w) };
    let bh = h;
    let hr = Rect::new(bx, y, bw, bh);
    if member {
        // The indent beside the members: a dark strip (FL dithers it).
        ui.c.fill_rect(Rect::new(x, y, INDENT, bh), t.s(0x2b3439));
    }
    let (top, bottom) = (base.shade(0.035), base.shade(-0.03));
    let (top, bottom) = (apply_track_opacity(top, opacity), apply_track_opacity(bottom, opacity));
    ui.c.fill_rect_gradient(hr, top, bottom, 0.0);
    crate::views::drag_preview::paint_playlist_track_header_highlight(ui, s, row, hr);
    let strip_rect = activity_rect(hr);
    match s.playlist.meter_mode {
        pl::TrackMeterMode::PeakMeter => {
            paint_track_meter(
                ui.c,
                t,
                strip_rect,
                if on { audio_level } else { 0.0 },
                if on { peak_level } else { 0.0 },
                base,
            );
        }
        pl::TrackMeterMode::ActivityLight => {
            let level = if on { audio_level.clamp(0.0, 1.0).sqrt() } else { 0.0 };
            paint_activity(ui.c, strip_rect, level, base, t.led(0xb6dcff));
        }
    }
    ui.hit_in(heads, hr, Action::PlHeader(row), "Track (double-click: rename, right-click: menu, Shift+wheel: move)");
    if strip {
        return;
    }
    let short = bh < 28.0;
    let led_y = (hr.y + (bh - 14.0).max(0.0) * 0.5).min(hr.bottom() - 14.0).max(hr.y);
    let led = Rect::new(hr.right() - 32.0, led_y, 14.0, 14.0);
    let led_hit = led.outset(4.0).intersect(&hr);
    ui.hit_in(heads, led_hit, Action::PlLed(row), "Mute track (right-click / Ctrl+click: solo; with Alt: the whole group)");
    // An audio or instrument track (§6c): a light disc with "A" / "I" before its name, which is drawn bright.
    let link = crate::track_links::link(&s.session, row);
    let badge = match link.kind {
        model::TrackLink::AUDIO => {
            Some(("A", "Audio track: its audio clips play through its mixer track (Track mode in the menu)"))
        }
        model::TrackLink::INSTRUMENT => Some(("I", "Instrument track: linked to a channel (Track mode in the menu)")),
        _ => None,
    };
    let text = if colored.is_some() || badge.is_some() || selected { ui.t.tx(0xdce8f0) } else { t.text_faint };
    let text = if on { text } else { text.shade(-0.35) };
    let editing = matches!(s.playlist.edit.as_ref().map(|e| e.target), Some(pl::EditTarget::TrackName(r)) if r == row);
    let mut name_x = hr.x + 7.0;
    let name_y = if short { hr.y + ((bh - 14.0).max(0.0) * 0.5) } else { hr.y + 3.0 };
    if let Some((letter, hint)) = badge {
        let b = Rect::new(hr.x + 6.0, name_y + 1.5, 11.0, 11.0);
        ui.c.fill_circle(b.cx(), b.cy(), 5.5, text);
        ui.c.text_center(Font::new(10), b, base.shade(-0.25), letter);
        ui.hit_in(heads, b, Action::PlHeader(row), hint);
        name_x += 14.0;
    }
    if has_audio_clip {
        let b = Rect::new(name_x, name_y + 0.5, 13.0, 13.0);
        ui.c.fill_rect(b, text.with_alpha(24));
        icons::draw(ui.c, Icon::FileAudio, b, text);
        ui.hit_in(heads, b, Action::PlHeader(row), "This track contains audio clips");
        name_x += 15.0;
    }
    let info = pl::track_info(&s.session, row);
    let has_clip_lock = info.is_some_and(|i| i.clip_lock.is_some());
    let right_reserved = 34.0 + if lead { 16.0 } else { 0.0 } + if has_clip_lock { 14.0 } else { 0.0 };
    if !editing {
        let name_w = (hr.right() - right_reserved - name_x).max(8.0);
        ui.c.text_clip(Font::new(14), name_x, name_y, name_w, text, &pl::track_name(&s.session, row));
    }
    // Interactive `...` track-height resize grip (click: toggle expand/reset, drag: resize vertically).
    let grip_h = if short { 11.0 } else { 17.0 };
    let grip = Rect::new(hr.x + 2.0, (hr.bottom() - grip_h).max(hr.y), 32.0, grip_h).intersect(&hr);
    let grip_act = Action::PlTrackResize(row);
    let grip_hov = ui.hit_in(
        heads,
        grip,
        grip_act.clone(),
        "Click: expand/reset track height  -  drag vertically: resize track",
    );
    let grip_down = ui.down(grip, &grip_act);
    let dot_col = if grip_down {
        t.h(0xffcf70)
    } else if grip_hov {
        ui.t.tx(0xffffff)
    } else {
        text.shade(-0.22)
    };
    if !short {
        let dot_y = (hr.bottom() - 6.0).round();
        for k in 0..3 {
            ui.c.fill_rect(Rect::new(hr.x + 8.0 + k as f32 * 4.0, dot_y, 2.0, 2.0), dot_col);
        }
    }
    if has_clip_lock {
        let x = if lead { led.x - 32.0 } else { led.x - 16.0 };
        let b = Rect::new(x, led.y + 1.0, 12.0, 12.0);
        ui.hit_in(
            heads,
            b,
            Action::PlHeader(row),
            "Locked to its clips: Draw and Paint place this source (TOOLS: Unlock all tracks)",
        );
        icons::draw(ui.c, Icon::Lock, b, text);
    }
    if lead {
        let a = Rect::new(led.x - 16.0, led.y, 14.0, 14.0);
        let mut a_hit = a.outset(3.0).intersect(&hr);
        if a_hit.right() > led_hit.x {
            a_hit.w = (led_hit.x - a_hit.x).max(0.0);
        }
        let hov = ui.hit_in(heads, a_hit, Action::PlGroupArrow(row), "Collapse / expand the group");
        let col = if hov { ui.t.tx(0xffffff) } else { text };
        let (cx, cy) = (a.cx(), a.cy());
        if info.is_some_and(|i| i.collapsed) {
            ui.c.fill_polygon(&[(cx - 4.0, cy - 2.0), (cx + 4.0, cy - 2.0), (cx, cy + 2.5)], col);
        } else {
            ui.c.fill_polygon(&[(cx - 4.0, cy + 2.5), (cx + 4.0, cy + 2.5), (cx, cy - 2.0)], col);
        }
    }
    if lead && info.is_some_and(|i| i.locked) {
        let (cx, cy) = (led.cx(), led.cy() + 1.0);
        let green = t.led(0xa0dd48);
        ui.c.fill_rrect(Rect::new(cx - 5.0, cy - 2.0, 10.0, 8.0), 1.5, green);
        ui.c.polyline(
            &[
                (cx - 3.0, cy - 2.0),
                (cx - 3.0, cy - 5.0),
                (cx - 1.5, cy - 7.0),
                (cx + 1.5, cy - 7.0),
                (cx + 3.0, cy - 5.0),
                (cx + 3.0, cy - 2.0),
            ],
            1.6,
            green,
        );
    } else {
        crate::views::led(ui, led.cx(), led.cy(), on);
    }
}

/// A full-height activity strip flush with the grid edge of its own track.
pub(super) fn activity_rect(header: Rect) -> Rect {
    let width = 9.0_f32.min(header.w.max(0.0));
    Rect::new(header.right() - width, header.y, width, header.h)
}

/// Maps a linear audio amplitude to a perceptual 0..1 meter height (-48 dB .. +3 dB).
fn track_meter_norm(amp: f32) -> f32 {
    if amp <= 1e-4 {
        return 0.0;
    }
    let db = 20.0 * amp.log10();
    ((db + 48.0) / 51.0).clamp(0.0, 1.0)
}

/// Recessed FL Studio-style meter/activity trough on the right edge of a Playlist track header.
fn paint_meter_trough(c: &mut ui::Canvas, r: Rect, base: Color) -> Rect {
    let border = base.shade(-0.34).mix(Color::rgb(0x111517), 0.6);
    let trough = base.shade(-0.42).mix(Color::rgb(0x161a1d), 0.72);
    c.fill_rect(r, border);
    let inner = Rect::new(r.x + 1.0, r.y + 1.0, (r.w - 2.0).max(0.0), (r.h - 2.0).max(0.0));
    if inner.w > 0.0 && inner.h > 0.0 {
        c.fill_rect(inner, trough);
    }
    inner
}

/// FL Studio-style full-height luminous activity light inside the track header's right-edge trough.
pub(super) fn paint_activity(c: &mut ui::Canvas, r: Rect, level: f32, base: Color, lit: Color) {
    let inner = paint_meter_trough(c, r, base);
    let level = level.clamp(0.0, 1.0);
    if level <= 0.001 || inner.w <= 0.0 || inner.h <= 0.0 {
        return;
    }
    let glow = base.shade(-0.25).mix(lit, (0.35 + 0.65 * level).clamp(0.0, 1.0));
    let top_col = glow.mix(Color::rgb(0xffffff), level.powi(2) * 0.45);
    let bot_col = glow.shade(-0.08).mix(Color::rgb(0xffffff), level.powi(3) * 0.25);
    c.fill_rect_gradient(inner, top_col, bot_col, 0.0);
    if inner.w >= 4.0 {
        let core = Rect::new(inner.x + 1.0, inner.y, inner.w - 2.0, inner.h);
        c.fill_rect(core, Color::rgb(0xffffff).with_alpha((level * 70.0).round() as u8));
    }
}

/// FL Studio-style vertical volume/peak meter with floating peak-hold line.
pub(super) fn paint_track_meter(
    c: &mut ui::Canvas,
    t: &theme::Palette,
    r: Rect,
    level: f32,
    peak: f32,
    base: Color,
) {
    let inner = paint_meter_trough(c, r, base);
    if inner.w <= 0.0 || inner.h <= 0.0 {
        return;
    }
    let norm = track_meter_norm(level);
    let peak_norm = track_meter_norm(peak);
    if norm > 0.005 {
        let bar_h = (inner.h * norm).clamp(1.0, inner.h);
        let bar_top = inner.bottom() - bar_h;
        let y_yel = inner.bottom() - inner.h * 0.78;
        let y_red = inner.bottom() - inner.h * 0.94;
        let green = (t.a(0xa0db40), t.a(0x88c838));
        let yellow = (t.h(0xfac050), t.h(0xeec757));
        let red = (t.meter_clip, t.meter_clip);
        for (z0, z1, (ct, cb)) in [(y_yel, inner.bottom(), green), (y_red, y_yel, yellow), (inner.y, y_red, red)] {
            let a = bar_top.max(z0);
            let b = z1.min(inner.bottom());
            if b - a < 0.5 {
                continue;
            }
            c.fill_rect_gradient(Rect::new(inner.x, a, inner.w, b - a), ct, cb, 0.0);
        }
        if inner.w >= 4.0 {
            c.fill_rect(Rect::new(inner.x + 1.0, bar_top, 1.0, bar_h), Color::rgb(0xffffff).with_alpha(38));
        }
    }
    if peak_norm > 0.01 {
        let hold_h = 1.5_f32.min(inner.h);
        let py = (inner.bottom() - inner.h * peak_norm).clamp(inner.y, inner.bottom() - hold_h);
        let hold_col = if peak >= 1.0 {
            t.meter_clip
        } else if peak_norm >= 0.78 {
            t.h(0xf5b864)
        } else {
            t.a(0xc8f278).mix(Color::rgb(0xffffff), 0.25)
        };
        c.fill_rect(Rect::new(inner.x, py, inner.w, hold_h), hold_col);
    }
}

/// The face behind a title-bar tool icon; returns the icon colour. Lemon: the active tool is a lit rounded square.
fn tool_face(ui: &mut Ui, b: Rect, on: bool, hov: bool) -> Color {
    let t = ui.t;
    if on {
        ui.c.fill_rrect(b.outset(1.0), 3.0, t.glyph.with_alpha(40));
    }
    if on {
        t.glyph
    } else if hov {
        t.text.shade(0.3)
    } else {
        t.text
    }
}

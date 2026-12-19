// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later

use super::*;

/// The bar the Start marker is in (0 without one): bars count from it (§7a).
pub(super) fn start_bar(bars: &pl::Bars, start: Option<u32>) -> i32 {
    start.map_or(0, |p| bars.index(p))
}

/// Bar numbers, time selection, song position (§7).
pub(super) fn ruler_paint(ui: &mut Ui, s: &State, g: &PGeom, ruler: Rect, f: &FrameInfo) {
    let t = ui.t;
    ui.c.fill_rect(ruler, t.ruler);
    ui.hit(ruler, Action::PlRuler, "Song position (right-drag: time selection)");
    ui.c.push_clip(ruler);
    let scale = ui.c.scale();
    if let Some((a, b)) = s.playlist.range {
        ui.c.fill_rect(
            pixel_rect(g.x_of(a as f32), g.x_of(b as f32), ruler.y, ruler.bottom(), scale),
            t.playhead.with_alpha(60),
        );
    }
    // Bars count from the Start marker (§7a): "1" on its bar; before it the ruler is darker and the bars have no
    // numbers.
    let start = pl::start_marker(&s.session);
    let bars = pl::Bars::new(&s.session);
    let sb = start_bar(&bars, start);
    if let Some(p) = start {
        let x = g.x_of(p as f32).clamp(ruler.x, ruler.right());
        ui.c.fill_rect(Rect::span(ruler.x, x, ruler.y, ruler.bottom()), offset(t.ruler, -8));
    }
    // Labels by the project's bar width; the song's bars follow the time-signature markers (`pl::Bars`).
    let every = label_step(s.session.project.bar_ticks() as f32 * g.ppt);
    // From the bars whose numbers still reach into view (a number is up to ~40 px wide): which labels are drawn must
    // not depend on the scroll position, or a scrolled ruler would differ from a repainted one.
    let t0 = ((g.scroll_x - 48.0) / g.ppt).max(0.0) as u32;
    let t1 = ((g.scroll_x + ruler.w) / g.ppt).max(0.0) as u32 + 1;
    let bar_px = s.session.project.bar_ticks() as f32 * g.ppt;
    let beat_ticks = g.ppq;
    for (b, tick, len) in bars.lines(t0, t1) {
        let n = b - sb;
        let x = pixel_snap(g.xs(f64::from(tick) * f64::from(g.bar_w) / f64::from(g.ppq * 4)) as f32, scale);
        if n >= 0 {
            let major = n % (every * 4) == 0;
            let tick_h = if major { 7.0 } else { 4.0 };
            ui.c.fill_rect(
                pixel_line(x, ruler.bottom() - tick_h, ruler.bottom(), scale),
                t.ruler_text.with_alpha(if major { 150 } else { 90 }),
            );
            if bar_px >= 64.0 {
                let mut q = beat_ticks;
                while q < len {
                    let bx =
                        pixel_snap(g.xs(f64::from(tick + q) * f64::from(g.bar_w) / f64::from(g.ppq * 4)) as f32, scale);
                    ui.c.fill_rect(
                        pixel_line(bx, ruler.bottom() - 3.0, ruler.bottom(), scale),
                        t.ruler_text.with_alpha(55),
                    );
                    q += beat_ticks;
                }
            }
        }
        if n < 0 || n % every != 0 {
            continue;
        }
        let major = n % (every * 4) == 0;
        let size = if major { 14.0 } else { 12.5 };
        let ink = if major { t.ruler_text } else { t.ruler_text.with_alpha(200) };
        ui.c.text(crate::views::fnt(size), x + 4.0, ruler.bottom() - 17.0 + (16.0 - size), ink, &format!("{}", n + 1));
    }
    ui.c.fill_rect(
        pixel_rect(ruler.x, ruler.right(), ruler.bottom() - 1.0 / scale, ruler.bottom(), scale),
        t.grid_gap.with_alpha(180),
    );
    // Song position: a bold handle on the playhead while playing the song, else on the start position (§7).
    let tick = if f.playing && f.song { f.tick as f32 } else { s.session.song_pos as f32 };
    let x = g.x_of(tick);
    playhead_handle(ui, x, ruler.y + 1.0 / scale, t.playhead);
    ui.c.pop_clip();
}

/// A square-shouldered, down-pointing playhead handle with a dark rim.
fn playhead_handle(ui: &mut Ui, x: f32, y: f32, color: Color) {
    let scale = ui.c.scale();
    let point = |dx: f32, dy: f32| (pixel_snap(x + dx, scale), pixel_snap(y + dy, scale));
    let rim = [
        point(-7.0, 0.0),
        point(7.0, 0.0),
        point(7.0, 6.0),
        point(3.0, 6.0),
        point(0.0, 10.0),
        point(-3.0, 6.0),
        point(-7.0, 6.0),
    ];
    let face = [
        point(-5.0, 1.0),
        point(5.0, 1.0),
        point(5.0, 5.0),
        point(2.0, 5.0),
        point(0.0, 8.0),
        point(-2.0, 5.0),
        point(-5.0, 5.0),
    ];
    ui.c.fill_polygon(&rim, ui.t.s(0x0b1114));
    ui.c.fill_polygon(&face, color);
}

/// Label every n bars so numbers stay clean and never crowd at low zoom.
fn label_step(bar_w: f32) -> i32 {
    let mut every = 1;
    while bar_w * (every as f32) < 30.0 {
        every *= 2;
    }
    every
}

pub(super) fn markers_paint(ui: &mut Ui, s: &State, g: &PGeom, lane: Rect) {
    let t = ui.t;
    ui.c.fill_rect(lane, t.ruler.shade(0.03));
    ui.hit(lane, Action::PlMarkers, "Time marker (click: song position, drag moves, right-click: menu)");
    ui.c.push_clip(lane);
    // A tab per marker (§7a): flat left edge on its position, rounded top-right corner, slanted right edge; its action's
    // icon, then its name.
    for m in pl::markers(&s.session) {
        let x64 = g.x64(f64::from(m.position));
        let x = x64 as f32;
        let w = pl::marker_w(s, m);
        if x > lane.right() || x + w < lane.x {
            continue;
        }
        let (top, bottom) = (lane.y + 1.0, lane.bottom());
        let slant = (bottom - top) * 0.45;
        // Offsets from the marker's grid point (`PGeom::xs64`).
        let at = |d: f32| pl::snap(x64 + f64::from(d));
        let right = at(w - slant);
        let tab = [
            (x, bottom),
            (x, top),
            (right - 3.0, top),
            (at(w - slant - 1.2), top + 0.4),
            (at(w - slant - 0.3), top + 1.5),
            (at(w), bottom),
        ];
        ui.c.fill_polygon(&tab, t.ruler.mix(t.track_header, 0.55));
        marker_glyph(ui, m.kind, x, top + 8.0);
        let tx = x + 3.0 + pl::marker_icon(m.kind).0;
        let label = crate::perform_ui::pad_name(s, m).unwrap_or_else(|| marker_label(m));
        ui.c.text_clip(Font::new(12), tx, lane.y + 1.0, right - tx, t.text, &label);
    }
    ui.c.pop_clip();
}

/// A time marker's action icon (§7a "Look"), Haze's own drawing at FL's measured sizes: light grey, the
/// recording markers' dot red; none for a plain marker. `x` is the marker's place, `cy` the middle of its tab.
fn marker_glyph(ui: &mut Ui, kind: u8, x: f32, cy: f32) {
    let grey = ui.t.s(0xa8abae);
    // Points on an ellipse around (cx, cy) from angle a0 to a1 (degrees, clockwise from the right).
    let arc = |cx: f32, cy: f32, rx: f32, ry: f32, a0: f32, a1: f32, n: usize| -> Vec<(f32, f32)> {
        (0..=n)
            .map(|i| (a0 + (a1 - a0) * i as f32 / n as f32).to_radians())
            .map(|a| (cx + rx * a.cos(), cy + ry * a.sin()))
            .collect()
    };
    match kind {
        // A "(" 5 x 13 px.
        TimeMarker::START => ui.c.polyline(&arc(x + 9.5, cy, 8.0, 8.0, 125.0, 235.0, 10), 1.5, grey),
        // A thick arrow down, its tip on the tick: 3 px stem, 9 px head.
        TimeMarker::LOOP => {
            ui.c.fill_rect(Rect::new(x - 1.5, cy - 6.5, 3.0, 6.5), grey);
            ui.c.fill_polygon(&[(x - 4.5, cy), (x + 4.5, cy), (x, cy + 6.0)], grey);
        }
        // An arrow turning back (↶), about 12 x 12 px from 5 px left of the tick.
        TimeMarker::MARKER_LOOP => {
            let mut pts = vec![(x + 6.0, cy + 6.5)];
            pts.extend(arc(x + 1.5, cy - 0.5, 4.5, 4.5, 0.0, -180.0, 12));
            ui.c.polyline(&pts, 1.5, grey);
            ui.c.fill_polygon(&[(x - 5.5, cy - 1.0), (x - 0.5, cy - 1.0), (x - 3.0, cy + 3.5)], grey);
        }
        // A filled ▶, 6 x 9 px.
        TimeMarker::SKIP => ui.c.fill_polygon(&[(x + 3.0, cy - 4.5), (x + 9.0, cy), (x + 3.0, cy + 4.5)], grey),
        // Two bars 2 x 7 px, 1 px apart.
        TimeMarker::PAUSE => {
            ui.c.fill_rect(Rect::new(x + 3.0, cy - 3.5, 2.0, 7.0), grey);
            ui.c.fill_rect(Rect::new(x + 6.0, cy - 3.5, 2.0, 7.0), grey);
        }
        // A red dot, 11 x 9 px.
        TimeMarker::PUNCH_IN | TimeMarker::PUNCH_OUT => {
            ui.c.fill_polygon(&arc(x + 8.5, cy, 5.5, 4.5, 0.0, 360.0, 24), Color::rgb(0xf86159))
        }
        // A clock outline, 11 px.
        TimeMarker::SIGNATURE => {
            let cx = x + 8.5;
            ui.c.stroke_circle(cx, cy, 5.0, 1.0, grey);
            ui.c.line(cx, cy, cx, cy - 3.5, 1.0, grey);
            ui.c.line(cx, cy, cx + 2.5, cy, 1.0, grey);
        }
        // An eighth note.
        TimeMarker::KEY => {
            ui.c.fill_polygon(&arc(x + 5.5, cy + 3.5, 2.6, 2.0, 0.0, 360.0, 16), grey);
            ui.c.line(x + 7.6, cy + 3.5, x + 7.6, cy - 6.0, 1.2, grey);
            ui.c.polyline(&[(x + 7.6, cy - 6.0), (x + 10.5, cy - 3.0), (x + 10.0, cy - 0.5)], 1.2, grey);
        }
        _ => {}
    }
}

/// A marker's label: its name; a time signature first shows the signature (spec: ui/pattern-time-signature.md §2).
pub fn marker_label(m: &TimeMarker) -> String {
    if m.kind == TimeMarker::SIGNATURE {
        // FL names a new signature marker after its signature ("3/8", spec: ui/pattern-time-signature.md §4): shown once.
        let sig = format!("{}/{}", m.numerator, m.denominator);
        if m.name.is_empty() || m.name == sig { sig } else { format!("{sig} {}", m.name) }
    } else {
        m.name.clone()
    }
}

/// Vertical lines snapped to whole pixels for crisp FL Studio-style rendering:
/// 4-bar groups tinted and strongly marked, regular bars medium, beats soft, and
/// 8th/16th subdivisions fading in only when there is enough pixel room.
pub(super) fn grid_lines(ui: &mut Ui, s: &State, g: &PGeom, bars: &pl::Bars, sb: i32) {
    let t = ui.t;
    let grid = g.grid;
    let bar_w = g.bar_w;
    // A bar's width is the project's (the time signature); bars of another length follow its markers (`pl::Bars`).
    let pb = s.session.project.bar_ticks() as f32 * g.ppt;
    let mut bar_step = 1;
    while pb * (bar_step as f32) < 14.0 {
        bar_step *= 2;
    }
    // Lines at the theme's line strength (spec: ui/flstheme.md §3, PLGridContrast).
    let scale = ui.c.scale();
    let beat = t.pl_line(t.grid_gap.mix(t.grid, 0.15));
    let bar_line = t.pl_line(t.grid_bar);
    let unit_t = pl::grid_ticks(g.ppq, bar_w);
    let half_beat = (g.ppq / 2).max(1);
    let unit = unit_t as f32 * g.ppt;
    let ref_t = g.ppq * 4;
    // Content x of `tick` (`PGeom::xs`): the same exact products as bars counted from 0 in 4/4.
    let tick_x = |tick: u32, d: f32| g.xs(f64::from(tick) * f64::from(bar_w) / f64::from(ref_t) + f64::from(d));
    let (grid_top, grid_bottom) = (pixel_snap(grid.y, scale), pixel_snap(grid.bottom(), scale));
    let t0 = (g.scroll_x / g.ppt).max(0.0) as u32;
    let t1 = ((g.scroll_x + grid.w) / g.ppt).max(0.0) as u32 + 1;
    for (b, at, len) in bars.lines(t0, t1) {
        if b.rem_euclid(bar_step) != 0 {
            continue;
        }
        let x = pixel_snap(tick_x(at, 0.0), scale);
        if (b - sb).div_euclid(4).rem_euclid(2) == 1 {
            let next = if bar_step == 1 { at + len } else { bars.floor(at + len * bar_step as u32).max(at + len) };
            let nx = pixel_snap(tick_x(next, 0.0), scale);
            ui.c.fill_rect(
                pixel_rect(x, nx.max(x + 1.0 / scale), grid_top, grid_bottom, scale),
                t.grid_alt.with_alpha(150),
            );
        }
        if bar_step == 1 && unit_t < ref_t {
            let mut q = 1;
            while q * unit_t < len {
                let rel = q * unit_t;
                let c = if rel % g.ppq == 0 {
                    beat.with_alpha(235)
                } else if rel % half_beat == 0 {
                    beat.mix(t.grid, 0.25).with_alpha(190)
                } else {
                    beat.mix(t.grid, 0.40).with_alpha(145)
                };
                let sx = pixel_snap(tick_x(at, q as f32 * unit), scale);
                if sx > x {
                    ui.c.fill_rect(pixel_line(sx, grid_top, grid_bottom, scale), c);
                }
                q += 1;
            }
        }
        let major_bar = (b - sb).rem_euclid(4) == 0;
        let line_col = if major_bar { bar_line } else { bar_line.with_alpha(225) };
        ui.c.fill_rect(pixel_line(x, grid_top, grid_bottom, scale), line_col);
    }
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// The bar the Start marker is in (0 without one): bars count from it (§7a).
pub(super) fn start_bar(bars: &pl::Bars, start: Option<u32>) -> i32 {
    start.map_or(0, |p| bars.index(p))
}

/// Bar numbers, time selection, song position (§7).
pub(super) fn ruler_paint(ui: &mut Ui, s: &State, g: &PGeom, ruler: Rect, f: &FrameInfo) {
    let t = ui.t;
    ui.c.fill_rect(ruler, t.ruler);
    ui.hit(
        ruler,
        Action::PlRuler,
        "Song position (right-drag: time selection)",
    );
    ui.c.push_clip(ruler);
    let scale = ui.c.scale();
    if let Some((a, b)) = s.playlist.range {
        ui.c.fill_rect(
            pixel_rect(
                g.x_of(a as f32),
                g.x_of(b as f32),
                ruler.y,
                ruler.bottom(),
                scale,
            ),
            t.playhead.with_alpha(60),
        );
    }
    if !s.playlist.tempo_grid {
        time_ruler(ui, s, g, ruler);
    } else {
        // Bars count from the Start marker (§7a): "1" on its bar; before it the ruler is darker and the bars have no
        // numbers.
        let start = pl::start_marker(&s.session);
        let bars = pl::Bars::new(&s.session);
        let sb = start_bar(&bars, start);
        if let Some(p) = start {
            let x = g.x_of(p as f32).clamp(ruler.x, ruler.right());
            ui.c.fill_rect(
                Rect::span(ruler.x, x, ruler.y, ruler.bottom()),
                offset(t.ruler, -8),
            );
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
            let x = pixel_snap(
                g.xs(f64::from(tick) * f64::from(g.bar_w) / f64::from(g.ppq * 4)),
                scale,
            );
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
                        let bx = pixel_snap(
                            g.xs(f64::from(tick + q) * f64::from(g.bar_w) / f64::from(g.ppq * 4)),
                            scale,
                        );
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
            let ink = if major {
                t.ruler_text
            } else {
                t.ruler_text.with_alpha(200)
            };
            ui.c.text(
                crate::views::fnt(size),
                x + 4.0,
                ruler.bottom() - 17.0 + (16.0 - size),
                ink,
                &format!("{}", n + 1),
            );
        }
    }
    ui.c.fill_rect(
        pixel_rect(
            ruler.x,
            ruler.right(),
            ruler.bottom() - 1.0 / scale,
            ruler.bottom(),
            scale,
        ),
        t.grid_gap.with_alpha(180),
    );
    // Song position: canonical playhead head on the active tick while playing, else on the start position (§7).
    let active = f.playing && f.song;
    let tick = if active {
        f.tick as f32
    } else {
        s.session.song_pos as f32
    };
    let x = g.x_of(tick);
    ui::kit::playhead::draw_head(ui.c, t, x, ruler.y + 1.0 / scale, active);
    ui.c.pop_clip();
}

/// Select readable elapsed-time intervals, all measured from time zero.
fn time_step(seconds_per_pixel: f64, label_spacing: f64) -> f64 {
    const STEPS: &[f64] = &[
        0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 120.0, 300.0,
        600.0, 1200.0, 1800.0, 3600.0, 7200.0, 14400.0, 28800.0, 86400.0,
    ];
    let required = seconds_per_pixel * label_spacing;
    for &step in STEPS {
        if step >= required {
            return step;
        }
    }
    let mut step = *STEPS.last().unwrap();
    while step < required && step <= f64::MAX / 2.0 {
        step *= 2.0;
    }
    step
}

fn elapsed_label(seconds: f64, step: f64) -> String {
    let precision = if step < 0.1 {
        2
    } else if step < 1.0 {
        1
    } else {
        0
    };
    let units = 10_u64.pow(precision);
    let total = (seconds.max(0.0) * units as f64).round() as u64;
    let whole = total / units;
    let fraction = total % units;
    let mut label = format!("{}:{:02}", whole / 60, whole % 60);
    if precision > 0 {
        label.push_str(&format!(".{fraction:0width$}", width = precision as usize));
    }
    label
}

/// The ruler and grid use the same visible marks and zoom-dependent interval.
struct TimeGrid {
    seconds_per_tick: f64,
    step: f64,
    first: u64,
    last: u64,
}

impl TimeGrid {
    fn new(ui: &mut Ui, s: &State, g: &PGeom) -> Option<Self> {
        let seconds_per_tick = session::edit::playlist::secs_per_tick(&s.session);
        let seconds_per_pixel = seconds_per_tick / f64::from(g.ppt);
        if !seconds_per_pixel.is_finite() || seconds_per_pixel <= 0.0 {
            return None;
        }
        let left = (f64::from(g.scroll_x) * seconds_per_pixel).max(0.0);
        let right = (f64::from(g.scroll_x + g.grid.w) * seconds_per_pixel).max(left);
        let font = crate::views::fnt(12.5);
        let widest_label = elapsed_label(right, 0.01);
        let spacing = f64::from(ui.c.text_width(font, &widest_label)) + 10.0;
        let step = time_step(seconds_per_pixel, spacing);
        Some(Self::between(seconds_per_tick, step, left, right))
    }

    fn between(seconds_per_tick: f64, step: f64, left: f64, right: f64) -> Self {
        Self {
            seconds_per_tick,
            step,
            first: (left / step).ceil() as u64,
            last: (right / step).floor() as u64,
        }
    }

    fn marks(&self) -> impl Iterator<Item = (f64, f64)> + '_ {
        (self.first..=self.last).map(|index| {
            let seconds = index as f64 * self.step;
            (seconds, seconds / self.seconds_per_tick)
        })
    }
}

/// Draw elapsed time at the same tick positions used by the playlist.
fn time_ruler(ui: &mut Ui, s: &State, g: &PGeom, ruler: Rect) {
    let Some(grid) = TimeGrid::new(ui, s, g) else {
        return;
    };
    let scale = ui.c.scale();
    for (seconds, tick) in grid.marks() {
        let x = pixel_snap(g.x64(tick) as f32, scale);
        ui.c.fill_rect(
            pixel_line(x, ruler.bottom() - 5.0, ruler.bottom(), scale),
            ui.t.ruler_text.with_alpha(120),
        );
        let label = elapsed_label(seconds, grid.step);
        ui.c.text(
            crate::views::fnt(12.5),
            x + 4.0,
            ruler.bottom() - 15.0,
            ui.t.ruler_text,
            &label,
        );
    }
}

/// Draw the elapsed-time grid at the ruler's marks.
pub(super) fn time_lines(ui: &mut Ui, s: &State, g: &PGeom) {
    let Some(grid) = TimeGrid::new(ui, s, g) else {
        return;
    };
    let scale = ui.c.scale();
    for (_, tick) in grid.marks() {
        let x = pixel_snap(g.x64(tick) as f32, scale);
        ui.c.fill_rect(
            pixel_line(
                x,
                pixel_snap(g.grid.y, scale),
                pixel_snap(g.grid.bottom(), scale),
                scale,
            ),
            ui.t.pl_line(ui.t.grid_bar),
        );
    }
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
    ui.hit(
        lane,
        Action::PlMarkers,
        "Time marker (click: song position, drag moves, right-click: menu)",
    );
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
        TimeMarker::START => {
            ui.c.polyline(&arc(x + 9.5, cy, 8.0, 8.0, 125.0, 235.0, 10), 1.5, grey)
        }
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
            ui.c.fill_polygon(
                &[
                    (x - 5.5, cy - 1.0),
                    (x - 0.5, cy - 1.0),
                    (x - 3.0, cy + 3.5),
                ],
                grey,
            );
        }
        // A filled ▶, 6 x 9 px.
        TimeMarker::SKIP => ui.c.fill_polygon(
            &[(x + 3.0, cy - 4.5), (x + 9.0, cy), (x + 3.0, cy + 4.5)],
            grey,
        ),
        // Two bars 2 x 7 px, 1 px apart.
        TimeMarker::PAUSE => {
            ui.c.fill_rect(Rect::new(x + 3.0, cy - 3.5, 2.0, 7.0), grey);
            ui.c.fill_rect(Rect::new(x + 6.0, cy - 3.5, 2.0, 7.0), grey);
        }
        // A red dot, 11 x 9 px.
        TimeMarker::PUNCH_IN | TimeMarker::PUNCH_OUT => ui.c.fill_polygon(
            &arc(x + 8.5, cy, 5.5, 4.5, 0.0, 360.0, 24),
            Color::rgb(0xf86159),
        ),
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
            ui.c.polyline(
                &[
                    (x + 7.6, cy - 6.0),
                    (x + 10.5, cy - 3.0),
                    (x + 10.0, cy - 0.5),
                ],
                1.2,
                grey,
            );
        }
        _ => {}
    }
}

/// A marker's label: its name; a time signature first shows the signature (spec: ui/pattern-time-signature.md §2).
pub fn marker_label(m: &TimeMarker) -> String {
    if m.kind == TimeMarker::SIGNATURE {
        // FL names a new signature marker after its signature ("3/8", spec: ui/pattern-time-signature.md §4): shown once.
        let sig = format!("{}/{}", m.numerator, m.denominator);
        if m.name.is_empty() || m.name == sig {
            sig
        } else {
            format!("{sig} {}", m.name)
        }
    } else {
        m.name.clone()
    }
}

/// Draw the same intervals used by placement, restarting at each time-signature boundary.
pub(super) fn grid_lines(ui: &mut Ui, s: &State, g: &PGeom, bars: &pl::Bars, sb: i32) {
    let t = ui.t;
    let grid = g.grid;
    let scale = ui.c.scale();
    let beat_color = t.pl_line(t.grid_gap.mix(t.grid, 0.15));
    let bar_color = t.pl_line(t.grid_bar);
    let sn = pl::grid_snap(s);
    let top = pixel_snap(grid.y, scale);
    let bottom = pixel_snap(grid.bottom(), scale);
    // Include lines whose centers round onto the viewport edge at device resolution.
    let edge = 0.5 / f64::from(scale);
    let t0 = ((f64::from(g.scroll_x) - edge) / f64::from(g.ppt)).max(0.0) as u32;
    let t1 = (((f64::from(g.scroll_x + grid.w) + edge) / f64::from(g.ppt)).max(0.0) as u32)
        .saturating_add(1);
    let ppt = f64::from(g.ppt);
    let x_at = |tick: u32| pixel_snap(g.x64(f64::from(tick)) as f32, scale);
    // At very low zoom draw a subset of bars to keep the ruler legible.
    let mut bar_stride = 1u32;
    while f64::from(s.session.project.bar_ticks()) * ppt * f64::from(bar_stride) < 14.0 {
        let next = bar_stride.saturating_mul(2);
        if next == bar_stride {
            break;
        }
        bar_stride = next;
    }
    for (number, at, len) in bars.lines(t0, t1) {
        if number.rem_euclid(bar_stride as i32) != 0 {
            continue;
        }
        let x = x_at(at);
        if (number - sb).div_euclid(4).rem_euclid(2) == 1 {
            let end = if bar_stride == 1 {
                at.saturating_add(len)
            } else {
                bars.floor(at.saturating_add(len.saturating_mul(bar_stride)))
                    .max(at.saturating_add(len))
            };
            ui.c.fill_rect(
                pixel_rect(x, x_at(end).max(x + 1.0 / scale), top, bottom, scale),
                t.grid_alt.with_alpha(150),
            );
        }
        if bar_stride == 1 {
            let beat = bars.beat_ticks(at);
            let beat_px = f64::from(beat) * ppt;
            // Only draw beat and sub-beat lines when zoomed in enough (logical px), keeping zoomed-out views clean.
            if beat_px >= 18.0 {
                let lo = ((f64::from(g.scroll_x) - edge) / ppt - f64::from(at)).max(0.0);
                let hi = ((f64::from(g.scroll_x + grid.w) + edge) / ppt - f64::from(at))
                    .min(f64::from(len));
                // Sub-beat / step subdivisions appear only at closer zoom levels and must divide the beat evenly.
                if beat_px >= 32.0 {
                    let unit = if sn == pl::Snap::None {
                        f64::from(beat)
                    } else {
                        pl::grid_interval(sn, beat, len, ppt)
                    };
                    let beat_f = f64::from(beat);
                    let mut inc = unit;
                    while inc * ppt < 12.0 && inc < beat_f {
                        inc *= 2.0;
                    }
                    let divs = beat_f / inc;
                    if inc > 0.0 && inc < beat_f && (divs - divs.round()).abs() < 1e-6 {
                        let mut rel = (lo / inc).ceil().max(1.0) * inc;
                        while rel < f64::from(len) && rel <= hi {
                            let at_multiple = |n: f64| (rel / n - (rel / n).round()).abs() < 1e-8;
                            if !at_multiple(beat_f) {
                                let col = if at_multiple(beat_f / 2.0) {
                                    beat_color.mix(t.grid, 0.25).with_alpha(190)
                                } else {
                                    beat_color.mix(t.grid, 0.40).with_alpha(145)
                                };
                                let x = pixel_snap(g.x64(f64::from(at) + rel) as f32, scale);
                                ui.c.fill_rect(pixel_line(x, top, bottom, scale), col);
                            }
                            let next = rel + inc;
                            if next == rel {
                                break;
                            }
                            rel = next;
                        }
                    }
                }
                let mut b = ((lo / f64::from(beat)).ceil().max(1.0) as u32).saturating_mul(beat);
                while b < len && f64::from(b) <= hi {
                    ui.c.fill_rect(
                        pixel_line(x_at(at.saturating_add(b)), top, bottom, scale),
                        beat_color.with_alpha(235),
                    );
                    b = b.saturating_add(beat);
                }
            }
        }
        let major = (number - sb).rem_euclid(4) == 0;
        ui.c.fill_rect(
            pixel_line(x, top, bottom, scale),
            if major {
                bar_color
            } else {
                bar_color.with_alpha(225)
            },
        );
    }
}

#[cfg(test)]
mod time_grid_tests {
    use super::{elapsed_label, time_step, TimeGrid};

    #[test]
    fn selects_round_intervals_as_zoom_changes() {
        let spacing = 60.0;
        for (seconds_per_pixel, expected) in [
            (10.0, 600.0),
            (2.0, 120.0),
            (1.0, 60.0),
            (0.5, 30.0),
            (0.25, 15.0),
            (0.15, 10.0),
            (0.08, 5.0),
            (0.01, 1.0),
            (0.005, 0.5),
        ] {
            assert_eq!(time_step(seconds_per_pixel, spacing), expected);
        }
    }

    #[test]
    fn marks_remain_aligned_to_zero_when_scrolled() {
        let grid = TimeGrid::between(0.01, 120.0, 64.0, 365.0);
        assert_eq!(
            grid.marks().collect::<Vec<_>>(),
            vec![(120.0, 12000.0), (240.0, 24000.0), (360.0, 36000.0)]
        );
        let origin = TimeGrid::between(0.01, 600.0, 0.0, 1200.0);
        assert_eq!(
            origin
                .marks()
                .map(|(seconds, _)| seconds)
                .collect::<Vec<_>>(),
            vec![0.0, 600.0, 1200.0]
        );
    }

    #[test]
    fn labels_use_elapsed_minutes_and_seconds() {
        assert_eq!(elapsed_label(120.0, 120.0), "2:00");
        assert_eq!(elapsed_label(600.0, 600.0), "10:00");
        assert_eq!(elapsed_label(59.5, 0.5), "0:59.5");
        assert_eq!(elapsed_label(60.05, 0.05), "1:00.05");
    }
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

pub(super) struct VisibleClip<'a> {
    pub index: usize,
    pub clip: &'a Clip,
    pub rect: Rect,
}

/// Whether a clip's drawn extent (including the minimum-width sliver and painted outline) reaches the grid.
pub(super) fn clip_intersects_grid_x(g: &PGeom, c: &Clip) -> bool {
    let (start, stop) = c.precise_range();
    let x = g.x64(start);
    let end = g.x64(stop);
    let width = ((end - x) as f32).max(3.0);
    x - 2.0 < f64::from(g.grid.right()) && x + f64::from(width) + 2.0 > f64::from(g.grid.x)
}

/// `c` with `d` added to each component, clamped (spec: ui/playlist.md §2, "Channel-colour rule").
pub(super) fn offset(c: Color, d: i16) -> Color {
    let f = |v: u8| (i16::from(v) + d).clamp(0, 255) as u8;
    Color {
        r: f(c.r),
        g: f(c.g),
        b: f(c.b),
        a: c.a,
    }
}

/// Explicit sample colours are drawn as chosen. Generated pastel colours retain the brighter waveform treatment.
pub(super) fn sample_wave_color(
    s: &crate::session::Session,
    source: ClipSource,
    t: &theme::Palette,
) -> Color {
    if let Some(color) = pl::source_color(s, source) {
        return rgb(color);
    }
    pl::clip_tint(s, source)
        .map(rgb)
        .map_or(cc(t, WAVE), |c| offset(c, 80))
}

#[cfg(test)]
mod sample_color_tests {
    use super::*;

    #[test]
    fn sample_wave_uses_the_exact_channel_colour() {
        let mut app = crate::app::App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
        app.state.session.project.project_mut_for_test().channels[0].color =
            Some(model::Rgb::new(18, 52, 171));
        let color = sample_wave_color(
            &app.state.session,
            ClipSource::Channel(0),
            &theme::Palette::default(),
        );
        assert_eq!(color, Color::rgb(0x1234ab));
    }
}

/// A clip on its way to where the magnet put it: its left edge, right edge and top are `at` px from their places
/// (spec: ui/animations.md §4.10). Only the drawing moves: the clip is already there.
pub(super) fn clip_gliding(
    ui: &mut Ui,
    s: &State,
    g: &PGeom,
    i: usize,
    c: &Clip,
    (left, right, down): (f32, f32, f32),
    selected: &Option<HashSet<usize>>,
) {
    let r = g.clip_rect(c);
    let drawn = Rect::span(r.x + left, r.right() + right, r.y + down, r.bottom() + down);
    s.motion
        .borrow_mut()
        .live(r.union(&drawn).outset(2.0).intersect(&g.grid));
    if !ui.c.visible(drawn.outset(2.0)) {
        return;
    }
    let mut at = g.clone();
    at.scroll_y -= down;
    if (left - right).abs() < 0.01 {
        at.scroll_x -= left;
        let clip_rect = at.clip_rect(c);
        clip_paint(ui, s, &at, i, c, clip_rect, selected);
    } else {
        let edged = pl::with_edges(&s.session, g, c, left, right);
        let clip_rect = at.clip_rect(&edged);
        clip_paint(ui, s, &at, i, &edged, clip_rect, selected);
    }
}

/// Paint deleted clips as a brief, luminous red outline on the exact bounds previously occupied by each clip,
/// fading smoothly without retraction or solid fill.
pub(super) fn ripples(ui: &mut Ui, s: &State, g: &PGeom) {
    let list = s.motion.borrow_mut().ripples();
    for d in list {
        if d.arrangement != s.session.project.current_arrangement || d.alpha <= 0.0 {
            continue;
        }
        let (r, _) = g.clip_draw_rect(&d.clip);
        let reach = r.outset(10.0).intersect(&g.grid);
        if reach.is_empty() || !ui.c.visible(reach) {
            continue;
        }
        s.motion.borrow_mut().live(reach);
        super::super::delete_fx::paint_delete_fx(ui, r, d.progress, ui.t.clip, 2.0);
    }
}

/// One clip (§2): a near-black outline with rounded top corners, the title strip (pattern clips neutral, audio and
/// automation clips in their channel's colour), the body in the track's colour, then the content.
/// Clips of one track at once (a copy laid on another, or two overlapping in part): each lies on the ones before it,
/// whose edges show as a stack above it over the time they share, a 3 px layer for each clip under it, three at most
/// (the piano roll's notes have 2 px ones). The clips keep their places; only the layers tell that more lie there.
pub(super) fn stack_edges(ui: &mut Ui, g: &PGeom, grid: Rect, clips: &[VisibleClip<'_>]) {
    const LAYER: f32 = 3.0;
    const MOST: usize = 3;
    let t = ui.t;
    // Clips in view, by track, in painting order (a collapsed group's strip shows none).
    let mut tracks: std::collections::BTreeMap<u16, Vec<Rect>> = std::collections::BTreeMap::new();
    for VisibleClip {
        clip: c, rect: r, ..
    } in clips
    {
        if !g.rows.strip(c.track)
            && r.right() > grid.x
            && r.x < grid.right()
            && r.bottom() > grid.y
            && r.y < grid.bottom()
        {
            tracks.entry(c.track).or_default().push(*r);
        }
    }
    let (rim, face) = (cc(t, CLIP_BORDER), cc(t, TITLE_TOP));
    for rects in tracks.values().filter(|v| v.len() > 1) {
        for (a, r) in rects.iter().enumerate() {
            let mut layer = 0;
            for under in rects[..a].iter().rev() {
                let (x0, x1) = (r.x.max(under.x) + 1.0, r.right().min(under.right()) - 1.0);
                if x1 - x0 < 1.0 {
                    continue;
                }
                layer += 1;
                let y = r.y - LAYER * layer as f32;
                ui.c.fill_rect(Rect::new(x0, y, x1 - x0, 1.0), rim);
                ui.c.fill_rect(Rect::new(x0, y + 1.0, x1 - x0, LAYER - 1.0), face);
                if layer == MOST {
                    break;
                }
            }
        }
    }
}

pub(super) fn clip_paint(
    ui: &mut Ui,
    s: &State,
    g: &PGeom,
    i: usize,
    c: &Clip,
    clip_rect: Rect,
    selected: &Option<HashSet<usize>>,
) {
    let t = ui.t;
    let (r, clip_x) = g.clip_draw_rect_at(c, clip_rect);
    let full_w = clip_rect.w;
    // On a collapsed group's strip a clip is a bar in its colour (§6a).
    if g.rows.strip(c.track) {
        let is_selected = selected
            .as_ref()
            .map_or_else(|| s.playlist.sel.contains(&i), |set| set.contains(&i));
        let opacity = pl::track_info(&s.session, c.track).map_or(100, |track| track.opacity);
        let col = if is_selected {
            cc(t, SEL_TITLE)
        } else {
            pl::clip_tint(&s.session, c.source)
                .or_else(|| pl::source_color(&s.session, c.source))
                .or_else(|| pl::track_info(&s.session, c.track).and_then(|t| t.color))
                .map_or(cc(t, TITLE_TOP), rgb)
        };
        let col = apply_track_opacity(
            if c.muted || !pl::track_on(&s.session, c.track) {
                col.mix(t.grid, 0.6)
            } else {
                col
            },
            opacity,
        );
        ui.c.fill_rrect(r, 1.5, col);
        if i != usize::MAX {
            flash(ui, s, g, c, r, true);
        }
        return;
    }
    let kind = pl::source_kind(&s.session, c.source);
    let selected = selected
        .as_ref()
        .map_or_else(|| s.playlist.sel.contains(&i), |set| set.contains(&i));
    let track_on = pl::track_on(&s.session, c.track);
    let dim = |col: Color| if track_on { col } else { col.mix(t.grid, 0.5) };
    let track = pl::track_info(&s.session, c.track);
    let opacity = track.map_or(100, |track| track.opacity);
    let body_color = |col| apply_track_opacity(dim(col), opacity);
    // Body colour: the track's colour, else the source's (§2 "Body colour source").
    let color = track
        .and_then(|t| t.color)
        .or_else(|| pl::source_color(&s.session, c.source))
        .map(rgb);
    let darken = |c: Color| c.mix(ui.t.s(0x000000), 0.55);
    let tint = pl::clip_tint(&s.session, c.source).map(rgb);

    // Title strip: (edge rows, highlight row, gradient top, gradient bottom, text).
    let (edge, high, top, bottom, text, body) = if selected {
        let sel = cc(t, SEL_TITLE);
        (
            sel.shade(-0.25),
            sel.shade(0.08),
            sel,
            sel.shade(-0.1),
            cc(t, SEL_TEXT),
            cc(t, SEL_BODY),
        )
    } else if c.muted {
        let m = cc(t, MUTED_TITLE);
        (
            m.shade(-0.2),
            m,
            m,
            m,
            cc(t, MUTED_TEXT),
            cc(t, DEFAULT_BODY),
        )
    } else {
        let body = color.map_or(cc(t, DEFAULT_BODY), darken);
        match (kind, tint) {
            (PickKind::Audio | PickKind::Automation, Some(c)) => (
                offset(c, -42),
                offset(c, -8),
                offset(c, -17),
                offset(c, -26),
                cc(t, TITLE_TEXT),
                body,
            ),
            _ => (
                cc(t, CLIP_BORDER),
                cc(t, TITLE_TOP),
                cc(t, TITLE_TOP),
                cc(t, TITLE_BOTTOM),
                cc(t, TITLE_TEXT),
                body,
            ),
        }
    };
    // Outline (rounded at the top only); a clip a few pixels wide keeps its colours to its edges.
    let outline = dim(t.s(0x03090d));
    let narrow = r.w < 8.0;
    // An automation clip's body lets the clips under it show through; its title strip stays solid.
    let see = |col: Color| {
        if kind == PickKind::Automation {
            col.with_alpha((u16::from(col.a) * u16::from(AUTO_ALPHA) / 255) as u8)
        } else {
            col
        }
    };
    // Rect fills with the top corners knocked out (cheaper than rounded paths for hundreds of clips).
    ui.c.fill_rect(r, see(outline));
    let row = if track_on {
        t.grid
    } else {
        t.grid.mix(t.grid_gap, 0.5)
    };
    if !narrow {
        ui.c.fill_rect(Rect::new(r.x, r.y, 1.0, 1.0), row);
        ui.c.fill_rect(Rect::new(r.right() - 1.0, r.y, 1.0, 1.0), row);
    }
    let side = if narrow { 0.0 } else { 1.0 };
    let inner = Rect::new(
        r.x + side,
        r.y + 1.0,
        (r.w - 2.0 * side).max(1.0),
        r.h - 2.0,
    );
    let title_h = TITLE_H - 2.0;
    // Edge colour behind the strip (its top corners in the outline's colour), then the highlight row and the gradient.
    ui.c.fill_rect(
        Rect::new(inner.x, inner.y, inner.w, title_h + 1.0),
        dim(edge),
    );
    if !narrow && inner.w > 4.0 {
        ui.c.fill_rect(Rect::new(inner.x, inner.y, 1.0, 1.0), outline);
        ui.c.fill_rect(Rect::new(inner.right() - 1.0, inner.y, 1.0, 1.0), outline);
    }
    if inner.w > 3.0 {
        ui.c.fill_rect(
            Rect::new(inner.x + 1.0, inner.y + 1.0, inner.w - 2.0, 1.0),
            dim(high),
        );
        ui.c.fill_rect_gradient(
            Rect::new(inner.x + 1.0, inner.y + 2.0, inner.w - 2.0, title_h - 3.0),
            dim(top),
            dim(bottom),
            0.0,
        );
    }
    // Body: a slightly darker first row and a darker last row.
    let body_r = g.body(c);
    let body_r = Rect::new(inner.x, body_r.y, inner.w, inner.bottom() - body_r.y);
    // The content is measured from the body's true edges (the drawn ones may be pulled in, `clip_draw_rect`).
    let body_at = Body {
        r: body_r,
        x: clip_x + f64::from(side),
        w: f64::from((full_w - 2.0 * side).max(1.0)),
    };
    if kind == PickKind::Automation {
        // One see-through fill: the outline under it is see-through too, and two would darken the clip behind.
        ui.c.fill_rect(body_r, see(body_color(body)));
    } else {
        ui.c.fill_rect(body_r, body_color(body));
        ui.c.fill_rect(
            Rect::new(body_r.x, body_r.y, body_r.w, 1.0),
            body_color(body.shade(-0.08)),
        );
        ui.c.fill_rect(
            Rect::new(body_r.x, body_r.bottom() - 1.0, body_r.w, 1.0),
            body_color(body.shade(-0.3)),
        );
    }

    ui.c.push_clip(inner.intersect(&g.grid));
    // Keep the title at the visible left edge while the clip scrolls beneath the viewport.
    let title_left = inner.x.max(g.grid.x);
    let title_right = inner.right();
    let title_width = (title_right - title_left).max(0.0);
    let (ix, iy) = (title_left + 3.0, inner.y + 2.0);
    let ic = dim(text);
    if title_width >= 12.0 {
        if c.muted {
            ui.c.line(ix, iy + 1.0, ix + 7.0, iy + 8.0, 1.2, ic);
            ui.c.line(ix + 7.0, iy + 1.0, ix, iy + 8.0, 1.2, ic);
        } else {
            // On whole pixels: a partial repaint draws it exactly as a full one (smooth scrolling stops between them).
            icons::draw(
                ui.c,
                source_icon(s, c.source, kind),
                Rect::new((ix - 0.5).round(), iy.round(), 10.0, 10.0),
                ic,
            );
        }
    }
    if title_width > 16.0 {
        // Level with the icon (its middle is iy + 5).
        let nf = Font::new(12);
        let ty = iy + 5.0 - ui.c.cap_mid(nf);
        let mut name = pl::source_name(&s.session, c.source);
        // An audio clip's own pitch after its name (spec: ui/audio-clip-pitch-reverse.md "What the owner sees").
        if let Some(p) = crate::clip_props::pitch_label(c).filter(|_| kind == PickKind::Audio) {
            name = format!("{name} {p}");
        }
        ui.c.text_clip(
            nf,
            title_left + 14.0,
            ty,
            (title_width - 16.0).max(0.0),
            ic,
            &name,
        );
    }
    // Content.
    let content = if c.muted {
        dim(text).with_alpha(90)
    } else {
        dim(cc(t, NOTE))
    };
    if !(c.muted && kind == PickKind::Pattern) {
        match (kind, c.source) {
            (PickKind::Pattern, ClipSource::Pattern(n)) => {
                pattern_notes(ui, s, g, c, n, body_at, content)
            }
            (PickKind::Audio, ClipSource::Channel(ch)) => {
                let wave = sample_wave_color(&s.session, c.source, t);
                let col = if c.muted { content } else { dim(wave) };
                // Colorful waveforms colour a clip that plays; a muted one keeps its grey.
                let waves = (!c.muted).then(|| crate::waves::current(t));
                pl::waveform::render_clip(
                    ui.c,
                    &s.session,
                    g,
                    c,
                    ch,
                    (body_at.x, body_at.w),
                    body_at.r,
                    col,
                    waves.as_ref().map(|w| (w, &dim as &dyn Fn(Color) -> Color)),
                );
                if !c.muted && i != usize::MAX {
                    fades(ui, s, g, i, c, body_at, dim(wave));
                }
                if s.session.samples.wait {
                    loading(ui, s, body_at.r);
                }
            }
            (PickKind::Automation, ClipSource::Channel(ch)) => {
                let col = if c.muted { content } else { dim(cc(t, CURVE)) };
                curve(ui, s, g, i, c, ch, body_at, dim(body).with_alpha(70), col);
            }
            _ => {}
        }
    }
    ui.c.pop_clip();
    if i != usize::MAX {
        flash(ui, s, g, c, r, false);
    }
}

/// An audio clip whose sample is still loading (spec: ui/project-loading.md): a soft highlight sweeps across its body
/// every 1.2 s, hidden at Animations Off (spec: ui/animations.md §4.8).
fn loading(ui: &mut Ui, s: &State, body: Rect) {
    if body.w < 8.0 {
        return;
    }
    let Some(u) = s.motion.borrow_mut().sweep(body) else {
        return;
    };
    let band = (body.w * 0.35).clamp(24.0, 140.0).round();
    let x0 = (body.x - band + u * (body.w + band)).round();
    let white = ui.t.tx(0xffffff);
    // 2 px columns, brightest in the middle.
    for k in 0..(band / 2.0) as usize {
        let x = x0 + 2.0 * k as f32;
        let col = Rect::new(
            x.max(body.x),
            body.y,
            (x + 2.0).min(body.right()) - x.max(body.x),
            body.h,
        );
        if col.w <= 0.0 {
            continue;
        }
        let a = (std::f32::consts::PI * (k as f32 + 0.5) / (band / 2.0)).sin();
        ui.c.fill_rect(col, white.with_alpha((a * a * 46.0).round() as u8));
    }
}

/// Discreetly highlights only the specific double-clicked clip instance (concentrated on its title strip
/// and subtle inner rim rather than flooding the body), held still at Animations Off.
fn flash(ui: &mut Ui, s: &State, g: &PGeom, c: &Clip, r: Rect, strip_only: bool) {
    let Some(key) = pl::clip_flash_key(s.session.project.current_arrangement, c) else {
        return;
    };
    let a = s.motion.borrow_mut().flash_of(key, r);
    if a <= 0.0 {
        return;
    }
    let white = ui.t.tx(0xffffff);
    ui.c.push_clip(r.intersect(&g.grid));
    if strip_only || r.h <= TITLE_H + 2.0 {
        ui.c.fill_rrect(r, 1.5, white.with_alpha((a * 255.0).round() as u8));
    } else {
        let header = Rect::new(
            r.x + 1.0,
            r.y + 1.0,
            (r.w - 2.0).max(1.0),
            (TITLE_H - 1.0).min(r.h - 2.0),
        );
        ui.c.fill_rect(header, white.with_alpha((a * 255.0).round() as u8));
        ui.c.stroke_rrect(
            r.inset(0.5),
            1.5,
            1.0,
            white.with_alpha((a * 0.85 * 255.0).round() as u8),
        );
    }
    ui.c.pop_clip();
}

/// A clip's body as drawn (`r`, its edges possibly pulled in by `PGeom::clip_draw_rect`) and its true left edge and
/// width, where the content is measured from: content positions are `x` plus a fixed offset, on the drawing grid
/// (`PGeom::xs64`).
#[derive(Clone, Copy)]
struct Body {
    r: Rect,
    x: f64,
    w: f64,
}

fn pattern_notes(ui: &mut Ui, s: &State, g: &PGeom, c: &Clip, n: u16, body: Body, col: Color) {
    let Some(p) = s.session.project.pattern(n) else {
        return;
    };
    if p.notes.is_empty() {
        return;
    }
    let br = body.r;
    let (w0, wl) = pl::window(&s.session, c);
    let (lo, hi) = p.notes.iter().fold((u16::MAX, 0u16), |(lo, hi), n| {
        (lo.min(n.key), hi.max(n.key))
    });
    let span = f32::from(hi - lo + 1);
    let h = ((br.h - 4.0) / span).clamp(1.0, 3.0);
    let usable = br.h - 4.0 - h;
    let step = (g.ppq / 4).max(1);
    // Only the notes reaching the painted part of the body.
    let Some(area) = ui.c.paint_regions_in(br).reduce(|a, b| a.union(&b)) else {
        return;
    };
    let (x_min, x_max) = (area.x.max(br.x), area.right().min(br.right()));
    let ppt = f64::from(g.ppt);
    for note in &p.notes {
        let pos = f64::from(note.position);
        let len = f64::from(if note.length == 0 { step } else { note.length });
        if pos + len <= w0 || pos >= w0 + wl {
            continue;
        }
        let a = pos.max(w0) - w0;
        let b = (pos + len).min(w0 + wl) - w0;
        let x0 = pl::snap(body.x + a * ppt);
        let x1 = pl::snap(body.x + b * ppt).max(x0 + 1.0);
        if x1 < x_min || x0 > x_max {
            continue;
        }
        let k = if span <= 1.0 {
            0.5
        } else {
            f32::from(note.key - lo) / (span - 1.0)
        };
        let y = pl::snap(f64::from(br.y) + 2.0 + f64::from(usable * (1.0 - k)));
        let y1 = pl::snap(f64::from(y) + f64::from(h));
        ui.c.fill_rect(Rect::new(x0, y, (x1 - x0 - 1.0).max(1.0), y1 - y), col);
    }
}

/// Sample a fade on the same grid as a full paint, including a margin around the damage for the stroke.
#[allow(clippy::too_many_arguments)]
fn fade_points(
    x0: f64,
    x1: f64,
    tension: f32,
    out: bool,
    grid: Rect,
    paint: Rect,
    bottom: f64,
    height: f64,
) -> Vec<(f32, f32)> {
    let left = x0.max(f64::from(grid.x));
    let right = x1.min(f64::from(grid.right()));
    if !left.is_finite() || !right.is_finite() || right <= left || x1 <= x0 {
        return Vec::new();
    }
    let n = ((right - left) / 2.0).ceil().max(2.0) as usize;
    let step = (right - left) / n as f64;
    let first = ((f64::from(paint.x) - 4.0 - left) / step)
        .floor()
        .clamp(0.0, n as f64) as usize;
    let last = ((f64::from(paint.right()) + 4.0 - left) / step)
        .ceil()
        .clamp(0.0, n as f64) as usize;
    (first..=last)
        .map(|k| {
            let x = left + (right - left) * k as f64 / n as f64;
            let u = ((x - x0) / (x1 - x0)).clamp(0.0, 1.0);
            let u = if out { 1.0 - u } else { u };
            (
                pl::snap(x),
                pl::snap(bottom - model::fade_curve(u, f64::from(tension)) * height),
            )
        })
        .collect()
}

/// The same crossfade as `pl::crossfade`, using the revision's overlap
/// index to avoid searching the full arrangement for each visible clip.
fn drawn_crossfade(s: &State, g: &PGeom, b: usize) -> Option<pl::Xfade> {
    let all = pl::clips(&s.session);
    let c = all
        .get(b)
        .filter(|c| !c.muted && !c.fade_in_set() && pl::is_audio_clip(&s.session, g, c))?;
    let index = s.playlist.render_index.borrow();
    let (a, _) = index.overlap(b).fade_in?;
    let prev = all.get(a).filter(|a| !a.muted && !a.fade_out_set())?;
    if index.overlap(a).fade_out.map(|(i, _)| i) != Some(b) {
        return None;
    }
    let (_, t_in) = c.stored_fade_in()?;
    Some(pl::Xfade {
        a,
        b,
        x0: g.body(c).x,
        x1: pl::fade_xs(&s.session, g, c).0,
        t_in,
        t_out: prev.fade_out_tension(),
    })
}

/// An audio clip's fade curves, and its handles while the mouse is over it (§9a): fade triangles at the top
/// corners (at the fades' ends), tension rings in the middle of each curve, the gain half-circle at the bottom. A
/// crossfade is drawn by its later clip, over both bodies: an X of the two fades across the overlap, with its handle
/// in the middle.
fn fades(ui: &mut Ui, s: &State, g: &PGeom, i: usize, c: &Clip, edges: Body, wave: Color) {
    let body = edges.r;
    if body.w < 12.0 || body.h < 10.0 {
        return;
    }
    let white = ui.t.tx(0xffffff);
    let hovered = s.playlist.hover_clip == Some(i);
    let lit = |h: pl::Handle| hovered && s.playlist.hover_handle == Some(h);
    let (fx_in, fx_out) = pl::fade_xs(&s.session, g, c);
    // Points on the drawing grid, from the body's true edges (`Body`).
    let (bottom, h) = (f64::from(body.bottom()), f64::from(body.h));
    let curve = |ui: &mut Ui, xa: f64, xb: f64, t: f32, out: bool| {
        let Some(paint) = ui.c.paint_regions_in(body).reduce(|a, b| a.union(&b)) else {
            return;
        };
        let pts = fade_points(xa, xb, t, out, g.grid, paint, bottom, h);
        if pts.len() > 1 {
            ui.c.polyline(&pts, 1.4, white.with_alpha(230));
        }
    };
    // This clip's crossfade with an earlier clip, and whether a later clip draws this clip's fade-out in its own.
    let xf = drawn_crossfade(s, g, i);
    let later = s
        .playlist
        .render_index
        .borrow()
        .overlap(i)
        .fade_out
        .map(|(b, _)| b)
        .filter(|&b| drawn_crossfade(s, g, b).is_some_and(|xf| xf.a == i));
    if let Some((_, t)) = c.stored_fade_in() {
        if xf.is_none() {
            curve(ui, edges.x, f64::from(fx_in), t, false);
        }
        ui.c.fill_rect(Rect::new(fx_in, body.y, 1.0, body.h), white.with_alpha(50));
    }
    if let Some((_, t)) = c.stored_fade_out() {
        if later.is_none() {
            curve(ui, f64::from(fx_out), edges.x + edges.w, t, true);
        }
        ui.c.fill_rect(
            Rect::new(fx_out - 1.0, body.y, 1.0, body.h),
            white.with_alpha(50),
        );
    }
    if let Some(xf) = xf {
        curve(ui, edges.x, f64::from(xf.x1), xf.t_in, false);
        curve(ui, edges.x, f64::from(xf.x1), xf.t_out, true);
    }
    // Handles only while the mouse is over the clip (as FL): white, brighter on the one under the mouse. They fade in
    // and out (spec: ui/animations.md §4.6).
    let area = body.outset(8.0);
    // Not lasting past a change in the list: the next clip would take this one's place, handles and all.
    let shown = s.motion.borrow_mut().hover(
        crate::motion::key(("clip handles", i, crate::playlist::clips(&s.session).len())),
        hovered,
        area,
    );
    if shown <= 0.0 {
        return;
    }
    let fading = (shown < 1.0).then(|| ui.c.begin_layer(area, false));
    handles(ui, s, g, c, body, xf, &lit, white);
    if let Some(l) = fading {
        ui.c.end_layer(l, shown);
    }
    let _ = wave;
}

/// An audio clip's handles (`fades`): `lit` says which is under the mouse.
#[allow(clippy::too_many_arguments)]
fn handles(
    ui: &mut Ui,
    s: &State,
    g: &PGeom,
    c: &Clip,
    body: Rect,
    xf: Option<pl::Xfade>,
    lit: &dyn Fn(pl::Handle) -> bool,
    white: Color,
) {
    let (fx_in, fx_out) = pl::fade_xs(&s.session, g, c);
    let col = |h: pl::Handle| if lit(h) { white } else { white.with_alpha(215) };
    let k = 6.0;
    ui.c.fill_polygon(
        &[(fx_in, body.y), (fx_in + k, body.y), (fx_in, body.y + k)],
        col(pl::Handle::FadeIn),
    );
    ui.c.fill_polygon(
        &[(fx_out, body.y), (fx_out - k, body.y), (fx_out, body.y + k)],
        col(pl::Handle::FadeOut),
    );
    // The gain handle: a half disc on the body's bottom edge (a shape, not a clipped circle: clips are costly).
    if let Some((gx, gy)) = pl::gain_handle_pos(g.body(c), g.grid) {
        let r = if lit(pl::Handle::Gain) { 5.0 } else { 4.0 };
        let half: Vec<(f32, f32)> = (0..=8)
            .map(|k| {
                let a = std::f32::consts::PI * k as f32 / 8.0;
                (gx - r * a.cos(), gy - r * a.sin())
            })
            .collect();
        ui.c.fill_polygon(&half, col(pl::Handle::Gain));
    }
    // The crossfade's handle: a big filled circle at the later clip's gain in the middle, a small ring at the earlier
    // clip's (§9a); where they meet the ring shows inside the circle.
    if let Some(xf) = xf.filter(|xf| xf.x1 - xf.x0 > 10.0) {
        let (hx, hy, ry) = pl::xfade_handle(g, c, &xf);
        let on = lit(pl::Handle::Crossfade);
        ui.c.fill_circle(
            hx,
            hy,
            if on { pl::XFADE_R + 1.0 } else { pl::XFADE_R },
            col(pl::Handle::Crossfade),
        );
        ui.c.fill_circle(hx, ry, 2.5, ui.t.s(0x1c2328).with_alpha(200));
        ui.c.stroke_circle(hx, ry, 2.5, 1.1, white);
    }
    for (h, on, xa, xb, out) in [
        (
            pl::Handle::TensionIn,
            c.stored_fade_in()
                .filter(|_| !pl::managed(&s.session, c, false)),
            body.x,
            fx_in,
            false,
        ),
        (
            pl::Handle::TensionOut,
            c.stored_fade_out()
                .filter(|_| !pl::managed(&s.session, c, true)),
            fx_out,
            body.right(),
            true,
        ),
    ] {
        let Some((_, t)) = on else { continue };
        if xb - xa <= 10.0 {
            continue;
        }
        let (mx, my) = pl::fade_mid(body, xa, xb, t, out);
        if lit(h) {
            ui.c.fill_circle(mx, my, 5.5, white);
        } else {
            ui.c.fill_circle(mx, my, 4.0, ui.t.s(0x1c2328).with_alpha(200));
            ui.c.stroke_circle(mx, my, 4.0, 1.3, white);
            ui.c.line(mx - 2.2, my + 2.2, mx + 2.2, my - 2.2, 1.1, white);
        }
    }
}

/// An automation's line sampled every 2 px (`pts`, by x), with its own points between `x0` and `x1` put in where they
/// fall (`x_of`: a point's beat to x; `y`: a value to y), both sides of a jump: a spike narrower than the samples is
/// drawn whole, wherever the samples land. Sampled alone, it showed or not as they moved, and twitched while a zoom
/// eased.
pub(super) fn with_points(
    mut pts: Vec<(f32, f32)>,
    a: &model::Automation,
    (x0, x1): (f32, f32),
    x_of: impl Fn(f64) -> f32,
    y: impl Fn(f64) -> f32,
) -> Vec<(f32, f32)> {
    // (x, order at one x: the value before a point, the point's, then a sample), as `pts` takes them.
    let mut knots: Vec<(f32, u8, f32)> = Vec::new();
    for (k, p) in a.points.iter().enumerate() {
        let x = x_of(p.beat);
        if !(x0..=x1).contains(&x) {
            continue;
        }
        if k > 0
            && a.points[k - 1].beat < p.beat
            && let Some(v) = a.value_at(p.beat - 1e-9)
        {
            knots.push((x, 0, y(v)));
        }
        knots.push((x, 1, y(p.value)));
    }
    if knots.is_empty() {
        return pts;
    }
    let mut all: Vec<(f32, u8, f32)> = pts.drain(..).map(|(x, v)| (x, 2, v)).chain(knots).collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    all.into_iter().map(|(x, _, v)| (x, v)).collect()
}

#[allow(clippy::too_many_arguments)]
fn curve(
    ui: &mut Ui,
    s: &State,
    g: &PGeom,
    i: usize,
    c: &Clip,
    ch: u16,
    edges: Body,
    bg: Color,
    col: Color,
) {
    let Some(a) = s.session.project.automation(ch) else {
        return;
    };
    if a.points.is_empty() {
        return;
    }
    let body = edges.r;
    let Some(paint) = ui.c.paint_regions_in(body).reduce(|a, b| a.union(&b)) else {
        return;
    };
    // A point every 2 px from the body's left edge (so a repaint of a strip draws the points a whole repaint draws),
    // over the painted part and a few points beyond it (the line's ends change the pixels next to them).
    let (lo, hi) = (f64::from(paint.x) - 8.0, f64::from(paint.right()) + 8.0);
    let k0 = ((lo - edges.x) / 2.0).floor().max(0.0);
    let x1 = (edges.x + edges.w).min(edges.x + 2.0 * ((hi - edges.x) / 2.0).ceil());
    let x0 = edges.x + 2.0 * k0;
    if x0 > x1 {
        return;
    }
    // The beat under content x (measured from the clip's start, as `pl::beat_at`).
    let (w0, _) = pl::window(&s.session, c);
    let clip_x = g.x64(c.precise_range().0);
    let beat = |x: f64| w0 + (x - clip_x) / f64::from(g.ppt) / f64::from(g.ppq);
    let point = |x: f64| {
        (
            pl::snap(x),
            pl::value_y(body, a.value_at(beat(x)).unwrap_or(0.0)),
        )
    };
    let mut pts = Vec::new();
    let mut k = k0;
    while edges.x + 2.0 * k <= x1 {
        pts.push(point(edges.x + 2.0 * k));
        k += 1.0;
    }
    pts.push(point(x1));
    let pts = with_points(
        pts,
        a,
        (x0 as f32, x1 as f32),
        |b| pl::point_x(&s.session, g, c, b),
        |v| pl::value_y(body, v),
    );
    let (x0, x1) = (pl::snap(x0), pl::snap(x1));
    let mut area = pts.clone();
    area.push((x1, body.bottom()));
    area.push((x0, body.bottom()));
    ui.c.fill_polygon(&area, bg.shade(0.07));
    ui.c.polyline(&pts, 1.5, col);
    // Points and tension handles while the mouse is over the clip (§8).
    if s.playlist.hover_clip == Some(i) {
        for (k, p) in a.points.iter().enumerate() {
            let px = pl::point_x(&s.session, g, c, p.beat);
            if px < body.x - 4.0 || px > body.right() + 4.0 {
                continue;
            }
            let py = pl::value_y(body, p.value);
            ui.c.fill_circle(px, py, 4.0, bg.with_alpha(255));
            ui.c.stroke_circle(px, py, 4.0, 1.5, col);
            if k > 0 {
                let q = a.points[k - 1];
                let x_a = pl::point_x(&s.session, g, c, q.beat);
                if p.mode.has_tension() && p.mode != AutoMode::Hold && px - x_a > 16.0 {
                    let mid = (q.beat + p.beat) / 2.0;
                    let hx = pl::point_x(&s.session, g, c, mid);
                    let hy = pl::value_y(body, a.value_at(mid).unwrap_or(0.0));
                    ui.c.stroke_circle(hx, hy, 2.5, 1.0, col.with_alpha(200));
                }
            }
        }
    }
}

#[cfg(test)]
mod waveform_tests {
    #[test]
    fn fade_curve_samples_only_visible_width() {
        let grid = ui::Rect::new(100.0, 0.0, 400.0, 80.0);
        let pts = super::fade_points(
            -1_000_000.0,
            1_000_000.0,
            0.0,
            false,
            grid,
            grid,
            60.0,
            40.0,
        );
        assert!(pts.len() <= 202);
        assert_eq!(
            (pts.first().unwrap().0, pts.last().unwrap().0),
            (100.0, 500.0)
        );
        assert!((pts[0].1 - 40.0).abs() < 0.01);
        assert!(super::fade_points(-100.0, 0.0, 0.0, false, grid, grid, 60.0, 40.0).is_empty());
        let strip = ui::Rect::new(300.0, 0.0, 12.0, 80.0);
        let partial = super::fade_points(
            -1_000_000.0,
            1_000_000.0,
            0.0,
            false,
            grid,
            strip,
            60.0,
            40.0,
        );
        assert!(partial.len() < 20);
        assert!(
            partial.iter().all(|p| pts.contains(p)),
            "partial points match the full curve"
        );
    }

    #[test]
    fn gain_handle_tracks_visible_clip() {
        let grid = ui::Rect::new(100.0, 0.0, 400.0, 80.0);
        for (x, width, expected) in [
            (-500.0, 1200.0, 300.0),
            (50.0, 150.0, 150.0),
            (400.0, 250.0, 450.0),
        ] {
            let pos = crate::playlist::gain_handle_pos(ui::Rect::new(x, 0.0, width, 40.0), grid);
            assert_eq!(pos, Some((expected, 40.0)));
        }
        for x in [-300.0, 500.0, 900.0] {
            assert_eq!(
                crate::playlist::gain_handle_pos(ui::Rect::new(x, 0.0, 200.0, 40.0), grid),
                None
            );
        }
    }
    #[test]
    fn activity_strip_follows_full_track_height_at_grid_edge() {
        for y in [-12.5, 0.0, 103.0] {
            for height in [
                crate::playlist::STRIP_H,
                crate::playlist::ROW_MIN,
                crate::playlist::ROW_H,
                96.0,
            ] {
                let header = ui::Rect::new(100.0, y, 122.0, height);
                let strip = super::activity_rect(header);
                assert_eq!(strip.right(), header.right());
                assert_eq!(strip.y, header.y);
                assert_eq!(strip.bottom(), header.bottom());
                assert_eq!(strip.w, 9.0);
            }
        }
    }

    #[test]
    #[ignore]
    fn activity_strip_visual_review() {
        let Some(dir) = std::env::var_os("OS_SHOT_DIR") else {
            return;
        };
        let mut canvas = ui::Canvas::new(360, 240, 1.0).unwrap();
        let base = ui::Color::rgb(0x42494d);
        let lit = ui::Color::rgb(0xa0dd48);
        for (y, height, active) in [
            (10.0, 16.0, true),
            (26.0, 32.0, false),
            (58.0, 64.0, true),
            (122.0, 96.0, true),
        ] {
            let header = ui::Rect::new(10.0, y, 122.0, height);
            canvas.fill_rect(header, base);
            canvas.fill_rect(
                ui::Rect::new(132.0, y, 220.0, height),
                ui::Color::rgb(0x272d30),
            );
            canvas.fill_circle(header.right() - 25.0, header.cy(), 5.0, lit);
            super::paint_activity(
                &mut canvas,
                super::activity_rect(header),
                if active { 1.0 } else { 0.0 },
                base,
                lit,
            );
        }
        canvas
            .pixmap
            .save_png(std::path::PathBuf::from(dir).join("activity-strip.png"))
            .unwrap();
    }

    #[test]
    #[ignore]
    fn signal_light_playback_visual_review() {
        let Some(path) = std::env::var_os("HAZE_LIGHT_REVIEW") else {
            return;
        };
        let mut canvas = ui::Canvas::new(420, 160, 1.0).unwrap();
        let base = ui::Color::rgb(0x42494d);
        let lit = ui::Color::rgb(0xa0dd48);
        let palette = theme::Palette::default();
        let mut level = 0.0;
        for i in 0..40 {
            let target = match i {
                3..=8 => 0.08,
                12..=17 => 0.35,
                21..=26 => 0.95,
                _ => 0.0,
            };
            level = ui::kit::signal_light(level, target, 0.02);
            let x = i as f32 * 10.0;
            let header = ui::Rect::new(x, 10.0, 10.0, 65.0);
            canvas.fill_rect(header, base);
            super::paint_activity(
                &mut canvas,
                super::activity_rect(header),
                level.sqrt(),
                base,
                lit,
            );
            ui::kit::led_level(&mut canvas, &palette, x + 5.0, 110.0, 4.0, level.sqrt());
        }
        canvas
            .pixmap
            .save_png(std::path::PathBuf::from(path))
            .unwrap();
    }

    #[test]
    fn headers_share_grid_edges_at_different_sizes_and_scrolls() {
        let mut app = crate::app::App::new(None);
        for height in [crate::playlist::ROW_MIN, crate::playlist::ROW_H, 96.0] {
            app.state.playlist.row_h = height;
            for scroll in [0.0, 17.5, 137.0] {
                app.state.playlist_scroll.1 = scroll;
                for width in [320.0, 600.0, 1200.0] {
                    for zoom in [30.0, 60.0, 180.0] {
                        app.state.playlist_bar_w = zoom;
                        let grid = ui::Rect::new(300.0, 100.0, width, 350.0);
                        let parts = super::scroll_parts(&app.state, grid);
                        assert_eq!(parts.heads.right(), grid.x);
                        let g = crate::playlist::PGeom::new(&app.state, grid);
                        for row in 0..20 {
                            assert_eq!(g.y_of(row) + g.rows.height(row), g.y_of(row + 1));
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn timeline_candidate_filter_limits_offscreen_clip_geometry_work() {
        let mut app = crate::app::App::new(None);
        app.state.playlist_bar_w = 384.0;
        let grid = ui::Rect::new(0.0, 0.0, 200.0, 100.0);
        let g = crate::playlist::PGeom::new(&app.state, grid);
        let clips: Vec<_> = (0..10_000)
            .map(|i| model::Clip::new(i * 24, 12, 0, model::ClipSource::Pattern(0)))
            .collect();
        let visible = clips
            .iter()
            .filter(|c| super::clip_intersects_grid_x(&g, c))
            .count();
        assert!(visible <= 10, "{visible} clips reach a 200 px grid");
        assert!(super::clip_intersects_grid_x(
            &g,
            &model::Clip::new(199, 1, 0, model::ClipSource::Pattern(0))
        ));
        assert!(!super::clip_intersects_grid_x(
            &g,
            &model::Clip::new(202, 1, 0, model::ClipSource::Pattern(0))
        ));
    }

    #[test]
    fn waveform_preserves_stereo_peaks_and_level() {
        let sample = engine::Sample {
            rate: 48000,
            left: vec![0.75, -0.25],
            right: vec![-0.75, 0.25],
        };
        let wave = crate::file_drop::waveform(&sample);
        assert_eq!(wave.range(0, 1), Some((-0.75, 0.75)));
        let quiet = engine::Sample {
            rate: 48000,
            left: vec![0.125],
            right: vec![-0.125],
        };
        assert_eq!(
            crate::file_drop::waveform(&quiet).range(0, 1),
            Some((-0.125, 0.125))
        );
    }
}

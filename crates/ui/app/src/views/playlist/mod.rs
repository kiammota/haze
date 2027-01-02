// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Playlist window: tools, picker, track headers, ruler, markers, clips, overlays and popup menus.
// spec: ui/main-window.md §5–6; ui/playlist.md

use std::collections::HashSet;

use model::{AutoMode, Clip, ClipSource, TimeMarker};
use ui::{Color, Font, Rect};

use super::{resize_zones, rgb, window_body, FrameInfo};
use crate::app::{Action, Seg, State, Ui, Win};
use crate::icons::{self, Icon};
pub use crate::playlist::BAR_W;
use crate::playlist::{self as pl, Mark, Overlay, PGeom, PickKind, MARKER_H, TITLE_H, TRACKS};

// Clip colours (spec: ui/playlist.md §2).
const CLIP_BORDER: u32 = 0x353c41;
const TITLE_TOP: u32 = 0x50595e;
/// How much of an automation clip's body covers what lies under it (`clip_paint`).
const AUTO_ALPHA: u8 = 130;
const TITLE_BOTTOM: u32 = 0x3f494d;
const TITLE_TEXT: u32 = 0xd6dfe4;
const SEL_TITLE: u32 = 0x75201f;
const SEL_TEXT: u32 = 0xc29d8f;
const SEL_BODY: u32 = 0x111517;
const MUTED_TITLE: u32 = 0x1e2326;
const MUTED_TEXT: u32 = 0x686e71;
const DEFAULT_BODY: u32 = 0x0d1214;
const NOTE: u32 = 0xa5aeb3;
const WAVE: u32 = 0xb1c7bd;
const CURVE: u32 = 0xd8e0b0;

/// A clip colour in the palette's design: Classic draws the measured value, Lemon its own neutral clip shades with
/// the lemon selection (spec: ui/lemon-design.md §7).
fn cc(t: &theme::Palette, v: u32) -> Color {
    let _ = t;
    Color::rgb(v)
}

fn apply_track_opacity(color: Color, opacity: u8) -> Color {
    color.with_alpha((u16::from(color.a) * u16::from(opacity.min(100)) / 100) as u8)
}

/// Playlist layout dimensions: picker, track headers, and title-bar toolbar.
const PICK_W: f32 = 160.0;
const HEAD_X_OFF: f32 = PICK_W + 2.0;
const HEAD_W: f32 = 122.0;
const HEAD_GAP: f32 = 0.0;
const TITLE_TOOLS_W: f32 = 130.0;
/// Picker item pitch (§1): the measured 30 px rows; taller items show a title strip of this height over their
/// preview.
const PICK_ROW: f32 = pl::PICK_ROW;
const PICK_TITLE: f32 = 26.0;

pub fn paint(ui: &mut Ui, s: &State, r: Rect, f: &FrameInfo) {
    let t = ui.t;
    window_body(ui, r);
    let outer = r;
    let arr = pl::arrangement_name(&s.session);
    // Leave room for the animated arrangement indicator between the two names.
    let title = format!(
        "Arranger - {arr}     {}  \u{203a}",
        pl::source_name(&s.session, pl::source(s))
    );
    // The grid covers most of the window and is painted all over (rows and gaps): the frame skips it.
    let (fr, fc) = super::frame_rects(s, Win::Playlist, r);
    let cover = grid_rect(s, fr, fc);
    ui.c.set_cover((fr.h >= 2.0 * crate::app::TITLE_H).then_some(cover));
    let (r, client) = super::framed(ui, s, Win::Playlist, r, &title, TITLE_TOOLS_W, true);
    ui.c.set_cover(None);
    // The arrangement name opens the arrangement menu; hovered it turns orange with a down arrow (§12, as FL).
    {
        let f = Font::new(17);
        let x0 = r.x + TITLE_TOOLS_W + ui.c.text_width(f, "Arranger - ");
        let w = ui.c.text_width(f, &arr);
        let arrow_w = ui.c.text_width(f, "  \u{203a}  ");
        // Short of the window buttons, as the title (a narrow window cuts it).
        let room = Rect::new(r.x, r.y, super::title_room(r, true).max(0.0), 23.0);
        let hit = Rect::new(x0 - 2.0, r.y, w + arrow_w * 0.7, 22.0).intersect(&room);
        ui.c.push_clip(room);
        let hover = ui.hit(
            hit,
            Action::PlArrangement,
            "Arrangements (switch, add, clone, rename, delete)",
        );
        if hover {
            let bg = ui.t.window_title;
            ui.c.fill_rect(Rect::new(x0 - 1.0, r.y + 1.0, w + arrow_w * 0.7, 20.0), bg);
            let hot = ui.t.h(0xf7a94c);
            ui.c.text(f, x0, r.y + 1.0, hot, &arr);
        }
        let open = ui.menu_open_at(hit);
        ui.menu_arrow(
            x0 + w + arrow_w * 0.35,
            r.y + 12.0,
            ui::kit::MenuIndicator::Triangle {
                half_width: 2.5,
                half_height: 4.0,
            },
            hit,
            hover,
            open,
            if hover || open {
                ui.t.h(0xf7a94c)
            } else {
                t.text_dim
            },
        );
        ui.c.pop_clip();
    }

    paint_toolbar(ui, s, r);
    if r.h < 2.0 * crate::app::TITLE_H {
        return; // collapsed to the title bar
    }

    // A part of its own: a repaint of the grid alone (a scroll) skips it.
    let pick = Rect::new(r.x, client.y, PICK_W, client.h);
    ui.part(Seg::PlPicker, pick, |ui| picker(ui, s, pick, f));

    // Track-header strip aligned flush with the track-header column.
    let head_x = r.x + HEAD_X_OFF;
    let head_w = HEAD_W;
    let header_strip = Rect::new(head_x, client.y + 1.0, head_w, 38.0);
    ui.part(Seg::PlHeaderStrip, header_strip, |ui| {
        paint_header_strip(ui, s, header_strip)
    });
    let grid = grid_rect(s, r, client);
    // Both rectangles describe the same layout, but their y coordinate can be computed through
    // different floating-point operation orders (frame_rects before `framed`, client after it).
    // Keep this as a geometry invariant without requiring bit-identical f32 results.
    const GEOMETRY_EPSILON: f32 = 1.0e-4;
    debug_assert!(
        (grid.x - cover.x).abs() <= GEOMETRY_EPSILON
            && (grid.y - cover.y).abs() <= GEOMETRY_EPSILON
            && (grid.w - cover.w).abs() <= GEOMETRY_EPSILON
            && (grid.h - cover.h).abs() <= GEOMETRY_EPSILON,
        "playlist grid and cover diverged: grid={grid:?}, cover={cover:?}"
    );
    let (grid_x, grid_y, grid_w) = (grid.x, grid.y, grid.w);
    let has_markers = !pl::markers(&s.session).is_empty();
    let lane_y = client.y + 42.0;
    let g = PGeom::new(s, grid);
    let (sx, sy) = s.playlist_scroll;
    let bar_w = s.playlist_bar_w;
    // The zoom counts in four quarter notes (`bar_t`), whatever the time signature; the song's extent is counted in
    // the project's bars.
    let bar_t = (g.ppq * 4) as f32;
    let proj_bar = s.session.project.bar_ticks() as f32;
    let mut visible =
        Vec::with_capacity(((grid.h / pl::STRIP_H).ceil() as usize).min(usize::from(TRACKS)));
    let mut row = g.track_at(grid.y);
    while row < TRACKS && g.y_of(row) < grid.bottom() {
        visible.push(row);
        row += 1;
    }
    let visible_tracks = visible
        .first()
        .zip(visible.last())
        .map(|(&first, &last)| (first, last));
    let gap_of = |row: u16| if g.rows.strip(row) { 1.0 } else { 3.0 };

    // Overview (horizontal scroll bar with a miniature of the clips) + ruler. The song extends 16 bars past
    // its last clip, at least 100 bars; 500 tracks.
    let clips = pl::clips(&s.session);
    let (audio_tracks, last) = {
        let mut index = s.playlist.render_index.borrow_mut();
        index.ensure(&s.session);
        let (audio, last, _, _) = index.summary(clips, &s.playlist.move_preview);
        (audio, last as f32 / proj_bar)
    };
    let bars = pl::scroll_extent(last, sx, grid_w, bar_w * proj_bar / bar_t) * proj_bar / bar_t;
    let (_, vbar) = bar_sizes();
    // Use the shared geometry helper so painting and hit-testing use identical coordinates.
    // Recomputing this from `client.y + 1.0` can differ by one f32 ULP from `grid.y - 41.0`.
    let over = overview_rect(s, grid);
    let arrow = if super::small_scrollbars() {
        0.0
    } else {
        over.h
    };
    let over_track = if arrow > 0.0 && over.w > arrow * 2.0 + 12.0 {
        super::scroll_arrow_button(
            ui,
            Rect::new(over.x, over.y, arrow, over.h),
            0,
            crate::app::Scroll::PlaylistX,
        );
        super::scroll_arrow_button(
            ui,
            Rect::new(over.right() - arrow, over.y, arrow, over.h),
            1,
            crate::app::Scroll::PlaylistX,
        );
        Rect::new(over.x + arrow, over.y, over.w - 2.0 * arrow, over.h)
    } else {
        over
    };
    super::scrollbar(
        ui,
        over_track,
        false,
        sx,
        grid_w,
        bars * bar_w,
        crate::app::Scroll::PlaylistX,
    );
    // High visibility: two lighter edges at the top and bottom of the track, around the thumb (spec:
    // ui/settings-choices.md "Display: PPI ruler, Force refreshes, Thick lines, High visibility").
    if crate::high_visibility::on() && over_track.h >= 6.0 {
        for (i, hex) in crate::high_visibility::PLAYLIST_EDGES
            .into_iter()
            .enumerate()
        {
            let k = i as f32;
            ui.c.fill_rect(
                Rect::new(over_track.x, over_track.y + k, over_track.w, 1.0),
                t.s(hex),
            );
            ui.c.fill_rect(
                Rect::new(
                    over_track.x,
                    over_track.bottom() - 1.0 - k,
                    over_track.w,
                    1.0,
                ),
                t.s(hex),
            );
        }
    }
    overview(ui, s, over_track, bars * bar_t);
    let ruler = ruler_rect(s, grid);
    ruler_paint(ui, s, &g, ruler, f);
    let vx = grid_x + grid_w + 4.0;
    ui.c.fill_rect(Rect::new(vx, client.y + 1.0, vbar, client.h), t.scrollbar);
    super::vzoom_corner_button(
        ui,
        Rect::new(vx, over.y, vbar, over.h),
        Action::PlaylistZoomFit,
        "Drag vertically: zoom track height  -  double-click: zoom to fit / reset",
        super::vzoom_frac(s.playlist.row_h, pl::TRACK_MIN_H, pl::ROW_MAX),
    );
    let vtrack = if arrow > 0.0 && (r.bottom() - grid_y) > arrow * 2.0 + 12.0 {
        let up = Rect::new(vx, (grid_y - arrow).max(over.bottom()), vbar, arrow);
        let down = Rect::new(vx, r.bottom() - arrow, vbar, arrow);
        super::scroll_arrow_button(ui, up, 2, crate::app::Scroll::PlaylistY);
        super::scroll_arrow_button(ui, down, 3, crate::app::Scroll::PlaylistY);
        Rect::new(vx, up.bottom(), vbar, (down.y - up.bottom()).max(0.0))
    } else {
        Rect::new(vx, grid_y, vbar, (r.bottom() - grid_y).max(0.0))
    };
    super::scrollbar(
        ui,
        vtrack,
        true,
        sy,
        vtrack.h,
        g.rows.total(),
        crate::app::Scroll::PlaylistY,
    );
    if has_markers {
        markers_paint(ui, s, &g, Rect::new(grid_x, lane_y, grid_w, MARKER_H));
    }

    // Grid background and lines; rows follow the track layout (collapsed groups' members are strips, §6a).
    ui.hit(grid, Action::PlaylistArea, "Arranger");
    ui.c.push_clip(grid);
    // Rows and the gaps under them (painted after the grid lines) tile the grid; past the last track it is a gap (the
    // frame skips the grid: `set_cover`).
    let scale = ui.c.scale();
    let (grid_top, grid_bottom) = (pixel_snap(grid.y, scale), pixel_snap(grid.bottom(), scale));
    let end = visible.last().map_or(grid_top, |&r| {
        pixel_snap(g.y_of(r) + g.rows.height(r), scale)
    });
    if end < grid_bottom {
        ui.c.fill_rect(
            pixel_rect(grid_x, grid.right(), end, grid_bottom, scale),
            t.grid_gap,
        );
    }
    for &row in &visible {
        let (y, bottom) = (
            pixel_snap(g.y_of(row), scale),
            pixel_snap(g.y_of(row) + g.rows.height(row), scale),
        );
        let row_rect = pixel_rect(grid_x, grid.right(), y, bottom, scale);
        if !ui.c.visible(row_rect) {
            continue;
        }
        let gap_top = pixel_snap(g.y_of(row) + g.rows.height(row) - gap_of(row), scale);
        let c = if pl::track_on(&s.session, row) {
            t.grid
        } else {
            t.grid.mix(t.grid_gap, 0.5)
        };
        let c = if g.rows.strip(row) {
            c.mix(t.grid_gap, 0.5)
        } else {
            c
        };
        ui.c.fill_rect(pixel_rect(grid_x, grid.right(), y, gap_top, scale), c);
        // Under the gap line, which a theme's line strength may make see-through.
        ui.c.fill_rect(
            pixel_rect(grid_x, grid.right(), gap_top, bottom, scale),
            t.grid,
        );
    }
    let start = pl::start_marker(&s.session);
    if let Some(p) = start.filter(|_| s.playlist.tempo_grid) {
        let x = g.x_of(p as f32).clamp(grid_x, grid.right());
        ui.c.fill_rect(
            pixel_rect(grid_x, x, grid.y, grid.bottom(), scale),
            t.s(0x000000).with_alpha(70),
        );
    }
    let bars = pl::Bars::new(&s.session);
    if s.playlist.tempo_grid {
        grid_lines(ui, s, &g, &bars, start_bar(&bars, start));
    } else {
        minute_lines(ui, s, &g);
    }
    for &row in &visible {
        let gy = pixel_snap(g.y_of(row) + g.rows.height(row) - gap_of(row), scale);
        let bottom = pixel_snap(g.y_of(row) + g.rows.height(row), scale);
        let gap_rect = pixel_rect(grid_x, grid.right(), gy, bottom, scale);
        if !ui.c.visible(gap_rect) {
            continue;
        }
        // The gap line at the theme's line strength (spec: ui/flstheme.md §3, PLGridContrast).
        ui.c.fill_rect(gap_rect, t.pl_line(t.grid_gap));
    }
    super::drag_preview::paint_playlist_track_row_highlight(ui, s, &g, grid);
    // Time selection (§7).
    if let Some((a, b)) = s.playlist.range {
        let (x0, x1) = (g.x_of(a as f32), g.x_of(b as f32));
        ui.c.fill_rect(
            pixel_rect(x0, x1, grid.y, grid.bottom(), scale),
            ui.t.tx(0xffffff).with_alpha(18),
        );
        ui.c.fill_rect(
            pixel_line(x0, grid.y, grid.bottom(), scale),
            t.playhead.with_alpha(90),
        );
        ui.c.fill_rect(
            pixel_line(x1, grid.y, grid.bottom(), scale),
            t.playhead.with_alpha(90),
        );
    }
    // Clips reaching the painted part of the grid (a scrolled-in strip is a small part, see `App::playlist_scrolled`);
    // a clip draws inside its own rect.
    let gliding = s.motion.borrow().clips_gliding();
    let mut visible_clips = Vec::new();
    let candidates = if gliding {
        (0..clips.len()).collect()
    } else {
        // Include the 3px minimum clip width and 2px outline. Exact geometry
        // below filters the conservative tick bounds.
        let from = ((f64::from(g.scroll_x) - 5.01) / f64::from(g.ppt))
            .floor()
            .max(0.0) as u32;
        let to = ((f64::from(g.scroll_x + grid.w) + 2.01) / f64::from(g.ppt)).ceil() as u32;
        let mut candidates = s.playlist.render_index.borrow().candidates(clips, from, to);
        // A moved clip may enter the view from outside the committed range.
        if !s.playlist.move_preview.is_empty() {
            candidates.extend(
                s.playlist
                    .move_preview
                    .keys()
                    .copied()
                    .filter(|&i| i < clips.len()),
            );
            candidates.sort_unstable();
            candidates.dedup();
        }
        candidates
    };
    for i in candidates {
        let c = pl::display_clip(s, i, &clips[i]);
        if !gliding
            && (!visible_tracks.is_some_and(|(first, last)| (first..=last).contains(&c.track))
                || !clip_intersects_grid_x(&g, c))
        {
            continue;
        }
        visible_clips.push(VisibleClip {
            index: i,
            clip: c,
            rect: g.clip_rect(c),
        });
    }
    let count = clips.len();
    let selected = (s.playlist.sel.len() >= 16)
        .then(|| s.playlist.sel.iter().copied().collect::<HashSet<_>>());
    for VisibleClip {
        index: i,
        clip: c,
        rect: clip_rect,
    } in &visible_clips
    {
        let glide = if gliding {
            s.motion.borrow_mut().clip_glide(pl::glide_key(*i, count))
        } else {
            None
        };
        if let Some(at) = glide {
            clip_gliding(ui, s, &g, *i, c, at, &selected);
        } else {
            if ui.c.visible(clip_rect.outset(2.0)) {
                clip_paint(ui, s, &g, *i, c, *clip_rect, &selected);
            }
        }
    }
    stack_edges(ui, &g, grid, &visible_clips);
    if let Some(preview) = &f.external_drop_preview {
        external_drop_preview(ui, s, &g, grid, preview);
    }
    ripples(ui, s, &g);
    // Performance mode: the part of the zone the MIDI channel's notes reach (spec: ui/performance-mode.md §3).
    if let Some((tr, n, a, b)) = crate::perform_ui::grid_area(s) {
        let (y0, y1) = (g.y_of(tr), g.y_of(tr + n));
        ui.c.stroke_rrect(
            Rect::span(g.x_of(a as f32), g.x_of(b as f32), y0, y1),
            0.0,
            1.0,
            t.playhead.with_alpha(140),
        );
    }
    // Performance mode: a launched clip's zone clip is outlined and filled as far as its pass has played (spec:
    // ui/performance-mode.md §3).
    if f.playing && f.song && s.playlist.perf_clip_progress {
        for (i, k) in crate::perform_ui::progress(s, f.tick.max(0.0) as u32) {
            let r = g.clip_rect(&pl::clips(&s.session)[i]);
            ui.c.fill_rect(Rect::new(r.x, r.y, r.w * k, r.h), t.playhead.with_alpha(60));
            ui.c.stroke_rrect(r, 0.0, 1.0, t.playhead);
        }
    }
    // Overlays.
    match s.playlist.overlay {
        Some(Overlay::Marquee(selection)) => {
            let m = g.selection_rect(selection);
            ui.c.fill_rect(m, Color::rgb(0xff5050).with_alpha(30));
            ui.c.stroke_rrect(m, 0.0, 1.0, Color::rgb(0xff6060));
        }
        Some(Overlay::ZoomBox(m)) => {
            ui.c.fill_rect(m, ui.t.tx(0xffffff).with_alpha(20));
            ui.c.stroke_rrect(m, 0.0, 1.0, ui.t.tx(0xd0d8dc));
        }
        Some(Overlay::Slice { tick, t0, t1 }) => {
            let x = g.x_of(tick as f32);
            let (y0, y1) = (
                g.y_of(t0.min(t1)),
                g.y_of(t0.max(t1)) + g.rows.height(t0.max(t1)) - 3.0,
            );
            ui.c.fill_rect(Rect::new(x - 0.5, y0, 1.5, y1 - y0), Color::rgb(0xff7a5a));
        }
        None => {}
    }
    // Playhead. Keep the stopped song position visible in both PAT and SONG modes. While a song is playing, the
    // transport tick takes over from the stored position.
    let playing_song = f.playing && f.song;
    let tick = if playing_song {
        f.tick
    } else {
        f64::from(s.session.song_pos)
    };
    let x = g.x_of(tick as f32);
    ui::kit::playhead::draw_line(
        ui.c,
        t,
        x,
        grid.y,
        grid.bottom(),
        playing_song,
        ui::kit::playhead::phase(tick),
    );
    if let Some(clip) = f.clip_gain_drag
        && let Some(c) = pl::clips(&s.session).get(clip)
    {
        let label = format!("{} dB", crate::clip_handles::text(c, pl::Handle::Gain));
        let font = Font::new(12);
        let body = g.body(c);
        let visible = body.intersect(&grid);
        if visible.w > 0.0 && visible.h > 0.0 {
            let r = pl::gain_tooltip_rect(ui.mouse, grid);
            ui.c.fill_rect(r, ui.t.s(0x20272b));
            ui.c.text_clip(
                font,
                r.x + 6.0,
                r.y + 3.0,
                (r.w - 12.0).max(0.0),
                ui.t.tx(0xffffff),
                &label,
            );
        }
    }
    ui.c.pop_clip();

    // Track headers (§6, §6a).
    let heads = Rect::new(head_x, grid_y, head_w, grid.h);
    debug_assert!({
        let p = scroll_parts(s, grid);
        p.ruler == ruler
            && p.heads == heads
            && p.lane == has_markers.then(|| Rect::new(grid_x, lane_y, grid_w, MARKER_H))
    });
    ui.part(Seg::PlHeaders, heads, |ui| {
        ui.c.push_clip(heads);
        for &row in &visible {
            let (level, peak) = s.playlist.activity.get(usize::from(row));
            header(
                ui,
                s,
                &g,
                row,
                heads,
                audio_tracks.contains(&row),
                level,
                peak,
            );
        }
        // Performance track progress (spec: ui/performance-mode.md §3): a bar along the bottom of a launched track's header.
        if f.playing && f.song && s.playlist.perf_track_progress {
            for (row, k) in crate::perform_ui::track_progress(s, f.tick.max(0.0) as u32) {
                if visible.contains(&row) {
                    let y = g.y_of(row) + g.rows.height(row) - 6.0;
                    ui.c.fill_rect(
                        Rect::new(head_x + 2.0, y, (head_w - 4.0) * k, 3.0),
                        ui.t.playhead,
                    );
                }
            }
        }
        ui.c.pop_clip();
    });
    resize_zones(ui, s, Win::Playlist, outer);
}

/// External OS file and Browser sample drop preview delegates to `drag_preview::paint_playlist_sample_preview`.
fn external_drop_preview(
    ui: &mut Ui,
    s: &State,
    g: &PGeom,
    grid: Rect,
    preview: &crate::file_drop::Preview,
) {
    super::drag_preview::paint_playlist_sample_preview(ui, s, g, grid, preview);
}

mod geometry;
mod picker;
mod miniature;
mod ruler;
mod clips;
mod headers;
mod overlays;

use self::geometry::*;
pub use self::geometry::{overview_rect, ruler_rect, grid_of, picker_rect, ScrollParts, scroll_parts};
use self::picker::*;
pub use self::picker::{active_picker_sources, pick_items};
use self::ruler::*;
pub use self::ruler::marker_label;
use self::clips::*;
#[cfg(test)]
use crate::views::activity_meter::paint_activity;
use self::headers::*;
pub use self::overlays::{paint_overlays, MenuFx, menu_panel, menu_highlight};

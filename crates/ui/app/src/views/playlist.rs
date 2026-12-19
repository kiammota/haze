// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Playlist window: tools, picker, track headers, ruler, markers, clips, overlays and popup menus.
// spec: ui/main-window.md §5–6; ui/playlist.md

use std::collections::HashSet;

use model::{AutoMode, Clip, ClipSource, TimeMarker};
use ui::kit::lemon as lk;
use theme::waves::Waves;
use ui::{Color, Font, Rect};

use super::{resize_zones, rgb, window_body, FrameInfo};
use crate::app::{Action, Seg, State, Ui, Win};
use crate::icons::{self, Icon};
use crate::playlist::{self as pl, Mark, Overlay, PGeom, PickKind, PlTool, MARKER_H, TITLE_H, TRACKS};

/// Default pixels per bar (the zoom is `State::playlist_bar_w`).
pub const BAR_W: f32 = 60.0;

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
    if !lk::on(t) {
        return Color::rgb(v);
    }
    use theme::design::lemon as brand;
    match v {
        CLIP_BORDER => Color::rgb(0x1e1e1e),
        TITLE_TOP | TITLE_BOTTOM => Color::rgb(0x5c5c5c),
        TITLE_TEXT => Color::rgb(0xf2f2f2),
        SEL_TITLE => t.brand_sel(brand::MAIN),
        SEL_TEXT => t.brand_sel(brand::COLORED_DARK),
        SEL_BODY => Color::rgb(0x2e2810),
        MUTED_TITLE => Color::rgb(0x2b2b2b),
        MUTED_TEXT => Color::rgb(0x767676),
        DEFAULT_BODY => Color::rgb(0x1c1c1c),
        NOTE => Color::rgb(0xd6d6d6),
        WAVE => Color::rgb(0xe6e6e6),
        CURVE => t.brand_lit(brand::HIGHLIGHT),
        _ => t.s(v),
    }
}

fn apply_track_opacity(color: Color, opacity: u8) -> Color {
    color.with_alpha((u16::from(color.a) * u16::from(opacity.min(100)) / 100) as u8)
}

/// Playlist layout dimensions: picker, track headers, and title-bar toolbar.
const PICK_W: f32 = 160.0;
const HEAD_X_OFF: f32 = PICK_W + 2.0;
const HEAD_W: f32 = 122.0;
const HEAD_GAP: f32 = 0.0;
const TITLE_TOOLS_W: f32 = 290.0;
const TOOL_ICONS: [Icon; 9] = [
    Icon::Pencil,
    Icon::Brush,
    Icon::Delete,
    Icon::Mute,
    Icon::Slip,
    Icon::Slice,
    Icon::Select,
    Icon::Zoom,
    Icon::Speaker,
];
/// Picker item pitch (§1): the measured 30 px rows; taller items show a title strip of this height over their
/// preview.
const PICK_ROW: f32 = pl::PICK_ROW;
const PICK_TITLE: f32 = 26.0;

pub fn paint(ui: &mut Ui, s: &State, r: Rect, f: &FrameInfo) {
    let t = ui.t;
    window_body(ui, r);
    let outer = r;
    let arr = pl::arrangement_name(&s.session);
    let title = format!("Arranger - {arr}  \u{203a}  {}  \u{203a}", pl::source_name(&s.session, pl::source(s)));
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
        if ui.hit(hit, Action::PlArrangement, "Arrangements (switch, add, clone, rename, delete)") {
            let bg = ui.t.window_title;
            ui.c.fill_rect(Rect::new(x0 - 1.0, r.y + 1.0, w + arrow_w * 0.7, 20.0), bg);
            let hot = ui.t.h(0xf7a94c);
            ui.c.text(f, x0, r.y + 1.0, hot, &arr);
            let ax = x0 + w + arrow_w * 0.35;
            ui.c.fill_polygon(&[(ax - 4.0, r.y + 9.0), (ax + 4.0, r.y + 9.0), (ax, r.y + 14.0)], hot);
        }
        ui.c.pop_clip();
    }

    paint_toolbar(ui, s, r);
    if r.h < 2.0 * crate::app::TITLE_H {
        return; // collapsed to the title bar
    }

    // A part of its own: a repaint of the grid alone (a scroll) skips it.
    let pick = Rect::new(r.x, client.y, PICK_W, client.h);
    ui.part(Seg::PlPicker, pick, |ui| picker(ui, s, pick));

    // Track-header strip aligned flush with the track-header column.
    let head_x = r.x + HEAD_X_OFF;
    let head_w = HEAD_W;
    paint_header_strip(ui, s, Rect::new(head_x, client.y + 1.0, head_w, 38.0));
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

    // Overview (horizontal scroll bar with a miniature of the clips) + ruler. The song extends 16 bars past
    // its last clip, at least 100 bars; 500 tracks.
    let clips = pl::clips(&s.session);
    let automation: HashSet<u16> = s.session.project.channels.iter()
        .filter(|c| c.kind == model::ChannelKind::Automation).map(|c| c.index).collect();
    let audio_tracks: HashSet<u16> = clips.iter().enumerate()
        .map(|(i, c)| pl::display_clip(s, i, c))
        .filter(|c| matches!(c.source, model::ClipSource::Channel(ch) if !automation.contains(&ch)))
        .map(|c| c.track).collect();
    let last = clips.iter().enumerate().map(|(i, c)| pl::display_clip(s, i, c).end() as f32 / proj_bar).fold(0.0, f32::max);
    let bars = pl::scroll_extent(last, sx, grid_w, bar_w * proj_bar / bar_t) * proj_bar / bar_t;
    let (_, vbar) = bar_sizes();
    // Use the shared geometry helper so painting and hit-testing use identical coordinates.
    // Recomputing this from `client.y + 1.0` can differ by one f32 ULP from `grid.y - 41.0`.
    let over = overview_rect(s, grid);
    super::scrollbar(ui, over, false, sx, grid_w, bars * bar_w, crate::app::Scroll::PlaylistX);
    // High visibility: two lighter edges at the top and bottom of the track, around the thumb (spec:
    // ui/settings-choices.md "Display: PPI ruler, Force refreshes, Thick lines, High visibility").
    if crate::high_visibility::on() && over.h >= 6.0 {
        for (i, hex) in crate::high_visibility::PLAYLIST_EDGES.into_iter().enumerate() {
            let k = i as f32;
            ui.c.fill_rect(Rect::new(over.x, over.y + k, over.w, 1.0), t.s(hex));
            ui.c.fill_rect(Rect::new(over.x, over.bottom() - 1.0 - k, over.w, 1.0), t.s(hex));
        }
    }
    overview(ui, s, over, bars * bar_t);
    let ruler = ruler_rect(s, grid);
    ruler_paint(ui, s, &g, ruler, f);
    ui.c.fill_rect(Rect::new(grid_x + grid_w + 4.0, client.y + 1.0, vbar, client.h), t.scrollbar);
    let vtrack = Rect::new(grid_x + grid_w + 4.0, grid_y, vbar, (r.bottom() - grid_y).max(0.0));
    super::scrollbar(ui, vtrack, true, sy, vtrack.h, g.rows.total(), crate::app::Scroll::PlaylistY);
    if has_markers {
        markers_paint(ui, s, &g, Rect::new(grid_x, lane_y, grid_w, MARKER_H));
    }

    // Grid background and lines; rows follow the track layout (collapsed groups' members are strips, §6a).
    ui.hit(grid, Action::PlaylistArea, "Arranger");
    let mut visible = Vec::with_capacity(((grid.h / pl::STRIP_H).ceil() as usize).min(usize::from(TRACKS)));
    let mut row = g.track_at(grid.y);
    while row < TRACKS && g.y_of(row) < grid.bottom() {
        visible.push(row);
        row += 1;
    }
    let gap_of = |row: u16| if g.rows.strip(row) { 1.0 } else { 3.0 };
    ui.c.push_clip(grid);
    // Rows and the gaps under them (painted after the grid lines) tile the grid; past the last track it is a gap (the
    // frame skips the grid: `set_cover`).
    let end = visible.last().map_or(grid.y, |&r| g.y_of(r) + g.rows.height(r));
    if end < grid.bottom() {
        ui.c.fill_rect(Rect::new(grid_x, end, grid_w, grid.bottom() - end), t.grid_gap);
    }
    for &row in &visible {
        let (y, h) = (g.y_of(row), g.rows.height(row));
        let c = if pl::track_on(&s.session, row) { t.grid } else { t.grid.mix(t.grid_gap, 0.5) };
        let c = if g.rows.strip(row) { c.mix(t.grid_gap, 0.5) } else { c };
        ui.c.fill_rect(Rect::new(grid_x, y, grid_w, h - gap_of(row)), c);
        // Under the gap line, which a theme's line strength may make see-through.
        ui.c.fill_rect(Rect::new(grid_x, y + h - gap_of(row), grid_w, gap_of(row)), t.grid);
    }
    let start = pl::start_marker(&s.session);
    if let Some(p) = start {
        let x = g.x_of(p as f32).clamp(grid_x, grid.right());
        ui.c.fill_rect(Rect::span(grid_x, x, grid.y, grid.bottom()), t.s(0x000000).with_alpha(70));
    }
    let bars = pl::Bars::new(&s.session);
    grid_lines(ui, s, &g, &bars, start_bar(&bars, start));
    for &row in &visible {
        let (y, h) = (g.y_of(row), g.rows.height(row));
        let gap = gap_of(row);
        let gy = (y + h - gap).round();
        // The gap line at the theme's line strength (spec: ui/flstheme.md §3, PLGridContrast).
        ui.c.fill_rect(Rect::new(grid_x, gy, grid_w, gap.round().max(1.0)), t.pl_line(t.grid_gap));
    }
    // Time selection (§7).
    if let Some((a, b)) = s.playlist.range {
        let (x0, x1) = (g.x_of(a as f32), g.x_of(b as f32));
        ui.c.fill_rect(Rect::span(x0, x1, grid.y, grid.bottom()), ui.t.tx(0xffffff).with_alpha(18));
        ui.c.fill_rect(Rect::new(x0, grid.y, 1.0, grid.h), t.playhead.with_alpha(90));
        ui.c.fill_rect(Rect::new(x1, grid.y, 1.0, grid.h), t.playhead.with_alpha(90));
    }
    // Clips reaching the painted part of the grid (a scrolled-in strip is a small part, see `App::playlist_scrolled`);
    // a clip draws inside its own rect.
    let gliding = s.motion.borrow().clips_gliding();
    let count = clips.len();
    let visible_tracks = visible.first().zip(visible.last()).map(|(&first, &last)| (first, last));
    let selected = (s.playlist.sel.len() >= 16).then(|| s.playlist.sel.iter().copied().collect::<HashSet<_>>());
    for (i, c) in clips.iter().enumerate() {
        let c = pl::display_clip(s, i, c);
        if !gliding && !visible_tracks.is_some_and(|(first, last)| (first..=last).contains(&c.track)) {
            continue;
        }
        let glide = if gliding { s.motion.borrow_mut().clip_glide(pl::glide_key(i, count)) } else { None };
        if let Some(at) = glide {
            clip_gliding(ui, s, &g, i, c, at, &selected);
        } else {
            let clip_rect = g.clip_rect(c);
            if ui.c.visible(clip_rect.outset(2.0)) {
                clip_paint(ui, s, &g, i, c, clip_rect, &selected);
            }
        }
    }
    stack_edges(ui, s, &g, grid);
    if let Some(preview) = &f.external_drop_preview {
        external_drop_preview(ui, &g, grid, preview);
    }
    ripples(ui, s, &g);
    // Performance mode: the part of the zone the MIDI channel's notes reach (spec: ui/performance-mode.md §3).
    if let Some((tr, n, a, b)) = crate::perform_ui::grid_area(s) {
        let (y0, y1) = (g.y_of(tr), g.y_of(tr + n));
        ui.c.stroke_rrect(Rect::span(g.x_of(a as f32), g.x_of(b as f32), y0, y1), 0.0, 1.0, t.playhead.with_alpha(140));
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
        Some(Overlay::Marquee(m)) => {
            ui.c.fill_rect(m, Color::rgb(0xff5050).with_alpha(30));
            ui.c.stroke_rrect(m, 0.0, 1.0, Color::rgb(0xff6060));
        }
        Some(Overlay::ZoomBox(m)) => {
            ui.c.fill_rect(m, ui.t.tx(0xffffff).with_alpha(20));
            ui.c.stroke_rrect(m, 0.0, 1.0, ui.t.tx(0xd0d8dc));
        }
        Some(Overlay::Slice { tick, t0, t1 }) => {
            let x = g.x_of(tick as f32);
            let (y0, y1) = (g.y_of(t0.min(t1)), g.y_of(t0.max(t1)) + g.rows.height(t0.max(t1)) - 3.0);
            ui.c.fill_rect(Rect::new(x - 0.5, y0, 1.5, y1 - y0), Color::rgb(0xff7a5a));
        }
        None => {}
    }
    // Playhead. Keep the stopped song position visible in both PAT and SONG modes. While a song is playing, the
    // transport tick takes over from the stored position.
    let tick = if f.playing && f.song { f.tick as f32 } else { s.session.song_pos as f32 };
    let x = g.x_of(tick);
    ui.c.fill_rect(Rect::new(x, grid.y, 1.5, grid.h), t.playhead);
    if let Some(clip) = f.clip_gain_drag {
        if let Some(c) = pl::clips(&s.session).get(clip) {
            let label = format!("{} dB", crate::clip_handles::text(c, pl::Handle::Gain));
            let font = Font::new(12);
            let width = ui.c.text_width(font, &label) + 12.0;
            let body = g.body(c);
            let visible = body.intersect(&grid);
            if visible.w > 0.0 && visible.h > 0.0 {
                let x = (pl::gain_handle_x(body, grid) - width / 2.0).clamp(grid.x, (grid.right() - width).max(grid.x));
                let y = (visible.cy() - 10.0).max(grid.y);
                ui.c.fill_rect(Rect::new(x, y, width, 20.0), ui.t.s(0x20272b));
                ui.c.text(font, x + 6.0, y + 3.0, ui.t.tx(0xffffff), &label);
            }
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
    ui.c.push_clip(heads);
    for &row in &visible {
        let level = s.playlist.lights.get(usize::from(row)).copied().unwrap_or(0.0);
        header(ui, s, &g, row, heads, audio_tracks.contains(&row), level);
    }
    // Performance track progress (spec: ui/performance-mode.md §3): a bar along the bottom of a launched track's header.
    if f.playing && f.song && s.playlist.perf_track_progress {
        for (row, k) in crate::perform_ui::track_progress(s, f.tick.max(0.0) as u32) {
            if visible.contains(&row) {
                let y = g.y_of(row) + g.rows.height(row) - 6.0;
                ui.c.fill_rect(Rect::new(head_x + 2.0, y, (head_w - 4.0) * k, 3.0), ui.t.playhead);
            }
        }
    }
    ui.c.pop_clip();
    resize_zones(ui, s, Win::Playlist, outer);
}

/// External OS file drop preview delegates directly to the unified playlist drop preview used by Browser drags.
fn external_drop_preview(ui: &mut Ui, g: &PGeom, grid: Rect, preview: &crate::file_drop::Preview) {
    if let Some(r) = crate::browser::playlist_drop_rect_geom(g, grid, preview.track, preview.tick, None) {
        crate::views::browser::paint_playlist_drop_preview(ui, r, 1.0);
    }
}

/// The overview bar above `grid` (a miniature of the clips that is also the horizontal scroll bar, §1).
pub fn overview_rect(s: &State, grid: Rect) -> Rect {
    let lane_y = grid.y - if pl::markers(&s.session).is_empty() { 0.0 } else { MARKER_H };
    Rect::new(grid.x, lane_y - 41.0, grid.w, bar_sizes().0)
}

/// The time ruler above `grid`, 3 px under the overview bar: 17 px tall, taller by what thin scroll bars free.
pub fn ruler_rect(s: &State, grid: Rect) -> Rect {
    let o = overview_rect(s, grid);
    Rect::new(grid.x, o.bottom() + 3.0, grid.w, 17.0 + 18.0 - o.h)
}

/// Thickness of the overview bar (the horizontal scroll bar) and of the vertical scroll bar: 18 px, or 9 and 10 px
/// with "Small scrollbars in editors" (FL measured 17 → 9 and about 19 → 10 px; spec: ui/settings-choices.md
/// "Miscellaneous").
fn bar_sizes() -> (f32, f32) {
    if super::small_scrollbars() { (9.0, 10.0) } else { (18.0, 18.0) }
}

/// The grid the playlist would paint now: None while it is collapsed to its title bar.
pub fn grid_of(s: &State) -> Option<Rect> {
    let (fr, fc) = super::frame_rects(s, Win::Playlist, s.win_rect(Win::Playlist));
    (fr.h >= 2.0 * crate::app::TITLE_H).then(|| grid_rect(s, fr, fc))
}

/// The parts of a playlist painted with its grid at `grid` that follow the view (`App::playlist_scrolled`): the
/// grid, the ruler and marker lane above it (sideways), the track headers (up and down); and the scroll bars.
pub struct ScrollParts {
    pub grid: Rect,
    pub ruler: Rect,
    pub lane: Option<Rect>,
    pub heads: Rect,
    pub overview: Rect,
    /// The vertical scroll bar's column.
    pub vbar: Rect,
}

pub fn scroll_parts(s: &State, grid: Rect) -> ScrollParts {
    let overview = overview_rect(s, grid);
    ScrollParts {
        grid,
        ruler: ruler_rect(s, grid),
        lane: (!pl::markers(&s.session).is_empty()).then(|| Rect::new(grid.x, overview.y + 41.0, grid.w, MARKER_H)),
        heads: Rect::new(grid.x - HEAD_W - HEAD_GAP, grid.y, HEAD_W, grid.h),
        vbar: Rect::new(grid.right(), overview.y, 4.0 + bar_sizes().1, grid.bottom() - overview.y),
        overview,
    }
}

/// The arrangement grid in a window laid out at `r` with client rect `client` (see `super::frame_rects`).
fn grid_rect(s: &State, r: Rect, client: Rect) -> Rect {
    let grid_x = r.x + HEAD_X_OFF + HEAD_W + HEAD_GAP;
    let grid_w = (r.right() - grid_x - 4.0 - bar_sizes().1).max(1.0);
    let grid_y = client.y + 42.0 + if pl::markers(&s.session).is_empty() { 0.0 } else { MARKER_H };
    Rect::new(grid_x, grid_y, grid_w, (r.bottom() - grid_y).max(0.0))
}

/// The icon of a kind of clip source: its picker tab's, also drawn on the left of its picker items and clip titles
/// (Haze, ui/playlist.md §1).
fn kind_icon(kind: PickKind) -> Icon {
    match kind {
        PickKind::Pattern => Icon::PianoRoll,
        PickKind::Audio => Icon::Wave,
        PickKind::Automation => Icon::Slide,
    }
}

/// The icon of clip source `src` (of kind `kind`): its channel's Change icon... choice, else its kind's.
fn source_icon(s: &State, src: ClipSource, kind: PickKind) -> Icon {
    let row = match src {
        ClipSource::Channel(ch) => s.session.project.channels.iter().position(|c| c.index == ch),
        ClipSource::Pattern(_) => None,
    };
    row.and_then(|r| pl::window_icon(&s.session.project, r)).unwrap_or_else(|| kind_icon(kind))
}

/// Picker panel: kind tabs, then the list of clip sources of that kind (§1).
fn picker(ui: &mut Ui, s: &State, p: Rect) {
    let t = ui.t;
    ui.c.fill_rect(p, t.picker);
    let tab_bar = Rect::new(p.x, p.y + 1.0, p.w - 6.0, 38.0);
    ui.c.fill_rect(Rect::new(tab_bar.x, tab_bar.bottom() - 1.0, tab_bar.w, 1.0), t.grid_gap.with_alpha(160));
    let tab_w = (tab_bar.w / 3.0).floor();
    for (i, (kind, hint)) in
        [(PickKind::Pattern, "Patterns"), (PickKind::Audio, "Audio clips"), (PickKind::Automation, "Automation clips")]
            .into_iter()
            .enumerate()
    {
        let icon = kind_icon(kind);
        let b = Rect::new(tab_bar.x + tab_w * i as f32 + 4.0, tab_bar.y + 5.0, tab_w - 8.0, 28.0);
        let hov = ui.hit(b, Action::PlPickTab(kind), hint);
        let on = s.playlist.picker == kind;
        if on {
            ui.c.fill_rrect(b, 3.0, t.button_hi.with_alpha(120));
            ui.c.fill_rect(Rect::new(b.x + 6.0, tab_bar.bottom() - 2.0, b.w - 12.0, 2.0), t.glyph);
        } else if hov {
            ui.c.fill_rrect(b, 3.0, t.button_hi.with_alpha(70));
        }
        icons::draw(
            ui.c,
            icon,
            Rect::new(b.cx() - 9.0, b.cy() - 9.0, 18.0, 18.0),
            if on {
                t.glyph
            } else if hov {
                t.text
            } else {
                t.text_faint
            },
        );
    }
    let items: Vec<ClipSource> = pick_items(s);
    let cur = pl::source(s);
    // spec: ui/playlist.md §1a (picker panel, measured from FL): framed list + 15 px scroll bar, 19 px footer with "+".
    let bottom = p.bottom() - FOOT_H;
    let bx = Rect::span(p.x, p.right() - 6.0, p.y + 42.0, bottom);
    if bx.h < 8.0 {
        return;
    }
    ui.c.fill_rect(bx, ui.t.s(0x131718));
    let list = Rect::span(bx.x + 1.0, bx.right() - 16.0, bx.y + 1.0, bx.bottom() - 1.0);
    ui.c.fill_rect(list, ui.t.s(0x202527));
    ui.hit(list, Action::PlPickList, "");
    // Each list keeps its own item size (a right-drag on the scroll bar, spec: ui/scroll-bars.md §3).
    let pitch = s.playlist.pick_row();
    let total = items.len() as f32 * pitch + 4.0;
    let scroll = s.playlist.pick_scroll.min((total - list.h).max(0.0)).max(0.0);
    ui.c.push_clip(list);
    let mut y = list.y + 3.0 - scroll;
    for src in items {
        if y > list.bottom() {
            break;
        }
        if y + pitch < list.y {
            y += pitch;
            continue;
        }
        let row = Rect::new(list.x + 2.0, y, list.w - 4.0, pitch - 1.0);
        // A taller item: the name in a title strip, its contents previewed under it (FL's resized picker).
        let tall = pitch > PICK_ROW;
        let title = if tall { Rect::new(row.x, row.y, row.w, PICK_TITLE) } else { row };
        let body = if tall {
            Rect::span(row.x + 3.0, row.right() - 3.0, title.bottom(), row.bottom() - 3.0)
        } else {
            row.inset(3.0)
        };
        let hov = ui.hit_in(list, row, Action::PlPick(src), "Select clip source (right-click for its menu)");
        let filled = pick_used(s, src);
        let k = if hov { 0.05 } else { 0.0 };
        let lemon = super::lemon(ui);
        // The source's colour, as its clips' titles take it (§2): an audio or automation clip's channel colour, a
        // pattern's own colour when it has one; an unused source a darker shade of it.
        let tint = match src {
            ClipSource::Pattern(_) => pl::source_color(&s.session, src),
            ClipSource::Channel(_) => pl::clip_tint(&s.session, src),
        }
        .map(rgb);
        let (edge, face) = match tint {
            Some(c) if filled => (offset(c, -42), offset(c, -17)),
            Some(c) => (offset(c, -70), offset(c, -55)),
            None if filled => (ui.t.s(0x2f3539), ui.t.s(0x464e53)),
            None => (ui.t.s(0x2a2d2e), ui.t.s(0x2a2d2e)),
        };
        let face = face.shade(k);
        if filled && lemon {
            lk::outlined(ui.c, row, lk::r_btn(ui.t), edge, face);
            preview(ui, s, src, body, tall, face);
        } else if filled {
            // Used source: a button with a faint preview of its contents (pl_asher.png).
            ui.c.fill_rect(row, edge);
            ui.c.fill_rect(row.inset(1.0), face);
            preview(ui, s, src, body, tall, face);
        } else if lemon {
            ui.c.fill_rrect(row, lk::r_btn(ui.t), face);
        } else if tint.is_some() {
            ui.c.fill_rect(row, edge);
            ui.c.fill_rect(row.inset(1.0), face);
        } else {
            // Empty pattern: dark face (owner's FL screenshot).
            ui.c.fill_rect_gradient(row, ui.t.s(0x2a2d2e).shade(k), ui.t.s(0x232627).shade(k), 0.0);
        }
        if src == cur && !filled {
            ui.c.stroke_rrect(row.inset(0.5), if lemon { lk::r_btn(ui.t) } else { 0.0 }, 1.0, ui.t.a(0xa8e44a));
        }
        let ic = Color::rgb(if filled { TITLE_TEXT } else { 0xa6aaab });
        icons::draw(
            ui.c,
            source_icon(s, src, pl::source_kind(&s.session, src)),
            Rect::new(row.x + 4.0, title.cy() - 6.0, 12.0, 12.0),
            ic,
        );
        let nf = Font::new(14);
        let ty = title.cy() - ui.c.cap_mid(nf);
        ui.c.text_clip(nf, row.x + 20.0, ty, row.w - 23.0, ic, &pl::source_name(&s.session, src));
        if src == cur {
            let ax = list.x - 1.0;
            let mark = if lemon { ui.t.accent } else { Color::rgb(0xe64363) };
            ui.c.fill_polygon(&[(ax, row.cy() - 5.0), (ax + 6.0, row.cy()), (ax, row.cy() + 5.0)], mark);
        }
        y += pitch;
    }
    ui.c.pop_clip();
    let track = Rect::span(list.right(), bx.right() - 1.0, list.y, list.bottom());
    ui.c.fill_rect(Rect::new(track.x, track.y, 1.0, track.h), ui.t.s(0x131718));
    let tr = Rect::span(track.x + 1.0, track.right(), track.y, track.bottom());
    if super::lemon(ui) {
        // The Lemon design's scroll bar, as the other views' (spec: ui/lemon-design.md).
        super::scrollbar(ui, tr, true, scroll, list.h, total, crate::app::Scroll::PlPick);
    } else {
        classic_pick_bar(ui, tr, scroll, list.h, total);
    }
    // Footer "+": new pattern (find first empty).
    let foot = Rect::new(p.x, bottom, bx.w, FOOT_H);
    let hov = ui.hit(foot, Action::PlPickAdd, "New pattern (find first empty)");
    let pc = if hov { ui.t.tx(0xa0a4a6) } else { ui.t.s(0x545657) };
    let (cx, cy) = ((list.x + list.right()) / 2.0, foot.y + FOOT_H / 2.0);
    ui.c.fill_rect(Rect::new(cx - 3.5, cy - 0.5, 8.0, 2.0), pc);
    ui.c.fill_rect(Rect::new(cx - 0.5, cy - 3.5, 2.0, 8.0), pc);
}

/// The picker's scroll bar in the Classic design (§1a, measured from FL): bordered dithered track, raised thumb with
/// a dark grip.
fn classic_pick_bar(ui: &mut Ui, tr: Rect, scroll: f32, view: f32, total: f32) {
    ui.c.fill_rect(tr, ui.t.s(0x212426));
    let mut yy = tr.y;
    while yy < tr.bottom() {
        ui.c.fill_rect(Rect::new(tr.x, yy, tr.w, 1.0), ui.t.s(0x23272a));
        yy += 2.0;
    }
    let max = (total - view).max(0.0);
    let thumb = if max > 0.0 { (view / total * tr.h).max(14.0) } else { 14.0 };
    let off = if max > 0.0 { scroll / max * (tr.h - thumb) } else { 0.0 };
    let hov = ui.hit(tr, Action::Scrollbar(crate::app::Scroll::PlPick), super::PICK_BAR_HINT);
    let th = Rect::new(tr.x, tr.y + off, tr.w, thumb);
    ui.c.fill_rect(th, ui.t.s(0x36383a));
    // A light thumb under High visibility (`ui::kit::scroll_thumb`).
    let face = if crate::high_visibility::on() {
        ui::kit::scroll_thumb(ui.t, ui::kit::State::hover(hov), true)
    } else {
        ui.t.s(0x2c2e30).shade(if hov { 0.06 } else { 0.0 })
    };
    ui.c.fill_rect(th.inset(1.0), face);
    ui.c.fill_rect(Rect::new(th.cx() - 1.0, th.cy() - 2.5, 2.0, 5.0), ui.t.s(0x000000));
    ui.bars.push(crate::app::Bar { target: crate::app::Scroll::PlPick, track: tr, vertical: true, max, view, thumb });
}

const FOOT_H: f32 = 19.0;

/// Sources listed in the picker: used patterns only (scrolling the selector must not add rows).
pub fn pick_items(s: &State) -> Vec<ClipSource> {
    match s.playlist.picker {
        PickKind::Pattern => {
            let v = crate::patterns::listed(s);
            if v.is_empty() { vec![ClipSource::Pattern(1)] } else { v.into_iter().map(ClipSource::Pattern).collect() }
        }
        PickKind::Audio => s
            .session
            .project
            .channels
            .iter()
            .filter(|c| c.kind == model::ChannelKind::AudioClip)
            .map(|c| ClipSource::Channel(c.index))
            .collect(),
        PickKind::Automation => s.session.project.automations.iter().map(|a| ClipSource::Channel(a.channel)).collect(),
    }
}

fn pick_used(s: &State, src: ClipSource) -> bool {
    match src {
        ClipSource::Pattern(n) => s.session.project.pattern(n).is_some_and(|p| !p.notes.is_empty()),
        _ => true,
    }
}

/// Preview of a picker item's contents in `r`: a pattern's notes, faint behind the name of an item at the measured
/// size; a `tall` item (resized, spec: ui/scroll-bars.md §3) shows them, an audio clip's waveform or an automation
/// clip's curve under its title strip, as a clip's body shows them (§2). `face`: the item's colour.
fn preview(ui: &mut Ui, s: &State, src: ClipSource, r: Rect, tall: bool, face: Color) {
    if r.h < 4.0 {
        return;
    }
    let t = ui.t;
    match (pl::source_kind(&s.session, src), src) {
        (PickKind::Pattern, ClipSource::Pattern(n)) => {
            let Some(p) = s.session.project.pattern(n) else { return };
            let len = crate::piano::pattern_length(&s.session, n).max(1) as f32;
            let lo = p.notes.iter().map(|n| n.key).min().unwrap_or(0);
            let hi = p.notes.iter().map(|n| n.key).max().unwrap_or(0);
            let span = f32::from(hi - lo + 1).max(6.0);
            let c = if tall { cc(t, NOTE) } else { t.s(0x5a6268) };
            for note in &p.notes {
                let x = r.x + note.position as f32 / len * r.w;
                let w = (note.length.max(s.session.project.ppq as u32 / 4) as f32 / len * r.w).max(2.0);
                let y = r.bottom() - 2.0 - f32::from(note.key - lo + 1) / span * (r.h - 2.0);
                ui.c.fill_rect(Rect::new(x, y, w.min(r.right() - x).max(0.0), 2.0), c);
            }
        }
        (PickKind::Audio, ClipSource::Channel(ch)) if tall => {
            let Some(path) = s.session.project.channel(ch).and_then(|c| c.sample_path.clone()) else { return };
            let Some(w) = s.session.samples.wave(&s.session.settings, &path) else { return };
            if w.peaks.is_empty() {
                return;
            }
            // The whole sample: each pixel column spans its peaks' minimum to maximum.
            let wave = pl::clip_tint(&s.session, src).map(rgb).map_or(cc(t, WAVE), |c| offset(c, 80));
            let (mid, amp) = (r.cy(), r.h / 2.0 - 1.0);
            let n = r.w.floor().max(1.0) as usize;
            let (mut top, mut bottom) = (Vec::with_capacity(n), Vec::with_capacity(n));
            for i in 0..n {
                let a = (i * w.peaks.len() / n).min(w.peaks.len() - 1);
                let b = ((i + 1) * w.peaks.len() / n).max(a + 1).min(w.peaks.len());
                let (lo, hi) = w.range(a, b).expect("a waveform column has at least one peak");
                let x = r.x + i as f32 + 0.5;
                top.push((x, mid - hi.clamp(-1.0, 1.0) * amp - 0.35));
                bottom.push((x, mid - lo.clamp(-1.0, 1.0) * amp + 0.35));
            }
            top.extend(bottom.into_iter().rev());
            ui.c.fill_polygon(&top, wave);
        }
        (PickKind::Automation, ClipSource::Channel(ch)) if tall => {
            let Some(a) = s.session.project.automation(ch) else { return };
            // Over its points' span.
            let Some(end) = a.points.last().map(|p| p.beat).filter(|&b| b > 0.0) else { return };
            let pts: Vec<(f32, f32)> = (0..=(r.w / 2.0).ceil() as usize)
                .map(|k| {
                    let x = (r.x + 2.0 * k as f32).min(r.right());
                    let beat = f64::from((x - r.x) / r.w) * end;
                    (x, pl::value_y(r, a.value_at(beat).unwrap_or(0.0)))
                })
                .collect();
            let pts = with_points(pts, a, (r.x, r.right()), |b| r.x + (b / end) as f32 * r.w, |v| pl::value_y(r, v));
            let mut area = pts.clone();
            area.push((r.right(), r.bottom()));
            area.push((r.x, r.bottom()));
            ui.c.fill_polygon(&area, face.shade(0.07));
            ui.c.polyline(&pts, 1.5, cc(t, CURVE));
        }
        _ => {}
    }
}

/// Miniature of the arrangement inside the overview bar (§1).
fn overview(ui: &mut Ui, s: &State, over: Rect, total_ticks: f32) {
    if !ui.c.visible(over) {
        return;
    }
    let cs = pl::clips(&s.session);
    let k = over.w / total_ticks.max(1.0);
    if !cs.is_empty() {
        let top = cs.iter().map(|c| c.track).min().unwrap_or(0);
        let bottom = cs.iter().map(|c| c.track).max().unwrap_or(0);
        let span = f32::from(bottom - top + 1).max(1.0);
        let row_h = ((over.h - 6.0) / span).clamp(1.0, 3.0);
        let mut colors = std::collections::HashMap::new();
        for (i, c) in cs.iter().enumerate() {
            let c = pl::display_clip(s, i, c);
            let key = match c.source { model::ClipSource::Pattern(n) => (false, n), model::ClipSource::Channel(n) => (true, n) };
            let col = *colors.entry(key).or_insert_with(|| pl::source_color(&s.session, c.source).map(rgb).unwrap_or(ui.t.clip).shade(0.2));
            let y = over.y + 3.0 + f32::from(c.track - top) / span * (over.h - 6.0);
            ui.c.fill_rect(
                Rect::new(over.x + c.position as f32 * k, y, (c.length as f32 * k).max(1.0), row_h),
                col.with_alpha(170),
            );
        }
    }
    // A flag per time marker (§7a "Look"): a 5 x 5 px right triangle with its upright edge on the marker's place, in its
    // action's colour, the edge a darker shade.
    for m in pl::markers(&s.session) {
        let x = (over.x + m.position as f32 * k).round();
        let col = Color::rgb(match m.kind {
            TimeMarker::PLAIN | TimeMarker::LOOP | TimeMarker::SKIP => 0xffffa9,
            TimeMarker::MARKER_LOOP => 0xa9ffff,
            TimeMarker::PAUSE => 0xffa9ff,
            TimeMarker::START => 0xff0000,
            _ => 0xffffff,
        });
        let y = over.y + 1.0;
        ui.c.fill_polygon(&[(x, y), (x + 6.0, y), (x, y + 6.0)], col.shade(-0.4));
        ui.c.fill_polygon(&[(x, y), (x + 5.0, y), (x, y + 5.0)], col);
    }
}

/// The bar the Start marker is in (0 without one): bars count from it (§7a).
fn start_bar(bars: &pl::Bars, start: Option<u32>) -> i32 {
    start.map_or(0, |p| bars.index(p))
}

/// Bar numbers, time selection, song position (§7).
fn ruler_paint(ui: &mut Ui, s: &State, g: &PGeom, ruler: Rect, f: &FrameInfo) {
    let t = ui.t;
    ui.c.fill_rect(ruler, t.ruler);
    ui.hit(ruler, Action::PlRuler, "Song position (right-drag: time selection)");
    ui.c.push_clip(ruler);
    if let Some((a, b)) = s.playlist.range {
        ui.c.fill_rect(
            Rect::span(g.x_of(a as f32), g.x_of(b as f32), ruler.y, ruler.bottom()),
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
        let x = g.xs(f64::from(tick) * f64::from(g.bar_w) / f64::from(g.ppq * 4)).round();
        if n >= 0 {
            let major = n % (every * 4) == 0;
            let tick_h = if major { 7.0 } else { 4.0 };
            ui.c.fill_rect(
                Rect::new(x, ruler.bottom() - tick_h, 1.0, tick_h),
                t.ruler_text.with_alpha(if major { 150 } else { 90 }),
            );
            if bar_px >= 64.0 {
                let mut q = beat_ticks;
                while q < len {
                    let bx = g.xs(f64::from(tick + q) * f64::from(g.bar_w) / f64::from(g.ppq * 4)).round();
                    ui.c.fill_rect(Rect::new(bx, ruler.bottom() - 3.0, 1.0, 3.0), t.ruler_text.with_alpha(55));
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
        ui.c.text(super::fnt(size), x + 4.0, ruler.bottom() - 17.0 + (16.0 - size), ink, &format!("{}", n + 1));
    }
    ui.c.fill_rect(Rect::new(ruler.x, ruler.bottom() - 1.0, ruler.w, 1.0), t.grid_gap.with_alpha(180));
    // Song position: a flag ◤ on the playhead while playing the song, else on the start position (§7: its left edge
    // on the position, its top along the ruler's top).
    let tick = if f.playing && f.song { f.tick as f32 } else { s.session.song_pos as f32 };
    let x = g.x_of(tick);
    let (y0, k) = (ruler.y + 0.5, 9.0);
    ui.c.fill_polygon(&[(x - 0.5, y0 - 0.5), (x + k + 1.0, y0 - 0.5), (x - 0.5, y0 + k + 1.0)], t.s(0x0b1114));
    ui.c.fill_polygon(&[(x, y0), (x + k, y0), (x, y0 + k)], t.playhead);
    ui.c.pop_clip();
}

/// Label every n bars so numbers stay clean and never crowd at low zoom.
fn label_step(bar_w: f32) -> i32 {
    let mut every = 1;
    while bar_w * (every as f32) < 30.0 {
        every *= 2;
    }
    every
}

fn markers_paint(ui: &mut Ui, s: &State, g: &PGeom, lane: Rect) {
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
fn grid_lines(ui: &mut Ui, s: &State, g: &PGeom, bars: &pl::Bars, sb: i32) {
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
    let beat = t.pl_line(t.grid_gap.mix(t.grid, 0.15));
    let bar_line = t.pl_line(t.grid_bar);
    let unit_t = pl::grid_ticks(g.ppq, bar_w);
    let half_beat = (g.ppq / 2).max(1);
    let unit = unit_t as f32 * g.ppt;
    let ref_t = g.ppq * 4;
    // Content x of `tick` (`PGeom::xs`): the same exact products as bars counted from 0 in 4/4.
    let tick_x = |tick: u32, d: f32| g.xs(f64::from(tick) * f64::from(bar_w) / f64::from(ref_t) + f64::from(d));
    let t0 = (g.scroll_x / g.ppt).max(0.0) as u32;
    let t1 = ((g.scroll_x + grid.w) / g.ppt).max(0.0) as u32 + 1;
    for (b, at, len) in bars.lines(t0, t1) {
        if b.rem_euclid(bar_step) != 0 {
            continue;
        }
        let x = tick_x(at, 0.0).round();
        if (b - sb).div_euclid(4).rem_euclid(2) == 1 {
            let next = if bar_step == 1 { at + len } else { bars.floor(at + len * bar_step as u32).max(at + len) };
            let nx = tick_x(next, 0.0).round();
            ui.c.fill_rect(Rect::new(x, grid.y, (nx - x).max(1.0), grid.h), t.grid_alt.with_alpha(150));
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
                let sx = tick_x(at, q as f32 * unit).round();
                if sx > x {
                    ui.c.fill_rect(Rect::new(sx, grid.y, 1.0, grid.h), c);
                }
                q += 1;
            }
        }
        let major_bar = (b - sb).rem_euclid(4) == 0;
        let line_col = if major_bar { bar_line } else { bar_line.with_alpha(225) };
        ui.c.fill_rect(Rect::new(x, grid.y, 1.0, grid.h), line_col);
    }
}

/// `c` with `d` added to each component, clamped (spec: ui/playlist.md §2, "Channel-colour rule").
fn offset(c: Color, d: i16) -> Color {
    let f = |v: u8| (i16::from(v) + d).clamp(0, 255) as u8;
    Color { r: f(c.r), g: f(c.g), b: f(c.b), a: c.a }
}

/// A clip on its way to where the magnet put it: its left edge, right edge and top are `at` px from their places
/// (spec: ui/animations.md §4.10). Only the drawing moves: the clip is already there.
fn clip_gliding(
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
    s.motion.borrow_mut().live(r.union(&drawn).outset(2.0).intersect(&g.grid));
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

/// Deleted clips rippling away (spec: ui/animations.md §4.10): a rounded shape in the clip's title colour, lifted
/// toward white, whose fill fades quickly while its outline grows a little and fades slowly.
fn ripples(ui: &mut Ui, s: &State, g: &PGeom) {
    let list = s.motion.borrow_mut().ripples();
    if list.is_empty() {
        return;
    }
    let t = ui.t;
    let corner = if super::lemon(ui) { lk::r_btn(t) } else { 3.0 };
    for d in list {
        if d.arrangement != s.session.project.current_arrangement {
            continue;
        }
        let c = &d.clip;
        let base = g.clip_draw_rect(c).0;
        let reach = base.outset(crate::motion::RIPPLE_REACH).intersect(&g.grid);
        s.motion.borrow_mut().live(reach);
        if !ui.c.visible(reach) {
            continue;
        }
        let top = if d.selected {
            cc(t, SEL_TITLE)
        } else if c.muted {
            cc(t, MUTED_TITLE)
        } else {
            match (pl::source_kind(&s.session, c.source), pl::clip_tint(&s.session, c.source).map(rgb)) {
                (PickKind::Audio | PickKind::Automation, Some(tint)) => offset(tint, -17),
                _ => cc(t, TITLE_TOP),
            }
        };
        let top = if pl::track_on(&s.session, c.track) { top } else { top.mix(t.grid, 0.5) };
        let col = top.mix(t.tx(0xffffff), 0.45);
        let r = base.outset(d.grow);
        let radius = (corner + d.grow).min(r.w / 2.0).min(r.h / 2.0);
        if d.fill > 0.0 {
            ui.c.fill_rrect(r, radius, col.with_alpha((d.fill * 255.0).round() as u8));
        }
        ui.c.stroke_rrect(r, radius, 2.0 - d.grow / 4.0, col.with_alpha((d.line * 255.0).round() as u8));
    }
}

/// One clip (§2): a near-black outline with rounded top corners, the title strip (pattern clips neutral, audio and
/// automation clips in their channel's colour), the body in the track's colour, then the content.
/// Clips of one track at once (a copy laid on another, or two overlapping in part): each lies on the ones before it,
/// whose edges show as a stack above it over the time they share, a 3 px layer for each clip under it, three at most
/// (the piano roll's notes have 2 px ones). The clips keep their places; only the layers tell that more lie there.
fn stack_edges(ui: &mut Ui, s: &State, g: &PGeom, grid: Rect) {
    const LAYER: f32 = 3.0;
    const MOST: usize = 3;
    let t = ui.t;
    // Clips in view, by track, in painting order (a collapsed group's strip shows none).
    let mut tracks: std::collections::BTreeMap<u16, Vec<Rect>> = std::collections::BTreeMap::new();
    for c in pl::clips(&s.session).iter().enumerate().map(|(i, c)| pl::display_clip(s, i, c)).filter(|c| !g.rows.strip(c.track)) {
        let r = g.clip_rect(c);
        if r.right() > grid.x && r.x < grid.right() && r.bottom() > grid.y && r.y < grid.bottom() {
            tracks.entry(c.track).or_default().push(r);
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

fn clip_paint(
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
        let is_selected = selected.as_ref().map_or_else(|| s.playlist.sel.contains(&i), |set| set.contains(&i));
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
            if c.muted || !pl::track_on(&s.session, c.track) { col.mix(t.grid, 0.6) } else { col },
            opacity,
        );
        ui.c.fill_rrect(r, 1.5, col);
        flash(ui, s, g, i, r, 1.5);
        return;
    }
    let kind = pl::source_kind(&s.session, c.source);
    let selected = selected.as_ref().map_or_else(|| s.playlist.sel.contains(&i), |set| set.contains(&i));
    let track_on = pl::track_on(&s.session, c.track);
    let dim = |col: Color| if track_on { col } else { col.mix(t.grid, 0.5) };
    let track = pl::track_info(&s.session, c.track);
    let opacity = track.map_or(100, |track| track.opacity);
    let body_color = |col| apply_track_opacity(dim(col), opacity);
    // Body colour: the track's colour, else the source's (§2 "Body colour source").
    let color = track.and_then(|t| t.color).or_else(|| pl::source_color(&s.session, c.source)).map(rgb);
    let darken = |c: Color| c.mix(ui.t.s(0x000000), 0.55);
    let tint = pl::clip_tint(&s.session, c.source).map(rgb);

    // Title strip: (edge rows, highlight row, gradient top, gradient bottom, text).
    let (edge, high, top, bottom, text, body) = if selected {
        let sel = cc(t, SEL_TITLE);
        (sel.shade(-0.25), sel.shade(0.08), sel, sel.shade(-0.1), cc(t, SEL_TEXT), cc(t, SEL_BODY))
    } else if c.muted {
        let m = cc(t, MUTED_TITLE);
        (m.shade(-0.2), m, m, m, cc(t, MUTED_TEXT), cc(t, DEFAULT_BODY))
    } else {
        let body = color.map_or(cc(t, DEFAULT_BODY), darken);
        match (kind, tint) {
            (PickKind::Audio | PickKind::Automation, Some(c)) => {
                (offset(c, -42), offset(c, -8), offset(c, -17), offset(c, -26), cc(t, TITLE_TEXT), body)
            }
            _ => (cc(t, CLIP_BORDER), cc(t, TITLE_TOP), cc(t, TITLE_TOP), cc(t, TITLE_BOTTOM), cc(t, TITLE_TEXT), body),
        }
    };
    // Outline (rounded at the top only); a clip a few pixels wide keeps its colours to its edges.
    let outline = dim(t.s(0x03090d));
    let narrow = r.w < 8.0;
    let lemon = super::lemon(ui);
    // An automation clip's body lets the clips under it show through; its title strip stays solid.
    let see = |col: Color| {
        if kind == PickKind::Automation {
            col.with_alpha((u16::from(col.a) * u16::from(AUTO_ALPHA) / 255) as u8)
        } else {
            col
        }
    };
    // Rect fills with the top corners knocked out (cheaper than rounded paths for hundreds of clips).
    if lemon {
        ui.c.fill_rrect(r, lk::r_btn(t).min(r.w / 2.0).min(r.h / 2.0), see(outline));
    } else {
        ui.c.fill_rect(r, see(outline));
    }
    let row = if track_on { t.grid } else { t.grid.mix(t.grid_gap, 0.5) };
    if !narrow && !lemon {
        ui.c.fill_rect(Rect::new(r.x, r.y, 1.0, 1.0), row);
        ui.c.fill_rect(Rect::new(r.right() - 1.0, r.y, 1.0, 1.0), row);
    }
    let side = if narrow { 0.0 } else { 1.0 };
    let inner = Rect::new(r.x + side, r.y + 1.0, (r.w - 2.0 * side).max(1.0), r.h - 2.0);
    let title_h = TITLE_H - 2.0;
    // Edge colour behind the strip (its top corners in the outline's colour), then the highlight row and the gradient.
    // Lemon (spec: ui/lemon-design.md §7): a rounded tile with a flat title strip.
    let ir = (lk::r_btn(t) - 1.0).min(inner.w / 2.0).min(inner.h / 2.0);
    if lemon {
        ui.c.fill_rrect(inner, ir, dim(top));
    } else {
        ui.c.fill_rect(Rect::new(inner.x, inner.y, inner.w, title_h + 1.0), dim(edge));
    }
    if !narrow && inner.w > 4.0 && !lemon {
        ui.c.fill_rect(Rect::new(inner.x, inner.y, 1.0, 1.0), outline);
        ui.c.fill_rect(Rect::new(inner.right() - 1.0, inner.y, 1.0, 1.0), outline);
    }
    if inner.w > 3.0 && !lemon {
        ui.c.fill_rect(Rect::new(inner.x + 1.0, inner.y + 1.0, inner.w - 2.0, 1.0), dim(high));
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
    let body_at = Body { r: body_r, x: clip_x + f64::from(side), w: f64::from((full_w - 2.0 * side).max(1.0)) };
    if kind == PickKind::Automation {
        // One see-through fill: the outline under it is see-through too, and two would darken the clip behind.
        ui.c.fill_rect(body_r, see(body_color(body)));
    } else if lemon {
        ui.c.fill_rrect(body_r, ir, body_color(body));
        ui.c.fill_rect(Rect::new(body_r.x, body_r.y, body_r.w, ir.min(body_r.h)), body_color(body));
    } else {
        ui.c.fill_rect(body_r, body_color(body));
        ui.c.fill_rect(Rect::new(body_r.x, body_r.y, body_r.w, 1.0), body_color(body.shade(-0.08)));
        ui.c.fill_rect(Rect::new(body_r.x, body_r.bottom() - 1.0, body_r.w, 1.0), body_color(body.shade(-0.3)));
    }

    ui.c.push_clip(inner.intersect(&g.grid));
    // Type icon (✕ when muted) and name; a narrow clip shows only its strip.
    let (ix, iy) = (inner.x + 3.0, inner.y + 2.0);
    let ic = dim(text);
    if r.w >= 12.0 {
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
    if r.w > 16.0 {
        // Level with the icon (its middle is iy + 5).
        let nf = Font::new(12);
        let ty = iy + 5.0 - ui.c.cap_mid(nf);
        let mut name = pl::source_name(&s.session, c.source);
        // An audio clip's own pitch after its name (spec: ui/audio-clip-pitch-reverse.md "What the owner sees").
        if let Some(p) = crate::clip_props::pitch_label(c).filter(|_| kind == PickKind::Audio) {
            name = format!("{name} {p}");
        }
        let label = (kind == PickKind::Audio)
            .then(|| format!("{} dB", crate::clip_handles::text(c, pl::Handle::Gain)));
        let label_w = label.as_ref().map_or(0.0, |v| ui.c.text_width(nf, v) + 6.0);
        ui.c.text_clip(nf, inner.x + 14.0, ty, (inner.w - 16.0 - label_w).max(0.0), ic, &name);
        if let Some(label) = label.filter(|_| inner.w >= label_w + 16.0) {
            ui.c.text_clip(nf, inner.right() - label_w, ty, label_w, ic, &label);
        }
    }
    // Content.
    let content = if c.muted { dim(text).with_alpha(90) } else { dim(cc(t, NOTE)) };
    if !(c.muted && kind == PickKind::Pattern) {
        match (kind, c.source) {
            (PickKind::Pattern, ClipSource::Pattern(n)) => pattern_notes(ui, s, g, c, n, body_at, content),
            (PickKind::Audio, ClipSource::Channel(ch)) => {
                // The channel colour lifted by 80 (§2); without one the measured default.
                let wave = tint.map_or(cc(t, WAVE), |c| offset(c, 80));
                let col = if c.muted { content } else { dim(wave) };
                // Colorful waveforms colour a clip that plays; a muted one keeps its grey.
                let waves = (!c.muted).then(|| crate::waves::current(t));
                waveform(ui, s, g, c, ch, body_at, col, waves.as_ref().map(|w| (w, &dim as &dyn Fn(Color) -> Color)));
                if !c.muted {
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
    flash(ui, s, g, i, r, if lemon { lk::r_btn(t).min(r.w / 2.0).min(r.h / 2.0) } else { 0.0 });
}

/// An audio clip whose sample is still loading (spec: ui/project-loading.md): a soft highlight sweeps across its body
/// every 1.2 s, hidden at Animations Off (spec: ui/animations.md §4.8).
fn loading(ui: &mut Ui, s: &State, body: Rect) {
    if body.w < 8.0 {
        return;
    }
    let Some(u) = s.motion.borrow_mut().sweep(body) else { return };
    let band = (body.w * 0.35).clamp(24.0, 140.0).round();
    let x0 = (body.x - band + u * (body.w + band)).round();
    let white = ui.t.tx(0xffffff);
    // 2 px columns, brightest in the middle.
    for k in 0..(band / 2.0) as usize {
        let x = x0 + 2.0 * k as f32;
        let col = Rect::new(x.max(body.x), body.y, (x + 2.0).min(body.right()) - x.max(body.x), body.h);
        if col.w <= 0.0 {
            continue;
        }
        let a = (std::f32::consts::PI * (k as f32 + 0.5) / (band / 2.0)).sin();
        ui.c.fill_rect(col, white.with_alpha((a * a * 46.0).round() as u8));
    }
}

/// The playlist clip just double-clicked flashes: a short white tint, held still at Animations Off
/// (spec: ui/animations.md §4.7).
fn flash(ui: &mut Ui, s: &State, g: &PGeom, i: usize, r: Rect, radius: f32) {
    let a = s.motion.borrow_mut().flash_of(pl::clip_key(i), r);
    if a > 0.0 {
        ui.c.push_clip(r.intersect(&g.grid));
        ui.c.fill_rrect(r, radius, ui.t.tx(0xffffff).with_alpha((a * 255.0).round() as u8));
        ui.c.pop_clip();
    }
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
    let Some(p) = s.session.project.pattern(n) else { return };
    if p.notes.is_empty() {
        return;
    }
    let br = body.r;
    let (w0, wl) = pl::window(&s.session, c);
    let (lo, hi) = p.notes.iter().fold((u16::MAX, 0u16), |(lo, hi), n| (lo.min(n.key), hi.max(n.key)));
    let span = f32::from(hi - lo + 1);
    let h = ((br.h - 4.0) / span).clamp(1.0, 3.0);
    let usable = br.h - 4.0 - h;
    let step = (g.ppq / 4).max(1);
    // Only the notes reaching the painted part of the body.
    let Some(area) = ui.c.paint_bounds() else { return };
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
        let k = if span <= 1.0 { 0.5 } else { f32::from(note.key - lo) / (span - 1.0) };
        let y = pl::snap(f64::from(br.y) + 2.0 + f64::from(usable * (1.0 - k)));
        let y1 = pl::snap(f64::from(y) + f64::from(h));
        ui.c.fill_rect(Rect::new(x0, y, (x1 - x0 - 1.0).max(1.0), y1 - y), col);
    }
}

/// The clip's part of the sample: every device-pixel column spans the minimum to the maximum of its samples, times
/// the clip's fades and gain, filled as one anti-aliased shape (§2, §9a). With `colours` (the colourful waveforms
/// setting, and how the clip dims its colours) each column takes the colour of the frames behind it.
#[allow(clippy::too_many_arguments)]
fn waveform(
    ui: &mut Ui,
    s: &State,
    g: &PGeom,
    c: &Clip,
    ch: u16,
    body: Body,
    col: Color,
    colours: Option<(&Waves, &dyn Fn(Color) -> Color)>,
) {
    let Some(channel) = s.session.project.channel(ch) else { return };
    let Some(path) = channel.sample_path.clone() else { return };
    let sample_reversed = channel.sound.fx.flags & model::SampleFx::REVERSE != 0;
    let Some(w) = s.session.samples.wave(&s.session.settings, &path) else { return };
    let Some(area) = ui.c.paint_bounds() else { return };
    // A reversed clip is drawn from its window's end backwards, and a pitch that changes the speed runs through the
    // sample that much faster, stopping at the window's end: the drawing shows what plays (spec:
    // ui/audio-clip-pitch-reverse.md "What the owner sees").
    let (w0, w1) = pl::window(&s.session, c);
    let rev = c.reversed();
    let ppt = f64::from(g.ppt);
    let ms_per_tick = pl::to_src(&s.session, c.source, 1.0) * pl::clip_pitch_speed(&s.session, c);
    // The sample's millisecond `d` px into the body, or `None` past the window.
    let source_ms = |ms: f64| waveform_source_ms(ms, w.frames, w.rate, sample_reversed);
    let at = move |d: f64| -> Option<f64> {
        let ms = d / ppt * ms_per_tick;
        (ms <= w1 - w0 + 1e-9).then_some(source_ms(if rev { w1 - ms } else { w0 + ms }))
    };
    let frames_per_ms = f64::from(w.rate) / 1000.0;
    let br = body.r;
    let mid = f64::from(br.y) + f64::from(br.h) / 2.0;
    let amp = f64::from(br.h / 2.0);
    // Columns one device pixel wide, counted from the body's left edge (so a repaint of a strip draws the columns a
    // whole repaint draws), over the painted part and a few columns beyond it (the shape's ends change the pixels
    // next to them).
    let px = 1.0 / f64::from(ui.c.scale.max(1.0));
    let (lo, hi) = (f64::from(area.x) - 3.0 * px, f64::from(area.right()) + 3.0 * px);
    let j0 = ((lo - body.x) / px).floor().max(0.0);
    let j1 = ((hi - body.x) / px).ceil();
    let x1 = (body.x + body.w).min(body.x + j1 * px);
    if body.x + j0 * px >= x1 {
        return;
    }
    // From the clip's start (the body starts a pixel in).
    let side = body.x - g.x64(f64::from(c.position));
    // The fades count the song's milliseconds (`pl::ms_px`), the window the sample's.
    let fade_ms = pl::fade_ms_per_tick(&s.session);
    let total_ms = f64::from(c.length) * fade_ms;
    let (fin, fout, gain) = (c.stored_fade_in(), c.stored_fade_out(), f64::from(c.gain()));
    // Gain of the fades `d` px into the body (the engine's law, model::fade_curve).
    let shape = |d: f64| -> f64 {
        let ms = (side + d) / ppt * fade_ms;
        let mut k = gain;
        if let Some((l, t)) = fin {
            k *= model::fade_curve(ms / f64::from(l), f64::from(t));
        }
        if let Some((l, t)) = fout {
            k *= model::fade_curve((total_ms - ms) / f64::from(l), f64::from(t));
        }
        k
    };
    // Peaks from `da` to `db` px into the body.
    let range = |da: f64, db: f64| -> Option<(f32, f32)> {
        let ms_a = at(da)?;
        let ms_b = at(db).unwrap_or_else(|| source_ms(if rev { w0 } else { w1 }));
        let (ms_a, ms_b) = (ms_a.min(ms_b), ms_a.max(ms_b));
        let fa = (ms_a * frames_per_ms).max(0.0) as usize / w.per;
        let fb = ((ms_b * frames_per_ms).max(0.0) as usize / w.per).max(fa + 1);
        if fa >= w.peaks.len() {
            return None;
        }
        let fb = fb.min(w.peaks.len());
        w.range(fa, fb)
    };
    // Draw each device column from its own extrema. Clip each endpoint independently.
    let tones = colours.filter(|(w, _)| w.on()).and_then(|_| s.session.samples.tones(&s.session.settings, &path));
    paint_waveform(ui.c, br.intersect(&g.grid), |canvas| {
        let mut j = j0;
        while body.x + j * px < x1 {
            let x = body.x + j * px;
            let d = j * px;
            let Some((lo, hi)) = range(d, d + px) else { break };
            let k = shape(d + px * 0.5) * amp;
            let (top, bottom) = waveform_column(lo, hi, k, mid, br);
            let color = match (colours, &tones) {
                (Some((waves, dim)), Some(tones)) => {
                    let frames = |d: f64| at(d).unwrap_or_else(|| source_ms(if rev { w0 } else { w1 })) * frames_per_ms;
                    let (a, b) = (frames(d), frames(d + px));
                    let t = tones.span(a.min(b), a.max(b));
                    waves.colour(t.centroid(), t.band_powers()).map_or(col, dim)
                }
                _ => col,
            };
            if bottom > top {
                canvas.fill_rect(Rect::new(x as f32, top, px.min(x1 - x) as f32, bottom - top), color);
            }
            j += 1.0;
        }
    });
}

fn paint_waveform(canvas: &mut ui::Canvas, bounds: Rect, draw: impl FnOnce(&mut ui::Canvas)) {
    canvas.push_clip(bounds);
    draw(canvas);
    canvas.pop_clip();
}

/// Map a min/max column to the clip body, clipping each endpoint independently.
fn waveform_column(lo: f32, hi: f32, gain_px: f64, mid: f64, body: Rect) -> (f32, f32) {
    let y = |v: f32| (mid - f64::from(v) * gain_px).clamp(f64::from(body.y), f64::from(body.bottom())) as f32;
    (y(hi), y(lo))
}

/// Map a position in a reversed sampler back to the original waveform's time axis.
fn waveform_source_ms(ms: f64, frames: usize, rate: u32, reversed: bool) -> f64 {
    if reversed && rate != 0 { (frames as f64 * 1000.0 / f64::from(rate) - ms).max(0.0) } else { ms }
}

#[cfg(test)]
mod waveform_tests {
    use super::{paint_waveform, waveform_column, waveform_source_ms};

    #[test]
    fn gain_handle_tracks_visible_clip() {
        let grid = ui::Rect::new(100.0, 0.0, 400.0, 80.0);
        for (x, width, expected) in [(-500.0, 1200.0, 300.0), (50.0, 150.0, 150.0), (400.0, 250.0, 450.0)] {
            assert_eq!(crate::playlist::gain_handle_x(ui::Rect::new(x, 0.0, width, 40.0), grid), expected);
        }
    }

    #[test]
    fn waveform_pixels_stay_out_of_the_header_and_adjacent_clips() {
        let mut c = ui::Canvas::new(40, 32, 1.0).unwrap();
        let bounds = ui::Rect::new(5.0, 12.0, 30.0, 16.0);
        paint_waveform(&mut c, bounds, |c| {
            c.fill_polygon(&[(-10.0, -10.0), (50.0, -10.0), (50.0, 40.0), (-10.0, 40.0)], ui::Color::rgb(0xffffff));
        });
        for y in 0..32 {
            for x in 0..40 {
                let alpha = c.pixmap.pixel(x, y).unwrap().alpha();
                assert_eq!(alpha > 0, (5..35).contains(&x) && (12..28).contains(&y), "{x},{y}");
            }
        }
    }

    #[test]
    fn gain_clips_only_excess_columns_at_all_boosts() {
        let body = ui::Rect::new(0.0, 0.0, 8.0, 40.0);
        for db in [0.0_f64, 12.0, 24.0, 36.0] {
            let gain = 10.0_f64.powf(db / 20.0);
            let (top, bottom) = waveform_column(-0.8, 0.8, 20.0 * gain, 20.0, body);
            let (quiet_top, quiet_bottom) = waveform_column(-0.001, 0.001, 20.0 * gain, 20.0, body);
            assert!((top - (20.0 - 16.0 * gain).max(0.0) as f32).abs() < 0.001);
            assert!((bottom - (20.0 + 16.0 * gain).min(40.0) as f32).abs() < 0.001);
            assert!((quiet_bottom - quiet_top - (0.04 * gain) as f32).abs() < 0.001);
            let mut canvas = ui::Canvas::new(8, 40, 1.0).unwrap();
            canvas.fill_rect(ui::Rect::new(0.0, top, 4.0, bottom - top), ui::Color::rgb(0xffffff));
            canvas.fill_rect(ui::Rect::new(4.0, quiet_top, 4.0, quiet_bottom - quiet_top), ui::Color::rgb(0xffffff));
            assert!(canvas.pixmap.pixel(1, 20).unwrap().alpha() > 0);
            assert_eq!(canvas.pixmap.pixel(5, 0).unwrap().alpha(), 0);
        }
    }

    #[test]
    fn activity_strip_follows_full_track_height_at_grid_edge() {
        for y in [-12.5, 0.0, 103.0] {
            for height in [crate::playlist::STRIP_H, crate::playlist::ROW_MIN, crate::playlist::ROW_H, 96.0] {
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
        let Some(dir) = std::env::var_os("OS_SHOT_DIR") else { return };
        let mut canvas = ui::Canvas::new(360, 240, 1.0).unwrap();
        let base = ui::Color::rgb(0x42494d);
        let lit = ui::Color::rgb(0xa0dd48);
        for (y, height, active) in [(10.0, 16.0, true), (26.0, 32.0, false), (58.0, 64.0, true), (122.0, 96.0, true)] {
            let header = ui::Rect::new(10.0, y, 122.0, height);
            canvas.fill_rect(header, base);
            canvas.fill_rect(ui::Rect::new(132.0, y, 220.0, height), ui::Color::rgb(0x272d30));
            canvas.fill_circle(header.right() - 25.0, header.cy(), 5.0, lit);
            super::paint_activity(&mut canvas, super::activity_rect(header), if active { 1.0 } else { 0.0 }, base, lit);
        }
        canvas.pixmap.save_png(std::path::PathBuf::from(dir).join("activity-strip.png")).unwrap();
    }

    #[test]
    #[ignore]
    fn signal_light_playback_visual_review() {
        let Some(path) = std::env::var_os("HAZE_LIGHT_REVIEW") else { return };
        let mut canvas = ui::Canvas::new(420, 160, 1.0).unwrap();
        let base = ui::Color::rgb(0x42494d);
        let lit = ui::Color::rgb(0xa0dd48);
        let palette = theme::Palette::default();
        let mut level = 0.0;
        for i in 0..40 {
            let target = match i { 3..=8 => 0.08, 12..=17 => 0.35, 21..=26 => 0.95, _ => 0.0 };
            level = ui::kit::signal_light(level, target, 0.02);
            let x = i as f32 * 10.0;
            let header = ui::Rect::new(x, 10.0, 10.0, 65.0);
            canvas.fill_rect(header, base);
            super::paint_activity(&mut canvas, super::activity_rect(header), level.sqrt(), base, lit);
            ui::kit::led_level(&mut canvas, &palette, x + 5.0, 110.0, 4.0, level.sqrt());
        }
        canvas.pixmap.save_png(std::path::PathBuf::from(path)).unwrap();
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
    fn waveform_preserves_stereo_peaks_and_level() {
        let sample = engine::Sample { rate: 48000, left: vec![0.75, -0.25], right: vec![-0.75, 0.25] };
        let wave = crate::file_drop::waveform(&sample);
        assert_eq!(wave.range(0, 1), Some((-0.75, 0.75)));
        let quiet = engine::Sample { rate: 48000, left: vec![0.125], right: vec![-0.125] };
        assert_eq!(crate::file_drop::waveform(&quiet).range(0, 1), Some((-0.125, 0.125)));
    }


    #[test]
    fn reversed_sampler_maps_trimmed_windows_to_original_frames() {
        assert_eq!(waveform_source_ms(100.0, 48000, 48000, false), 100.0);
        assert_eq!(waveform_source_ms(100.0, 48000, 48000, true), 900.0);
        assert_eq!(waveform_source_ms(400.0, 48000, 48000, true), 600.0);
    }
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
        let n = ((xb - xa) / 2.0).ceil().max(2.0) as usize;
        let pts: Vec<(f32, f32)> = (0..=n)
            .map(|k| {
                let u = k as f64 / n as f64;
                let x = if out { 1.0 - u } else { u };
                (pl::snap(xa + (xb - xa) * u), pl::snap(bottom - model::fade_curve(x, f64::from(t)) * h))
            })
            .collect();
        ui.c.polyline(&pts, 1.4, white.with_alpha(230));
    };
    // This clip's crossfade with an earlier clip, and whether a later clip draws this clip's fade-out in its own.
    let xf = pl::crossfade(&s.session, g, i);
    let later = model::crossfade::partner_after(&s.session.project, pl::clips(&s.session), i)
        .filter(|&b| pl::crossfade(&s.session, g, b).is_some());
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
        ui.c.fill_rect(Rect::new(fx_out - 1.0, body.y, 1.0, body.h), white.with_alpha(50));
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
    ui.c.fill_polygon(&[(fx_in, body.y), (fx_in + k, body.y), (fx_in, body.y + k)], col(pl::Handle::FadeIn));
    ui.c.fill_polygon(&[(fx_out, body.y), (fx_out - k, body.y), (fx_out, body.y + k)], col(pl::Handle::FadeOut));
    // The gain handle: a half disc on the body's bottom edge (a shape, not a clipped circle: clips are costly).
    let (gx, gy) = (pl::gain_handle_x(body, g.grid), body.bottom());
    let r = if lit(pl::Handle::Gain) { 5.0 } else { 4.0 };
    let half: Vec<(f32, f32)> = (0..=8)
        .map(|k| {
            let a = std::f32::consts::PI * k as f32 / 8.0;
            (gx - r * a.cos(), gy - r * a.sin())
        })
        .collect();
    ui.c.fill_polygon(&half, col(pl::Handle::Gain));
    // The crossfade's handle: a big filled circle at the later clip's gain in the middle, a small ring at the earlier
    // clip's (§9a); where they meet the ring shows inside the circle.
    if let Some(xf) = xf.filter(|xf| xf.x1 - xf.x0 > 10.0) {
        let (hx, hy, ry) = pl::xfade_handle(g, c, &xf);
        let on = lit(pl::Handle::Crossfade);
        ui.c.fill_circle(hx, hy, if on { pl::XFADE_R + 1.0 } else { pl::XFADE_R }, col(pl::Handle::Crossfade));
        ui.c.fill_circle(hx, ry, 2.5, ui.t.s(0x1c2328).with_alpha(200));
        ui.c.stroke_circle(hx, ry, 2.5, 1.1, white);
    }
    for (h, on, xa, xb, out) in [
        (
            pl::Handle::TensionIn,
            c.stored_fade_in().filter(|_| !pl::managed(&s.session, c, false)),
            body.x,
            fx_in,
            false,
        ),
        (
            pl::Handle::TensionOut,
            c.stored_fade_out().filter(|_| !pl::managed(&s.session, c, true)),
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
fn with_points(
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
        if k > 0 && a.points[k - 1].beat < p.beat {
            if let Some(v) = a.value_at(p.beat - 1e-9) {
                knots.push((x, 0, y(v)));
            }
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
fn curve(ui: &mut Ui, s: &State, g: &PGeom, i: usize, c: &Clip, ch: u16, edges: Body, bg: Color, col: Color) {
    let Some(a) = s.session.project.automation(ch) else { return };
    if a.points.is_empty() {
        return;
    }
    let Some(paint) = ui.c.paint_bounds() else { return };
    let body = edges.r;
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
    let clip_x = g.x64(f64::from(c.position));
    let beat = |x: f64| w0 + (x - clip_x) / f64::from(g.ppt) / f64::from(g.ppq);
    let point = |x: f64| (pl::snap(x), pl::value_y(body, a.value_at(beat(x)).unwrap_or(0.0)));
    let mut pts = Vec::new();
    let mut k = k0;
    while edges.x + 2.0 * k <= x1 {
        pts.push(point(edges.x + 2.0 * k));
        k += 1.0;
    }
    pts.push(point(x1));
    let pts =
        with_points(pts, a, (x0 as f32, x1 as f32), |b| pl::point_x(&s.session, g, c, b), |v| pl::value_y(body, v));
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

/// A track header (§6, §6a): a rectangular row with the name, activity indicator and mute control. A group is one block
/// in its group track's colour: the group track spans the width with a collapse arrow, its members are indented;
/// a collapsed group's members are bare strips. `heads` is the header column: a row scrolled part way out of it takes
/// clicks only inside it (issue #411: a tall track's header took the title bar's).
/// Compact title-bar toolbar: Options | Snap | 9 editing tools | Stretch, with consistent 18x18 buttons.
fn paint_toolbar(ui: &mut Ui, s: &State, r: Rect) {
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
        let hov = ui.hit(b, Action::PlTool(tool), tool.hint());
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
fn paint_header_strip(ui: &mut Ui, s: &State, strip: Rect) {
    let t = ui.t;
    ui.c.fill_rect(strip, t.track_header);
    ui.c.fill_rect(Rect::new(strip.x, strip.bottom() - 1.0, strip.w, 1.0), t.grid_gap.with_alpha(180));

    let add = Rect::new(strip.x + 5.0, strip.y + (strip.h - 22.0) * 0.5, 22.0, 22.0);
    let hov = ui.hit(add, Action::PlPickAdd, "Add pattern / source");
    if hov {
        ui.c.fill_rrect(add, 3.0, t.button_hi.with_alpha(110));
    }
    icons::draw(ui.c, Icon::Plus, add.inset(3.0), if hov { t.glyph } else { t.text });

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

fn header(ui: &mut Ui, s: &State, g: &PGeom, row: u16, heads: Rect, has_audio_clip: bool, audio_level: f32) {
    let (x, w) = (heads.x, heads.w);
    const INDENT: f32 = 6.0;
    let t = ui.t;
    let (y, h) = (g.y_of(row), g.rows.height(row));
    let strip = g.rows.strip(row);
    let leader = pl::group_track(&s.session, row);
    let lead = pl::is_group_track(&s.session, row);
    let member = leader.is_some();
    let on = pl::track_on(&s.session, row);
    let selected = s.playlist.track == row;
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
    let (top, bottom) = if super::lemon(ui) { (base, base) } else { (base.shade(0.035), base.shade(-0.03)) };
    let (top, bottom) = (apply_track_opacity(top, opacity), apply_track_opacity(bottom, opacity));
    ui.c.fill_rect_gradient(hr, top, bottom, 0.0);
    paint_activity(ui.c, activity_rect(hr), if on { audio_level.sqrt() } else { 0.0 }, base, t.led(0xe9d4a3));
    ui.hit_in(heads, hr, Action::PlHeader(row), "Track (double-click: rename, right-click: menu, Shift+wheel: move)");
    if strip {
        return;
    }
    let short = g.rows.row_h < pl::ROW_H - 8.0;
    let led_y = (hr.y + (bh - 14.0).max(0.0) * 0.5).min(hr.bottom() - 14.0).max(hr.y);
    let led = Rect::new(hr.right() - 32.0, led_y, 14.0, 14.0);
    ui.hit_in(heads, led, Action::PlLed(row), "Mute track (right-click / Ctrl+click: solo; with Alt: the whole group)");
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
    let name_y = if short { hr.y + ((bh - 14.0).max(0.0) * 0.5) } else { hr.y + 4.0 };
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
    if !short {
        ui.c.text(Font::new(12), hr.x + 8.0, hr.bottom() - 16.0, text.shade(-0.25), "...");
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
        let hov = ui.hit_in(heads, a, Action::PlGroupArrow(row), "Collapse / expand the group");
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
        super::led(ui, led.cx(), led.cy(), on);
    }
}

/// A full-height activity strip flush with the grid edge of its own track.
fn activity_rect(header: Rect) -> Rect {
    let width = 9.0_f32.min(header.w.max(0.0));
    Rect::new(header.right() - width, header.y, width, header.h)
}

fn paint_activity(c: &mut ui::Canvas, r: Rect, level: f32, base: Color, lit: Color) {
    let level = 0.16 + 0.84 * level.clamp(0.0, 1.0);
    let color = base.shade(-0.12).mix(lit, level).mix(Color::rgb(0xffffff), level.powi(4) * 0.8);
    c.fill_rect(r, color);
}

/// The face behind a title-bar tool icon; returns the icon colour. Lemon: the active tool is a lit rounded square.
fn tool_face(ui: &mut Ui, b: Rect, on: bool, hov: bool) -> Color {
    let t = ui.t;
    if super::lemon(ui) {
        if on {
            lk::lit_in(ui.c, ui.t, b.outset(1.0), lk::r_btn(t), hov);
        } else if hov {
            ui.c.fill_rrect(b.outset(1.0), lk::r_btn(t), t.button_hi);
        }
        return if on { lk::ink_on_lit(ui.t) } else { t.glyph };
    }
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

/// The open playlist popup menu and its submenu, and the inline text box (drawn above everything).
pub fn paint_overlays(ui: &mut Ui, s: &State) {
    if let Some(p) = &s.playlist.popup {
        // At the Pop-ups scaling (spec: ui/ui-scaling.md §1).
        ui.scaled(super::popup_scale(ui.c.scale), |ui, k| {
            let (w, h) = ui.c.size();
            // What the menu is: its entries, where it opened (spec: ui/animations.md §4.2).
            let key = crate::motion::key((
                p.x.to_bits(),
                p.y.to_bits(),
                p.items.iter().map(|it| &*it.label).collect::<Vec<_>>(),
            ));
            let fx = MenuFx { s, slot: crate::motion::Slot::Popup, key, anchor: (p.x / k, p.y / k), k };
            let (_, rows) = popup_list(ui, &p.items, p.x / k, p.y / k, (w, h), p.sub, fx, p.scroll[0]);
            if let Some(i) = p.sub {
                if let (Some(item), Some(rr)) = (p.items.get(i), rows.get(i)) {
                    let key = crate::motion::key((key, i));
                    let fx = MenuFx { s, slot: crate::motion::Slot::Sub, key, anchor: (rr.right(), rr.y), k };
                    popup_list(ui, &item.children, rr.right(), rr.y - 2.0, (w, h), None, fx, p.scroll[1]);
                }
            }
        });
    }
    if let Some(e) = &s.playlist.edit
        && let pl::EditTarget::TypeIn(t, norm) = e.target
    {
        super::typein::paint(ui, s, e, t, norm);
    } else if let Some(e) = &s.playlist.edit {
        let t = ui.t;
        let r = Rect::new(e.at.0, e.at.1, 150.0, 20.0);
        let hint = match e.target {
            pl::EditTarget::MixerInsert(_) => {
                "How many mixer tracks to insert: type a number, Enter inserts, Esc cancels"
            }
            pl::EditTarget::MixerGroup(_) => "Group name: type, Enter creates the group, Esc cancels",
            pl::EditTarget::MixerSubmix(_) => {
                "Submix name: type, Enter names the routed tracks and this one, Esc keeps their names"
            }
            pl::EditTarget::Chords => {
                "Chords, one a bar (C G Am F, or I V vi IV; \"Am:\" first sets the key): Enter writes them into the piano roll, Esc cancels"
            }
            _ => "Type, Enter accepts, Esc cancels",
        };
        ui.hit(r, Action::Swallow, hint);
        ui.c.fill_rect(r, ui.t.s(0x0e1214));
        ui.c.stroke_rrect(r, 0.0, 1.0, t.glyph);
        let len = crate::line_edit::char_len(&e.text);
        let (cursor, anchor) = if e.sel { (len, (len > 0).then_some(0)) } else { (e.cursor, e.anchor) };
        let style = crate::line_edit::Style {
            font: Font::new(14),
            text: t.text,
            sel_bg: Color::rgb(0x315d8a),
            sel_text: None,
            caret: t.text,
            caret_w: 1.0,
            sel_pad_x: 1.0,
            sel_inset_y: 2.0,
            caret_inset_y: 2.0,
        };
        let clip = Rect::new(r.x + 4.0, r.y + 1.0, (r.w - 8.0).max(0.0), r.h - 2.0);
        crate::line_edit::draw(ui, style, clip, r.y + 2.0, &e.text, cursor, anchor, true, None);
    }
}

// Row heights follow the display scale like FL's popup menus (spec: ui/ui-scaling.md §2).
fn item_h(m: &ui::kit::menu::Metrics, it: &pl::PItem) -> f32 {
    if it.col {
        0.0
    } else if it.sep {
        m.sep
    } else if it.head {
        m.head
    } else {
        m.row
    }
}

/// Column and y offset of each item: a new column starts at a column break or when the next item would pass
/// `max_h` (long menus such as the channel rack's options wrap, spec: ui/channel-rack.md §17-18).
fn popup_layout(m: &ui::kit::menu::Metrics, items: &[pl::PItem], max_h: f32) -> (Vec<(usize, f32)>, usize, f32) {
    let (mut col, mut y, mut h) = (0usize, 0.0f32, 0.0f32);
    let mut out = Vec::with_capacity(items.len());
    for it in items {
        let ih = item_h(m, it);
        if it.col || (y > 0.0 && y + ih > max_h) {
            col += 1;
            y = 0.0;
        }
        out.push((col, y));
        y += ih;
        h = h.max(y);
    }
    (out, col + 1, h)
}

/// Whether any entry of a submenu (or of its own submenus) does something.
fn any_enabled(items: &[pl::PItem]) -> bool {
    items
        .iter()
        .any(|c| !c.head && !c.sep && !c.col && c.enabled && (c.children.is_empty() || any_enabled(&c.children)))
}

/// Which menu a popup list is and how it moves (`crate::motion`): opened from `anchor`, painted at `k` times the
/// window's scale.
#[derive(Clone, Copy)]
pub struct MenuFx<'a> {
    pub s: &'a State,
    pub slot: crate::motion::Slot,
    pub key: u64,
    pub anchor: (f32, f32),
    pub k: f32,
}

impl MenuFx<'_> {
    /// `r` (the canvas's px) in the window's px.
    pub fn up(&self, r: Rect) -> Rect {
        Rect::new(r.x * self.k, r.y * self.k, r.w * self.k, r.h * self.k)
    }
}

/// A menu's panel. At Animations Off, menus take a plain look: square, with a 1 px grey border (spec:
/// ui/animations.md §4.2).
pub fn menu_panel(ui: &mut Ui, r: Rect, m: &ui::kit::menu::Metrics) {
    let t = ui.t;
    if crate::anim::level() == crate::anim::Level::Off {
        ui.c.fill_rect(r, t.menu_pop);
        ui.c.stroke_rrect(Rect::new(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0), 0.0, 1.0, t.menu_pop_dim);
    } else if super::lemon(ui) {
        ui::kit::popup(ui.c, t, r);
    } else {
        ui.c.fill_rect(r, t.menu_pop);
        ui.c.stroke_rrect(
            Rect::new(r.x + m.line, r.y + m.line, r.w - 2.0 * m.line, r.h - 2.0 * m.line),
            0.0,
            m.border,
            t.menu_pop_border,
        );
    }
}

/// A menu row's highlight bar.
pub fn menu_highlight(ui: &mut Ui, rr: Rect, lemon: bool) {
    // At Animations Off, menus are plain and square (`menu_panel`).
    if lemon && crate::anim::level() != crate::anim::Level::Off {
        ui::kit::row_highlight(ui.c, ui.t, rr);
    } else {
        ui.c.fill_rect(rr, ui.t.menu_pop_hi);
    }
}

/// Draw a popup list at (x, y) kept on screen; returns its rect and each item's row rect. Columns wider than the
/// screen: the ones that fit from column `scroll` on, and a scroll bar under them (spec: ui/menus.md "Menus wider than
/// the window"). It appears and its highlight glides as `fx` says (spec: ui/animations.md §4.2).
#[allow(clippy::too_many_arguments)]
fn popup_list(
    ui: &mut Ui,
    items: &[pl::PItem],
    x: f32,
    y: f32,
    screen: (f32, f32),
    open: Option<usize>,
    fx: MenuFx,
    scroll: usize,
) -> (Rect, Vec<Rect>) {
    let sub = fx.slot == crate::motion::Slot::Sub;
    let t = ui.t;
    let font = Font::new(14);
    let mut lw: f32 = 80.0;
    let mut kw: f32 = 0.0;
    for it in items {
        lw = lw.max(ui.c.text_width(font, &it.label));
        if !it.key.is_empty() {
            kw = kw.max(ui.c.text_width(font.italic(), it.key));
        }
    }
    let cw = 20.0 + lw + if kw > 0.0 { kw + 24.0 } else { 12.0 } + 14.0;
    let m = ui::kit::menu::metrics(ui.c.scale);
    // Text sits where it does at 100 %, moved by half of what the row lost.
    let dy = (m.row - ui::kit::menu::ROW) / 2.0;
    let max_h = (screen.1 - 8.0).max(m.row);
    let (mut layout, mut cols, mut body_h) = popup_layout(&m, items, max_h);
    // Wider than the screen: the columns wrap a scroll bar's height sooner, and as many as fit are shown.
    let room = screen.0 - 2.0;
    let bar_h = if cols > 1 && cw * cols as f32 > room { ui::kit::METRICS.scrollbar + 4.0 } else { 0.0 };
    if bar_h > 0.0 {
        (layout, cols, body_h) = popup_layout(&m, items, (max_h - bar_h).max(m.row));
    }
    let shown = if bar_h > 0.0 { ((room / cw) as usize).clamp(1, cols) } else { cols };
    let first = scroll.min(cols - shown);
    let (w, h) = (cw * shown as f32, body_h + 2.0 * m.border + bar_h);
    let x = x.min(screen.0 - w - 2.0).max(0.0);
    let y = y.min(screen.1 - h - 2.0).max(0.0);
    let r = Rect::new(x, y, w, h);
    let menu = if sub { crate::app::MENU_SUB } else { crate::app::MENU_POPUP };
    let mut rows = Vec::with_capacity(items.len());
    let lemon = super::lemon(ui);
    let mut draw = fx.s.motion.borrow_mut().menu_begin(ui.c, fx.slot, fx.key, r, fx.anchor, fx.k);
    fx.s.motion.borrow_mut().menu_behind(ui.c, &mut draw, fx.slot, open.is_some(), r, fx.k);
    fx.s.motion.borrow_mut().captions_live(fx.slot, r, fx.k);
    menu_panel(ui, r, &m);
    ui.hit(r, Action::Swallow, "");
    // A column out of view is placed beside the shown ones.
    let at = |col: usize| r.x + m.border + (col as f32 - first as f32) * cw;
    let row_rect =
        |i: usize| Rect::new(at(layout[i].0), r.y + m.border + layout[i].1, cw - 2.0 * m.border, item_h(&m, &items[i]));
    let action_of = |i: usize| if sub { Action::PlPopupSub(i) } else { Action::PlPopup(i) };
    let shows = |i: usize| layout[i].0 >= first && layout[i].0 < first + shown;
    // The highlight bar goes to the row under the mouse, gliding there from Polished up.
    let hot = (0..items.len()).find(|&i| {
        let it = &items[i];
        it.enabled && !it.head && !it.sep && !it.col && shows(i) && ui.hovers(row_rect(i), &action_of(i))
    });
    let bar = fx.s.motion.borrow_mut().glide(fx.slot, fx.key, hot.map(row_rect), fx.up(r));
    if let Some(b) = bar {
        menu_highlight(ui, b, lemon);
    }
    for (i, it) in items.iter().enumerate() {
        let (col, _) = layout[i];
        let rr = row_rect(i);
        rows.push(rr);
        let action = action_of(i);
        if col < first || col >= first + shown {
            // The wheel still steps to its rows: where the scroll that shows the column puts them.
            if it.enabled && !it.head && !it.sep && !it.col {
                let reveal = if col < first { col } else { col + 1 - shown };
                ui.hidden_menu_row(Rect { x: at(col + first - reveal), ..rr }, action, menu, reveal);
            }
            continue;
        }
        if col > first && (i == 0 || layout[i - 1].0 != col) {
            ui.c.fill_rect(
                Rect::new(rr.x - m.border, r.y + m.border, 1.0, r.h - 2.0 * m.border - bar_h),
                t.menu_pop_head,
            );
        }
        if it.col {
            continue;
        }
        if it.sep {
            ui.c.fill_rect(Rect::new(rr.x, rr.y + m.sep_line, rr.w, m.line), t.menu_pop_head);
            continue;
        }
        if it.head {
            if lemon {
                ui.c.fill_rrect(
                    Rect::new(rr.x + 3.0, rr.y + 1.0, rr.w - 6.0, rr.h - 2.0),
                    4.0f32.min(rr.h / 2.0 - 1.0).max(0.0),
                    t.menu_pop_head,
                );
            } else {
                ui.c.fill_rect(rr, t.menu_pop_head);
            }
            ui.c.text(
                Font::new(12),
                rr.x + 4.0,
                rr.y + 1.0 + (rr.h - ui::kit::menu::HEAD) / 2.0,
                t.menu_pop_head_text,
                &it.label,
            );
            continue;
        }
        // Greyed out: a disabled entry, or a submenu with nothing available in it (it still opens, to show what is
        // planned). Disabled entries never light up.
        let live = it.enabled && (it.children.is_empty() || any_enabled(&it.children));
        if it.enabled {
            ui.hit(rr, action, it.label.to_string());
            ui.menu_row(menu);
            // The row whose submenu is open stays lit (the bar is on the row under the mouse).
            if open == Some(i) && hot != Some(i) {
                menu_highlight(ui, rr, lemon);
            }
        } else if matches!(it.cmd, pl::Cmd::NotYet(_)) {
            ui.hit(rr, action, crate::app::off_text(&it.label));
        } else {
            // Disabled here and now (nothing to merge, the last arrangement), not missing.
            ui.hit(rr, action, it.label.to_string());
        }
        // A working entry drawn dim: a Manage messages entry that is off (spec: ui/settings-choices.md "Hints and
        // warnings: Manage messages and Project data size warning (2026-10-16)").
        let color = if live && !it.dim { t.menu_pop_text } else { t.menu_pop_dim };
        let (mx, my) = (rr.x + 10.0, rr.y + m.row / 2.0);
        match it.mark {
            Mark::Check(true) => {
                ui.c.line(mx - 4.0, my, mx - 1.0, my + 3.0, 1.5, color);
                ui.c.line(mx - 1.0, my + 3.0, mx + 4.0, my - 3.0, 1.5, color);
            }
            // Unticked checks show a faint tick (FL browser options menu, spec ui/browser.md §4).
            Mark::Check(false) => {
                ui.c.line(mx - 4.0, my, mx - 1.0, my + 3.0, 1.5, t.menu_pop_dim.shade(-0.15));
                ui.c.line(mx - 1.0, my + 3.0, mx + 4.0, my - 3.0, 1.5, t.menu_pop_dim.shade(-0.15));
            }
            Mark::Radio(true) => ui.c.fill_circle(mx, my, 3.0, color),
            Mark::Radio(false) => ui.c.stroke_circle(mx, my, 3.5, 1.0, t.menu_pop_dim),
            _ => {}
        }
        // At Playful the captions enter one after another; the rest of a row is there at once.
        let (left, shows) = fx.s.motion.borrow().caption(fx.slot, i);
        let color = color.with_alpha((f32::from(color.a) * shows) as u8);
        ui.c.text_clip(font, rr.x + 20.0 - left, rr.y + 2.0 + dy, lw + 4.0, color, &it.label);
        let right = rr.right() - if it.children.is_empty() { 8.0 } else { 16.0 };
        if !it.key.is_empty() {
            let sc = if live { t.menu_pop_shortcut } else { t.menu_pop_dim.mix(t.menu_pop, 0.35) };
            ui.c.text_right(font.italic(), right, rr.y + 3.0 + dy, sc, it.key);
        }
        if !it.children.is_empty() {
            let ax = rr.right() - 11.0;
            ui.c.line(ax, my - 3.5, ax + 3.5, my, 1.2, t.menu_pop_dim);
            ui.c.line(ax + 3.5, my, ax, my + 3.5, 1.2, t.menu_pop_dim);
        }
    }
    if bar_h > 0.0 {
        // In whole columns.
        let track = Rect::new(
            r.x + m.border + 2.0,
            r.bottom() - m.border - bar_h + 2.0,
            r.w - 2.0 * m.border - 4.0,
            bar_h - 4.0,
        );
        let target = if sub { crate::app::Scroll::PopupSub } else { crate::app::Scroll::Popup };
        super::scrollbar(ui, track, false, first as f32, shown as f32, cols as f32, target);
    }
    crate::motion::Motion::menu_end(ui.c, draw);
    (r, rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use model::{AutoPoint, Automation};

    /// A spike narrower than the 2 px the line is sampled at is drawn whole at every zoom, and a jump stays upright:
    /// sampled alone, the spike showed or not as the samples moved over it, so it twitched while a zoom eased.
    #[test]
    fn narrow_automation_spikes_are_drawn_whole_at_any_zoom() {
        let points = vec![
            AutoPoint::new(0.0, 0.0),
            AutoPoint::new(1.0, 0.0),
            AutoPoint::new(1.001, 1.0),
            AutoPoint::new(1.002, 0.0),
            AutoPoint::new(2.0, 0.0),
            AutoPoint::new(2.0, 0.5),
            AutoPoint::new(4.0, 0.5),
        ];
        let a =
            Automation { channel: 0, targets: vec![], points, header: vec![], tail: vec![], lfo: Default::default() };
        let y = |v: f64| 100.0 - 100.0 * v as f32;
        for step in 0..40 {
            // From about 20 to 60 px a beat, as an eased zoom passes through.
            let px = 20.0 + step as f32 * 1.013;
            let x_of = |b: f64| 3.7 + b as f32 * px;
            let sampled: Vec<(f32, f32)> = (0..=(4.0 * px / 2.0) as usize)
                .map(|k| {
                    let x = 3.7 + 2.0 * k as f32;
                    (x, y(a.value_at(f64::from((x - 3.7) / px)).unwrap_or(0.0)))
                })
                .collect();
            let pts = with_points(sampled, &a, (x_of(0.0), x_of(4.0)), x_of, y);
            let top = pts.iter().map(|p| p.1).fold(f32::MAX, f32::min);
            assert_eq!(top, y(1.0), "the spike's top at {px} px a beat");
            assert!(pts.windows(2).all(|w| w[0].0 <= w[1].0), "in x order");
            let jump: Vec<f32> = pts.iter().filter(|p| p.0 == x_of(2.0)).map(|p| p.1).collect();
            assert!(jump.contains(&y(0.0)) && jump.contains(&y(0.5)), "both sides of the jump at its x: {jump:?}");
        }
    }
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Centralized visual drag-and-drop previews: compact cursor card with zero lag/oscillation,
//! snapped Playlist placement preview with true sample duration, and valid/replace/invalid target feedback.

use std::rc::Rc;

use ui::{Color, Font, Rect};

use crate::app::{State, Win};
use crate::icons::{self, Icon};
use crate::playlist::{self as pl, PGeom, Wave};
use crate::views::browser::Item;

/// Offset from the pointer hotspot to the cursor preview card's top-left corner (logical px).
/// Keeps the pointer tip and target grid/track boundaries unobstructed.
pub const CARD_PIN: (f32, f32) = (14.0, 14.0);
const CARD_PAD_EDGE: f32 = 4.0;
const CARD_COMPACT_H: f32 = 24.0;
const CARD_SAMPLE_H: f32 = 38.0;
const CARD_SAMPLE_MIN_W: f32 = 148.0;
const CARD_SAMPLE_MAX_W: f32 = 200.0;
const CARD_GENERIC_MIN_W: f32 = 64.0;
const CARD_GENERIC_MAX_W: f32 = 212.0;
const CARD_WAVE_COLS: usize = 48;
const SHADOW_PAD_X: f32 = 3.0;
const SHADOW_PAD_BOTTOM: f32 = 6.0;

/// Semantic target feedback state for drag-and-drop destinations and the cursor card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DropStatus {
    #[default]
    Neutral,
    Valid,
    Replace,
    Invalid,
}

/// Visual item category carried by the active drag card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragKind {
    Sample,
    Pattern,
    Channel,
    Effect,
    Generator,
    Param,
    Container,
}

impl DragKind {
    pub fn from_item(item: &Item) -> Self {
        match item {
            Item::Sample(_) => Self::Sample,
            Item::Pattern(_) => Self::Pattern,
            Item::Channel(_) => Self::Channel,
            Item::Effect(_) => Self::Effect,
            Item::Generator(_) => Self::Generator,
            Item::Param(_, _) => Self::Param,
            Item::Container => Self::Container,
            Item::None | Item::File(_) | Item::History(_) | Item::Preset(_) => Self::Sample,
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::Sample => Icon::FileAudio,
            Self::Pattern => Icon::PianoRoll,
            Self::Channel => Icon::ChannelRack,
            Self::Effect | Self::Generator => Icon::Plug,
            Self::Param => Icon::MidiControl,
            Self::Container => Icon::Folder,
        }
    }
}

/// Fixed-size waveform summary sampled once from `Wave` so dragging performs zero per-frame allocations.
#[derive(Debug, Clone, PartialEq)]
pub struct DragWave {
    pub cols: [(f32, f32); CARD_WAVE_COLS],
}

impl DragWave {
    /// Summarize `wave` into `CARD_WAVE_COLS` min/max amplitude pairs in `[-1.0, 1.0]`.
    pub fn from_wave(wave: &Wave) -> Option<Self> {
        let len = wave.peaks.len();
        if len == 0 {
            return None;
        }
        let mut cols = [(0.0f32, 0.0f32); CARD_WAVE_COLS];
        for (i, slot) in cols.iter_mut().enumerate() {
            let start = i * len / CARD_WAVE_COLS;
            let end = ((i + 1) * len / CARD_WAVE_COLS).max(start + 1).min(len);
            if let Some((lo, hi)) = wave.range(start, end) {
                *slot = (lo.clamp(-1.0, 1.0), hi.clamp(-1.0, 1.0));
            }
        }
        Some(Self { cols })
    }
}

/// Immutable-during-motion snapshot of the dragged item shown beside the cursor.
#[derive(Debug, Clone, PartialEq)]
pub struct DragGhost {
    pub label: String,
    pub x: f32,
    pub y: f32,
    pub kind: DragKind,
    pub has_waveform: bool,
    pub wave_path: Option<String>,
    pub wave: Option<DragWave>,
    pub status: DropStatus,
}

impl DragGhost {
    pub fn new(label: String, x: f32, y: f32, kind: DragKind, wave_path: Option<String>) -> Self {
        let has_waveform = kind == DragKind::Sample || wave_path.is_some();
        Self {
            label,
            x,
            y,
            kind,
            has_waveform,
            wave_path,
            wave: None,
            status: DropStatus::Neutral,
        }
    }

    /// Resolve the cached waveform summary once when available.
    pub fn attach_wave(&mut self, wave: Option<&Rc<Wave>>) {
        if self.wave.is_none()
            && let Some(w) = wave
        {
            self.wave = DragWave::from_wave(w);
        }
    }
}

fn card_width(c: &mut ui::Canvas, label: &str, has_waveform: bool) -> f32 {
    let text_w = c.text_width(Font::new(12), label);
    if has_waveform {
        (text_w + 42.0)
            .clamp(CARD_SAMPLE_MIN_W, CARD_SAMPLE_MAX_W)
            .round()
    } else {
        (text_w + 38.0)
            .clamp(CARD_GENERIC_MIN_W, CARD_GENERIC_MAX_W)
            .round()
    }
}

fn card_height(has_waveform: bool) -> f32 {
    if has_waveform {
        CARD_SAMPLE_H
    } else {
        CARD_COMPACT_H
    }
}

/// Exact top-left-anchored rectangle for the drag card at pointer `(x, y)` inside `screen`.
fn card_rect(x: f32, y: f32, w: f32, h: f32, screen: (f32, f32)) -> Rect {
    let raw_x = (x + CARD_PIN.0).round();
    let raw_y = (y + CARD_PIN.1).round();
    let max_x = (screen.0 - w - CARD_PAD_EDGE).max(CARD_PAD_EDGE);
    let max_y = (screen.1 - h - CARD_PAD_EDGE).max(CARD_PAD_EDGE);
    Rect::new(raw_x.min(max_x), raw_y.min(max_y), w, h)
}

/// Conservative dirty rectangle covering the drag card and its shadow for partial damage tracking.
pub fn damage_bounds(x: f32, y: f32, has_waveform: bool, screen: (f32, f32)) -> Rect {
    let (min_w, max_w) = if has_waveform {
        (CARD_SAMPLE_MIN_W, CARD_SAMPLE_MAX_W)
    } else {
        (CARD_GENERIC_MIN_W, CARD_GENERIC_MAX_W)
    };
    let h = card_height(has_waveform);
    let raw_x = (x + CARD_PIN.0).round();
    let raw_y = (y + CARD_PIN.1).round();
    let min_clamped_x = (screen.0 - max_w - CARD_PAD_EDGE).max(CARD_PAD_EDGE);
    let max_clamped_right = (screen.0 - min_w - CARD_PAD_EDGE).max(CARD_PAD_EDGE) + min_w;
    let max_clamped_y = (screen.1 - h - CARD_PAD_EDGE).max(CARD_PAD_EDGE);
    let left = raw_x.min(min_clamped_x) - SHADOW_PAD_X;
    let top = raw_y.min(max_clamped_y);
    let right = (raw_x + max_w).max(max_clamped_right).min(screen.0) + SHADOW_PAD_X;
    Rect::new(
        left.max(0.0),
        top.max(0.0),
        (right - left.max(0.0)).max(max_w + 2.0 * SHADOW_PAD_X),
        h + SHADOW_PAD_BOTTOM,
    )
}

pub fn ghost_bounds(ghost: &DragGhost, screen: (f32, f32)) -> Rect {
    damage_bounds(ghost.x, ghost.y, ghost.has_waveform, screen)
}

/// Conservative dirty bounds for a card rendered at visual pose `(x, y, angle, zoom)`.
pub fn pose_bounds(
    x: f32,
    y: f32,
    has_waveform: bool,
    angle: f32,
    zoom: f32,
    screen: (f32, f32),
) -> Rect {
    let base = damage_bounds(x, y, has_waveform, screen);
    let subpixel = (x - x.round()).abs() >= 0.05 || (y - y.round()).abs() >= 0.05;
    if angle.abs() < 1e-4 && (zoom - 1.0).abs() < 1e-4 && !subpixel {
        return base;
    }
    let pad = 24.0;
    let left = (base.x - pad).max(0.0);
    let top = (base.y - pad).max(0.0);
    Rect::new(
        left,
        top,
        (base.right() + pad - left).max(base.w),
        (base.bottom() + pad - top).max(base.h),
    )
}

fn status_accent(t: &theme::Palette, status: DropStatus) -> Color {
    match status {
        DropStatus::Neutral => t.browser_tab_outline,
        DropStatus::Valid => t.accent,
        DropStatus::Replace => t.browser_search,
        DropStatus::Invalid => t.record,
    }
}

fn scale_alpha(color: Color, factor: f32) -> Color {
    color.with_alpha((f32::from(color.a) * factor.clamp(0.0, 1.0)).round() as u8)
}

/// Paints the active cursor preview card with smoothed follow, subtle tilt, and lift transition.
pub fn paint_cursor(ui: &mut crate::app::Ui, s: &State) {
    let Some(ghost) = &s.browser_drag else { return };
    let pose = s.motion.borrow_mut().drag_pose(s.screen);
    paint_card_pose(ui, ghost, pose);
}

/// Paints the natural release or cancel settle transition in window `win`.
pub fn paint_cancel(ui: &mut crate::app::Ui, s: &State, win: Option<Win>) {
    if let Some((ghost, pose)) = s.motion.borrow_mut().drag_release_frame(win, s.screen) {
        paint_card_pose(ui, &ghost, pose);
    }
}

/// Paints `ghost` using its smoothed visual `pose`. Uses direct rendering when stationary/unrotated
/// and a tight subpixel-interpolated sprite layer while gliding, tilting, or scaling for lift/release.
fn paint_card_pose(ui: &mut crate::app::Ui, ghost: &DragGhost, pose: crate::motion::DragPose) {
    let opacity = (0.90 * pose.alpha).clamp(0.0, 1.0);
    if opacity <= 0.01 {
        return;
    }
    let base_x = pose.x.round();
    let base_y = pose.y.round();
    let dx = pose.x - base_x;
    let dy = pose.y - base_y;
    if pose.angle.abs() < 1e-4
        && (pose.zoom - 1.0).abs() < 1e-4
        && dx.abs() < 0.05
        && dy.abs() < 0.05
    {
        paint_card_at(ui, ghost, base_x, base_y, opacity);
        return;
    }
    let w = card_width(ui.c, &ghost.label, ghost.has_waveform);
    let h = card_height(ghost.has_waveform);
    let card = card_rect(base_x, base_y, w, h, ui.c.size());
    let layer_rect = Rect::new(card.x - 4.0, card.y - 1.0, w + 8.0, h + 7.0);
    let layer = ui.c.begin_layer(layer_rect, true);
    paint_card_at(ui, ghost, base_x, base_y, 1.0);
    if let Some(sprite) = ui.c.take_layer(layer) {
        ui.c.sprite(
            &sprite,
            card.cx(),
            card.y + 3.0,
            pose.angle,
            pose.zoom,
            dx,
            dy,
            opacity,
        );
    }
}

/// Direct-rendered compact DAW preview card with subtle drop shadow, name, status indicator, and sample waveform.
pub fn paint_card(ui: &mut crate::app::Ui, ghost: &DragGhost, opacity: f32) {
    paint_card_at(ui, ghost, ghost.x, ghost.y, opacity);
}

fn paint_card_at(ui: &mut crate::app::Ui, ghost: &DragGhost, at_x: f32, at_y: f32, opacity: f32) {
    let opacity = opacity.clamp(0.0, 1.0);
    if opacity <= 0.01 {
        return;
    }
    let t = ui.t;
    let w = card_width(ui.c, &ghost.label, ghost.has_waveform);
    let h = card_height(ghost.has_waveform);
    let card = card_rect(at_x, at_y, w, h, ui.c.size());

    // Subtle multi-tier depth shadow below the card (strictly >= card.y so nothing bleeds above the card).
    for (dx, dy, grow_w, grow_h, a) in [(-2.0, 2.0, 4.0, 3.0, 26.0), (-1.0, 1.0, 2.0, 1.5, 44.0)] {
        let sh = Rect::new(card.x + dx, card.y + dy, card.w + grow_w, card.h + grow_h);
        ui.c.fill_rrect(
            sh,
            5.0,
            Color::rgb(0).with_alpha((a * opacity).round() as u8),
        );
    }

    let bg = match ghost.status {
        DropStatus::Invalid => t.browser_row_hi.shade(-0.08).mix(t.record, 0.08),
        DropStatus::Replace => t.browser_row_hi.shade(-0.03).mix(t.browser_search, 0.06),
        DropStatus::Valid => t.browser_row_hi.shade(-0.02).mix(t.accent, 0.05),
        DropStatus::Neutral => t.browser_row_hi.shade(-0.04),
    };
    let border = status_accent(t, ghost.status);
    let border_alpha = match ghost.status {
        DropStatus::Neutral => 0.72,
        DropStatus::Valid | DropStatus::Replace | DropStatus::Invalid => 0.94,
    };

    ui.c.fill_rrect(card, 4.0, bg.with_alpha((235.0 * opacity).round() as u8));
    ui.c.fill_rect(
        Rect::new(card.x + 2.0, card.y + 1.0, (card.w - 4.0).max(0.0), 1.0),
        t.tx(0xffffff).with_alpha((20.0 * opacity).round() as u8),
    );
    ui.c.stroke_rrect(
        card,
        4.0,
        1.0,
        border.with_alpha((245.0 * border_alpha * opacity).round() as u8),
    );

    ui.c.push_clip(card.inset(1.0));
    let header_h = if ghost.has_waveform {
        16.0
    } else {
        card.h - 2.0
    };
    let icon_rect = Rect::new(
        card.x + 6.0,
        card.y + ((header_h - 11.0) * 0.5).round(),
        11.0,
        11.0,
    );
    let icon_col = match ghost.status {
        DropStatus::Invalid => t.record,
        DropStatus::Replace => t.browser_search,
        _ if ghost.kind == DragKind::Sample => t.browser_search,
        _ => t.text_dim,
    };
    icons::draw(
        ui.c,
        ghost.kind.icon(),
        icon_rect,
        scale_alpha(icon_col, opacity),
    );

    let badge_w = if ghost.status == DropStatus::Neutral {
        0.0
    } else {
        14.0
    };
    let font = Font::new(12);
    let text_x = card.x + 21.0;
    let text_w = (card.w - 26.0 - badge_w).max(8.0);
    let text_y = card.y + ((header_h - ui.c.line_height(font)) * 0.5).round();
    let text_col = if ghost.status == DropStatus::Invalid {
        t.text_dim
    } else {
        t.glyph
    };
    ui.c.text_clip(
        font,
        text_x,
        text_y,
        text_w,
        scale_alpha(text_col, opacity),
        &ghost.label,
    );

    paint_status_glyph(ui.c, card, header_h, ghost.status, border, opacity);

    if ghost.has_waveform {
        let strip = Rect::new(
            card.x + 4.0,
            card.y + header_h + 1.0,
            (card.w - 8.0).max(4.0),
            card.h - header_h - 4.0,
        );
        paint_card_wave(ui.c, t, strip, ghost, opacity);
    }
    ui.c.pop_clip();
}

fn paint_status_glyph(
    c: &mut ui::Canvas,
    card: Rect,
    header_h: f32,
    status: DropStatus,
    color: Color,
    opacity: f32,
) {
    let cx = card.right() - 8.5;
    let cy = card.y + header_h * 0.5;
    let col = scale_alpha(color, opacity);
    match status {
        DropStatus::Neutral => {}
        DropStatus::Valid => {
            c.fill_rect(Rect::new(cx - 2.5, cy - 0.5, 5.0, 1.0), col);
            c.fill_rect(Rect::new(cx - 0.5, cy - 2.5, 1.0, 5.0), col);
        }
        DropStatus::Replace => {
            c.stroke_rrect(Rect::new(cx - 3.0, cy - 3.0, 6.0, 6.0), 3.0, 1.2, col);
        }
        DropStatus::Invalid => {
            c.line(cx - 2.5, cy - 2.5, cx + 2.5, cy + 2.5, 1.2, col);
            c.line(cx + 2.5, cy - 2.5, cx - 2.5, cy + 2.5, 1.2, col);
        }
    }
}

fn paint_card_wave(
    c: &mut ui::Canvas,
    t: &theme::Palette,
    strip: Rect,
    ghost: &DragGhost,
    opacity: f32,
) {
    if strip.w < 8.0 || strip.h < 6.0 {
        return;
    }
    c.fill_rrect(
        strip,
        2.0,
        t.sunken_dark.with_alpha((210.0 * opacity).round() as u8),
    );
    let mid_y = strip.cy();
    c.fill_rect(
        Rect::new(strip.x + 1.0, mid_y.round(), (strip.w - 2.0).max(0.0), 1.0),
        t.text_faint.with_alpha((48.0 * opacity).round() as u8),
    );
    let Some(wave) = &ghost.wave else { return };
    let inner_x = strip.x + 2.0;
    let inner_w = (strip.w - 4.0).max(1.0);
    let amp = (strip.h * 0.44).max(1.0);
    let wave_col = match ghost.status {
        DropStatus::Invalid => t.text_dim,
        DropStatus::Replace => t.browser_search.mix(t.glyph, 0.35),
        _ => t.h(0xd68863).mix(t.glyph, 0.2),
    };
    let bar_col = scale_alpha(wave_col.with_alpha(205), opacity);
    let step = inner_w / CARD_WAVE_COLS as f32;
    let bar_w = (step * 0.78).max(1.0);
    for (i, &(lo, hi)) in wave.cols.iter().enumerate() {
        let bx = inner_x + i as f32 * step;
        let top = (mid_y - hi * amp).min(mid_y - 0.5);
        let bot = (mid_y - lo * amp).max(mid_y + 0.5);
        c.fill_rect(Rect::new(bx, top, bar_w, (bot - top).max(1.0)), bar_col);
    }
}

/// Crisp, FL-style translucent clip placement cue for Patterns, Channels, Parameters, or pending drops.
pub fn paint_playlist_clip_cue(ui: &mut crate::app::Ui, r: Rect, alpha: f32, label: Option<&str>) {
    if r.w < 1.0 || r.h < 1.0 || alpha <= 0.0 {
        return;
    }
    let t = ui.t;
    let a = alpha.clamp(0.0, 1.0);
    let fill = t.accent.mix(t.tx(0xd8dee2), 0.55);
    let edge = t.accent;

    ui.c.fill_rrect(r, 2.0, fill.with_alpha((44.0 * a).round() as u8));
    if r.h >= 22.0 {
        let header_h = 13.0f32.min(r.h * 0.45);
        ui.c.fill_rect(
            Rect::new(r.x + 1.0, r.y + 1.0, (r.w - 2.0).max(0.0), header_h),
            fill.with_alpha((32.0 * a).round() as u8),
        );
        if let Some(name) = label
            && r.w >= 32.0
        {
            let font = Font::new(11);
            let ty = r.y + 1.0 + ((header_h - ui.c.line_height(font)) * 0.5).round();
            ui.c.text_clip(
                font,
                r.x + 5.0,
                ty,
                (r.w - 8.0).max(0.0),
                t.glyph.with_alpha((220.0 * a).round() as u8),
                name,
            );
        }
    }
    ui.c.stroke_rrect(r, 2.0, 1.0, edge.with_alpha((195.0 * a).round() as u8));
    // Crisp 2 px anchor on the snapped start tick.
    ui.c.fill_rect(
        Rect::new(r.x, r.y, 2.0f32.min(r.w), r.h),
        edge.with_alpha((235.0 * a).round() as u8),
    );
}

/// Paints the hovered Playlist drop preview: either replacing an existing audio clip or inserting a new snapped clip
/// with true duration and cached waveform.
pub(crate) fn paint_playlist_sample_preview(
    ui: &mut crate::app::Ui,
    s: &State,
    g: &PGeom,
    grid: Rect,
    preview: &crate::file_drop::Preview,
) {
    let t = ui.t;
    if let Some(clip_idx) = preview.replace_clip {
        if let Some(clip) = pl::clips(&s.session).get(clip_idx) {
            let r = g.clip_rect(clip).intersect(&grid);
            if !r.is_empty() {
                let c = t.browser_search;
                ui.c.push_clip(grid);
                ui.c.fill_rrect(r, 2.0, c.with_alpha(38));
                ui.c.stroke_rrect(r.inset(0.5), 2.0, 1.5, c.with_alpha(235));
                if r.w >= 54.0 && r.h >= 16.0 {
                    let pill = Rect::new(r.x + 3.0, r.y + 2.0, (r.w - 6.0).min(180.0), 13.0);
                    ui.c.fill_rrect(pill, 2.0, t.sunken_dark.with_alpha(215));
                    let f = Font::new(11);
                    let ty = pill.y + ((pill.h - ui.c.line_height(f)) * 0.5).round();
                    ui.c.text_clip(
                        f,
                        pill.x + 4.0,
                        ty,
                        (pill.w - 8.0).max(0.0),
                        c.mix(t.glyph, 0.3),
                        &format!("Replace: {}", preview.name),
                    );
                }
                ui.c.pop_clip();
            }
        }
        return;
    }

    if let Some(r) = crate::browser::playlist_drop_rect_precise(
        g,
        grid,
        preview.track,
        preview.precise_tick,
        preview.len_ticks,
    ) {
        ui.c.push_clip(grid);
        paint_playlist_clip_cue(ui, r, 1.0, Some(&preview.name));
        if let Some(wave) = &preview.wave
            && !wave.peaks.is_empty()
            && r.w >= 4.0
        {
            let body_top = if r.h >= 22.0 { r.y + 14.0 } else { r.y + 1.0 };
            let body_h = (r.bottom() - 1.0 - body_top).max(1.0);
            let middle = body_top + body_h * 0.5;
            let amplitude = (body_h * 0.44).max(1.0);
            let colour = t.glyph.with_alpha(200);
            let width = r.w.ceil().max(1.0) as usize;
            let clip_box = r.intersect(&grid);
            let start_col = ((clip_box.x - r.x).floor().max(0.0) as usize).min(width);
            let end_col = ((clip_box.right() - r.x).ceil().max(0.0) as usize).min(width);
            ui.c.push_clip(clip_box);
            for column in start_col..end_col {
                let start = column * wave.peaks.len() / width;
                let end = ((column + 1) * wave.peaks.len() / width)
                    .max(start + 1)
                    .min(wave.peaks.len());
                let Some((low, high)) = wave.range(start, end) else {
                    continue;
                };
                let x = r.x + column as f32 + 0.5;
                ui.c.line(
                    x,
                    middle - high.clamp(-1.0, 1.0) * amplitude,
                    x,
                    middle - low.clamp(-1.0, 1.0) * amplitude,
                    1.0,
                    colour,
                );
            }
            ui.c.pop_clip();
        }
        ui.c.pop_clip();
    }
}

/// Subtle row band highlight on the targeted Playlist track inside the grid.
pub fn paint_playlist_track_row_highlight(
    ui: &mut crate::app::Ui,
    s: &State,
    g: &PGeom,
    grid: Rect,
) {
    let Some(track) = s.drop_track else { return };
    if track >= pl::TRACKS {
        return;
    }
    let y0 = g.y_of(track).max(grid.y);
    let y1 = g.y_of(track + 1).min(grid.bottom());
    if y1 <= y0 {
        return;
    }
    let (col, a) = match s.drop_status {
        DropStatus::Valid => (ui.t.accent, 14),
        DropStatus::Replace => (ui.t.browser_search, 16),
        DropStatus::Invalid => (ui.t.record, 22),
        DropStatus::Neutral => return,
    };
    ui.c.fill_rect(Rect::new(grid.x, y0, grid.w, y1 - y0), col.with_alpha(a));
}

/// Discrete indicator on the targeted Playlist track header.
pub fn paint_playlist_track_header_highlight(
    ui: &mut crate::app::Ui,
    s: &State,
    row: u16,
    hr: Rect,
) {
    if s.drop_track != Some(row) {
        return;
    }
    let (col, fill_a, bar_a) = match s.drop_status {
        DropStatus::Valid => (ui.t.accent, 22, 230),
        DropStatus::Replace => (ui.t.browser_search, 24, 235),
        DropStatus::Invalid => (ui.t.record, 24, 225),
        DropStatus::Neutral => return,
    };
    ui.c.fill_rect(hr, col.with_alpha(fill_a));
    ui.c.fill_rect(Rect::new(hr.x, hr.y, 2.5, hr.h), col.with_alpha(bar_a));
}

/// Paints target outlines/bars for Channel Rack, Mixer, Playlist transfers, or Hosted plugin windows.
pub fn paint_drop_targets(ui: &mut crate::app::Ui, s: &State, win: Win) {
    let t = ui.t;
    let status_col = match s.drop_status {
        DropStatus::Replace => t.browser_search,
        DropStatus::Invalid => t.record,
        _ => t.accent,
    };
    if win == Win::ChannelRack {
        if let Some((_, r)) = s.drop_on.filter(|(w, _)| *w == win) {
            if r.h <= 3.0 {
                ui.c.fill_rect(r, status_col);
                // Crisp end-caps make insertion position unmistakable between channels.
                ui.c.fill_rect(
                    Rect::new(r.x, (r.y - 2.0).max(0.0), 3.0, r.h + 4.0),
                    status_col,
                );
            } else {
                ui.c.fill_rrect(r.inset(1.0), 2.0, status_col.with_alpha(28));
                ui.c.stroke_rrect(r.inset(1.0), 2.0, 1.5, status_col);
            }
        }
        return;
    }
    let glows = s.motion.borrow_mut().drop_glows(s.drop_on, win);
    let label = s.browser_drag.as_ref().map(|g| g.label.as_str());
    for (r, a) in glows {
        if win == Win::Playlist {
            paint_playlist_clip_cue(ui, r, a, label);
        } else {
            ui.c.fill_rrect(r, 2.0, status_col.with_alpha((a * 28.0) as u8));
            ui.c.stroke_rrect(
                r.inset(0.75),
                2.0,
                1.5,
                status_col.with_alpha((a * 215.0) as u8),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_wave_buckets_preserve_extrema_without_distortion() {
        let mut peaks = vec![(0.0f32, 0.0f32); 96];
        peaks[10] = (-0.8, 0.9);
        peaks[80] = (-0.4, 0.6);
        let wave = Wave::new(48_000, 96 * 64, 64, peaks);
        let summary = DragWave::from_wave(&wave).expect("non-empty wave produces fixed buckets");
        assert_eq!(summary.cols[5], (-0.8, 0.9));
        assert_eq!(summary.cols[40], (-0.4, 0.6));
    }

    #[test]
    fn card_tracks_cursor_directly_and_stays_inside_screen() {
        let r1 = card_rect(100.0, 200.0, 160.0, 38.0, (1920.0, 1080.0));
        assert_eq!((r1.x, r1.y), (114.0, 214.0));
        let r2 = card_rect(1900.0, 1060.0, 160.0, 38.0, (1920.0, 1080.0));
        assert!(r2.right() <= 1920.0 - CARD_PAD_EDGE);
        assert!(r2.bottom() <= 1080.0 - CARD_PAD_EDGE);
        let bounds = damage_bounds(100.0, 200.0, true, (1920.0, 1080.0));
        assert!(
            bounds.y >= 214.0,
            "shadow and card do not extend above CARD_PIN.1"
        );
    }
}

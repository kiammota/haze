// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Channel rack window: a floating, resizable child window.
// spec: ui/channel-rack.md

use ui::{Color, Font, Rect};

use super::{rgb, FrameInfo};
use crate::app::{Action, Live, Scroll, State, Ui, Win};
use crate::clip_colors::NAME_MIX;
use crate::icons::{self, Icon};
use crate::knobs::KnobId;
pub use crate::rack::{DEFAULT_SIZE, MIN_H, ROW_H, STEP_W};
use crate::rack::{self as rk, FillHit, FillType, Tab};

/// Space above the first row and below the last one inside the rows panel.
const PAD: f32 = 18.0;
/// Graph editor panel height (§14), its tab row included.
pub const GRAPH_H: f32 = 240.0;
const GRAPH_TABS_H: f32 = 20.0;
/// Advanced fill dialog size (§22, Haze layout).
pub const FILL_W: f32 = 285.0;
pub const FILL_H: f32 = 446.0;

/// Horizontal layout of a row (§3, §17): the name button width and the mixer column move everything right of them.
#[derive(Debug, Clone, Copy)]
pub struct Cols {
    /// Shift of the name button's left edge (the mixer column hidden moves it left).
    pub name_x: f32,
    pub name_w: f32,
    /// Shift of everything right of the name button against the default layout.
    pub dx: f32,
    pub slot_x: f32,
    pub step_x: f32,
    /// Extra width of loop mode (§15).
    pub loop_w: f32,
}

pub fn cols(s: &State) -> Cols {
    let mix_off = if s.rack.show_mixer { 0.0 } else { rk::MIX_W };
    let name_w = (rk::NAME_W * s.rack.name_pct as f32 / 100.0).round();
    let dx = name_w - rk::FL_NAME_W - mix_off;
    Cols {
        name_x: 108.0 - mix_off,
        name_w,
        dx,
        slot_x: 200.0 + dx,
        step_x: 217.0 + dx,
        loop_w: if rk::loop_boxes(s) { rk::LOOP_W } else { 0.0 },
    }
}

/// Width of a window showing one step (§5: W = 259 + 16·(n − 1) in the default layout).
pub fn base_w(s: &State) -> f32 {
    let c = cols(s);
    259.0 + c.dx + c.loop_w
}

/// Smallest width (Haze's; FL's is 4 steps, §5): four beats of the project's signature, and never under the
/// default 16 steps, below which the title bar's right group runs into the speaker and the "Channel rack" title.
pub fn min_w(s: &State) -> f32 {
    let steps = (4 * rk::beat_steps(&s.session)).max(16);
    let step_min = base_w(s) + STEP_W * (steps - 1) as f32;
    // Leave room for the shared window buttons and the rack's title controls.
    let extra_steps = ((480.0 - step_min) / STEP_W).ceil().max(0.0);
    step_min + extra_steps * STEP_W
}

/// Snap a dragged size so whole steps and rows appear (§5), at least [`min_w`] and one row.
pub fn snap_size(s: &State, w: f32, h: f32) -> (f32, f32) {
    let b = base_w(s);
    let w = b + STEP_W * ((w - b) / STEP_W).round();
    let h = 96.0 + ROW_H * ((h - 96.0) / ROW_H).round();
    (w.max(min_w(s)), h.max(MIN_H))
}

/// Whether every note of channel `ch` in the pattern is a plain step (§6: otherwise the row shows
/// the mini piano roll even in step mode).
fn plain_steps(notes: &[model::Note], ch: u16) -> bool {
    notes
        .iter()
        .filter(|n| n.channel == ch)
        .all(|n| n.length == 0 && n.key == 60)
}

/// The window's outer rectangle (clamped on drag and resize through `win_clamp`, like the other floating windows).
pub fn rect(s: &State) -> Rect {
    // A detached rack is positioned within its native surface by `on_surface`.
    if s.is_detached(Win::ChannelRack) {
        s.wins[3].rect
    } else {
        s.win_rect(Win::ChannelRack)
    }
}

/// Where the window paints: its rect and the graph editor, which hangs below it (§14).
pub fn paint_area(s: &State) -> Rect {
    match graph_rect(s) {
        Some(g) => rect(s).union(&g.outset(2.0)),
        None => rect(s),
    }
}

/// Everything the window can paint or hit (incl. the resize zones past its edges and the graph editor, which hangs
/// below the window, §14).
pub fn bounds(s: &State) -> Rect {
    let r = rect(s).outset(4.0);
    match graph_rect(s) {
        Some(g) => r.union(&g.outset(2.0)),
        None => r,
    }
}

/// Inside of the rows panel (§1: border at x 4 and W−6, y 29 and H−30).
pub fn panel(win: Rect) -> Rect {
    Rect::span(
        win.x + 8.0,
        win.right() - 8.0,
        win.y + 30.0,
        win.bottom() - 30.0,
    )
}

/// Steps that fit the visible window width (§3: 16 at the default width, 36 at 819 px).
pub fn visible_steps(s: &State) -> u32 {
    (((rect(s).w - base_w(s)) / STEP_W).floor() as i32 + 1).max(1) as u32
}

/// A shown row: its channel, the content offset of its name button top, and whether it is zipped (§17).
#[derive(Debug, Clone, Copy)]
pub struct RowPos {
    pub row: usize,
    pub top: f32,
    pub zipped: bool,
}

impl RowPos {
    pub fn pitch(&self) -> f32 {
        if self.zipped { rk::ZIP_H } else { ROW_H }
    }
}

pub fn layout(s: &State) -> Vec<RowPos> {
    let mut y = PAD + 2.0;
    rk::shown(&s.session)
        .into_iter()
        .map(|row| {
            let zipped = s
                .session
                .project
                .channels
                .get(row)
                .is_some_and(|c| c.rack.zipped);
            let p = RowPos {
                row,
                top: y,
                zipped,
            };
            y += p.pitch();
            p
        })
        .collect()
}

/// Height of the shown rows.
pub fn rows_h(s: &State) -> f32 {
    layout(s).iter().map(RowPos::pitch).sum()
}

/// Height of all rows plus the padding (content pixels for the vertical scroll bar).
pub fn content_h(s: &State) -> f32 {
    rows_h(s) + 2.0 * PAD
}

fn scroll(s: &State) -> f32 {
    let inner = panel(rect(s));
    s.rack_scroll.clamp(0.0, (content_h(s) - inner.h).max(0.0))
}

/// Screen y of a row's name button top.
fn row_y(s: &State, p: &RowPos) -> f32 {
    rect(s).y + 30.0 + p.top - scroll(s) - 2.0
}

/// The channel row at screen y `y` (inside the rows panel), if any.
pub fn row_at(s: &State, y: f32) -> Option<usize> {
    let inner = panel(rect(s));
    if y < inner.y || y >= inner.bottom() {
        return None;
    }
    layout(s)
        .into_iter()
        .find(|p| {
            let band = row_y(s, p) - (ROW_H - 22.0) / 2.0;
            y >= band && y < band + p.pitch()
        })
        .map(|p| p.row)
}

/// The name button of row `r` when it is shown.
pub fn name_rect(s: &State, r: usize) -> Option<Rect> {
    let p = layout(s).into_iter().find(|p| p.row == r)?;
    let c = cols(s);
    let ry = row_y(s, &p);
    Some(Rect::new(rect(s).x + c.name_x, ry, c.name_w, 26.0))
}

/// The step column under screen x `x` (any row), if inside the step area.
pub fn step_at(s: &State, x: f32) -> Option<u32> {
    let c = cols(s);
    let f = (x - (rect(s).x + c.step_x) + sx(s)) / STEP_W;
    (f >= 0.0).then_some(f as u32)
}

/// Horizontal step scroll in pixels.
fn sx(s: &State) -> f32 {
    let shown = visible_steps(s);
    let total = rk::pattern_steps(&s.session).max(shown) + 256;
    s.rack_scroll_x
        .clamp(0.0, ((total - shown) as f32 * STEP_W).max(0.0))
}

/// Name width that fits the longest channel name (Options > Channel button width > Size to fit).
pub fn fit_name_w(s: &State) -> f32 {
    let longest = s
        .session
        .project
        .channels
        .iter()
        .map(|c| c.name.as_deref().unwrap_or("Channel 00").chars().count())
        .max()
        .unwrap_or(8);
    (longest as f32 * 7.5 + 14.0).max(40.0)
}

/// Graph editor panel (§14) under the focused row: steps area wide, `GRAPH_H` tall.
pub fn graph_rect(s: &State) -> Option<Rect> {
    if !s.rack.graph_open || !s.shown(Win::ChannelRack) || s.wins[3].mini {
        return None;
    }
    if s.dock_manages(Win::ChannelRack) {
        let r = s.dock_rect(Win::ChannelRack)?;
        let height = GRAPH_H.min((r.h - 48.0).max(0.0) * 0.5);
        if height < 40.0 || r.w < 80.0 {
            return None;
        }
        return Some(Rect::new(
            r.x + 4.0,
            r.bottom() - height - 22.0,
            r.w - 8.0,
            height,
        ));
    }
    let p = layout(s)
        .into_iter()
        .find(|p| p.row == s.selected_channel && !p.zipped)?;
    let c = cols(s);
    let x = rect(s).x + c.step_x - 2.0;
    let w = visible_steps(s) as f32 * STEP_W + 3.0;
    Some(Rect::new(x, row_y(s, &p) + 27.0, w, GRAPH_H))
}

/// The columns of the steps playing at ticks `a` and `b` in pattern mode, when they differ: lit steps down the
/// column and the footer marker (§16) are all that a new step changes.
pub fn step_columns(s: &State, a: f64, b: f64) -> Vec<Rect> {
    let per_step = f64::from(rk::per_step(&s.session).max(1));
    let len = rk::pattern_steps(&s.session).max(1);
    let step = |t: f64| (t / per_step).floor().max(0.0) as u32 % len;
    let (ka, kb) = (step(a), step(b));
    if ka == kb {
        return Vec::new();
    }
    let win = rect(s);
    let inner = panel(win);
    let x0 = win.x + cols(s).step_x - sx(s);
    let bottom = win.bottom() - 22.0;
    [ka, kb]
        .into_iter()
        .map(|k| {
            Rect::new(
                x0 + STEP_W * k as f32 - 2.0,
                inner.y,
                STEP_W + 1.0,
                bottom - inner.y,
            )
        })
        .collect()
}

/// The bars area of the graph editor (above its tab row).
pub fn graph_bars(s: &State) -> Option<Rect> {
    graph_rect(s).map(|g| Rect::new(g.x, g.y + 2.0, g.w, g.h - GRAPH_TABS_H - 4.0))
}

mod controls;
mod fill;
pub(crate) mod insertion;
mod frame;
mod graph;
mod title;

use controls::{add_button, name_wave, shorten, spin_mark, step_button};
pub use controls::insert_name;
pub use fill::paint_fill;
pub use frame::paint;
use graph::{graph_editor, mini_roll};
use title::title_bar;

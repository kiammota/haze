// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Interactive view of an immutable oscillator table. Editing stays on the UI
//! thread and produces one revision-checked publication when the stroke ends.

use std::cell::RefCell;

use dsp::wavetable::{MAX_SOURCE_AMPLITUDE, TABLE_SIZE, Wavetable};
use theme::Palette;
use ui::{Canvas, Font, Rect};

// More layers make adjacent waveforms indistinguishable at the editor's height.
const MAX_LAYERS: usize = 17;
const SURFACE_RAILS: usize = 9;
const HIT_DISTANCE: f32 = 12.0;

#[derive(Debug, PartialEq)]
pub(super) enum WaveAction {
    None,
    BeginSelect(f32),
    Select(f32),
    SelectOnce(f32),
    EndSelect,
    Commit {
        frame: usize,
        samples: Vec<f32>,
        revision: u64,
    },
    Import,
    CycleFrameSize,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    TwoD,
    ThreeD,
}

#[derive(Clone, Copy)]
struct Layout {
    modes: [Rect; 2],
    draw: Rect,
    import: Rect,
    size: Rect,
    plot: Rect,
    rail: Rect,
}

impl Layout {
    fn new(bounds: Rect) -> Self {
        let unit = (bounds.w / 420.0).clamp(0.0, 1.0);
        let button = |right: f32, width: f32| {
            Rect::new(
                bounds.right() - right * unit,
                bounds.y + 3.0,
                width * unit,
                22.0_f32.min(bounds.h),
            )
        };
        let size = button(78.0, 74.0);
        let import = button(137.0, 55.0);
        let draw = button(187.0, 46.0);
        let three = button(224.0, 33.0);
        let two = button(261.0, 33.0);
        let plot = Rect::new(
            bounds.x + 7.0,
            bounds.y + 30.0,
            (bounds.w - 14.0).max(0.0),
            (bounds.h - 55.0).max(0.0),
        );
        let rail = Rect::new(
            plot.x + 5.0,
            plot.bottom() + 3.0,
            (plot.w - 10.0).max(0.0),
            19.0,
        );
        Self {
            modes: [two, three],
            draw,
            import,
            size,
            plot,
            rail,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Point {
    x: f32,
    y: f32,
}

struct Layer {
    position: f32,
    points: Vec<Point>,
    rails: [Point; SURFACE_RAILS],
}

#[derive(Default)]
struct Geometry {
    layers: Vec<Layer>,
    selected: Vec<Point>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct CacheKey {
    table: usize,
    revision: u64,
    local: u64,
    position: u32,
    bounds: [u32; 4],
    mode: Mode,
}

#[derive(Default)]
struct Cache {
    key: Option<CacheKey>,
    geometry: Geometry,
    scale_key: Option<(usize, u64)>,
    scale: f32,
}

impl Cache {
    fn scale(&mut self, table: &Wavetable, revision: u64) -> f32 {
        let key = (std::ptr::from_ref(table) as usize, revision);
        if self.scale_key != Some(key) {
            self.scale = display_scale(table);
            self.scale_key = Some(key);
        }
        self.scale
    }
}

struct Stroke {
    frame: usize,
    samples: Vec<f32>,
    previous: usize,
    revision: u64,
    scale: f32,
}

enum Capture {
    Rail,
    Surface { start: Point, position: f32 },
    Stroke(Stroke),
}

/// The same view handles native and hosted input. Each oscillator passes its
/// own table and revision. Cancel capture before switching oscillators.
#[derive(Default)]
pub(super) struct WaveView {
    mode: Mode,
    draw: bool,
    capture: Option<Capture>,
    local: u64,
    cache: RefCell<Cache>,
}

fn unit(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn frame_at(position: f32, count: usize) -> usize {
    (unit(position) * count.saturating_sub(1) as f32).round() as usize
}

fn frame_position(frame: usize, count: usize) -> f32 {
    frame.min(count.saturating_sub(1)) as f32 / count.saturating_sub(1).max(1) as f32
}

/// Sample periodically, including the endpoint so the drawn period closes.
fn sample(samples: &[f32], phase: f32) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let p = unit(phase) * samples.len() as f32;
    let a = p as usize % samples.len();
    let b = (a + 1) % samples.len();
    let frac = p.fract();
    let v = samples[a] + (samples[b] - samples[a]) * frac;
    if v.is_finite() { v } else { 0.0 }
}

/// Use one vertical scale for the whole bank. Imported periods may exceed
/// unity, and clipping their display would hide real shape and amplitude.
fn display_scale(table: &Wavetable) -> f32 {
    (0..table.len())
        .filter_map(|index| table.frame(index))
        .flatten()
        .map(|value| value.abs())
        .filter(|value| value.is_finite())
        .fold(1.0_f32, f32::max)
        .min(MAX_SOURCE_AMPLITUDE)
}

/// Orthographic projection of phase, frame position and amplitude. Reserve
/// screen space for depth in both axes so wide editors retain a visible tilt.
struct Projection {
    plot: Rect,
    width: f32,
    height: f32,
    depth_x: f32,
    depth_y: f32,
}

impl Projection {
    fn new(plot: Rect, mode: Mode) -> Self {
        let (depth_x, depth_y) = if mode == Mode::ThreeD {
            ((plot.w * 0.32).min(plot.h * 1.55), plot.h * 0.43)
        } else {
            (0.0, 0.0)
        };
        Self {
            plot,
            width: (plot.w - depth_x - 12.0).max(0.0),
            height: (plot.h - depth_y - 12.0).max(0.0),
            depth_x,
            depth_y,
        }
    }

    fn point(&self, position: f32, phase: f32, value: f32) -> Point {
        let depth = unit(position);
        Point {
            x: self.plot.x + 6.0 + self.depth_x * depth + unit(phase) * self.width,
            y: self.plot.y
                + 6.0
                + self.depth_y * (1.0 - depth)
                + self.height * (0.5 - value.clamp(-1.0, 1.0) * 0.46),
        }
    }
}

fn projection(plot: Rect, mode: Mode, position: f32, phase: f32, value: f32) -> Point {
    Projection::new(plot, mode).point(
        if mode == Mode::ThreeD { position } else { 0.0 },
        phase,
        value,
    )
}

/// Preserve peaks that fall between display columns, including for dense frames
/// viewed in perspective. Extrema are emitted in phase order.
fn path(
    plot: Rect,
    mode: Mode,
    position: f32,
    steps: usize,
    mut value: impl FnMut(f32) -> f32,
) -> Vec<Point> {
    let intervals = steps.saturating_sub(1).max(1);
    let mut points = Vec::with_capacity(steps);
    let mut previous = value(0.0);
    points.push(projection(plot, mode, position, 0.0, previous));
    for column in 0..intervals {
        let start = column as f32 / intervals as f32;
        let end = (column + 1) as f32 / intervals as f32;
        let next = value(end);
        let mut low = (start, previous.min(next));
        let mut high = (start, previous.max(next));
        let first = (start * TABLE_SIZE as f32).floor() as usize + 1;
        let last = (end * TABLE_SIZE as f32).ceil() as usize;
        let mut found_low = false;
        let mut found_high = false;
        for i in first..last {
            let phase = i as f32 / TABLE_SIZE as f32;
            let v = value(phase);
            if v < low.1 {
                low = (phase, v);
                found_low = true;
            }
            if v > high.1 {
                high = (phase, v);
                found_high = true;
            }
        }
        if found_low && found_high {
            let (a, b) = if low.0 < high.0 {
                (low, high)
            } else {
                (high, low)
            };
            points.push(projection(plot, mode, position, a.0, a.1));
            points.push(projection(plot, mode, position, b.0, b.1));
        } else if found_low {
            points.push(projection(plot, mode, position, low.0, low.1));
        } else if found_high {
            points.push(projection(plot, mode, position, high.0, high.1));
        }
        points.push(projection(plot, mode, position, end, next));
        previous = next;
    }
    points
}

fn morph(table: &Wavetable, position: f32, phase: f32) -> f32 {
    let p = unit(position) * table.len().saturating_sub(1) as f32;
    let a = p as usize;
    let b = (a + 1).min(table.len().saturating_sub(1));
    let x = table.frame(a).map_or(0.0, |f| sample(f, phase));
    let y = table.frame(b).map_or(0.0, |f| sample(f, phase));
    x + (y - x) * p.fract()
}

fn geometry(
    plot: Rect,
    mode: Mode,
    table: &Wavetable,
    position: f32,
    scale: f32,
    stroke: Option<&Stroke>,
) -> Geometry {
    let mut layers = Vec::new();
    if mode == Mode::ThreeD && table.len() > 1 {
        let count = table.len().min(MAX_LAYERS);
        // Back to front. Frame indices remain real even when the bank is large.
        for i in (0..count).rev() {
            let frame = (i as f32 * (table.len() - 1) as f32 / (count - 1) as f32).round() as usize;
            let p = frame_position(frame, table.len());
            let source = table.frame(frame).unwrap_or_default();
            let points = path(plot, mode, p, 97, |phase| sample(source, phase) / scale);
            let projection = Projection::new(plot, mode);
            let rails = std::array::from_fn(|rail| {
                let phase = rail as f32 / (SURFACE_RAILS - 1) as f32;
                projection.point(p, phase, sample(source, phase) / scale)
            });
            layers.push(Layer {
                position: p,
                points,
                rails,
            });
        }
    }
    let steps = if mode == Mode::TwoD {
        (plot.w.ceil() as usize + 1).clamp(64, 513)
    } else {
        129
    };
    let selected = path(plot, mode, position, steps, |phase| {
        stroke.map_or_else(
            || morph(table, position, phase),
            |s| sample(&s.samples, phase),
        ) / scale
    });
    Geometry { layers, selected }
}

fn distance_to_segment(p: Point, a: Point, b: Point) -> f32 {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let length = dx * dx + dy * dy;
    let t = if length > 0.0 {
        (((p.x - a.x) * dx + (p.y - a.y) * dy) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p.x - a.x - t * dx).powi(2) + (p.y - a.y - t * dy).powi(2)
}

fn path_distance(p: Point, points: &[Point]) -> f32 {
    points
        .windows(2)
        .map(|w| distance_to_segment(p, w[0], w[1]))
        .fold(f32::INFINITY, f32::min)
}

fn draw_path(c: &mut Canvas, points: &[Point], width: f32, color: theme::Color) {
    let coordinates: Vec<_> = points.iter().map(|p| (p.x, p.y)).collect();
    c.polyline_smooth(&coordinates, width, color);
}

fn draw_grid(c: &mut Canvas, t: &Palette, plot: Rect, mode: Mode) {
    let grid = t.text_dim.with_alpha(38);
    if mode == Mode::ThreeD {
        // Draw the floor in the same projection as the waveform. The rails
        // identify phase and the cross lines identify frame position.
        let projection = Projection::new(plot, mode);
        for i in 0..=8 {
            let phase = i as f32 / 8.0;
            let front = projection.point(0.0, phase, -1.0);
            let back = projection.point(1.0, phase, -1.0);
            c.line(front.x, front.y, back.x, back.y, 1.0, grid);
        }
        for i in 0..=4 {
            let depth = i as f32 / 4.0;
            let left = projection.point(depth, 0.0, -1.0);
            let right = projection.point(depth, 1.0, -1.0);
            c.line(left.x, left.y, right.x, right.y, 1.0, grid);
        }
    } else {
        for i in 1..4 {
            let y = plot.y + plot.h * i as f32 / 4.0;
            c.line(plot.x, y, plot.right(), y, 1.0, grid);
        }
        for i in 1..8 {
            let x = plot.x + plot.w * i as f32 / 8.0;
            c.line(x, plot.y, x, plot.bottom(), 1.0, grid);
        }
    }
}

fn draw_surface(c: &mut Canvas, t: &Palette, layers: &[Layer]) {
    let mut previous: Option<&Layer> = None;
    for layer in layers {
        if let Some(back) = previous {
            // A subtle fill separates adjacent periods without hiding their
            // shape. Paths are ordered from the rear of the table to the front.
            let outline: Vec<_> = back
                .points
                .iter()
                .chain(layer.points.iter().rev())
                .map(|p| (p.x, p.y))
                .collect();
            let shade = t.accent.mix(t.sunken_dark, 0.25 + layer.position * 0.25);
            c.fill_polygon(&outline, shade.with_alpha(58));
        }
        let near = 1.0 - layer.position;
        let color = t
            .accent
            .mix(t.text_dim, 0.55)
            .with_alpha((65.0 + 75.0 * near) as u8);
        draw_path(c, &layer.points, 1.1, color);
        previous = Some(layer);
    }
    if layers.len() < 2 {
        return;
    }
    for rail in 0..SURFACE_RAILS {
        let points: Vec<_> = layers.iter().map(|layer| layer.rails[rail]).collect();
        draw_path(c, &points, 0.9, t.accent.with_alpha(48));
    }
}

impl Stroke {
    fn point(&mut self, plot: Rect, x: f32, y: f32) {
        let index = (unit((x - plot.x - 6.0) / (plot.w - 12.0).max(1.0))
            * self.samples.len().saturating_sub(1) as f32)
            .round() as usize;
        let value =
            ((plot.cy() - y) / ((plot.h - 12.0).max(1.0) * 0.46)).clamp(-1.0, 1.0) * self.scale;
        let previous = self.previous;
        let old = self.samples[previous];
        let (a, b) = (previous.min(index), previous.max(index));
        for (i, point) in self.samples[a..=b].iter_mut().enumerate() {
            let index_at = a + i;
            let mix = if previous == index {
                1.0
            } else {
                (index_at as f32 - previous as f32) / (index as f32 - previous as f32)
            };
            *point = old + (value - old) * mix;
        }
        self.previous = index;
    }
}

impl WaveView {
    fn touch(&mut self) {
        self.local = self.local.wrapping_add(1);
    }

    pub(super) fn revision(&self) -> u64 {
        self.local
    }

    pub(super) fn captured(&self) -> bool {
        self.capture.is_some()
    }

    fn key(&self, plot: Rect, table: &Wavetable, position: f32, revision: u64) -> CacheKey {
        CacheKey {
            table: std::ptr::from_ref(table) as usize,
            revision,
            local: self.local,
            position: unit(position).to_bits(),
            bounds: [
                plot.x.to_bits(),
                plot.y.to_bits(),
                plot.w.to_bits(),
                plot.h.to_bits(),
            ],
            mode: self.mode,
        }
    }

    pub(super) fn paint(
        &self,
        c: &mut Canvas,
        t: &Palette,
        bounds: Rect,
        source: (&Wavetable, u64),
        position: f32,
        frame_size: usize,
    ) {
        let (table, revision) = source;
        if bounds.is_empty() {
            return;
        }
        let layout = Layout::new(bounds);
        let scale = self.cache.borrow_mut().scale(table, revision);
        c.fill_rrect(bounds, 2.0, t.sunken_dark);
        c.fill_rect(
            Rect::new(bounds.x + 1.0, bounds.y + 1.0, bounds.w - 2.0, 28.0),
            t.sunken_dark.mix(t.window_body, 0.22),
        );
        c.fill_rect(
            Rect::new(bounds.x + 1.0, bounds.y + 1.0, 3.0, 28.0),
            t.accent,
        );
        c.line(
            bounds.x + 1.0,
            bounds.y + 29.0,
            bounds.right() - 1.0,
            bounds.y + 29.0,
            1.0,
            t.text.with_alpha(26),
        );
        c.stroke_rrect(bounds, 2.0, 1.0, t.text.with_alpha(34));
        let font = Font::new(10).bold();
        c.text(font, bounds.x + 10.0, bounds.y + 9.0, t.text, "WAVETABLE");
        if scale > 1.001 {
            c.text(
                font,
                bounds.x + 86.0,
                bounds.y + 9.0,
                t.accent,
                &format!("±{scale:.1}"),
            );
        }
        for (rect, label, active) in [
            (layout.modes[0], "2D", self.mode == Mode::TwoD),
            (layout.modes[1], "3D", self.mode == Mode::ThreeD),
            (layout.draw, "DRAW", self.draw),
            (layout.import, "IMPORT", false),
        ] {
            c.fill_rrect(
                rect,
                1.5,
                if active {
                    t.accent.with_alpha(32)
                } else {
                    t.sunken_dark
                },
            );
            c.stroke_rrect(
                rect,
                1.5,
                1.0,
                if active {
                    t.accent
                } else {
                    t.text.with_alpha(32)
                },
            );
            c.text_center(font, rect, if active { t.text } else { t.text_dim }, label);
        }
        c.fill_rrect(layout.size, 1.5, t.sunken_dark);
        c.stroke_rrect(layout.size, 1.5, 1.0, t.text.with_alpha(32));
        c.text_center(font, layout.size, t.text_dim, &format!("SIZE {frame_size}"));

        let plot = layout.plot;
        c.push_clip(plot);
        draw_grid(c, t, plot, self.mode);

        let key = self.key(plot, table, position, revision);
        let mut cache = self.cache.borrow_mut();
        if cache.key != Some(key) {
            let stroke = match self.capture.as_ref() {
                Some(Capture::Stroke(s)) => Some(s),
                _ => None,
            };
            cache.geometry = geometry(plot, self.mode, table, position, scale, stroke);
            cache.key = Some(key);
        }
        if self.mode == Mode::ThreeD {
            draw_surface(c, t, &cache.geometry.layers);
            // Separate the selected/interpolated period from crossing wires.
            draw_path(
                c,
                &cache.geometry.selected,
                4.0,
                t.sunken_dark.with_alpha(215),
            );
            draw_path(c, &cache.geometry.selected, 2.1, t.accent);
        } else {
            draw_path(c, &cache.geometry.selected, 3.6, t.accent.with_alpha(48));
            draw_path(c, &cache.geometry.selected, 1.8, t.accent.mix(t.text, 0.22));
        }
        drop(cache);
        c.pop_clip();

        let rail = layout.rail;
        let y = rail.cy();
        c.line(rail.x, y, rail.right(), y, 2.0, t.text_dim.with_alpha(95));
        if table.len() > 1 {
            for i in 0..table.len().min(32) {
                let p = i as f32 / (table.len().min(32) - 1) as f32;
                let x = rail.x + p * rail.w;
                c.line(x, y - 2.0, x, y + 2.0, 1.0, t.text_dim.with_alpha(140));
            }
        }
        let x = rail.x + unit(position) * rail.w;
        c.fill_rrect(Rect::new(x - 3.0, y - 5.0, 6.0, 10.0), 3.0, t.accent);
    }

    pub(super) fn down(
        &mut self,
        bounds: Rect,
        table: &Wavetable,
        position: f32,
        revision: u64,
        x: f32,
        y: f32,
    ) -> WaveAction {
        if self.capture.is_some() || bounds.is_empty() || !x.is_finite() || !y.is_finite() {
            return WaveAction::None;
        }
        let layout = Layout::new(bounds);
        if layout.modes[0].contains(x, y) || layout.modes[1].contains(x, y) {
            self.mode = if layout.modes[0].contains(x, y) {
                Mode::TwoD
            } else {
                Mode::ThreeD
            };
            if self.mode == Mode::ThreeD {
                self.draw = false;
            }
            self.touch();
            return WaveAction::None;
        }
        if layout.draw.contains(x, y) {
            self.draw = !self.draw;
            if self.draw {
                self.mode = Mode::TwoD;
            }
            self.touch();
            return WaveAction::None;
        }
        if layout.import.contains(x, y) {
            return WaveAction::Import;
        }
        if layout.size.contains(x, y) {
            return WaveAction::CycleFrameSize;
        }
        if layout.rail.contains(x, y) && table.len() > 1 {
            let p = unit((x - layout.rail.x) / layout.rail.w.max(1.0));
            self.capture = Some(Capture::Rail);
            self.touch();
            return WaveAction::BeginSelect(p);
        }
        if !layout.plot.contains(x, y) {
            return WaveAction::None;
        }
        let scale = self.cache.get_mut().scale(table, revision);
        if self.draw {
            let frame = frame_at(position, table.len());
            if let Some(samples) = table.frame(frame).filter(|s| !s.is_empty()) {
                let previous = (unit((x - layout.plot.x - 6.0) / (layout.plot.w - 12.0).max(1.0))
                    * samples.len().saturating_sub(1) as f32)
                    .round() as usize;
                let mut stroke = Stroke {
                    frame,
                    samples: samples.to_vec(),
                    previous,
                    revision,
                    scale,
                };
                stroke.point(layout.plot, x, y);
                self.capture = Some(Capture::Stroke(stroke));
                self.touch();
                let snapped = frame_position(frame, table.len());
                if (snapped - unit(position)).abs() > f32::EPSILON {
                    return WaveAction::SelectOnce(snapped);
                }
            }
        } else if self.mode == Mode::ThreeD && table.len() > 1 {
            let geometry = geometry(layout.plot, self.mode, table, position, scale, None);
            let p = Point { x, y };
            let nearest = geometry
                .layers
                .iter()
                .map(|layer| (path_distance(p, &layer.points), layer.position))
                .chain(std::iter::once((
                    path_distance(p, &geometry.selected),
                    unit(position),
                )))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((distance, position)) =
                nearest.filter(|(d, _)| *d <= HIT_DISTANCE * HIT_DISTANCE)
            {
                let _ = distance;
                self.capture = Some(Capture::Surface { start: p, position });
                self.touch();
                return WaveAction::BeginSelect(position);
            }
        }
        WaveAction::None
    }

    pub(super) fn move_to(&mut self, bounds: Rect, x: f32, y: f32) -> WaveAction {
        if !x.is_finite() || !y.is_finite() {
            return WaveAction::None;
        }
        let layout = Layout::new(bounds);
        let action = match self.capture.as_mut() {
            Some(Capture::Rail) => {
                WaveAction::Select(unit((x - layout.rail.x) / layout.rail.w.max(1.0)))
            }
            Some(Capture::Surface { start, position }) => WaveAction::Select(unit(
                *position
                    + (x - start.x) / layout.plot.w.max(1.0)
                    + (start.y - y) / layout.plot.h.max(1.0),
            )),
            Some(Capture::Stroke(s)) => {
                s.point(layout.plot, x, y);
                WaveAction::None
            }
            None => return WaveAction::None,
        };
        self.touch();
        action
    }

    pub(super) fn up(&mut self) -> WaveAction {
        let Some(capture) = self.capture.take() else {
            return WaveAction::None;
        };
        self.touch();
        match capture {
            Capture::Rail | Capture::Surface { .. } => WaveAction::EndSelect,
            Capture::Stroke(s) => WaveAction::Commit {
                frame: s.frame,
                samples: s.samples,
                revision: s.revision,
            },
        }
    }

    pub(super) fn cancel(&mut self) -> WaveAction {
        let capture = self.capture.take();
        self.touch();
        match capture {
            Some(Capture::Rail | Capture::Surface { .. }) => WaveAction::EndSelect,
            _ => WaveAction::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table() -> Wavetable {
        Wavetable::from_frames(&[
            &[0.0, 1.0, 0.0, -1.0],
            &[0.0, 0.5, 0.0, -0.5],
            &[0.0, -1.0, 0.0, 1.0],
        ])
        .unwrap()
    }

    fn bounds() -> Rect {
        Rect::new(18.0, 135.0, 624.0, 190.0)
    }

    #[test]
    fn periodic_samples_and_morph_match_real_frames() {
        let table = table();
        let source = table.frame(0).unwrap();
        assert_eq!(sample(source, 0.0), sample(source, 1.0));
        assert!((morph(&table, 0.25, 0.25) - 0.75).abs() < 1e-6);
        assert!((morph(&table, 1.0, 0.25) + 1.0).abs() < 1e-6);
        assert_eq!(frame_at(f32::NAN, 3), 0);
        assert_eq!(frame_position(0, 1), 0.0);
    }

    #[test]
    fn imported_amplitudes_above_unity_remain_visible_and_editable() {
        let table =
            Wavetable::from_frames(&[&[0.0, 2.0, 0.0, -2.0], &[0.0, 0.5, 0.0, -0.5]]).unwrap();
        let scale = display_scale(&table);
        assert_eq!(scale, 2.0);
        assert_eq!(sample(table.frame(0).unwrap(), 0.25), 2.0);

        let plot = Layout::new(bounds()).plot;
        let geo = geometry(plot, Mode::TwoD, &table, 0.0, scale, None);
        let peak = projection(plot, Mode::TwoD, 0.0, 0.25, 1.0);
        assert!(path_distance(peak, &geo.selected) < 0.001);

        let mut stroke = Stroke {
            frame: 0,
            samples: vec![0.0; TABLE_SIZE],
            previous: 0,
            revision: 0,
            scale,
        };
        let x = plot.x + 6.0 + (plot.w - 12.0) * 0.25;
        let y = plot.cy() - (plot.h - 12.0) * 0.46;
        stroke.point(plot, x, y);
        assert!((stroke.samples[TABLE_SIZE / 4] - 2.0).abs() < 1e-5);
    }

    #[test]
    fn display_columns_retain_peaks_between_sampled_phases() {
        let plot = Layout::new(bounds()).plot;
        let points = path(plot, Mode::TwoD, 0.0, 9, |p| {
            (p * 16.0 * std::f32::consts::PI).sin()
        });
        assert!(points.len() > 9);
        assert!(points.iter().any(|p| p.y < plot.cy() - 0.4 * plot.h));
        assert!(points.iter().any(|p| p.y > plot.cy() + 0.4 * plot.h));
        assert!(points.windows(2).all(|p| p[0].x <= p[1].x));
    }

    #[test]
    fn three_dimensional_projection_separates_depth_and_preserves_phase() {
        let plot = Layout::new(bounds()).plot;
        let projection = Projection::new(plot, Mode::ThreeD);
        let front = projection.point(0.0, 0.25, 0.0);
        let back = projection.point(1.0, 0.25, 0.0);
        assert!(back.x > front.x + 0.20 * plot.w);
        assert!(back.y < front.y - 0.30 * plot.h);
        for position in [0.0, 0.5, 1.0] {
            for phase in [0.0, 0.5, 1.0] {
                for value in [-1.0, 0.0, 1.0] {
                    let point = projection.point(position, phase, value);
                    assert!(point.x >= plot.x && point.x <= plot.right());
                    assert!(point.y >= plot.y && point.y <= plot.bottom());
                }
            }
        }
        let flat = Projection::new(plot, Mode::TwoD);
        assert_eq!(flat.point(0.0, 0.25, 0.0), flat.point(1.0, 0.25, 0.0));
    }

    #[test]
    fn rail_gestures_cover_all_frames_and_end_on_cancel() {
        let table = table();
        let rail = Layout::new(bounds()).rail;
        let mut view = WaveView::default();
        assert_eq!(
            view.down(bounds(), &table, 0.0, 17, rail.x, rail.cy()),
            WaveAction::BeginSelect(0.0)
        );
        assert!(view.captured());
        assert_eq!(
            view.move_to(bounds(), rail.right() + 50.0, rail.cy()),
            WaveAction::Select(1.0)
        );
        assert_eq!(view.cancel(), WaveAction::EndSelect);
        assert!(!view.captured());
        assert_eq!(view.up(), WaveAction::None);
    }

    #[test]
    fn drawing_snaps_to_a_real_frame_and_commits_only_on_release() {
        let table = table();
        let layout = Layout::new(bounds());
        let mut view = WaveView::default();
        assert_eq!(
            view.down(
                bounds(),
                &table,
                0.0,
                17,
                layout.draw.cx(),
                layout.draw.cy()
            ),
            WaveAction::None
        );
        assert_eq!(
            view.down(
                bounds(),
                &table,
                0.4,
                17,
                layout.plot.cx(),
                layout.plot.y + 8.0
            ),
            WaveAction::SelectOnce(0.5)
        );
        assert!(view.captured());
        assert_eq!(
            view.move_to(bounds(), layout.plot.right(), layout.plot.bottom()),
            WaveAction::None
        );
        let WaveAction::Commit {
            frame,
            samples,
            revision,
        } = view.up()
        else {
            panic!("missing stroke")
        };
        assert_eq!((frame, revision), (1, 17));
        assert!(samples.iter().any(|v| v.abs() > 0.6));
        assert_eq!(view.up(), WaveAction::None);
        assert_eq!(
            view.down(
                bounds(),
                &table,
                0.5,
                18,
                layout.plot.cx(),
                layout.plot.cy()
            ),
            WaveAction::None
        );
        assert_eq!(view.cancel(), WaveAction::None);
        assert_eq!(view.up(), WaveAction::None);
    }

    #[test]
    fn three_dimensional_layers_and_hit_testing_use_the_table() {
        let table = table();
        let layout = Layout::new(bounds());
        let mut view = WaveView::default();
        view.down(
            bounds(),
            &table,
            0.0,
            0,
            layout.modes[1].cx(),
            layout.modes[1].cy(),
        );
        assert!(view.mode == Mode::ThreeD);
        let geo = geometry(
            layout.plot,
            view.mode,
            &table,
            0.0,
            display_scale(&table),
            None,
        );
        assert_eq!(geo.layers.len(), table.len());
        for layer in &geo.layers {
            for (rail, point) in layer.rails.iter().enumerate() {
                let phase = rail as f32 / (SURFACE_RAILS - 1) as f32;
                let frame = frame_at(layer.position, table.len());
                let value = sample(table.frame(frame).unwrap(), phase);
                assert_eq!(
                    *point,
                    projection(layout.plot, Mode::ThreeD, layer.position, phase, value)
                );
            }
        }
        let target = geo.layers[0].points[24];
        assert!(matches!(
            view.down(bounds(), &table, 0.0, 0, target.x, target.y),
            WaveAction::BeginSelect(p) if (0.0..=1.0).contains(&p)
        ));
        assert!(matches!(
            view.move_to(bounds(), target.x + 15.0, target.y - 10.0),
            WaveAction::Select(_)
        ));
        assert_eq!(view.up(), WaveAction::EndSelect);
        view.down(bounds(), &table, 0.0, 0, layout.draw.cx(), layout.draw.cy());
        assert!(view.mode == Mode::TwoD && view.draw);
    }

    #[test]
    fn controls_and_cache_follow_slot_revision_and_position() {
        let table = table();
        let layout = Layout::new(bounds());
        let mut view = WaveView::default();
        assert_eq!(
            view.down(
                bounds(),
                &table,
                0.0,
                3,
                layout.import.cx(),
                layout.import.cy()
            ),
            WaveAction::Import
        );
        assert_eq!(
            view.down(bounds(), &table, 0.0, 3, layout.size.cx(), layout.size.cy()),
            WaveAction::CycleFrameSize
        );
        let key = view.key(layout.plot, &table, 0.25, 3);
        assert!(key == view.key(layout.plot, &table, 0.25, 3));
        assert!(key != view.key(layout.plot, &table, 0.5, 3));
        assert!(key != view.key(layout.plot, &table, 0.25, 4));
        view.down(
            bounds(),
            &table,
            0.0,
            3,
            layout.modes[1].cx(),
            layout.modes[1].cy(),
        );
        assert!(key != view.key(layout.plot, &table, 0.25, 3));
    }
}

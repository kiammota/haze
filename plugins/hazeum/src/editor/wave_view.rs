// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Interactive view of an immutable oscillator table. Editing stays on the UI
//! thread and produces one revision-checked publication when the stroke ends.

use std::cell::RefCell;

use dsp::wavetable::{TABLE_SIZE, Wavetable};
use theme::Palette;
use ui::{Canvas, Font, Rect};

const MAX_LAYERS: usize = 32;
const HIT_DISTANCE: f32 = 12.0;

#[derive(Debug, PartialEq)]
pub(super) enum WaveAction {
    None,
    BeginSelect(f32),
    Select(f32),
    SelectOnce(f32),
    EndSelect,
    Commit { frame: usize, samples: Vec<f32>, revision: u64 },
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
            Rect::new(bounds.right() - right * unit, bounds.y + 3.0, width * unit, 22.0_f32.min(bounds.h))
        };
        let size = button(78.0, 74.0);
        let import = button(137.0, 55.0);
        let draw = button(187.0, 46.0);
        let three = button(224.0, 33.0);
        let two = button(261.0, 33.0);
        let plot = Rect::new(bounds.x + 7.0, bounds.y + 30.0, (bounds.w - 14.0).max(0.0), (bounds.h - 55.0).max(0.0));
        let rail = Rect::new(plot.x + 5.0, plot.bottom() + 3.0, (plot.w - 10.0).max(0.0), 19.0);
        Self { modes: [two, three], draw, import, size, plot, rail }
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
}

struct Stroke {
    frame: usize,
    samples: Vec<f32>,
    previous: usize,
    revision: u64,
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
    if value.is_finite() { value.clamp(0.0, 1.0) } else { 0.0 }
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
    if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 }
}

fn projection(plot: Rect, mode: Mode, position: f32, phase: f32, value: f32) -> Point {
    let depth = if mode == Mode::ThreeD { unit(position) } else { 0.0 };
    let dx = (plot.w * 0.12).min(48.0) * depth;
    let dy = if mode == Mode::ThreeD { (plot.h * 0.26).min(32.0) } else { 0.0 };
    let depth_width = if mode == Mode::ThreeD { (plot.w * 0.12).min(48.0) } else { 0.0 };
    let width = (plot.w - depth_width - 12.0).max(0.0);
    let height = (plot.h - dy - 12.0).max(0.0);
    let top = plot.y + 6.0 + dy * (1.0 - depth);
    Point { x: plot.x + 6.0 + dx + unit(phase) * width, y: top + height * (0.5 - value.clamp(-1.0, 1.0) * 0.46) }
}

/// Preserve peaks that fall between display columns, including for dense frames
/// viewed in perspective. Extrema are emitted in phase order.
fn path(plot: Rect, mode: Mode, position: f32, steps: usize, mut value: impl FnMut(f32) -> f32) -> Vec<Point> {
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
            let (a, b) = if low.0 < high.0 { (low, high) } else { (high, low) };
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

fn geometry(plot: Rect, mode: Mode, table: &Wavetable, position: f32, stroke: Option<&Stroke>) -> Geometry {
    let mut layers = Vec::new();
    if mode == Mode::ThreeD && table.len() > 1 {
        let count = table.len().min(MAX_LAYERS);
        // Back to front. Frame indices remain real even when the bank is large.
        for i in (0..count).rev() {
            let frame = (i as f32 * (table.len() - 1) as f32 / (count - 1) as f32).round() as usize;
            let p = frame_position(frame, table.len());
            let points = path(plot, mode, p, 97, |phase| table.frame(frame).map_or(0.0, |f| sample(f, phase)));
            layers.push(Layer { position: p, points });
        }
    }
    let steps = if mode == Mode::TwoD { (plot.w.ceil() as usize + 1).clamp(64, 513) } else { 129 };
    let selected = path(plot, mode, position, steps, |phase| {
        stroke.map_or_else(|| morph(table, position, phase), |s| sample(&s.samples, phase))
    });
    Geometry { layers, selected }
}

fn distance_to_segment(p: Point, a: Point, b: Point) -> f32 {
    let dx = b.x - a.x;
    let dy = b.y - a.y;
    let length = dx * dx + dy * dy;
    let t = if length > 0.0 { (((p.x - a.x) * dx + (p.y - a.y) * dy) / length).clamp(0.0, 1.0) } else { 0.0 };
    (p.x - a.x - t * dx).powi(2) + (p.y - a.y - t * dy).powi(2)
}

fn path_distance(p: Point, points: &[Point]) -> f32 {
    points.windows(2).map(|w| distance_to_segment(p, w[0], w[1])).fold(f32::INFINITY, f32::min)
}

fn draw_path(c: &mut Canvas, points: &[Point], width: f32, color: theme::Color) {
    for pair in points.windows(2) {
        c.line(pair[0].x, pair[0].y, pair[1].x, pair[1].y, width, color);
    }
}

impl Stroke {
    fn point(&mut self, plot: Rect, x: f32, y: f32) {
        let index = (unit((x - plot.x - 6.0) / (plot.w - 12.0).max(1.0)) * self.samples.len().saturating_sub(1) as f32)
            .round() as usize;
        let value = ((plot.cy() - y) / ((plot.h - 12.0).max(1.0) * 0.46)).clamp(-1.0, 1.0);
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
            bounds: [plot.x.to_bits(), plot.y.to_bits(), plot.w.to_bits(), plot.h.to_bits()],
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
        c.fill_rrect(bounds, 7.0, t.sunken_dark);
        let font = Font::new(10).bold();
        c.text(font, bounds.x + 9.0, bounds.y + 9.0, t.text_dim, "WAVETABLE");
        for (rect, label, active) in [
            (layout.modes[0], "2D", self.mode == Mode::TwoD),
            (layout.modes[1], "3D", self.mode == Mode::ThreeD),
            (layout.draw, "Draw", self.draw),
            (layout.import, "Import", false),
        ] {
            c.fill_rrect(rect, 4.0, if active { t.accent_dim } else { t.window_body });
            c.text_center(font, rect, if active { t.text } else { t.text_dim }, label);
        }
        c.fill_rrect(layout.size, 4.0, t.window_body);
        c.text_center(font, layout.size, t.text_dim, &format!("Size {frame_size}"));

        let plot = layout.plot;
        c.push_clip(plot);
        for i in 1..4 {
            let y = plot.y + plot.h * i as f32 / 4.0;
            c.line(plot.x, y, plot.right(), y, 1.0, t.text_dim.with_alpha(40));
        }
        for i in 1..8 {
            let x = plot.x + plot.w * i as f32 / 8.0;
            c.line(x, plot.y, x, plot.bottom(), 1.0, t.text_dim.with_alpha(35));
        }

        let key = self.key(plot, table, position, revision);
        let mut cache = self.cache.borrow_mut();
        if cache.key != Some(key) {
            let stroke = match self.capture.as_ref() {
                Some(Capture::Stroke(s)) => Some(s),
                _ => None,
            };
            cache.geometry = geometry(plot, self.mode, table, position, stroke);
            cache.key = Some(key);
        }
        for layer in &cache.geometry.layers {
            draw_path(c, &layer.points, 1.0, t.text_dim.with_alpha(110));
        }
        draw_path(c, &cache.geometry.selected, 1.8, t.accent);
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
            self.mode = if layout.modes[0].contains(x, y) { Mode::TwoD } else { Mode::ThreeD };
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
        if self.draw {
            let frame = frame_at(position, table.len());
            if let Some(samples) = table.frame(frame).filter(|s| !s.is_empty()) {
                let previous = (unit((x - layout.plot.x - 6.0) / (layout.plot.w - 12.0).max(1.0))
                    * samples.len().saturating_sub(1) as f32)
                    .round() as usize;
                let mut stroke = Stroke { frame, samples: samples.to_vec(), previous, revision };
                stroke.point(layout.plot, x, y);
                self.capture = Some(Capture::Stroke(stroke));
                self.touch();
                let snapped = frame_position(frame, table.len());
                if (snapped - unit(position)).abs() > f32::EPSILON {
                    return WaveAction::SelectOnce(snapped);
                }
            }
        } else if self.mode == Mode::ThreeD && table.len() > 1 {
            let geometry = geometry(layout.plot, self.mode, table, position, None);
            let p = Point { x, y };
            let nearest = geometry
                .layers
                .iter()
                .map(|layer| (path_distance(p, &layer.points), layer.position))
                .chain(std::iter::once((path_distance(p, &geometry.selected), unit(position))))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((distance, position)) = nearest.filter(|(d, _)| *d <= HIT_DISTANCE * HIT_DISTANCE) {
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
            Some(Capture::Rail) => WaveAction::Select(unit((x - layout.rail.x) / layout.rail.w.max(1.0))),
            Some(Capture::Surface { start, position }) => WaveAction::Select(unit(
                *position + (x - start.x) / layout.plot.w.max(1.0) + (start.y - y) / layout.plot.h.max(1.0),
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
        let Some(capture) = self.capture.take() else { return WaveAction::None };
        self.touch();
        match capture {
            Capture::Rail | Capture::Surface { .. } => WaveAction::EndSelect,
            Capture::Stroke(s) => WaveAction::Commit { frame: s.frame, samples: s.samples, revision: s.revision },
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
        Wavetable::from_frames(&[&[0.0, 1.0, 0.0, -1.0], &[0.0, 0.5, 0.0, -0.5], &[0.0, -1.0, 0.0, 1.0]]).unwrap()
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
    fn display_columns_retain_peaks_between_sampled_phases() {
        let plot = Layout::new(bounds()).plot;
        let points = path(plot, Mode::TwoD, 0.0, 9, |p| (p * 16.0 * std::f32::consts::PI).sin());
        assert!(points.len() > 9);
        assert!(points.iter().any(|p| p.y < plot.cy() - 0.4 * plot.h));
        assert!(points.iter().any(|p| p.y > plot.cy() + 0.4 * plot.h));
        assert!(points.windows(2).all(|p| p[0].x <= p[1].x));
    }

    #[test]
    fn rail_gestures_cover_all_frames_and_end_on_cancel() {
        let table = table();
        let rail = Layout::new(bounds()).rail;
        let mut view = WaveView::default();
        assert_eq!(view.down(bounds(), &table, 0.0, 17, rail.x, rail.cy()), WaveAction::BeginSelect(0.0));
        assert!(view.captured());
        assert_eq!(view.move_to(bounds(), rail.right() + 50.0, rail.cy()), WaveAction::Select(1.0));
        assert_eq!(view.cancel(), WaveAction::EndSelect);
        assert!(!view.captured());
        assert_eq!(view.up(), WaveAction::None);
    }

    #[test]
    fn drawing_snaps_to_a_real_frame_and_commits_only_on_release() {
        let table = table();
        let layout = Layout::new(bounds());
        let mut view = WaveView::default();
        assert_eq!(view.down(bounds(), &table, 0.0, 17, layout.draw.cx(), layout.draw.cy()), WaveAction::None);
        assert_eq!(
            view.down(bounds(), &table, 0.4, 17, layout.plot.cx(), layout.plot.y + 8.0),
            WaveAction::SelectOnce(0.5)
        );
        assert!(view.captured());
        assert_eq!(view.move_to(bounds(), layout.plot.right(), layout.plot.bottom()), WaveAction::None);
        let WaveAction::Commit { frame, samples, revision } = view.up() else { panic!("missing stroke") };
        assert_eq!((frame, revision), (1, 17));
        assert!(samples.iter().any(|v| v.abs() > 0.6));
        assert_eq!(view.up(), WaveAction::None);
        assert_eq!(view.down(bounds(), &table, 0.5, 18, layout.plot.cx(), layout.plot.cy()), WaveAction::None);
        assert_eq!(view.cancel(), WaveAction::None);
        assert_eq!(view.up(), WaveAction::None);
    }

    #[test]
    fn three_dimensional_layers_and_hit_testing_use_the_table() {
        let table = table();
        let layout = Layout::new(bounds());
        let mut view = WaveView::default();
        view.down(bounds(), &table, 0.0, 0, layout.modes[1].cx(), layout.modes[1].cy());
        assert!(view.mode == Mode::ThreeD);
        let geo = geometry(layout.plot, view.mode, &table, 0.0, None);
        assert_eq!(geo.layers.len(), table.len());
        let target = geo.layers[0].points[24];
        assert!(matches!(
            view.down(bounds(), &table, 0.0, 0, target.x, target.y),
            WaveAction::BeginSelect(p) if (0.0..=1.0).contains(&p)
        ));
        assert!(matches!(view.move_to(bounds(), target.x + 15.0, target.y - 10.0), WaveAction::Select(_)));
        assert_eq!(view.up(), WaveAction::EndSelect);
        view.down(bounds(), &table, 0.0, 0, layout.draw.cx(), layout.draw.cy());
        assert!(view.mode == Mode::TwoD && view.draw);
    }

    #[test]
    fn controls_and_cache_follow_slot_revision_and_position() {
        let table = table();
        let layout = Layout::new(bounds());
        let mut view = WaveView::default();
        assert_eq!(view.down(bounds(), &table, 0.0, 3, layout.import.cx(), layout.import.cy()), WaveAction::Import);
        assert_eq!(view.down(bounds(), &table, 0.0, 3, layout.size.cx(), layout.size.cy()), WaveAction::CycleFrameSize);
        let key = view.key(layout.plot, &table, 0.25, 3);
        assert!(key == view.key(layout.plot, &table, 0.25, 3));
        assert!(key != view.key(layout.plot, &table, 0.5, 3));
        assert!(key != view.key(layout.plot, &table, 0.25, 4));
        view.down(bounds(), &table, 0.0, 3, layout.modes[1].cx(), layout.modes[1].cy());
        assert!(key != view.key(layout.plot, &table, 0.25, 3));
    }
}

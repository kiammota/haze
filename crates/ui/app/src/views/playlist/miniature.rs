// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The overview is a miniature of every clip. Cache its device-pixel spans,
//! then composite them over the scrollbar in painting order. This keeps
//! overlapping translucent clips identical to individual rectangle fills.

use model::Clip;
use ui::{Color, RasterImage, Rect};

use crate::app::State;
use crate::playlist::{self as pl, OverviewKey, OverviewSpan};

const MAX_SPANS: usize = 1_000_000;

#[derive(Clone, Copy)]
struct Map {
    over: Rect,
    scale: f32,
    total: f32,
    top: u16,
    bottom: u16,
    origin: (i32, i32),
    size: (u32, u32),
}

fn span(map: Map, clip: &Clip, color: Color) -> OverviewSpan {
    let span = (u32::from(map.bottom) - u32::from(map.top) + 1) as f32;
    let row_h = ((map.over.h - 6.0) / span).clamp(1.0, 3.0);
    let k = map.over.w / map.total.max(1.0);
    let y = map.over.y
        + 3.0
        + (i32::from(clip.track) - i32::from(map.top)) as f32 / span * (map.over.h - 6.0);
    let (x0, x1) = ui::snap_span(
        map.over.x + clip.position as f32 * k,
        (clip.length as f32 * k).max(1.0),
        map.scale,
    );
    let (y0, y1) = ui::snap_span(y, row_h, map.scale);
    let (ox, oy) = map.origin;
    let (w, h) = (map.size.0 as i32, map.size.1 as i32);
    OverviewSpan {
        rect: [
            (x0 - ox).clamp(0, w),
            (y0 - oy).clamp(0, h),
            (x1 - ox).clamp(0, w),
            (y1 - oy).clamp(0, h),
        ],
        color,
    }
}

fn color(s: &State, clip: &Clip, fallback: Color) -> Color {
    pl::source_color(&s.session, clip.source)
        .map(super::rgb)
        .map_or(fallback, |c| c.shade(0.2))
        .with_alpha(170)
}

/// Canvas rectangle fills use integer alpha blending on opaque pixels.
/// The overview's alpha is 170, so the exact result is (2 * src + dst) / 3.
fn blend(dst: u32, src: Color) -> u32 {
    let channel = |d: u32, s: u8| (d + 2 * u32::from(s)) / 3;
    (channel((dst >> 16) & 255, src.r) << 16)
        | (channel((dst >> 8) & 255, src.g) << 8)
        | channel(dst & 255, src.b)
}

/// Draw the cached miniature. Return false when the image would exceed its
/// allocation limit, allowing the caller to use the original rectangles.
pub(super) fn paint(
    canvas: &mut ui::Canvas,
    palette: &theme::Palette,
    s: &State,
    over: Rect,
    total: f32,
) -> bool {
    let clips = pl::clips(&s.session);
    if clips.is_empty() {
        return true;
    }
    if clips.len() > MAX_SPANS {
        return false;
    }
    let scale = canvas.scale();
    let (cw, ch) = (canvas.pixmap.width() as i32, canvas.pixmap.height() as i32);
    let (x0, x1) = ui::snap_span(over.x, over.w, scale);
    let (y0, y1) = ui::snap_span(over.y, over.h, scale);
    let (x0, x1, y0, y1) = (
        x0.clamp(0, cw),
        x1.clamp(0, cw),
        y0.clamp(0, ch),
        y1.clamp(0, ch),
    );
    if x1 <= x0 || y1 <= y0 {
        return true;
    }
    let (w, h) = ((x1 - x0) as u32, (y1 - y0) as u32);
    let preview = &s.playlist.move_preview;
    let (_, _, top, bottom) = s.playlist.render_index.borrow().summary(clips, preview);
    let (top, bottom) = (top.unwrap_or(0), bottom.unwrap_or(0));
    let map = Map {
        over,
        scale,
        total,
        top,
        bottom,
        origin: (x0, y0),
        size: (w, h),
    };
    let fallback = palette.clip.shade(0.2).with_alpha(170);
    let key = OverviewKey {
        revision: s.session.project.revision(),
        geometry: [
            over.x.to_bits(),
            over.y.to_bits(),
            over.w.to_bits(),
            over.h.to_bits(),
            scale.to_bits(),
            total.to_bits(),
            u32::from(top),
            u32::from(bottom),
            w,
            h,
        ],
        fallback,
    };
    let mut cache = s.playlist.overview_cache.borrow_mut();
    if cache
        .image
        .as_ref()
        .is_none_or(|image| image.dimensions() != (w, h))
    {
        cache.image = RasterImage::new(w, h);
        if cache.image.is_none() {
            return false;
        }
    }
    if cache.key != Some(key) {
        // Most clips share a source, so resolve its colour once per rebuild.
        let mut colors = std::collections::HashMap::new();
        cache.spans = clips
            .iter()
            .map(|c| {
                let key = match c.source {
                    model::ClipSource::Pattern(n) => (false, n),
                    model::ClipSource::Channel(n) => (true, n),
                };
                let col = *colors.entry(key).or_insert_with(|| color(s, c, fallback));
                span(map, c, col)
            })
            .collect();
        cache.key = Some(key);
    }
    let cache = &mut *cache;
    let image = cache.image.as_mut().expect("allocated overview image");
    let pixels = image.pixels_mut();
    let stride = canvas.pixmap.width() as usize;
    let rgba = canvas.pixmap.data();
    let width = w as usize;
    // Only damaged pixels are painted by raster(). The scrollbar and its
    // visibility lines have already been painted inside that damage.
    for y in 0..h as usize {
        let start = ((y + y0 as usize) * stride + x0 as usize) * 4;
        let row = &rgba[start..start + width * 4];
        for (dst, p) in pixels[y * width..(y + 1) * width]
            .iter_mut()
            .zip(row.as_chunks::<4>().0)
        {
            *dst = (u32::from(p[0]) << 16) | (u32::from(p[1]) << 8) | u32::from(p[2]);
        }
    }
    for (i, &cached) in cache.spans.iter().enumerate() {
        let current = preview
            .get(&i)
            .map_or(cached, |c| span(map, c, color(s, c, fallback)));
        let [a, b, c, d] = current.rect;
        if a >= c || b >= d {
            continue;
        }
        for y in b as usize..d as usize {
            for dst in &mut pixels[y * width + a as usize..y * width + c as usize] {
                *dst = blend(*dst, current.color);
            }
        }
    }
    let rect = Rect::new(
        x0 as f32 / scale,
        y0 as f32 / scale,
        w as f32 / scale,
        h as f32 / scale,
    );
    canvas.raster(rect, image);
    true
}

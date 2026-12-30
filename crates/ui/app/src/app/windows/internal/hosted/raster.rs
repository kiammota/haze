// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Revisioned tiles for linked editors painted into the workspace.
//!
//! Both compositors draw the same pixels. Tiling keeps each texture within the
//! UI kit's one-megapixel limit, including for wide instrument editors.

use ui::{Canvas, RasterImage, Rect};

const TILE_EDGE: u32 = 1024;
const MAX_EDITOR_EDGE: u32 = 8192;
const MAX_EDITOR_PIXELS: u64 = 4 * (TILE_EDGE as u64) * (TILE_EDGE as u64);

#[derive(Default)]
pub(super) struct EditorRaster {
    size: (u32, u32),
    tiles: Vec<Tile>,
}

struct Tile {
    x: u32,
    y: u32,
    image: RasterImage,
}

impl EditorRaster {
    /// Reject unreasonable sizes before allocating the shared editor scratch.
    pub(super) fn supports(width: u32, height: u32) -> bool {
        width > 0
            && height > 0
            && width <= MAX_EDITOR_EDGE
            && height <= MAX_EDITOR_EDGE
            && u64::from(width) * u64::from(height) <= MAX_EDITOR_PIXELS
    }

    /// Update changed pixels only, retaining texture identities for unchanged frames.
    pub(super) fn update(&mut self, width: u32, height: u32, pixels: &[u32]) {
        if !Self::supports(width, height) || pixels.len() < width as usize * height as usize {
            return;
        }
        if self.size != (width, height) {
            self.tiles.clear();
            for y in (0..height).step_by(TILE_EDGE as usize) {
                for x in (0..width).step_by(TILE_EDGE as usize) {
                    let tile_width = (width - x).min(TILE_EDGE);
                    let tile_height = (height - y).min(TILE_EDGE);
                    let image =
                        RasterImage::new(tile_width, tile_height).expect("bounded editor tile");
                    self.tiles.push(Tile { x, y, image });
                }
            }
            self.size = (width, height);
        }
        let stride = width as usize;
        for tile in &mut self.tiles {
            let (tile_width, tile_height) = tile.image.dimensions();
            let (x, y) = (tile.x as usize, tile.y as usize);
            let (tile_width, tile_height) = (tile_width as usize, tile_height as usize);
            let source_row = |row: usize| {
                let start = (y + row) * stride + x;
                &pixels[start..start + tile_width]
            };
            let changed = (0..tile_height).any(|row| {
                tile.image.pixels()[row * tile_width..(row + 1) * tile_width] != *source_row(row)
            });
            if changed {
                let dest = tile.image.pixels_mut();
                for row in 0..tile_height {
                    dest[row * tile_width..(row + 1) * tile_width].copy_from_slice(source_row(row));
                }
            }
        }
    }

    /// Draw each tile at the same scale and origin as the editor's input geometry.
    pub(super) fn draw(&self, canvas: &mut Canvas, viewport: Rect) {
        let (width, height) = self.size;
        if width == 0 || height == 0 {
            return;
        }
        let scale_x = viewport.w / width as f32;
        let scale_y = viewport.h / height as f32;
        for tile in &self.tiles {
            let (w, h) = tile.image.dimensions();
            let rect = Rect::new(
                viewport.x + tile.x as f32 * scale_x,
                viewport.y + tile.y as f32 * scale_y,
                w as f32 * scale_x,
                h as f32 * scale_y,
            );
            canvas.raster(rect, &tile.image);
        }
    }
}

#[cfg(test)]
mod tests;

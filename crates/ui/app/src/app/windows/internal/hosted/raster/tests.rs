// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;
use ui::DrawCommand;

#[test]
fn tiles_preserve_pixels_and_only_changed_textures_are_updated() {
    let mut raster = EditorRaster::default();
    let width = TILE_EDGE + 2;
    let mut pixels = vec![0; width as usize * 2];
    pixels[0] = 0x123456;
    pixels[TILE_EDGE as usize] = 0xabcdef;
    raster.update(width, 2, &pixels);
    assert_eq!(raster.tiles.len(), 2);
    assert_eq!(raster.tiles[0].image.pixels()[0], 0x123456);
    assert_eq!(raster.tiles[1].image.pixels()[0], 0xabcdef);

    let mut canvas = Canvas::new(1100, 20, 1.0).unwrap();
    let viewport = Rect::new(10.0, 3.0, width as f32, 2.0);
    canvas.begin_gpu_draws();
    raster.draw(&mut canvas, viewport);
    let first = canvas.take_gpu_draws();
    let rectangles: Vec<_> = first
        .commands()
        .iter()
        .filter_map(|c| match c {
            DrawCommand::Raster(r) => Some(r.rect),
            _ => None,
        })
        .collect();
    assert_eq!(
        rectangles,
        vec![
            Rect::new(10.0, 3.0, TILE_EDGE as f32, 2.0),
            Rect::new(1034.0, 3.0, 2.0, 2.0)
        ]
    );

    canvas.begin_gpu_draws();
    raster.update(width, 2, &pixels);
    raster.draw(&mut canvas, viewport);
    assert_eq!(
        first.commands(),
        canvas.take_gpu_draws().commands(),
        "unchanged tiles reuse their GPU revisions"
    );

    pixels[TILE_EDGE as usize] = 0x654321;
    canvas.begin_gpu_draws();
    raster.update(width, 2, &pixels);
    raster.draw(&mut canvas, viewport);
    let changed = canvas.take_gpu_draws();
    assert_eq!(first.commands()[0], changed.commands()[0]);
    assert_ne!(first.commands()[1], changed.commands()[1]);
}

#[test]
fn invalid_sizes_do_not_allocate_or_replace_the_current_raster() {
    let mut raster = EditorRaster::default();
    raster.update(1, 1, &[0x123456]);
    for (width, height) in [(0, 1), (1, 0), (8193, 1), (8192, 8192)] {
        assert!(!EditorRaster::supports(width, height));
        raster.update(width, height, &[]);
        assert_eq!(raster.size, (1, 1));
    }
    raster.update(2, 2, &[1, 2, 3]);
    assert_eq!(raster.size, (1, 1));
}

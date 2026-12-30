// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Regression tests for the hosted sampler's CPU and GPU composition.

use super::*;
use ui::{DrawCommand, RasterCommand};

fn raster_command(canvas: &mut Canvas, editor: &mut InlineSampler, body: Rect) -> RasterCommand {
    canvas.begin_gpu_draws();
    editor.paint(canvas, body, &theme::Palette::default());
    let draws = canvas.take_gpu_draws();
    draws
        .commands()
        .iter()
        .find_map(|command| match command {
            DrawCommand::Raster(raster) => Some(raster.clone()),
            _ => None,
        })
        .expect("the sampler must be present in the GPU draw list")
}

#[test]
fn hosted_sampler_records_its_bitmap_and_reuses_unchanged_pixels() {
    let mut editor = InlineSampler::new(
        Arc::new(SamplerParams::default()),
        Arc::new(Shared::default()),
        0.0,
    );
    let mut canvas = Canvas::new(1200, 900, 1.25).unwrap();
    let body = Rect::new(50.0, 70.0, 620.0, 500.0);
    let first = raster_command(&mut canvas, &mut editor, body);
    let second = raster_command(&mut canvas, &mut editor, body);
    assert_eq!(
        first, second,
        "unchanged frames must reuse the GPU texture revision"
    );
    assert_eq!(first.rect, editor.viewport.get());
    assert!(
        editor
            .raster
            .as_ref()
            .unwrap()
            .pixels()
            .iter()
            .any(|pixel| *pixel != 0)
    );

    editor.logic.view.tab = 1;
    let changed = raster_command(&mut canvas, &mut editor, body);
    assert_ne!(
        first, changed,
        "changing the editor page must update the GPU texture"
    );
}

#[test]
fn sampler_viewport_keeps_controls_and_bitmap_aligned_when_resized() {
    for body in [
        Rect::new(30.0, 50.0, 560.0, 437.0),
        Rect::new(10.0, 20.0, 780.0, 500.0),
        Rect::new(10.0, 20.0, 420.0, 360.0),
    ] {
        let viewport = SamplerViewport::new(body).unwrap();
        let mut editor = InlineSampler::new(
            Arc::new(SamplerParams::default()),
            Arc::new(Shared::default()),
            0.0,
        );
        let mut canvas = Canvas::new(1200, 900, 1.25).unwrap();
        let raster = raster_command(&mut canvas, &mut editor, body);
        assert_eq!(raster.rect, viewport.rect);
        let control = viewport.at(108.0, 3.0, 52.0, 41.0);
        let (x, y) = editor.local((control.cx(), control.cy()));
        assert!((x - 134.0).abs() < 0.001);
        assert!((y - 23.5).abs() < 0.001);
    }
    assert!(SamplerViewport::new(Rect::new(0.0, 0.0, 0.0, 100.0)).is_none());
}

#[test]
fn sampler_crop_ignores_frame_pixels_outside_the_editor() {
    let mut image = RasterImage::new(view::EDITOR_W, view::EDITOR_H).unwrap();
    let mut full = vec![0; (view::W * view::H) as usize];
    let first = (view::CROP_Y * view::W + view::CROP_X) as usize;
    full[0] = 0x123456;
    full[first] = 0xabcdef;
    update_raster(&mut image, &full);
    assert_eq!(image.pixels()[0], 0xabcdef);
    assert_eq!(image.pixels()[1], 0);
}

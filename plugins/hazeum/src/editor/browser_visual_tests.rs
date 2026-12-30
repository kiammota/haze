// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

fn capture_browser(canvas: &Canvas, width: u32, height: u32, name: &str) {
    let mut pixels = vec![0; (width * height) as usize];
    canvas.copy_to_xrgb(&mut pixels);
    assert!(pixels.iter().any(|&pixel| pixel != pixels[0]));
    if let Some(dir) = std::env::var_os("HAZEUM_BROWSER_CAPTURE_DIR").map(std::path::PathBuf::from)
    {
        use std::io::Write;
        let path = dir.join(name);
        let mut file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
        write!(file, "P6\n{width} {height}\n255\n").unwrap();
        for pixel in pixels {
            file.write_all(&[(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8])
                .unwrap();
        }
    }
}

#[test]
fn focused_browser_search_renders_at_multiple_scales() {
    let mut view = View::new(
        HazeumState::new(Arc::new(crate::params::WaveParams::default())),
        None,
    );
    view.library_loaded = true;
    view.set_page(Page::Browser);
    view.down(
        BODY.x + BODY.w * 0.1,
        BODY.y + BODY.h * 0.13,
        false,
        false,
        false,
    );
    assert!(view.browser.search_focused());
    view.browser.set_query(
        "Bass sustained recording with a long descriptive preset name and additional variations"
            .into(),
    );
    for scale in [1.0_f32, 1.5] {
        let (width, height) = pixel_size(scale);
        let mut canvas = Canvas::new(width, height, scale).unwrap();
        view.paint(&mut canvas, &theme::current());
        capture_browser(
            &canvas,
            width,
            height,
            &format!("hazeum-browser-{scale}x.ppm"),
        );
    }
}

#[test]
fn category_popup_renders_at_multiple_scales() {
    let mut view = View::new(
        HazeumState::new(Arc::new(crate::params::WaveParams::default())),
        None,
    );
    view.library_loaded = true;
    view.set_page(Page::Browser);
    view.down(
        BODY.x + BODY.w * 0.87,
        BODY.y + BODY.h * 0.13,
        false,
        false,
        false,
    );
    for scale in [1.0_f32, 1.5] {
        let (width, height) = pixel_size(scale);
        let mut canvas = Canvas::new(width, height, scale).unwrap();
        view.paint(&mut canvas, &theme::current());
        capture_browser(
            &canvas,
            width,
            height,
            &format!("hazeum-categories-{scale}x.ppm"),
        );
    }
}

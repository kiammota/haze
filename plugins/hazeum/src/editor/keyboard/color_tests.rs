// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;
use ui::{DrawCommand, RoundedRectCommand};

struct KeyboardImage {
    pixels: Vec<u8>,
    rectangles: Vec<RoundedRectCommand>,
}

fn render(palette: &Palette, scale: f32, held: Option<u8>) -> KeyboardImage {
    let mut canvas = Canvas::new((1080.0 * scale) as u32, (780.0 * scale) as u32, scale).unwrap();
    canvas.begin_gpu_draws();
    State {
        held,
        ..State::default()
    }
    .paint(&mut canvas, palette);
    // The surrounding label may follow the theme. Compare only the keys.
    let top = (BOUNDS.y * scale).round() as usize;
    let bottom = (BOUNDS.bottom() * scale).round() as usize;
    let stride = canvas.pixmap.width() as usize * 4;
    let pixels = canvas.pixmap.data()[top * stride..bottom * stride].to_vec();
    let rectangles = canvas
        .take_gpu_draws()
        .commands()
        .iter()
        .filter_map(|command| match command {
            DrawCommand::RoundedRect(rect)
                if rect.rect.y >= BOUNDS.y && rect.rect.y < BOUNDS.bottom() =>
            {
                Some(*rect)
            }
            _ => None,
        })
        .collect();
    KeyboardImage { pixels, rectangles }
}

#[test]
fn keyboard_colors_are_neutral_for_each_theme_and_scale() {
    for scale in [1.0, 1.5, 2.0] {
        for held in [None, Some(FIRST_KEY), Some(FIRST_KEY + 1)] {
            let baseline = render(&theme::design::palette(None), scale, held);
            for (name, text) in theme::presets::PRESETS {
                let theme = theme::FlTheme::parse(text);
                let palette = theme::design::palette(Some(&theme));
                let image = render(&palette, scale, held);
                assert_eq!(
                    image.pixels, baseline.pixels,
                    "{name}, scale={scale}, held={held:?}"
                );
                assert_eq!(
                    image.rectangles, baseline.rectangles,
                    "GPU primitives: {name}, scale={scale}"
                );
            }
        }
    }
}

#[test]
fn keyboard_colors_show_held_notes_without_recoloring_the_face() {
    let palette = theme::design::palette(None);
    let idle = render(&palette, 1.0, None);
    for (held, black) in [(FIRST_KEY, false), (FIRST_KEY + 1, true)] {
        let active = render(&palette, 1.0, Some(held));
        let changed = idle
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(active.pixels.as_chunks::<4>().0)
            .filter(|(a, b)| a != b)
            .count();
        assert!(changed > 0 && changed < idle.pixels.len() / 4 / 20);
        let color = keys::marks(black).1;
        assert!(
            active
                .pixels
                .as_chunks::<4>()
                .0
                .contains(&[color.r, color.g, color.b, 255])
        );
    }
}

#[test]
fn capture_keyboard_for_visual_review_when_requested() {
    let Some(directory) = std::env::var_os("HAZE_SAMPLER_KEYS_CAPTURE_DIR") else {
        return;
    };
    let directory = std::path::PathBuf::from(directory);
    std::fs::create_dir_all(&directory).unwrap();
    let palette = theme::design::palette(None);
    let mut canvas = Canvas::new(1080, 780, 1.0).unwrap();
    State {
        held: Some(FIRST_KEY),
        ..State::default()
    }
    .paint(&mut canvas, &palette);
    canvas
        .pixmap
        .save_png(directory.join("hazeum-keyboard.png"))
        .unwrap();
}

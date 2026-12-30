// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;
use ui::{DrawCommand, RoundedRectCommand};

struct EmptyModel;

impl Model for EmptyModel {
    fn norm(&self, _: &str) -> f32 {
        0.0
    }
    fn plain(&self, _: &str) -> f32 {
        0.0
    }
    fn text(&self, _: &str) -> String {
        String::new()
    }
}

struct KeyboardImage {
    pixels: Vec<u8>,
    rectangles: Vec<RoundedRectCommand>,
}

fn render(palette: &Palette, scale: f32, hand: bool, active: bool) -> KeyboardImage {
    let mut canvas =
        Canvas::new((W as f32 * scale) as u32, (H as f32 * scale) as u32, scale).unwrap();
    canvas.begin_gpu_draws();
    // These keys are visible in both the normal and the larger touch keyboard.
    let state = ViewState {
        hand,
        lit: if active { vec![48, 49, 50] } else { Vec::new() },
        ..ViewState::default()
    };
    {
        let mut ui = Ui {
            c: &mut canvas,
            t: palette,
            m: &EmptyModel,
            st: &state,
            hits: Vec::new(),
        };
        if hand {
            hand_keyboard(&mut ui, 48);
        } else {
            keyboard(&mut ui, 48, 43, 58, true);
        }
    }
    // Exclude the themed scroll bar and the surrounding editor.
    let top = (y(365.0) * scale).round() as usize;
    let bottom = (if hand { y(454.0) } else { y(439.0) } * scale).round() as usize;
    let stride = canvas.pixmap.width() as usize * 4;
    let pixels = canvas.pixmap.data()[top * stride..bottom * stride].to_vec();
    let rectangles = canvas
        .take_gpu_draws()
        .commands()
        .iter()
        .filter_map(|command| match command {
            DrawCommand::RoundedRect(rect) if rect.rect.y >= y(365.0) && rect.rect.y < y(439.0) => {
                Some(*rect)
            }
            _ => None,
        })
        .collect();
    KeyboardImage { pixels, rectangles }
}

#[test]
fn keyboard_colors_are_theme_independent_at_multiple_dpi_scales() {
    for scale in [1.0, 1.5, 2.0] {
        for hand in [false, true] {
            for active in [false, true] {
                let baseline = render(&theme::design::palette(None), scale, hand, active);
                for (name, text) in theme::presets::PRESETS {
                    let theme = theme::FlTheme::parse(text);
                    let palette = theme::design::palette(Some(&theme));
                    let image = render(&palette, scale, hand, active);
                    assert_eq!(
                        image.pixels, baseline.pixels,
                        "{name}, {scale}, hand={hand}, active={active}"
                    );
                    assert_eq!(
                        image.rectangles, baseline.rectangles,
                        "GPU primitives: {name}, {scale}, hand={hand}, active={active}"
                    );
                }
            }
        }
    }
}

#[test]
fn keyboard_colors_show_notes_without_recoloring_the_entire_key() {
    let palette = theme::design::palette(None);
    for hand in [false, true] {
        let idle = render(&palette, 1.0, hand, false);
        let active = render(&palette, 1.0, hand, true);
        let idle_pixels = idle.pixels.as_chunks::<4>().0;
        let active_pixels = active.pixels.as_chunks::<4>().0;
        let changed_pixels = idle_pixels
            .iter()
            .zip(active_pixels)
            .filter(|(a, b)| a != b)
            .count();
        assert!(changed_pixels > 0);
        assert!(
            changed_pixels < idle.pixels.len() / 4 / 8,
            "markers should occupy only a small part of the keys"
        );
        for (r, g, b) in [keys::ACTIVE_MARK, keys::ACTIVE_MARK_ON_WHITE].map(|c| (c.r, c.g, c.b)) {
            assert!(active_pixels.contains(&[r, g, b, 255]));
        }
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
    for hand in [false, true] {
        let image = render(&palette, 1.0, hand, true);
        let size =
            tiny_skia::IntSize::from_wh(W, (image.pixels.len() / (W as usize * 4)) as u32).unwrap();
        let pixmap = tiny_skia::Pixmap::from_vec(image.pixels, size).unwrap();
        let name = if hand {
            "sampler-multitouch.png"
        } else {
            "sampler-keyboard.png"
        };
        pixmap.save_png(directory.join(name)).unwrap();
    }
}

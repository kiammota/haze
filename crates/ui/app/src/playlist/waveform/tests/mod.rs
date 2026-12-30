// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::rc::Rc;

use super::{render, Source, Wave};
use ui::{Canvas, Color, Rect};

mod gain;
mod geometry;
mod performance;
mod raster;

fn wave(peaks: &[(f32, f32)]) -> Rc<Wave> {
    Rc::new(Wave::new(48_000, peaks.len() * 64, 64, peaks.to_vec()))
}

fn source(width: f64, wave: &Wave) -> Source {
    Source {
        x0: 0.0,
        x1: width,
        frame0: 0.0,
        frames_per_x: wave.frames as f64 / width,
    }
}

fn colour() -> Color {
    Color::rgb(0xc1cbd0)
}

// Harmonic, plucked, transient and quiet signals exercise distinct envelopes.
fn sample(kind: usize, frames: usize) -> std::sync::Arc<engine::Sample> {
    let left: Vec<f32> = (0..frames)
        .map(|i| {
            let t = i as f32 / 48_000.0;
            let phase = std::f32::consts::TAU * t;
            match kind {
                0 => {
                    let phrase = (phase * 2.7).sin().max(0.0).powf(0.7);
                    phrase
                        * (0.22 * (phase * 141.0).sin()
                            + 0.11 * (phase * 282.0).sin()
                            + 0.05 * (phase * 423.0).sin())
                }
                1 => {
                    (-t * 2.0).exp() * (0.32 * (phase * 220.0).sin() + 0.09 * (phase * 660.0).sin())
                }
                2 => {
                    (-t * 28.0).exp() * ((phase * 70.0).sin() * 0.7 + (phase * 1871.0).sin() * 0.15)
                }
                _ => {
                    if i < frames / 3 {
                        0.0
                    } else {
                        0.001 * (phase * 330.0).sin()
                    }
                }
            }
        })
        .collect();
    let right = left.iter().map(|v| v * 0.85).collect();
    std::sync::Arc::new(engine::Sample {
        rate: 48_000,
        left,
        right,
    })
}

fn signal(kind: usize, frames: usize) -> Rc<Wave> {
    let sample = sample(kind, frames);
    Rc::new(Wave::from_sample(&sample))
}

#[test]
#[ignore = "set HAZE_WAVEFORM_REVIEW to write a rendered contact sheet"]
fn visual_review() {
    let Some(path) = std::env::var_os("HAZE_WAVEFORM_REVIEW") else {
        return;
    };
    let mut canvas = Canvas::new(1000, 1120, 1.0).unwrap();
    canvas.clear(Color::rgb(0x202527));
    let gains = [-36.0_f64, -12.0, 0.0, 12.0, 24.0, 36.0];
    for kind in 0..4 {
        let sample = sample(kind, 96_000);
        let wave = Rc::new(Wave::from_shared_sample(&sample));
        for (row, db) in gains.into_iter().enumerate() {
            let y = (kind * 6 + row) as f32 * 36.0 + 10.0;
            let body = Rect::new(80.0, y, 905.0, 30.0);
            canvas.fill_rect(body, Color::rgb(0x111618));
            canvas.text(
                ui::Font::new(12),
                5.0,
                y + 7.0,
                colour(),
                &format!("{db:+.0} dB"),
            );
            render(
                &mut canvas,
                &wave,
                body,
                body,
                Source {
                    x0: 80.0,
                    x1: 985.0,
                    frame0: 0.0,
                    frames_per_x: wave.frames as f64 / 905.0,
                },
                |_| 10.0_f64.powf(db / 20.0),
                colour(),
                None,
            );
        }
        let y = 910.0 + kind as f32 * 48.0;
        let body = Rect::new(80.0, y, 905.0, 40.0);
        canvas.fill_rect(body, Color::rgb(0x111618));
        canvas.text(ui::Font::new(12), 5.0, y + 13.0, colour(), "PCM zoom");
        render(
            &mut canvas,
            &wave,
            body,
            body,
            Source {
                x0: 80.0,
                x1: 985.0,
                frame0: [2_400.0, 480.0, 96.0, 40_000.0][kind],
                frames_per_x: 0.5,
            },
            |_| if kind == 3 { 40.0 } else { 1.0 },
            colour(),
            None,
        );
    }
    canvas
        .pixmap
        .save_png(std::path::PathBuf::from(path))
        .unwrap();
}

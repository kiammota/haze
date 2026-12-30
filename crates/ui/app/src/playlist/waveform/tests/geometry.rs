// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::{source, wave};
use super::super::{columns, Source};

#[test]
fn high_zoom_preserves_bin_extrema_and_asymmetry_in_both_directions() {
    let wave = wave(&[(-0.1, 0.2), (-0.8, 0.3), (-0.05, 0.9), (0.0, 0.0)]);
    for reverse in [false, true] {
        let mut map = source(400.0, &wave);
        if reverse {
            map.frame0 = wave.frames as f64;
            map.frames_per_x *= -1.0;
        }
        let peaks = columns::sample(&wave, map, 0.0, 400.0, 1.0);
        assert!(peaks.windows(2).all(|p| p[0].x <= p[1].x));
        assert!(peaks.iter().any(|p| p.lo == -0.8 && p.hi == 0.3));
        assert!(peaks.iter().any(|p| p.lo == -0.05 && p.hi == 0.9));
        assert!(peaks.iter().all(|p| p.lo >= -0.8 && p.hi <= 0.9));
    }
}

#[test]
fn low_zoom_keeps_transients_in_their_pixel() {
    let mut data = vec![(-0.01, 0.01); 1024];
    data[511] = (-0.9, 0.75);
    let wave = wave(&data);
    let peaks = columns::sample(&wave, source(32.0, &wave), 0.0, 32.0, 1.0);
    assert!(peaks.iter().any(|p| p.lo == -0.9 && p.hi == 0.75));
    assert!(peaks.iter().filter(|p| p.x < 15.0).all(|p| p.hi == 0.01));
}

#[test]
fn source_bounds_respect_trim_and_reverse() {
    let wave = wave(&[(-0.1, 0.1); 4]);
    let map = Source {
        x0: 10.0,
        x1: 100.0,
        frame0: 300.0,
        frames_per_x: -5.0,
    };
    assert_eq!(map.bounds(&wave), Some((18.8, 70.0)));
}

#[test]
fn decoded_audio_uses_the_same_peak_data() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../audio/engine/tests/data/click_sine.mp3");
    let sample = engine::sample::load(&path).unwrap();
    let wave = super::super::Wave::from_sample(&sample);
    let map = source(100.0, &wave);
    let peaks = columns::sample(&wave, map, 0.0, 100.0, 1.0);
    assert!(peaks.iter().any(|p| p.hi > 0.0 && p.lo < 0.0));
    assert!(peaks.iter().all(|p| p.lo <= p.hi));
}

#[test]
fn playlist_uses_live_pcm_for_close_zoom_and_reverses_the_interpolated_trace() {
    use std::rc::Rc;

    let left: Vec<f32> = (0..128)
        .map(|i| ((i * 37 % 101) as f32 / 50.0) - 1.0)
        .collect();
    let right: Vec<f32> = left.iter().map(|v| -*v * 0.7).collect();
    let sample = std::sync::Arc::new(engine::Sample {
        rate: 48_000,
        left,
        right,
    });
    let wave = Rc::new(super::super::Wave::from_shared_sample(&sample));
    let body = ui::Rect::new(0.0, 0.0, 128.0, 40.0);
    let draw = |frame0, frames_per_x| {
        let mut canvas = ui::Canvas::new(128, 40, 1.0).unwrap();
        let map = Source {
            x0: 0.0,
            x1: 128.0,
            frame0,
            frames_per_x,
        };
        super::super::render(
            &mut canvas,
            &wave,
            body,
            body,
            map,
            |_| 1.0,
            ui::Color::rgb(0xf0f0f0),
            None,
        );
        canvas
    };

    let zoomed = draw(0.0, 0.25);
    let reversed = draw(32.0, -0.25);
    assert_ne!(
        zoomed.pixmap.data(),
        reversed.pixmap.data(),
        "reverse maps the exact sample frames in descending order"
    );

    let summary_only = Rc::new(super::super::Wave::new(
        wave.rate,
        wave.frames,
        wave.per,
        wave.peaks.to_vec(),
    ));
    let mut envelope = ui::Canvas::new(128, 40, 1.0).unwrap();
    super::super::render(
        &mut envelope,
        &summary_only,
        body,
        body,
        Source {
            x0: 0.0,
            x1: 128.0,
            frame0: 0.0,
            frames_per_x: 0.25,
        },
        |_| 1.0,
        ui::Color::rgb(0xf0f0f0),
        None,
    );
    assert_ne!(
        zoomed.pixmap.data(),
        envelope.pixmap.data(),
        "close zoom uses PCM rather than magnifying coarse peak bins"
    );
}

#[test]
fn reversed_sampler_maps_trimmed_windows_to_original_frames() {
    let map = super::super::clip::waveform_source_ms;
    assert_eq!(map(100.0, 48000, 48000, false), 100.0);
    assert_eq!(map(100.0, 48000, 48000, true), 900.0);
    assert_eq!(map(400.0, 48000, 48000, true), 600.0);
}

#[test]
fn columns_use_exact_bin_extrema_at_every_zoom() {
    let wave = wave(&[(-0.1, 0.2), (-0.8, 0.3), (-0.05, 0.9), (0.0, 0.0)]);
    for width in [2.0, 7.5, 400.0] {
        for scale in [1.0, 1.5, 2.0] {
            for reverse in [false, true] {
                let mut map = source(width, &wave);
                if reverse {
                    map.frame0 = wave.frames as f64;
                    map.frames_per_x *= -1.0;
                }
                let peaks = columns::sample(&wave, map, 0.0, width, scale);
                assert!(!peaks.is_empty());
                assert!(peaks.windows(2).all(|p| p[0].x <= p[1].x));
                for p in &peaks {
                    let pixel = (p.x.min(width - 0.0001) * scale).floor();
                    let a = (pixel / scale).max(0.0);
                    let b = ((pixel + 1.0) / scale).min(width);
                    let expected =
                        super::super::peaks::range(&wave, map.frame(a), map.frame(b)).unwrap();
                    assert_eq!((p.lo, p.hi), expected, "{width} {scale} {reverse}");
                }
            }
        }
    }
}

#[test]
fn close_zoom_uses_pcm_inside_a_peak_block() {
    let mut left = vec![0.0; 128];
    left[41] = 0.95;
    let sample = std::sync::Arc::new(engine::Sample {
        rate: 48_000,
        right: left.clone(),
        left,
    });
    let wave = super::super::Wave::from_shared_sample(&sample);
    let map = Source {
        x0: 0.0,
        x1: 64.0,
        frame0: 0.0,
        frames_per_x: 2.0,
    };
    let peaks = columns::sample(&wave, map, 0.0, 64.0, 1.0);
    assert!(
        peaks
            .iter()
            .any(|p| p.hi == 0.95 && (20.0..21.0).contains(&p.x))
    );
    assert!(
        peaks
            .iter()
            .filter(|p| p.x < 19.0 || p.x > 22.0)
            .all(|p| p.hi == 0.0)
    );
}

#[test]
fn streamed_windows_match_full_pcm_at_fractional_zoom_and_dpi() {
    use std::sync::Arc;

    let left: Vec<f32> = (0..512)
        .map(|i| ((i * 37 % 101) as f32 / 50.0 - 1.0) * 0.8)
        .collect();
    let right: Vec<f32> = left.iter().map(|v| -*v * 0.7).collect();
    let full = Arc::new(engine::Sample {
        rate: 48_000,
        left: left.clone(),
        right: right.clone(),
    });
    let window = Arc::new(engine::Sample {
        rate: 48_000,
        left: left[64..384].to_vec(),
        right: right[64..384].to_vec(),
    });
    let complete = std::rc::Rc::new(super::super::Wave::from_shared_sample(&full));
    let summary = std::rc::Rc::new(super::super::Wave::new(
        complete.rate,
        complete.frames,
        complete.per,
        complete.peaks.to_vec(),
    ));
    let body = ui::Rect::new(0.0, 0.0, 128.0, 40.0);
    for scale in [1.0, 1.5, 2.0] {
        for reverse in [false, true] {
            let map = Source {
                x0: 0.0,
                x1: 128.0,
                frame0: if reverse { 300.0 } else { 100.0 },
                frames_per_x: if reverse { -0.5 } else { 0.5 },
            };
            let draw = |wave: &std::rc::Rc<super::super::Wave>, window| {
                let mut canvas =
                    ui::Canvas::new((128.0 * scale) as u32, (40.0 * scale) as u32, scale).unwrap();
                super::super::render_window(
                    &mut canvas,
                    wave,
                    body,
                    body,
                    map,
                    window,
                    |_| 1.0,
                    ui::Color::rgb(0xf0f0f0),
                    None,
                );
                canvas
            };
            let reference = draw(&complete, None);
            let streamed = draw(&summary, Some((64, Arc::clone(&window))));
            assert_eq!(
                reference.pixmap.data(),
                streamed.pixmap.data(),
                "scale {scale}, reverse {reverse}"
            );
        }
    }
}

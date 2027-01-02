// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Reproducible offscreen playlist benchmark. Times include CPU painting and
//! the app's damage calculation. They exclude OS presentation and display
//! pacing. Synthetic stereo PCM, peaks and tone analysis are prepared before
//! timing; the first full paint is reported separately from warmed frames.
//!
//! Run with:
//! `cargo test --release -p app --lib playlist::tests::large_ui_bench::profile_playlist_large_ui -- --exact --ignored --nocapture --test-threads=1`
//!
//! Optional comma-separated settings:
//! - HAZE_UI_BENCH_CLIPS=20000,100000
//! - HAZE_UI_BENCH_SCALE=1,1.5,2
//! - HAZE_UI_BENCH_LAYOUT=spread,stacked
//! - HAZE_UI_BENCH_COLOR=off,map,multiband
//! - HAZE_UI_BENCH_CASE=scroll,zoom,select,move,waveform
//! - HAZE_UI_BENCH_FRAMES=24
//!
//! Defaults use 20k/100k clips, scale 1, spread layout, off/multiband
//! color, all cases, and 24 measured frames after 2 warm-up frames. Logical
//! viewport size is 1600×900. Animation and wheel smoothing are disabled to
//! make each input correspond to its immediate view change. Percentiles
//! use nearest rank. The waveform case explicitly damages the whole grid.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use model::{ChannelKind, Clip, ClipSource};
use ui::{Canvas, Rect};

use crate::app::{Action, App, Drag, Win};
use crate::playlist::{arr_mut, clips, PlDrag, PGeom, Wave, BAR_W};
use crate::snap::EditorSnap;

const WIDTH: u32 = 1600;
const HEIGHT: u32 = 900;
const WARMUP: usize = 2;
const SAMPLE_RATE: u32 = 48_000;

fn options(name: &str, default: &str) -> Vec<String> {
    let value = std::env::var(name).unwrap_or_else(|_| default.to_string());
    let values: Vec<_> = value.split(',').map(|s| s.trim().to_string()).collect();
    assert!(
        values.iter().all(|s| !s.is_empty()),
        "{name} contains an empty value"
    );
    values
}

fn millis(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

/// Nearest-rank percentiles, with the maximum retained separately.
fn report(name: &str, phase: &str, mut times: Vec<f64>) {
    assert!(!times.is_empty());
    times.sort_by(f64::total_cmp);
    let rank = |percent: usize| times[(times.len() * percent).div_ceil(100) - 1];
    let (p50, p95, max) = (rank(50), rank(95), times[times.len() - 1]);
    println!("{name} {phase} ms p50 {p50:.3} p95 {p95:.3} max {max:.3}");
    println!("QA_METRIC {name}_{phase}_p50_ms {p50:.3}");
    println!("QA_METRIC {name}_{phase}_p95_ms {p95:.3}");
    println!("QA_METRIC {name}_{phase}_max_ms {max:.3}");
}

/// Builds a deterministic project using real audio clip and waveform paths.
/// The returned samples keep the waveform's optional PCM references alive.
fn fixture(count: usize, layout: &str) -> (App, Vec<Arc<engine::Sample>>) {
    assert!(
        (1_000..=1_000_000).contains(&count),
        "clip count must be between 1000 and 1000000"
    );
    assert!(
        matches!(layout, "spread" | "stacked"),
        "unknown layout {layout}"
    );
    let mut app = super::app();
    let mut samples = Vec::new();
    let mut channels = Vec::new();
    for (i, channel) in app
        .state
        .session
        .project
        .project_mut_for_test()
        .channels
        .iter_mut()
        .enumerate()
    {
        let path = format!("ui-benchmark-{i}.wav");
        channel.kind = ChannelKind::AudioClip;
        channel.sample_path = Some(path.clone());
        channels.push(channel.index);
        // Five distinct harmonic/transient signals, with stereo variation.
        let frequency = 110.0 + 37.0 * i as f32;
        let signal = |frame: usize, side: f32| {
            let t = frame as f32 / SAMPLE_RATE as f32;
            let phase = std::f32::consts::TAU * frequency * t;
            let attack = (1.0 - (t * 4.0).fract()).powi(3);
            attack * (0.55 * (phase + side).sin() + 0.22 * (phase * 2.7).sin())
        };
        let sample = Arc::new(engine::Sample {
            rate: SAMPLE_RATE,
            left: (0..SAMPLE_RATE as usize * 2)
                .map(|n| signal(n, 0.0))
                .collect(),
            right: (0..SAMPLE_RATE as usize * 2)
                .map(|n| signal(n, 0.3))
                .collect(),
        });
        app.state.session.samples.waves.borrow_mut().insert(
            path.clone(),
            Some(Rc::new(Wave::from_shared_sample(&sample))),
        );
        let tones = dsp::tone::Tones::analyse_stereo(&sample.left, &sample.right, sample.rate);
        app.state
            .session
            .samples
            .tones
            .borrow_mut()
            .insert(path, Some(Rc::new(tones)));
        samples.push(sample);
    }
    assert!(!channels.is_empty());
    let list = (0..count)
        .map(|i| {
            let (bar, track) = match layout {
                "spread" => (i / 32, (i % 32) as u16),
                // Four overlapping clips on each of four tracks.
                "stacked" => (i / 16, ((i / 4) % 4) as u16),
                _ => unreachable!(),
            };
            let source = if i % 5 == 4 {
                ClipSource::Pattern(1)
            } else {
                ClipSource::Channel(channels[i % channels.len()])
            };
            Clip::new(
                (bar as u32) * 96,
                if layout == "stacked" { 144 } else { 80 },
                track,
                source,
            )
        })
        .collect();
    arr_mut(&mut app.state.session).clips = list;
    app.state.z = vec![Win::Playlist];
    app.state.wins[Win::Playlist.slot().unwrap()].maxed = true;
    app.state.playlist.snap = EditorSnap::Events;
    (app, samples)
}

fn paint_damage(app: &mut App, canvas: &mut Canvas) {
    let damage = app
        .take_damage()
        .expect("input must damage or scroll the playlist");
    app.paint_region(canvas, damage.as_deref());
}

#[test]
#[ignore = "offscreen playback repaint benchmark"]
fn profile_playhead_with_audio_clips() {
    use crate::app::Shown;

    let (mut app, _samples) = fixture(1_000, "spread");
    let channel = app.state.session.project.channels[0].index;
    let mut canvas = Canvas::new(WIDTH, HEIGHT, 1.0).unwrap();
    for audio in [false, true] {
        crate::playlist::arr_mut(&mut app.state.session).clips = if audio {
            (0..4)
                .map(|i| Clip::new(i * 384, 384, 0, ClipSource::Channel(channel)))
                .collect()
        } else {
            Vec::new()
        };
        app.state.playlist_scroll = (0.0, 0.0);
        app.show_playback(Shown {
            playing: true,
            song: true,
            ..Default::default()
        });
        let _ = app.take_damage();
        app.paint(&mut canvas, None);
        let mut times = Vec::new();
        for frame in 1..=120 {
            let started = Instant::now();
            app.show_playback(Shown {
                playing: true,
                song: true,
                tick: f64::from(frame) * 4.0,
                ..Default::default()
            });
            paint_damage(&mut app, &mut canvas);
            times.push(millis(started));
        }
        report(
            if audio {
                "playhead_audio"
            } else {
                "playhead_empty"
            },
            "frame",
            times,
        );
        app.show_playback(Shown::default());
    }
}

fn run_case(app: &mut App, canvas: &mut Canvas, name: &str, case: &str, frames: usize) {
    app.drag = None;
    app.state.playlist.overlay = None;
    app.state.playlist.sel.clear();
    app.state.playlist.move_preview.clear();
    let scroll_x = (clips(&app.state.session).len() as f32 * BAR_W / 32.0 * 0.2).min(2000.0);
    app.state.playlist_scroll = (scroll_x, 0.0);
    app.state.playlist_bar_w = BAR_W;
    app.invalidate();
    paint_damage(app, canvas);
    let grid = crate::views::playlist::grid_of(&app.state).expect("visible playlist");
    let center = (grid.cx(), grid.cy());
    assert!(
        app.top_hit(center.0, center.1)
            .is_some_and(|h| h.action == Action::PlaylistArea)
    );
    app.mouse_move(center.0, center.1);
    if app.has_damage() {
        paint_damage(app, canvas);
    }

    let mut origin = (grid.x + 10.0, grid.y + 4.0);
    match case {
        "select" => {
            let anchor = PGeom::new(&app.state, grid).selection_point(origin.0, origin.1);
            app.drag = Some(Drag::Pl(PlDrag::Marquee {
                anchor,
                base: Vec::new(),
                toggle: false,
                original: Vec::new(),
            }));
        }
        "move" => {
            let geom = PGeom::new(&app.state, grid);
            let (index, clip, rect) = clips(&app.state.session)
                .iter()
                .enumerate()
                .map(|(i, c)| (i, *c, geom.clip_rect(c).intersect(&grid)))
                .find(|(_, _, r)| r.w > 6.0 && r.h > 6.0)
                .expect("visible clip for drag");
            origin = (rect.cx(), rect.cy());
            app.drag = Some(Drag::Pl(PlDrag::Move {
                x0: origin.0,
                y0: origin.1,
                anchor_tick: geom.tick_at64(origin.0),
                orig: vec![(index, clip)],
                fresh: false,
            }));
        }
        "scroll" | "zoom" | "waveform" => {}
        _ => panic!("unknown benchmark case {case}"),
    }

    let mut input = Vec::with_capacity(frames);
    let mut paint = Vec::with_capacity(frames);
    let mut total = Vec::with_capacity(frames);
    for frame in 0..(WARMUP + frames) {
        let start = Instant::now();
        match case {
            "scroll" => {
                let before = app.state.playlist_scroll.0;
                app.wheel(if frame % 2 == 0 { -1.0 } else { 1.0 }, 0.0, false, false);
                assert_ne!(
                    app.state.playlist_scroll.0, before,
                    "horizontal wheel must scroll"
                );
            }
            "zoom" => {
                let before = app.state.playlist_bar_w;
                app.wheel(0.0, if frame % 2 == 0 { 1.0 } else { -1.0 }, false, true);
                assert_ne!(app.state.playlist_bar_w, before, "Ctrl+wheel must zoom");
            }
            "select" => {
                let k = (frame % 8) as f32 / 8.0;
                app.mouse_move(
                    grid.x + grid.w * (0.45 + 0.35 * k),
                    grid.y + grid.h * (0.45 + 0.35 * k),
                );
                assert!(
                    !app.state.playlist.sel.is_empty(),
                    "marquee must select clips"
                );
            }
            "move" => {
                app.mouse_move(origin.0 + 10.0 + (frame % 8) as f32 * 4.0, origin.1);
                assert!(
                    !app.state.playlist.move_preview.is_empty(),
                    "drag must preview a clip"
                );
            }
            "waveform" => {
                // Repaint the actual playlist grid, including the waveforms.
                app.damage_rect(Rect::new(grid.x, grid.y, grid.w, grid.h));
            }
            _ => unreachable!(),
        }
        let damage = app
            .take_damage()
            .expect("benchmark operation must request paint");
        let input_ms = millis(start);
        let paint_start = Instant::now();
        app.paint_region(canvas, damage.as_deref());
        let paint_ms = millis(paint_start);
        let total_ms = millis(start);
        if frame >= WARMUP {
            input.push(input_ms);
            paint.push(paint_ms);
            total.push(total_ms);
        }
    }
    report(name, "input", input);
    report(name, "paint", paint);
    report(name, "total", total);
    app.drag = None;
}

#[test]
#[ignore = "explicit offscreen performance benchmark"]
fn profile_playlist_large_ui() {
    let counts = options("HAZE_UI_BENCH_CLIPS", "20000,100000");
    let scales = options("HAZE_UI_BENCH_SCALE", "1");
    let layouts = options("HAZE_UI_BENCH_LAYOUT", "spread");
    let colors = options("HAZE_UI_BENCH_COLOR", "off,multiband");
    let cases = options("HAZE_UI_BENCH_CASE", "scroll,zoom,select,move,waveform");
    let frames: usize = std::env::var("HAZE_UI_BENCH_FRAMES")
        .unwrap_or_else(|_| "24".into())
        .parse()
        .expect("frame count");
    assert!(
        (1..=10_000).contains(&frames),
        "frame count must be between 1 and 10000"
    );

    crate::anim::set_level(crate::anim::Level::Off);
    crate::prefs::set_slider(&crate::prefs::SMOOTHING, 0);
    crate::prefs::set_slider(&crate::prefs::HORIZONTAL_SCROLLING_SPEED, 256);
    crate::prefs::set_slider(&crate::prefs::VERTICAL_SCROLLING_SPEED, 256);
    for count in counts {
        let count: usize = count.parse().expect("clip count");
        for layout in &layouts {
            for scale in &scales {
                let scale: f32 = scale.parse().expect("scale");
                assert!(
                    (0.5..=3.0).contains(&scale),
                    "scale must be between 0.5 and 3"
                );
                for color in &colors {
                    let color_index = match color.as_str() {
                        "off" => 0,
                        "map" => 1,
                        "multiband" => 2,
                        _ => panic!("unknown waveform color {color}"),
                    };
                    crate::prefs::set_choice(&crate::prefs::COLORFUL_WAVEFORMS, color_index);
                    let (mut app, _samples) = fixture(count, layout);
                    let mut canvas = Canvas::new(
                        (WIDTH as f32 * scale).round() as u32,
                        (HEIGHT as f32 * scale).round() as u32,
                        scale,
                    )
                    .expect("create benchmark canvas");
                    let scale_tag = format!("{scale:.2}").replace('.', "_");
                    let prefix = format!("ui_{count}_{layout}_{scale_tag}_{color}");
                    let start = Instant::now();
                    app.paint(&mut canvas, None);
                    println!("QA_METRIC {prefix}_cold_full_paint_ms {:.3}", millis(start));
                    for case in &cases {
                        run_case(
                            &mut app,
                            &mut canvas,
                            &format!("{prefix}_{case}"),
                            case,
                            frames,
                        );
                    }
                }
            }
        }
    }
}

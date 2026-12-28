// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

#[test]
fn waveform_history_flows_downward() {
    let r = ui::Rect::new(10.0, 20.0, 12.0, 200.0);
    let mut wave: std::collections::VecDeque<_> = (0..4000).map(|_| [0.0, 0.0]).collect();
    wave[3998] = [-1.0, 0.5];
    wave[3950] = [0.5, 0.5];
    let ends = (1..=4000).collect();
    let pts = super::meter_view::wave_outline(r, &wave, &ends, 4000.0, 1000, 1.0);
    assert_eq!(pts[0], (10.0, 20.0));
    assert_eq!(pts[1], (16.0, 21.0));
    assert_eq!(pts[2], (16.0, 22.0));
    assert_eq!(pts[399], (19.0, 22.0));
    assert_eq!(pts[200].1, 220.0);
    assert_eq!(pts.last(), Some(&(19.0, 20.0)));
}

#[test]
fn waveform_filled_outline_visual_review() {
    let Some(path) = std::env::var_os("HAZE_WAVE_REVIEW") else { return };
    let mut canvas = ui::Canvas::new(240, 260, 1.0).unwrap();
    canvas.fill_rect(ui::Rect::new(0.0, 0.0, 240.0, 260.0), ui::Color::rgb(0x24282b));
    for (i, width) in [12.0, 24.0, 48.0].into_iter().enumerate() {
        let wave = (0..220)
            .map(|n| {
                let x = n as f32;
                let a = (x * 0.14).sin().abs() * (x * 0.036).sin().abs();
                [-a, a * 0.8]
            })
            .collect();
        let ends = (1..=220).map(|n| n * 48).collect();
        let pts = super::meter_view::wave_outline(
            ui::Rect::new(20.0 + i as f32 * 70.0, 20.0, width, 220.0),
            &wave,
            &ends,
            220.0 * 48.0,
            48000,
            1.0,
        );
        canvas.fill_polygon(&pts, ui::Color::rgb(0xa0db40));
    }
    canvas.pixmap.save_png(std::path::PathBuf::from(path)).unwrap();
}

#[test]
fn waveform_colours_only_the_loud_portions() {
    use ui::{Canvas, Color, Rect};
    let mut canvas = Canvas::new(100, 100, 1.0).unwrap();
    let green = Color::rgb(0x00ff00);
    let yellow = Color::rgb(0xffff00);
    let red = Color::rgb(0xff0000);
    let points =
        [(0.0, 0.0), (100.0, 0.0), (100.0, 30.0), (55.0, 30.0), (55.0, 90.0), (45.0, 90.0), (45.0, 30.0), (0.0, 30.0)];
    super::meter_view::paint_wave_zones(
        &mut canvas,
        Rect::new(0.0, 0.0, 100.0, 100.0),
        &points,
        1.25,
        0.5,
        1.0,
        green,
        yellow,
        red,
    );
    let pixel = |x, y| canvas.pixmap.pixel(x, y).unwrap();
    assert_eq!(pixel(5, 10).red(), 255);
    assert_eq!(pixel(5, 10).green(), 0);
    assert_eq!(pixel(20, 10).green(), 255);
    assert_eq!(pixel(20, 10).red(), 255);
    assert_eq!(pixel(50, 10).red(), 0);
    assert_eq!(pixel(50, 60).red(), 0);
    assert_eq!(pixel(50, 60).green(), 255);
    assert_eq!(pixel(95, 60).alpha(), 0);
}
use super::*;

#[test]
fn fader_detent_approaches_latches_and_releases_smoothly() {
    let mut latched = false;
    // Outside approach band: exact 1:1 tracking.
    assert_eq!(fader_detent(0.5, &mut latched), 0.5);
    assert!(!latched);

    // Inside approach band from below: slowed down without jumping.
    let approaching = fader_detent(FADER_DETENT_POS - 0.014, &mut latched);
    assert!(approaching > FADER_DETENT_POS - 0.014 && approaching < FADER_DETENT_POS);
    assert!(!latched);

    // Enter detent from below: snaps to exact 0.0 dB.
    assert_eq!(fader_detent(FADER_DETENT_POS - 0.003, &mut latched), FADER_DETENT_POS);
    assert!(latched);
    assert_eq!(engine::laws::fader_gain(FADER_DETENT_POS), 1.0);

    // Hysteresis holds 0.0 dB against small jitter on both sides.
    assert_eq!(fader_detent(FADER_DETENT_POS + 0.009, &mut latched), FADER_DETENT_POS);
    assert_eq!(fader_detent(FADER_DETENT_POS - 0.010, &mut latched), FADER_DETENT_POS);
    assert!(latched);

    // Breaking past EXIT releases smoothly above 0 dB with no permanent lock or big jump.
    let released = fader_detent(FADER_DETENT_POS + FADER_DETENT_EXIT + 0.002, &mut latched);
    assert!(!latched);
    assert!((released - (FADER_DETENT_POS + 0.002)).abs() < 1e-12);

    // Symmetric approach and latch from above.
    assert_eq!(fader_detent(FADER_DETENT_POS + 0.002, &mut latched), FADER_DETENT_POS);
    assert!(latched);
    let released_down = fader_detent(FADER_DETENT_POS - FADER_DETENT_EXIT - 0.004, &mut latched);
    assert!(!latched);
    assert!((released_down - (FADER_DETENT_POS - 0.004)).abs() < 1e-12);
}

#[test]
fn fader_readout_only_shows_unity_while_held() {
    use super::*;
    assert_eq!(fader_readout(FADER_DETENT_POS, false), None);
    assert_eq!(fader_readout(FADER_DETENT_POS, true).as_deref(), Some("0.0 dB"));
    assert!(fader_readout(0.5, false).unwrap().starts_with('-'));
    assert!(fader_readout(1.0, false).unwrap().starts_with('+'));
    assert_eq!(fader_readout(0.0, false).as_deref(), Some("-inf dB"));
}

#[test]
fn fader_and_meter_share_the_level_area() {
    use super::*;
    let ly = Ly::new(ui::Rect::new(0.0, 20.0, 800.0, 500.0));
    let area = ly.levels();
    assert_eq!(ly.fader_y(1.0), area.y + HANDLE_MARGIN);
    assert_eq!(ly.fader_y(0.0), area.bottom() - HANDLE_MARGIN);
    assert_eq!(ly.travel(), area.h - 2.0 * HANDLE_MARGIN);
}

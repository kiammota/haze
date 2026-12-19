// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

#[test]
fn waveform_history_flows_downward() {
    let r = ui::Rect::new(10.0, 20.0, 12.0, 200.0);
    let wave = [[0.1, 0.1], [0.5, 0.25], [1.0, 0.5]].into_iter().collect();
    let ends = [100, 200, 300].into_iter().collect();
    let pts = super::meter_view::wave_outline(r, &wave, &ends, 300.0, 10000);
    assert_eq!(pts[0], (10.0, 20.0));
    assert_eq!(pts[1], (13.0, 21.0));
    assert_eq!(pts[2], (15.4, 22.0));
    assert_eq!(pts[200].1, 220.0);
    assert_eq!(pts.last(), Some(&(22.0, 20.0)));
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
                [a, a * 0.8]
            })
            .collect();
        let ends = (1..=220).map(|n| n * 480).collect();
        let pts = super::meter_view::wave_outline(
            ui::Rect::new(20.0 + i as f32 * 70.0, 20.0, width, 220.0),
            &wave,
            &ends,
            220.0 * 480.0,
            48000,
        );
        canvas.fill_polygon(&pts, ui::Color::rgb(0xa0db40));
    }
    canvas.pixmap.save_png(std::path::PathBuf::from(path)).unwrap();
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

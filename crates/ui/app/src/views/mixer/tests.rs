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
    let pts = super::meter_view::wave_outline(r, &wave, &ends, 4000.0, 1000);
    assert_eq!(pts[0], (10.0, 20.0));
    assert_eq!(pts[1], (16.0, 21.0));
    assert!((pts[2].0 - (16.0 - 6.0 * (48.0 + 20.0 * 0.5_f32.log10()) / 48.0)).abs() < 0.001);
    assert!((pts[399].0 - (16.0 + 6.0 * (48.0 + 20.0 * 0.5_f32.log10()) / 48.0)).abs() < 0.001);
    assert_eq!(pts[200].1, 220.0);
    assert_eq!(pts.last(), Some(&(22.0, 20.0)));
}

#[test]
fn waveform_filled_outline_visual_review() {
    let Some(path) = std::env::var_os("HAZE_WAVE_REVIEW") else {
        return;
    };
    let mut canvas = ui::Canvas::new(240, 260, 1.0).unwrap();
    canvas.fill_rect(
        ui::Rect::new(0.0, 0.0, 240.0, 260.0),
        ui::Color::rgb(0x24282b),
    );
    for (i, width) in [12.0, 24.0, 48.0].into_iter().enumerate() {
        let wave = (0..4000)
            .map(|n| {
                let x = n as f32 / (4000.0 / 220.0);
                let a = (x * 0.14).sin().abs() * (x * 0.036).sin().abs();
                [-a, a * 0.8]
            })
            .collect();
        let ends = (1..=4000).map(|n| n * 48).collect();
        let pts = super::meter_view::wave_outline(
            ui::Rect::new(20.0 + i as f32 * 70.0, 20.0, width, 220.0),
            &wave,
            &ends,
            4000.0 * 48.0,
            48000,
        );
        canvas.fill_polygon(&pts, ui::Color::rgb(0xa0db40));
    }
    canvas
        .pixmap
        .save_png(std::path::PathBuf::from(path))
        .unwrap();
}

#[test]
fn waveform_colours_only_the_loud_portions() {
    use ui::{Canvas, Color, Rect};
    let mut canvas = Canvas::new(100, 100, 1.0).unwrap();
    let green = Color::rgb(0x00ff00);
    let yellow = Color::rgb(0xffff00);
    let red = Color::rgb(0xff0000);
    let points = [
        (0.0, 0.0),
        (100.0, 0.0),
        (100.0, 30.0),
        (55.0, 30.0),
        (55.0, 90.0),
        (45.0, 90.0),
        (45.0, 30.0),
        (0.0, 30.0),
    ];
    super::meter_view::paint_wave_zones(
        &mut canvas,
        Rect::new(0.0, 0.0, 100.0, 100.0),
        &points,
        0.5,
        0.8,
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
fn fader_and_scale_share_db_positions_and_drag_mapping() {
    let ly = Ly::new(Rect::new(0.0, 0.0, 900.0, 760.0));
    for alternate in [false, true] {
        let scale = FaderScale {
            floor: -60.0,
            alternate,
        };
        for db in [0.0_f32, -3.0, -6.0, -12.0, -24.0, -36.0] {
            let value = engine::laws::fader_of_gain(10.0_f64.powf(f64::from(db) / 20.0));
            let expected = level_y(ly.level_scale(), db, scale.floor, alternate);
            let y = scale.y(&ly, value);
            assert!(
                (y - expected).abs() < 0.01,
                "{db} dB, alternate {alternate}"
            );
            let moved = scale.dragged(&ly, value, 2.0);
            assert!(
                (scale.y(&ly, moved) - y - 2.0).abs() < 0.01,
                "{db} dB, alternate {alternate}"
            );
        }
        assert!(scale.dragged(&ly, 0.8, -10000.0) > 1.0);
        assert!(scale.dragged(&ly, 0.8, 10000.0) < 0.0);
    }
}

#[test]
fn routing_cable_fits_above_scrollbar_without_moving_sockets() {
    let points = [
        (0.0, 60.0),
        (25.0, 95.0),
        (50.0, 140.0),
        (75.0, 95.0),
        (100.0, 62.0),
    ];
    let fitted = frame::fit_cable(&points, 80.0);
    assert_eq!(fitted[0], points[0]);
    assert_eq!(fitted[4], points[4]);
    assert!(fitted.iter().all(|p| p.1 <= 80.0));
    assert!(matches!(
        frame::fit_cable(&points, 150.0),
        std::borrow::Cow::Borrowed(_)
    ));
}

#[test]
fn waveform_reaches_meter_edges_at_full_scale_and_clamps() {
    let r = Rect::new(10.0, 20.0, 12.0, 4.0);
    let ends = [4000].into_iter().collect();
    for envelope in [[-1.5, 0.0], [0.0, 1.0], [-1.0, 1.0]] {
        let wave = [envelope].into_iter().collect();
        let points = meter_view::wave_outline(r, &wave, &ends, 4000.0, 1000);
        assert_eq!(points[0].0, r.x);
        assert_eq!(points.last().unwrap().0, r.right());
    }
}

#[test]
fn search_focus_keeps_strip_geometry_and_controls_leave_a_safe_gap() {
    use crate::app::{App, Action, Win};

    let mut app = App::new(None);
    app.state.z = vec![Win::Mixer];
    let mut canvas = ui::Canvas::new(1920, 1080, 1.0).unwrap();
    app.paint(&mut canvas, None);
    let hit = |app: &App, action: Action| {
        app.hits
            .iter()
            .rev()
            .find(|h| h.action == action)
            .unwrap()
            .rect
    };
    let search = hit(&app, Action::MixerSearch);
    let pan = hit(&app, Action::Knob(KnobId::MixPan(0)));
    let fader = hit(&app, Action::Fader(0));
    assert!(search.bottom() < pan.y);
    assert!(fader.y - pan.bottom() >= 40.0);
    assert_eq!(fader.w, 20.0);
    assert!(crate::mixer::key(
        &mut app,
        &crate::keys::Key::Character("f".into()),
        true,
        false
    ));
    app.paint(&mut canvas, None);
    assert_eq!(hit(&app, Action::MixerSearch), search);
    assert_eq!(hit(&app, Action::Knob(KnobId::MixPan(0))), pan);
    assert_eq!(hit(&app, Action::Fader(0)), fader);
}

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
    assert_eq!(
        fader_detent(FADER_DETENT_POS - 0.003, &mut latched),
        FADER_DETENT_POS
    );
    assert!(latched);
    assert_eq!(engine::laws::fader_gain(FADER_DETENT_POS), 1.0);

    // Hysteresis holds 0.0 dB against small jitter on both sides.
    assert_eq!(
        fader_detent(FADER_DETENT_POS + 0.009, &mut latched),
        FADER_DETENT_POS
    );
    assert_eq!(
        fader_detent(FADER_DETENT_POS - 0.010, &mut latched),
        FADER_DETENT_POS
    );
    assert!(latched);

    // Breaking past EXIT releases smoothly above 0 dB with no permanent lock or big jump.
    let released = fader_detent(FADER_DETENT_POS + FADER_DETENT_EXIT + 0.002, &mut latched);
    assert!(!latched);
    assert!((released - (FADER_DETENT_POS + 0.002)).abs() < 1e-12);

    // Symmetric approach and latch from above.
    assert_eq!(
        fader_detent(FADER_DETENT_POS + 0.002, &mut latched),
        FADER_DETENT_POS
    );
    assert!(latched);
    let released_down = fader_detent(FADER_DETENT_POS - FADER_DETENT_EXIT - 0.004, &mut latched);
    assert!(!latched);
    assert!((released_down - (FADER_DETENT_POS - 0.004)).abs() < 1e-12);
}

#[test]
fn fader_readout_only_shows_unity_while_held() {
    use super::*;
    assert_eq!(fader_readout(FADER_DETENT_POS, false), None);
    assert_eq!(
        fader_readout(FADER_DETENT_POS, true).as_deref(),
        Some("0.0 dB")
    );
    assert!(fader_readout(0.5, false).unwrap().starts_with('-'));
    assert!(fader_readout(1.0, false).unwrap().starts_with('+'));
    assert_eq!(fader_readout(0.0, false).as_deref(), Some("—"));
    assert_eq!(fader_db_text(0.0), "—");
}

#[test]
fn levels_fill_available_height_and_readout_stays_above() {
    let mut previous_height = 0.0;
    for height in [MIN_STRIP_H, 300.0, 400.0, 800.0, 1200.0] {
        let ly = Ly::new(Rect::new(0.0, 20.0, 900.0, height));
        let levels = ly.levels();
        let readout = ly.db_readout(0.0, STRIP_W);
        assert!(levels.h >= MIN_LEVEL_H && levels.h > previous_height);
        assert_eq!(levels.bottom(), ly.bottom - FOOTER_H - CHANNEL_CONTROLS_H);
        assert!(readout.bottom() < levels.y);
        previous_height = levels.h;
    }
}

#[test]
fn unity_label_survives_compact_scales() {
    for height in [MIN_STRIP_H, 320.0, 400.0, 1080.0] {
        for alternate in [false, true] {
            let ly = Ly::new(Rect::new(0.0, 0.0, 900.0, height));
            let labels: Vec<_> = scale_labels(ly.level_scale(), -60.0, alternate).collect();
            assert_eq!(
                labels.iter().filter(|(label, _)| *label == "0 dB").count(),
                1
            );
            assert!(
                labels
                    .windows(2)
                    .all(|pair| pair[1].1 - pair[0].1 >= SCALE_LABEL_H)
            );
        }
    }
}

#[test]
fn excessive_docks_leave_master_and_panel_uncovered() {
    let strips = Rect::new(10.0, 0.0, 320.0, 400.0);
    let docks = Docks {
        parts: Default::default(),
        widths: [500.0, 0.0, 500.0],
        w: STRIP_W,
    };
    let middle = docks.area(strips);
    assert_eq!(middle.x, strips.x + MASTER_END);
    assert_eq!(middle.w, 0.0);
    assert!(middle.right() <= strips.right());
}

#[test]
fn fader_and_meter_share_the_level_area() {
    use super::*;
    let ly = Ly::new(ui::Rect::new(0.0, 20.0, 800.0, 500.0));
    let area = ly.levels();
    let scale = FaderScale {
        floor: -60.0,
        alternate: false,
    };
    assert!(scale.y(&ly, 1.0) >= area.y + HANDLE_MARGIN);
    assert_eq!(scale.y(&ly, 0.0), ly.level_scale().bottom());
    assert_eq!(ly.travel(), ly.level_scale().h);
}

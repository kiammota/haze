// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Windows devices have a Mode combo (spec: audio/wasapi-low-latency.md 4.2): in exclusive mode a line says other
/// programs can't play on the device, and its buffer lengths are the device's periods; under an ASIO driver the
/// combo is greyed. Linux devices have one too (the sound server, or ALSA directly). Elsewhere there is none.
#[test]
fn the_mode_combo_on_windows_devices() {
    use crate::audio_cfg::{AudioCfg, Set, SMALLEST};
    use crate::device::Periods;
    use crate::views::settings::{page, Row, SAct, AUDIO, BUFFER_LENGTH, MODE};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.open_settings(AUDIO);
    let rows = |app: &App| {
        page(AUDIO, &app.state)
            .into_iter()
            .flat_map(|g| g.rows)
            .collect::<Vec<_>>()
    };
    let mode = |app: &App| {
        rows(app).iter().find_map(|r| match r {
            Row::Combo(v, _, l) if *l == MODE => Some(v.clone()),
            _ => None,
        })
    };
    let alone = |app: &App| {
        rows(app)
            .iter()
            .any(|r| matches!(r, Row::Text(t, _) if t.starts_with("Other programs can't play on")))
    };
    let has_mode = cfg!(windows) || cfg!(target_os = "linux");
    assert_eq!(
        (mode(&app), alone(&app)),
        (has_mode.then(|| "Shared".to_string()), false)
    );
    if cfg!(target_os = "linux") {
        app.state.settings.audio = AudioCfg::default().with(Set::Mode(true));
        assert_eq!(
            (mode(&app).as_deref(), alone(&app)),
            (Some("Exclusive"), true)
        );
    }
    if !cfg!(windows) {
        return;
    }
    // Exclusive, on this PC's Realtek endpoint as measured (only the page's copy of the settings: nothing opens).
    let realtek = Periods {
        rate: 48000,
        shared: Some((480, 480, 480, 480)),
        shared_buffer: 1056,
        exclusive: (100_000, 30_000),
        exclusive_rates: vec![],
    };
    app.state.settings.audio = AudioCfg::default().with(Set::Mode(true));
    app.state.settings.periods = Some(realtek);
    app.state.settings.rate = Some(48000);
    assert_eq!(
        (mode(&app).as_deref(), alone(&app)),
        (Some("Exclusive"), true)
    );
    app.invalidate();
    frame(&mut app, &mut c, None);
    let combo = |app: &App, label: &str| {
        app.hits
            .iter()
            .rev()
            .find(|h| matches!(&h.action, Action::Settings(SAct::Combo(l, ..)) if *l == label))
            .map(|h| h.rect)
    };
    let r = combo(&app, BUFFER_LENGTH).expect("buffer length");
    click(&mut app, &mut c, r);
    let labels: Vec<String> = app
        .state
        .playlist
        .popup
        .take()
        .expect("a menu")
        .items
        .iter()
        .map(|i| i.label.to_string())
        .collect();
    assert_eq!(
        labels[..3],
        [
            "Device (480 frames (10.0 ms))",
            "Smallest (144 frames (3.0 ms))",
            "256 frames (5.3 ms)"
        ]
    );
    app.state.settings.audio.buffer = Some(SMALLEST);
    let buffer = rows(&app).iter().find_map(|r| match r {
        Row::Combo(v, _, l) if *l == BUFFER_LENGTH => Some(v.clone()),
        _ => None,
    });
    assert_eq!(buffer.as_deref(), Some("Smallest (144 frames (3.0 ms))"));
    // Under an ASIO driver: shown greyed, no menu.
    app.state.settings.audio = AudioCfg::default()
        .with(Set::Mode(true))
        .with(Set::Asio("Some ASIO".into()));
    app.invalidate();
    frame(&mut app, &mut c, None);
    assert_eq!(
        (mode(&app).as_deref(), alone(&app)),
        (Some("Exclusive"), false)
    );
    assert!(combo(&app, MODE).is_none(), "greyed");
}

#[test]
fn transport_releases_typed_keys_until_they_are_pressed_again() {
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.selected_channel = 1;
    app.state.toggles.push("typing");
    assert!(app.typing_key(KeyCode::KeyZ, true, false, false));
    app.state.session.transport.stop();
    app.release_transport_keys();
    assert!(app.typing_held.is_empty());
    assert!(app.typing_key(KeyCode::KeyZ, true, false, false));
    assert!(app.typing_held.is_empty(), "a held key cannot retrigger");
    assert!(app.typing_key(KeyCode::KeyZ, false, false, false));
    assert!(app.typing_key(KeyCode::KeyZ, true, false, false));
    assert_eq!(app.typing_held.len(), 1);
}

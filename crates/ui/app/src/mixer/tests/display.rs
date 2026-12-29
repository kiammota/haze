// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

#[test]
fn strip_switches_update_their_track_and_keep_slot_settings() {
    let mut a = app();
    let before = track(&a.state.session, 2).unwrap().clone();
    hit(&mut a, MHit::Polarity(2));
    hit(&mut a, MHit::Swap(2));
    hit(&mut a, MHit::Effects(2));
    let after = track(&a.state.session, 2).unwrap();
    assert_eq!(after.polarity, !before.polarity);
    assert_eq!(after.swap, !before.swap);
    assert_eq!(after.slots_enabled, !before.slots_enabled);
    assert_eq!(after.slots, before.slots, "the effects and their individual switches are preserved");
    hit(&mut a, MHit::Effects(2));
    assert_eq!(track(&a.state.session, 2).unwrap().slots_enabled, before.slots_enabled);
}

#[test]
fn strip_controls_fit_at_minimum_window_height() {
    use crate::app::{Action, Win};
    use crate::knobs::KnobId;

    let mut a = app();
    let ws = &mut a.state.wins[Win::Mixer.slot().unwrap()];
    (ws.maxed, ws.rect) = (false, ui::Rect::new(100.0, 100.0, 900.0, 400.0));
    a.state.z = vec![Win::Mixer];
    let mut canvas = ui::Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    a.paint(&mut canvas, None);
    let rect =
        |action: Action| a.hits.iter().rev().find(|h| h.action == action).map(|h| h.rect).expect("visible control");
    let fader = rect(Action::Fader(2));
    let sep = rect(Action::Knob(KnobId::MixSep(2)));
    let switches =
        [rect(Action::Mix(MHit::Polarity(2))), rect(Action::Mix(MHit::Swap(2))), rect(Action::Mix(MHit::Effects(2)))];
    assert!(fader.h > 24.0 && fader.bottom() < sep.y);
    assert!(switches.iter().all(|r| sep.bottom() < r.y));
    assert!(switches.windows(2).all(|r| r[0].right() < r[1].x));
    assert!(switches[2].bottom() < rect(Action::Mix(MHit::Arm(2))).y);
}

/// Gradient color...: greyed with one track selected; with several, their colours run from the first one's to the
/// last one's in track order (a hue sweep when either has none), one undo step.
#[test]
fn gradient_color_over_the_selected_tracks() {
    let mut a = app();
    let entry =
        |a: &App, n: u16| track_items(&a.state, n).into_iter().find(|i| i.label == "Gradient color...").unwrap();
    select(&mut a.state, 2, false);
    assert!(!entry(&a, 2).enabled, "one track");
    select(&mut a.state, 6, true);
    select(&mut a.state, 4, true);
    assert_eq!((entry(&a, 4).enabled, entry(&a, 4).cmd), (true, Cmd::Mixer(MCmd::GradientColor)));
    assert!(!entry(&a, 9).enabled, "a track outside the selection");
    let (red, blue) = (Rgb::new(200, 0, 0), Rgb::new(0, 0, 100));
    track_mut(&mut a.state.session, 2).unwrap().color = Some(red);
    track_mut(&mut a.state.session, 6).unwrap().color = Some(blue);
    let steps = a.state.session.history.at();
    run(&mut a, MCmd::GradientColor);
    let col = |a: &App, n: u16| track(&a.state.session, n).unwrap().color;
    assert_eq!((col(&a, 2), col(&a, 4), col(&a, 6)), (Some(red), Some(Rgb::new(100, 0, 50)), Some(blue)));
    assert_eq!(col(&a, 3), None, "unselected tracks keep theirs");
    assert_eq!(a.state.session.history.at(), steps + 1);
    crate::history_ui::undo(&mut a.state);
    assert_eq!(col(&a, 4), None);
}

/// File ▸ Render to wave file...: the Export form for the selected tracks, or the one clicked, named after it and
/// with WAV ticked; its export writes those tracks' outputs (`export::Job::tracks`).
#[test]
fn render_to_wave_file_opens_the_form_for_the_tracks() {
    let mut a = app();
    a.state.session.project.project_mut_for_test().patterns[0].notes.push(model::Note::step(0, 0));
    a.state.set_song_mode(false);
    let file = track_items(&a.state, 2).into_iter().find(|i| i.label == "File").unwrap();
    assert_eq!(file.children[3].cmd, Cmd::Mixer(MCmd::RenderWave(2)));
    track_mut(&mut a.state.session, 2).unwrap().name = Some("Bass: sub".into());
    run(&mut a, MCmd::RenderWave(2));
    let form = |a: &App| match &a.state.dialogs.last().expect("the form").body {
        crate::dialog::Body::Project(crate::project_forms::Form::Export(f)) => (**f).clone(),
        _ => panic!("not the Export form"),
    };
    let f = form(&a);
    assert_eq!(
        (f.tracks.clone(), f.name.text.as_str(), f.o.formats),
        (vec![2], "Bass_ sub", [true, false, false, false])
    );
    assert!(!f.check(2).1 && !f.check(3).1, "Split mixer tracks does not apply");
    let job = a.export_job(&f);
    assert_eq!((job.tracks, job.options.split), (vec![2], true));
    // The selection, when the track clicked is in it.
    a.state.dialogs.clear();
    select(&mut a.state, 2, false);
    select(&mut a.state, 4, true);
    run(&mut a, MCmd::RenderWave(4));
    let mut t = form(&a).tracks;
    t.sort_unstable();
    assert_eq!(t, [2, 4]);
}

/// Options ▸ View ▸ Waveforms (Alt+W, the title bar's View waveforms) and Extra properties (Haze's design):
/// switches of the window; with Waveforms on each track keeps its recent peaks, newest last, and the meters keep
/// moving until the waveforms are quiet.
#[test]
fn waveform_history_depends_on_audio_time_not_ui_updates() {
    let collect = |batch: usize| {
        let mut a = app();
        run(&mut a, MCmd::ViewWaveforms);
        let now = std::time::Instant::now();
        let bins: Vec<_> = (1..=200)
            .map(|i| {
                let v = if i == 43 { 0.8 } else { 0.125 };
                (i * 480, vec![[v, v * 0.5]])
            })
            .collect();
        for part in bins.chunks(batch) {
            feed_waveforms(&mut a.state, part.last().unwrap().0, 48000, part, true, now);
        }
        (a.state.mixer.wave_ends, a.state.mixer.waves, a.state.mixer.wave_cursor)
    };
    assert_eq!(collect(1), collect(17));
}

#[test]
fn view_waveforms_and_extra_properties() {
    use crate::keys::Key;
    let mut a = app();
    use crate::editor_settings::{self as es, EXTRA, WAVEFORMS};
    use crate::views::settings::{SAct, APPEARANCE};
    let view = |a: &App, label| {
        let group = crate::views::settings::page(APPEARANCE, &a.state).into_iter().find(|g| g.title == es::MIXER).unwrap();
        assert!(group.rows.iter().any(|r| matches!(r, crate::views::settings::Row::Check(k, _) if *k == label)));
        es::check(&a.state, label).unwrap()
    };
    assert!(!view(&a, WAVEFORMS));
    assert!(view(&a, EXTRA));
    a.settings_act(SAct::Check(EXTRA));
    assert!(!a.state.mixer.extra);
    assert!(key(&mut a, &Key::Character("w".into()), false, true), "Alt+W");
    assert!(view(&a, WAVEFORMS));
    assert!(feed_meters(&mut a.state, &[[0.5, -0.25], [0.0, 0.0]]));
    let now = std::time::Instant::now();
    assert!(feed_waveforms(&mut a.state, 480, 48000, &[(480, vec![[0.5, 0.25], [0.0, 0.0]])], true, now));
    assert_eq!(a.state.mixer.waves[0].back(), Some(&[0.5, 0.25]));
    assert_eq!(a.state.mixer.waves[1].back(), Some(&[0.0, 0.0]));
    let silence: Vec<_> = (2..=WAVE_LEN + 1).map(|i| (i as u64 * 480, vec![[0.0; 2]; 2])).collect();
    feed_waveforms(&mut a.state, (WAVE_LEN as u64 + 1) * 480, 48000, &silence, true, now);
    assert_eq!(a.state.mixer.waves[0].len(), WAVE_LEN);
    assert!(!a.state.mixer.waves[0].iter().any(|p| p[0] > 0.0), "scrolled out");
    a.state.mixer.meters.clear();
    a.state.mixer.activity = Default::default();
    assert!(!feed_meters(&mut a.state, &[[0.0, 0.0], [0.0, 0.0]]), "quiet: still");
    run(&mut a, MCmd::ViewWaveforms);
    assert!(!a.state.mixer.waveforms && a.state.mixer.waves.is_empty());
}

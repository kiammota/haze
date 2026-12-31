// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Slots holding the file's parametric EQ get a Lemon Parametric EQ instance and show its name; adding the EQ
/// stores the file's EQ (spec: plugins/lemon-parametric-eq-2.md Â§8).
#[test]
#[cfg(feature = "stock-parametric-eq-2")]
fn parametric_eq_slots_are_hosted() {
    use crate::plugins::{fx_key, EQ_FILE_NAME, HAZE_EQ};
    let mut a = App::new(None);
    a.state.session.project = crate::locked::Locked::new(test_project());
    a.reset_hosted();
    a.state.session.plugins.effects = crate::plugins::builtin_effects();
    let mut fl = haze_eq::params::default_state();
    haze_eq::params::set_field(&mut fl, 1, -600);
    a.state.session.project.project_mut_for_test().mixer[2].slots[1] = Some(model::SlotPlugin {
        id: model::Id::NONE,
        name: EQ_FILE_NAME.into(),
        state: fl.clone(),
    });
    a.sync_effects();
    assert!(a.state.session.plugins.hosted.contains_key(&fx_key(2, 1)));
    assert_eq!(
        crate::edit::mixer::slot_name(&a.state.session, 2, 1).as_deref(),
        Some(HAZE_EQ)
    );
    assert_eq!(
        a.state.session.plugins.eq_file_state(fx_key(2, 1)),
        Some(fl)
    );
    // A second pass changes nothing.
    let before = a.state.session.plugins.hosted.len();
    a.sync_effects();
    assert_eq!(a.state.session.plugins.hosted.len(), before);
    assert_eq!(
        crate::plugins::new_slot(HAZE_EQ).state,
        haze_eq::params::default_state()
    );
}

/// Retired FL effect slots stay unhosted and round-trip their original names and states.
#[test]
fn retired_fl_effects_are_preserved_unhosted() {
    use crate::plugins::fx_key;
    let names = [
        "Fruity Chorus",
        "Fruity Flanger",
        "Fruity Phaser",
        "Vocodex",
        "Fruity Fast Dist",
        "Transient Processor",
        "Fruity Balance",
        "Fruity Stereo Enhancer",
        "Fruity Stereo Shaper",
        "Fruity Love Philter",
        "Maximus",
        "Wave Candy",
        "Fruity Formula Controller",
    ];
    let mut a = App::new(None);
    a.state.session.project = crate::locked::Locked::new(test_project());
    a.state.session.file = None;
    a.state.session.path = None;
    a.reset_hosted();
    a.state.session.plugins.effects = crate::plugins::builtin_effects();
    let cases: Vec<_> = names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let track = (i / 10) as u16;
            let slot = (i % 10) as u8;
            let state = vec![i as u8; 8];
            a.state.session.project.project_mut_for_test().mixer[usize::from(track)].slots
                [usize::from(slot)] = Some(model::SlotPlugin {
                id: model::Id::NONE,
                name: (*name).into(),
                state: state.clone(),
            });
            (track, slot, *name, state)
        })
        .collect();
    a.sync_effects();
    for (track, slot, name, _) in &cases {
        assert!(
            !a.state
                .session
                .plugins
                .hosted
                .contains_key(&fx_key(*track, *slot)),
            "{name}"
        );
    }
    let path =
        std::env::temp_dir().join(format!("haze-retired-fl-effects-{}.hz", std::process::id()));
    a.save_to(path.clone());
    assert!(
        a.state
            .message
            .as_deref()
            .is_some_and(|m| m.starts_with("Saved")),
        "{:?}",
        a.state.message
    );
    let saved = session::project_io::read(&path)
        .map(|(_, project, _)| project)
        .map_err(|(error, _)| error)
        .expect("read saved project");
    let _ = std::fs::remove_file(&path);
    for (track, slot, name, state) in cases {
        let slot = saved.mixer[usize::from(track)].slots[usize::from(slot)]
            .as_ref()
            .unwrap();
        assert_eq!(
            (slot.name.as_str(), slot.state.as_slice()),
            (name, state.as_slice())
        );
    }
}

/// Writes the toolbar with a live-looking signal to OS_MONITOR_SHOT (a look-and-feel check, not an assertion).
#[test]
fn new_project_is_one_empty_haze_sampler() {
    let p = default_project(&crate::settings_file::store());
    assert_eq!(p.channels.len(), 1);
    let c = &p.channels[0];
    assert_eq!(
        (
            c.kind,
            c.name.as_deref(),
            c.sample_path.as_deref(),
            c.mixer_track
        ),
        (ChannelKind::Sampler, Some("Haze Sampler"), None, 1)
    );
    // Its starting Haze Sampler state names no sample and carries the channel's envelope records.
    let st = crate::plugins::sampler_state(&crate::settings_file::store(), c);
    let json = String::from_utf8_lossy(&st[8..]).to_string();
    assert!(
        json.contains("\"envvol_on\":{\"bool\":false}")
            && json.contains("\"sample-path\":\"\\\"\\\"\""),
        "{json}"
    );
}

/// Settings > Audio â–¸ Mixer (spec: ui/settings-choices.md "Transport: Play truncated notes and Reset plugins"):
/// "Play truncated notes on transport" is on and "Reset plugins on transport" off by default; a click switches
/// each (kept as a program setting), and the next start of playback goes by them.
#[test]
fn audio_settings_transport_checks() {
    use crate::prefs::{
        self, PLAY_TRUNCATED_ON_TRANSPORT as TRUNCATED, RESET_PLUGINS_ON_TRANSPORT as RESET,
    };
    use crate::transport::Starts;
    use crate::views::settings::{SAct, AUDIO};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    assert_eq!(
        (prefs::check(&TRUNCATED), prefs::check(&RESET)),
        (true, false),
        "the defaults"
    );
    assert_eq!(
        Starts::from_prefs(&crate::settings_file::store()),
        Starts {
            truncated: true,
            reset: false,
            count_in: 0
        }
    );
    let mut app = App::new(None);
    app.open_settings(AUDIO);
    frame(&mut app, &mut c, None);
    for (check, said) in [
        (&TRUNCATED, "Play truncated notes on transport: off"),
        (&RESET, "Reset plugins on transport: on"),
    ] {
        assert!(
            !app.hits
                .iter()
                .any(|h| h.action == Action::Placeholder(check.label)),
            "{} works",
            check.label
        );
        let r = hit_rect(&app, &Action::Settings(SAct::Check(check.label)));
        click(&mut app, &mut c, r);
        assert_eq!(app.state.message.as_deref(), Some(said));
    }
    assert_eq!(
        (prefs::check(&TRUNCATED), prefs::check(&RESET)),
        (false, true)
    );
    assert_eq!(
        Starts::from_prefs(&crate::settings_file::store()),
        Starts {
            truncated: false,
            reset: true,
            count_in: 0
        },
        "the next start goes by them"
    );
    // And back.
    for check in [&TRUNCATED, &RESET] {
        let r = hit_rect(&app, &Action::Settings(SAct::Check(check.label)));
        click(&mut app, &mut c, r);
    }
    assert_eq!(
        Starts::from_prefs(&crate::settings_file::store()),
        Starts {
            truncated: true,
            reset: false,
            count_in: 0
        }
    );
}

// spec: ui/settings-choices.md "Miscellaneous: naming, detached plugins and startup"
/// "Name channels after their sample or plugin": a sample dropped on a sampler row, chosen in Load sample... or sent from the browser to
/// the selected channel renames that channel after the file (without its extension) while the check is on; off,
/// the sample loads and the channel keeps its name. A channel made new for a dropped sample takes its name either
/// way.
#[test]
fn auto_name_channels_on_every_sample_path() {
    use crate::browser::BCmd;
    use crate::prefs::{self, AUTO_NAME_CHANNELS};
    let dir = std::env::temp_dir().join(format!("os_auto_name_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let wav = |n: &str| {
        let p = dir.join(format!("{n}.wav"));
        engine::wav::write_f32_stereo(&mut std::fs::File::create(&p).unwrap(), 44100, &[0.0; 8])
            .unwrap();
        p.to_string_lossy().into_owned()
    };
    let (kick6, kick12) = (wav("Grv Kick 06"), wav("Grv Kick 12"));
    let mut app = App::new(None);
    let r = (0..app.state.session.project.channels.len())
        .find(|&r| app.state.session.project.channels[r].kind.is_sampler())
        .unwrap();
    let y = views::rack::name_rect(&app.state, r).unwrap().cy();
    // The browser lists the folder's two samples; row `r` is the selected channel.
    app.state.browser_folders.push(dir.clone());
    app.state
        .browser_open
        .insert(crate::views::browser::disk_key(&dir));
    app.state.selected_channel = r;
    let now = |app: &App| {
        let ch = &app.state.session.project.channels[r];
        (
            ch.name.clone().unwrap_or_default(),
            ch.sample_path.clone().unwrap_or_default(),
        )
    };
    let had = |name: &str, path: &str| (name.to_string(), path.to_string());
    app.state.session.project.project_mut_for_test().channels[r].name = Some("808 Snare".into());
    app.sample_to_rack(kick6.clone(), y);
    assert_eq!(
        now(&app),
        had("Grv Kick 06", &kick6),
        "on: a drop on the row"
    );
    crate::rack::sample_chosen(&mut app, r, kick12.clone().into());
    assert_eq!(now(&app), had("Grv Kick 12", &kick12), "on: Load sample...");
    app.browser_cmd(BCmd::Send(1));
    assert_eq!(
        now(&app),
        had("Grv Kick 06", &kick6),
        "on: the browser's send"
    );
    prefs::set_check(&AUTO_NAME_CHANNELS, false);
    app.state.session.project.project_mut_for_test().channels[r].name = Some("808 HiHat".into());
    app.browser_cmd(BCmd::Send(1));
    assert_eq!(
        now(&app),
        had("808 HiHat", &kick12),
        "off: the browser's send"
    );
    app.sample_to_rack(kick6.clone(), y);
    assert_eq!(
        now(&app),
        had("808 HiHat", &kick6),
        "off: a drop on the row"
    );
    crate::rack::sample_chosen(&mut app, r, kick12.clone().into());
    assert_eq!(now(&app), had("808 HiHat", &kick12), "off: Load sample...");
    // Below the rows the drop makes a new channel, named after the file.
    let n = app.state.session.project.channels.len();
    app.sample_to_rack(
        kick12.clone(),
        views::rack::rect(&app.state).bottom() + 40.0,
    );
    assert_eq!(app.state.session.project.channels.len(), n + 1);
    assert_eq!(
        app.state.session.project.channels[app.state.selected_channel]
            .name
            .as_deref(),
        Some("Grv Kick 12")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_held_press_slides_the_mixer_selection_across_strips() {
    use crate::mixer::MHit;
    let mut a = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.wins.iter_mut().for_each(|w| w.maxed = false);
    app.state.z = vec![Win::Mixer];
    frame(&mut app, &mut a, None);
    let (r2, r3) = (
        hit_rect(&app, &Action::Mix(MHit::Strip(2))),
        hit_rect(&app, &Action::Mix(MHit::Strip(3))),
    );
    app.mouse_move(r2.x + 5.0, r2.y + 5.0); // Header: the fader control overlays the strip body.
    app.mouse_down();
    assert_eq!(app.state.selected_mixer, 2);
    // Into the next strip's column, above the strips: still follows the column.
    app.mouse_move(r3.cx(), r3.y - 30.0);
    assert_eq!(app.state.selected_mixer, 3);
    app.mouse_move(r2.cx(), r2.cy());
    assert_eq!(app.state.selected_mixer, 2);
    app.mouse_up();
    app.mouse_move(r3.cx(), r3.cy());
    assert_eq!(
        app.state.selected_mixer, 2,
        "released: hovering selects nothing"
    );
    assert_eq!(app.state.mixer.sel, Vec::<u16>::new());
}

/// Shift+wheel over a strip moves its track, as Move left / right; Ctrl+Shift+drag across strips adds them to the
/// selection, and a second sweep keeps the first.
#[test]
fn mixer_shift_wheel_moves_and_ctrl_shift_sweeps() {
    use crate::mixer::MHit;
    let mut a = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.wins.iter_mut().for_each(|w| w.maxed = false);
    app.state.z = vec![Win::Mixer];
    crate::mixer::track_mut(&mut app.state.session, 3)
        .unwrap()
        .name = Some("Moved".into());
    frame(&mut app, &mut a, None);
    let r3 = hit_rect(&app, &Action::Mix(MHit::Strip(3)));
    app.mouse_move(r3.x + 5.0, r3.y + 5.0); // Use the strip header, not its fader hit box.
    app.wheel(0.0, 1.0, true, false);
    assert_eq!(
        crate::mixer::name(&app.state.session, 2),
        "Moved",
        "up: one place left"
    );
    assert_eq!(app.state.selected_mixer, 2);
    // The mouse kept still: the next notch moves the same track, now out from under it.
    app.wheel(0.0, -1.0, true, false);
    app.wheel(0.0, -1.0, true, false);
    assert_eq!(crate::mixer::name(&app.state.session, 4), "Moved");
    frame(&mut app, &mut a, None);

    let strip = |app: &App, n: u16| hit_rect(app, &Action::Mix(MHit::Strip(n)));
    let sweep = |app: &mut App, c: &mut Canvas, from: u16, to: u16| {
        let (r0, r1) = (strip(app, from), strip(app, to));
        (app.ctrl, app.shift) = (true, true);
        app.mouse_move(r0.x + 5.0, r0.y + 5.0); // Start on the strip action, above its controls.
        app.mouse_down();
        app.mouse_move(r1.cx(), r1.cy());
        app.mouse_up();
        (app.ctrl, app.shift) = (false, false);
        frame(app, c, None);
    };
    let selected = |app: &App| {
        let mut v = crate::mixer::selected(&app.state);
        v.sort_unstable();
        v
    };
    let r1 = strip(&app, 1);
    app.mouse_move(r1.x + 5.0, r1.y + 5.0);
    app.mouse_down();
    app.mouse_up();
    frame(&mut app, &mut a, None);
    sweep(&mut app, &mut a, 2, 4);
    assert_eq!(selected(&app), [1, 2, 3, 4]);
    sweep(&mut app, &mut a, 7, 6);
    assert_eq!(
        selected(&app),
        [1, 2, 3, 4, 6, 7],
        "a second sweep adds to the first"
    );
    assert!(
        app.state.playlist.edit.is_none(),
        "Ctrl+Shift opens no rename box"
    );
}

#[test]
fn mixer_eq_fader_and_knobs_edit_the_track() {
    use crate::knobs::KnobId;
    let mut a = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.wins.iter_mut().for_each(|w| w.maxed = false);
    app.state.z = vec![Win::Mixer];
    app.state.selected_mixer = 1;
    frame(&mut app, &mut a, None);
    let i = app
        .state
        .session
        .project
        .mixer
        .iter()
        .position(|m| m.index == 1)
        .unwrap();
    // Band 2's fader: up 40 px is a quarter of the range, +9 dB.
    let r = hit_rect(&app, &Action::Knob(KnobId::Eq(1, 1, 0)));
    app.mouse_move(r.cx(), r.cy());
    app.mouse_down();
    app.mouse_move(r.cx(), r.cy() - 40.0);
    app.mouse_up();
    assert_eq!(app.state.session.project.mixer[i].eq[1][0], 900);
    frame(&mut app, &mut a, None);
    let hint = app
        .hits
        .iter()
        .find(|h| h.action == Action::Knob(KnobId::Eq(1, 1, 0)))
        .map(|h| h.hint.to_string());
    assert_eq!(hint.as_deref(), Some("EQ band 2 (peaking) level: 9.0dB"));
    let (target, name, v) = app
        .automation_target(&Action::Knob(KnobId::Eq(1, 1, 0)))
        .unwrap();
    assert_eq!(
        (target, name.as_str()),
        (
            model::target::mixer(1, model::target::EQ_GAIN + 1),
            "Bus 1 - EQ band 2 (peaking) level"
        )
    );
    assert!((v - 0.75).abs() < 1e-6);
    // Band 3's frequency knob, when the panel is tall enough to show it.
    if app
        .hits
        .iter()
        .any(|h| h.action == Action::Knob(KnobId::Eq(1, 2, 1)))
    {
        let r = hit_rect(&app, &Action::Knob(KnobId::Eq(1, 2, 1)));
        app.mouse_move(r.cx(), r.cy());
        app.mouse_down();
        app.mouse_move(r.cx(), r.cy() - 20.0);
        app.mouse_up();
        assert!(app.state.session.project.mixer[i].eq[2][1] > model::EQ_DEFAULT[2][1]);
    }
}

#[test]
fn mixer_eq_graph_drags_the_nearest_band() {
    use crate::knobs::KnobId;
    use crate::mixer::MHit;
    let mut a = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut b = Canvas::new(1920, 1080, 1.0).unwrap();
    let mut app = App::new(None);
    app.state.wins.iter_mut().for_each(|w| w.maxed = false);
    app.state.z = vec![Win::Mixer];
    app.state.selected_mixer = 1;
    frame(&mut app, &mut a, None);
    let _ = app.take_damage();
    let i = app
        .state
        .session
        .project
        .mixer
        .iter()
        .position(|m| m.index == 1)
        .unwrap();
    let g = hit_rect(&app, &Action::Mix(MHit::EqGraph));
    // Each change repaints the graph with the faders and knobs, and that matches a full repaint.
    let check = |app: &mut App, a: &mut Canvas, b: &mut Canvas, what: &str| {
        let d = app.take_damage();
        let Some(Some(rects)) = &d else {
            panic!("{what}: repaints regions, not the frame")
        };
        assert!(
            rects.iter().any(|r| r.contains(g.cx(), g.cy())),
            "{what}: the graph is repainted"
        );
        frame_damage(app, a, d);
        frame(app, b, None);
        assert_same(a, b, what);
    };
    // A knob: the graph follows.
    let k = hit_rect(&app, &Action::Knob(KnobId::Eq(1, 1, 0)));
    app.mouse_move(k.cx(), k.cy());
    frame(&mut app, &mut a, None);
    let _ = app.take_damage();
    app.mouse_down();
    frame(&mut app, &mut a, None);
    let _ = app.take_damage();
    app.mouse_move(k.cx(), k.cy() - 30.0);
    check(&mut app, &mut a, &mut b, "fader drag");
    app.mouse_up();
    app.state.session.project.project_mut_for_test().mixer[i].eq = model::EQ_DEFAULT;
    frame(&mut app, &mut a, None);
    let _ = app.take_damage();
    // The graph's hint reads the frequency under the cursor and the band a press would take: here band 2 (1500 Hz).
    let x = g.x + 1.0 + (g.w - 2.0) * 0.55;
    app.mouse_move(x, g.cy());
    assert!(app.hint.ends_with("Hz  Tweak band 2"), "{}", app.hint);
    // Pressing there and dragging up and left: band 2 follows the cursor, the others stay.
    app.mouse_down();
    frame(&mut app, &mut a, None);
    let _ = app.take_damage();
    app.mouse_move(x - 10.0, g.cy() - (g.h / 2.0 - 4.0) / 2.0);
    check(&mut app, &mut a, &mut b, "graph drag");
    app.mouse_up();
    let eq = app.state.session.project.mixer[i].eq;
    assert_eq!(eq[1][0], 900, "half way up is +9 dB");
    let want = (crate::mixer::eq_graph_pos(g, x - 10.0) * 65536.0).round() as i32;
    assert_eq!(eq[1][1], want);
    assert_eq!((eq[0], eq[2]), (model::EQ_DEFAULT[0], model::EQ_DEFAULT[2]));
    // At the left edge the low shelf is the nearest.
    app.mouse_move(g.x + 3.0, g.cy());
    assert!(app.hint.ends_with("Tweak band 1"), "{}", app.hint);
}

#[test]
fn knobs_drag_and_wheel() {
    use crate::knobs::KnobId;
    let mut a = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut b = Canvas::new(1920, 1080, 1.0).unwrap();
    let mut app = App::new(None);
    app.state.wins.iter_mut().for_each(|w| w.maxed = false);
    app.state.z = vec![Win::Mixer, Win::ChannelRack];
    frame(&mut app, &mut a, None);
    let _ = app.take_damage();
    for id in [KnobId::ChanVol(0), KnobId::MixPan(1), KnobId::ChanPan(0)] {
        let r = hit_rect(&app, &Action::Knob(id));
        let v0 = app.state.knob(id);
        app.mouse_move(r.cx(), r.cy());
        frame(&mut app, &mut a, None);
        app.mouse_down();
        assert!(app.cursor_locked(), "knob drags lock the cursor");
        app.mouse_move(r.cx(), r.cy() - 100.0);
        let want = (v0 + 100.0 * id.drag_rate()).min(1.0);
        assert!(
            (app.state.knob(id) - want).abs() < 1e-4,
            "{id:?}: {} vs {want}",
            app.state.knob(id)
        );
        frame(&mut app, &mut a, None);
        app.mouse_up();
        // Damage repaint of the drag equals a full repaint.
        let d = app.take_damage();
        frame_damage(&mut app, &mut a, d);
        frame(&mut app, &mut b, None);
        assert_same(&a, &b, "after knob drag");
        let before = app.state.knob(id);
        app.mouse_move(r.cx(), r.cy());
        frame(&mut app, &mut a, None);
        app.mouse_down_middle();
        assert_eq!(
            app.state.knob(id),
            id.default_value(),
            "middle click resets {id:?}"
        );
        app.state.set_knob(id, before);
        frame(&mut app, &mut a, None);
        app.wheel(0.0, 1.0, false, false);
        assert!(
            (app.state.knob(id) - (before + id.notch()).min(1.0)).abs() < 1e-4,
            "wheel {id:?}"
        );
    }
    assert!(
        app.state
            .session
            .project
            .mixer
            .iter()
            .find(|m| m.index == 1)
            .unwrap()
            .pan
            .unwrap()
            > 0.0,
        "mixer pan written to the model"
    );
}

/// Alt+click as a press on the knob drawn in the mixer (the tests in `history.rs` act on the knob directly): pan and
/// stereo separation go back to their defaults, and the cursor stays free as no drag follows (spec: ui/mixer.md Â§4).
#[test]
fn mixer_knob_alt_press_resets() {
    use crate::knobs::KnobId;
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.wins.iter_mut().for_each(|w| w.maxed = false);
    app.state.z = vec![Win::Mixer];
    frame(&mut app, &mut c, None);
    let (id, text) = (KnobId::MixPan(1), "Panning: Centered");
    app.state.set_knob(id, 0.25);
    let r = hit_rect(&app, &Action::Knob(id));
    app.mouse_move(r.cx(), r.cy());
    frame(&mut app, &mut c, None);
    app.alt = true;
    app.mouse_down();
    assert_eq!(app.state.knob(id), id.default_value(), "{id:?}");
    assert_eq!(app.hint, text);
    assert!(!app.cursor_locked(), "no drag follows {id:?}");
    app.mouse_move(r.cx(), r.cy() - 60.0);
    assert_eq!(
        app.state.knob(id),
        id.default_value(),
        "{id:?} after the mouse moved"
    );
    app.mouse_up();
    app.alt = false;
    frame(&mut app, &mut c, None);
}

/// The wheel over a mixer fader moves it instead of scrolling the mixer: three notches up from unity read
/// `103%  0.8dB  1.09`, and a run of notches is one undo step (spec: ui/mixer.md Â§4).
#[test]
fn wheel_moves_a_mixer_fader() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.z = vec![Win::Mixer];
    frame(&mut app, &mut c, None);
    let vol = |app: &App| {
        crate::edit::mixer::track(&app.state.session, 1)
            .unwrap()
            .volume
            .unwrap()
    };
    assert_eq!(vol(&app), 0.8);
    let r = hit_rect(&app, &Action::Fader(1));
    app.mouse_move(r.cx(), r.cy());
    let scroll = app.state.mixer_scroll;
    for _ in 0..3 {
        app.wheel(0.0, 1.0, false, false);
    }
    assert_eq!(app.hint, "Volume: 103%  0.8dB  1.09");
    assert_eq!(app.state.mixer_scroll, scroll, "the mixer does not scroll");
    assert!(crate::history_ui::undo(&mut app.state).is_some());
    assert_eq!(vol(&app), 0.8, "one undo step for the three notches");
    for _ in 0..200 {
        app.wheel(0.0, -1.0, false, false);
    }
    assert_eq!(vol(&app), 0.0, "stops at the bottom");
}

/// Every knob and fader the main window draws (toolbar, mixer, its equaliser and sends, channel rack) goes back to
/// its default with a middle click and with Reset, the first entry of its right-click menu (spec: ui/knobs.md,
/// ui/mixer.md Â§6.3, ui/channel-rack.md Â§19).
#[test]
fn every_knob_and_fader_resets() {
    use crate::knobs::{Control, KnobId};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.wins.iter_mut().for_each(|w| w.maxed = false);
    app.state.z = vec![Win::ChannelRack, Win::Mixer];
    frame(&mut app, &mut c, None);
    let value = |app: &App, c: Control| match c {
        Control::Knob(id) => app.state.knob(id),
        Control::Fader(t) => crate::edit::mixer::track(&app.state.session, t)
            .and_then(|m| m.volume)
            .unwrap_or(0.8) as f32,
        _ => unreachable!(),
    };
    let default = |c: Control| match c {
        Control::Knob(id) => id.default_value(),
        _ => 0.8,
    };
    // Away from the default, by a step the stored value can hold.
    let disturb = |app: &mut App, c: Control| {
        let v = if default(c) < 0.5 { 0.875 } else { 0.125 };
        match c {
            Control::Knob(id) => app.state.set_knob(id, v),
            Control::Fader(t) => {
                crate::edit::mixer::track_mut(&mut app.state.session, t)
                    .unwrap()
                    .volume = Some(f64::from(v))
            }
            _ => unreachable!(),
        }
        assert!((value(app, c) - default(c)).abs() > 0.1, "{c:?} moved");
    };
    // The controls the mouse can reach (not under another window), once each.
    let mut seen = Vec::new();
    let controls: Vec<(Control, f32, f32)> = app
        .hits
        .iter()
        .filter_map(|h| Some((Control::of(&h.action)?, h.rect.cx(), h.rect.cy())))
        .filter(|&(c, x, y)| app.top_hit(x, y).and_then(|h| Control::of(&h.action)) == Some(c))
        .filter(|&(c, ..)| {
            !seen.contains(&c) && {
                seen.push(c);
                true
            }
        })
        .collect();
    for want in [
        Control::Knob(KnobId::MasterVol),
        Control::Knob(KnobId::MasterPitch),
        Control::Knob(KnobId::Swing),
        Control::Knob(KnobId::ChanVol(0)),
        Control::Knob(KnobId::ChanPan(0)),
        Control::Knob(KnobId::MixPan(1)),
        Control::Fader(1),
    ] {
        assert!(seen.contains(&want), "{want:?} is drawn");
    }
    assert!(
        seen.iter()
            .any(|c| matches!(c, Control::Knob(KnobId::Eq(..)))),
        "the equaliser's knobs are drawn"
    );
    for (ctl, x, y) in controls {
        app.mouse_move(x, y);
        disturb(&mut app, ctl);
        app.mouse_down_middle();
        app.mouse_up();
        assert!(
            (value(&app, ctl) - default(ctl)).abs() < 1e-4,
            "middle click resets {ctl:?}"
        );
        disturb(&mut app, ctl);
        app.mouse_down_right();
        app.mouse_up();
        let menu = app
            .state
            .playlist
            .popup
            .clone()
            .unwrap_or_else(|| panic!("{ctl:?} has a menu"));
        assert_eq!(menu.items[0].label, "Reset", "{ctl:?}");
        app.act(Action::PlPopup(0));
        assert!(
            (value(&app, ctl) - default(ctl)).abs() < 1e-4,
            "Reset resets {ctl:?}"
        );
        assert!(app.state.playlist.popup.is_none());
        frame(&mut app, &mut c, None);
    }
}

/// The plugin window menu names its docking entry for what it does: Detach while docked, Attach while detached.
#[test]
fn plugin_menu_says_detach_or_attach() {
    for (detached, label) in [(false, "Detach"), (true, "Attach")] {
        let m = crate::playlist::plugin_window_menu(0, detached, 0.0, 0.0);
        let it = m
            .items
            .iter()
            .find(|i| i.cmd == crate::playlist::Cmd::PluginDetach(0, !detached))
            .expect("the entry");
        assert_eq!(it.label, label);
        assert_eq!(it.mark, crate::playlist::Mark::None, "no check mark");
    }
}

/// A knob or fader whose value jumps shows the new value on the next frames by a glide at the Smoothing slider's
/// time constant, closer while something is dragged, and the value itself is there at once (spec:
/// ui/animations.md Â§4.5). Each frame's partial repaint matches a whole one; it ends as a still frame does. At Off
/// and at Smoothing 0 it jumps.
#[test]
fn knobs_and_faders_glide() {
    use crate::anim::Level;
    use crate::knobs::KnobId;
    use crate::prefs::{set_slider, SMOOTHING};
    let size = (1600, 900);
    let (mut c, mut whole, mut want) = (
        Canvas::new(size.0, size.1, 1.0).expect("create test canvas"),
        Canvas::new(size.0, size.1, 1.0).expect("create test canvas"),
        Canvas::new(size.0, size.1, 1.0).expect("create test canvas"),
    );
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.session.file = None;
    app.state.session.path = None;
    app.state.playlist.reset();
    app.state.session.song_pos = 0;
    app.state.z = vec![Win::Mixer];
    frame(&mut app, &mut c, None);
    let pan = KnobId::MixPan(1);
    let knob = hit_rect(&app, &Action::Knob(pan));
    let fader = hit_rect(&app, &Action::Fader(1));
    crate::anim::set_clock(true);
    fn pixels(c: &Canvas, r: Rect) -> Vec<u8> {
        (r.y as u32..r.bottom() as u32)
            .flat_map(|y| (r.x as u32..r.right() as u32).map(move |x| (x, y)))
            .filter_map(|(x, y)| c.pixmap.pixel(x, y))
            .flat_map(|p| [p.red(), p.green(), p.blue()])
            .collect()
    }
    let mut jump = |app: &mut App,
                    c: &mut Canvas,
                    level: Level,
                    smoothing: u16,
                    r: Rect,
                    set: &dyn Fn(&mut App, bool),
                    hi: bool,
                    what: &str| {
        crate::anim::set_level(level);
        set_slider(&SMOOTHING, smoothing);
        set(app, !hi);
        app.invalidate();
        let d = app.take_damage();
        frame_damage(app, c, d);
        let mut guard = 0;
        while app.state.motion.borrow().moving() {
            crate::anim::advance(16);
            app.tick();
            let d = app.take_damage();
            frame_damage(app, c, d);
            guard += 1;
            assert!(guard < 60, "{what} settles first");
        }
        let from = pixels(c, r);
        set(app, hi);
        app.invalidate();
        let d = app.take_damage();
        frame_damage(app, c, d);
        let mut frames = 0;
        let mut shots = vec![pixels(c, r)];
        while app.state.motion.borrow().moving() {
            crate::anim::advance(16);
            app.tick();
            let d = app.take_damage();
            frame_damage(app, c, d);
            frame(app, &mut whole, None);
            assert_same(c, &whole, what);
            shots.push(pixels(c, r));
            frames += 1;
            assert!(frames < 60, "{what} arrives");
        }
        let to = shots.last().cloned().unwrap_or_default();
        assert_ne!(from, to, "{what} shows the new value");
        let between = shots.iter().filter(|s| **s != from && **s != to).count();
        let t = crate::anim::now();
        crate::anim::set_clock(false);
        frame(app, &mut want, None);
        assert_same(c, &want, what);
        crate::anim::set_clock_at(t);
        (frames, between)
    };
    let set_pan: &dyn Fn(&mut App, bool) =
        &|app, hi| app.state.set_knob(pan, if hi { 1.0 } else { 0.5 });
    let set_fader: &dyn Fn(&mut App, bool) = &|app, hi| {
        let m = app
            .state
            .session
            .project
            .project_mut_for_test()
            .mixer
            .iter_mut()
            .find(|m| m.index == 1)
            .expect("track 1");
        m.volume = Some(if hi { 0.9 } else { 0.3 });
    };
    // The value is there at once, whatever the picture does.
    crate::anim::set_level(Level::Polished);
    set_pan(&mut app, true);
    assert_eq!(app.state.knob(pan), 1.0, "the value doesn't wait");
    let (frames, between) = jump(
        &mut app,
        &mut c,
        Level::Polished,
        128,
        knob,
        set_pan,
        true,
        "a knob's glide",
    );
    assert!(
        (12..=20).contains(&frames) && between > 3,
        "about 46 ms a time constant: {frames} frames, {between} between"
    );
    let (frames, between) = jump(
        &mut app,
        &mut c,
        Level::Playful,
        128,
        fader,
        set_fader,
        true,
        "a fader's glide",
    );
    assert!(
        (12..=22).contains(&frames) && between > 3,
        "the fader too: {frames} frames, {between} between"
    );
    // Dragging, it keeps close.
    app.drag = Some(Drag::Knob {
        id: pan,
        y0: 0.0,
        v0: 1.0,
        fine: false,
    });
    let (frames, _) = jump(
        &mut app,
        &mut c,
        Level::Polished,
        128,
        knob,
        set_pan,
        true,
        "a dragged knob",
    );
    assert!(
        (3..=8).contains(&frames),
        "about 15 ms a time constant: {frames} frames"
    );
    app.drag = None;
    // No glide when asked for none.
    assert_eq!(
        jump(
            &mut app,
            &mut c,
            Level::Off,
            128,
            knob,
            set_pan,
            true,
            "at Off"
        )
        .0,
        0
    );
    assert_eq!(
        jump(
            &mut app,
            &mut c,
            Level::Polished,
            0,
            knob,
            set_pan,
            true,
            "at Smoothing 0"
        )
        .0,
        0
    );
    set_slider(&SMOOTHING, 128);
    crate::anim::set_level(Level::Polished);
    crate::anim::set_clock(false);
}

/// With hundreds of plugins (issue #134) F8's plugin palette keeps its own size inside the window (the menu it
/// replaced grew wider than the window): its list scrolls, and Manage works (spec: ui/plugin-menu.md Â§6).
#[test]
fn plugin_palette_with_many_plugins_keeps_its_size() {
    use crate::plugin_palette::{self as pal, PalAct};
    use crate::keys::{Key, NamedKey};
    let mut c = Canvas::new(1366, 768, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.plugins = crate::plugins::Plugins::builtins();
    for i in 0..300 {
        app.state
            .session
            .plugins
            .available
            .push(crate::plugin_db::fake(
                &format!("Test Synth {i}"),
                host::Kind::Instrument,
            ));
        app.state
            .session
            .plugins
            .effects
            .push(crate::plugin_db::fake(
                &format!("Test FX {i}"),
                host::Kind::Effect,
            ));
    }
    app.state.plugdb.rebuild(&app.state.session.plugins);
    frame(&mut app, &mut c, None);
    app.key(&Key::Named(NamedKey::F8), false, false);
    frame(&mut app, &mut c, None);
    let win = pal::rect(&app.state);
    assert!(
        win.w == pal::W
            && win.h <= pal::H
            && win.x >= 0.0
            && win.right() <= 1366.0
            && win.bottom() <= 768.0,
        "{win:?}"
    );
    let bar = app.bar(Scroll::Palette).expect("the list scrolls");
    assert!(bar.max > 0.0 && bar.track.x > win.x && bar.track.right() < win.right());
    click(
        &mut app,
        &mut c,
        Rect::new(bar.track.x, bar.track.bottom() - 3.0, bar.track.w, 1.0),
    );
    assert!(
        pal::is_open(&app.state) && app.state.palette.scroll > 0.0,
        "the bar scrolls the list"
    );
    let manage = hit_rect(&app, &Action::Palette(PalAct::Manage));
    click(&mut app, &mut c, manage);
    assert!(app.state.settings.open && app.state.settings.tab == views::settings::PLUGINS);
}

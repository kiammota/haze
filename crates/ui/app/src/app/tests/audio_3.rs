// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Channel rack (spec: ui/channel-rack.md Â§5): stacking with other windows, name button opens
/// the plugin window, select slot, mixer-track drag, add, resize; drags repaint like full frames.
#[test]
fn channel_rack_window() {
    let mut a = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut b = Canvas::new(1920, 1080, 1.0).unwrap();
    let mut app = App::new(None);
    frame(&mut app, &mut a, None);
    // Clicking the playlist next to the rack puts the rack behind it; F6 brings it back.
    let rack = views::rack::rect(&app.state);
    click(
        &mut app,
        &mut a,
        Rect::new(rack.right() + 50.0, rack.y + 100.0, 2.0, 2.0),
    );
    assert_eq!(app.state.z.last(), Some(&Win::Playlist));
    let over = (rack.right() - 60.0, rack.y + 100.0); // inside both windows
    assert_eq!(
        app.top_hit(over.0, over.1).and_then(|h| h.win),
        Some(Win::Playlist),
        "the playlist covers the rack there"
    );
    app.act(Action::ToggleWin(Win::ChannelRack));
    frame(&mut app, &mut a, None);
    assert_eq!(app.state.z.last(), Some(&Win::ChannelRack));
    app.act(Action::ToggleWin(Win::ChannelRack));
    assert!(
        !app.state.shown(Win::ChannelRack),
        "F6 on the front rack hides it"
    );
    app.act(Action::ToggleWin(Win::ChannelRack));
    frame(&mut app, &mut a, None);

    // Name button opens the channel's Haze Sampler (a sampler row never shows the info window); the slot selects.
    let hr = hit_rect(&app, &Action::ChannelSelect(2));
    click(&mut app, &mut a, hr);
    assert_eq!(
        (app.state.session.pending_open, app.state.selected_channel),
        (Some(2), 2)
    );
    assert!(!app.state.shown(Win::Plugin));
    let hr = hit_rect(&app, &Action::RackSelect(3));
    click(&mut app, &mut a, hr);
    assert_eq!(app.state.rack.sel, std::collections::BTreeSet::from([3]));
    assert_eq!(
        app.state.z.last(),
        Some(&Win::ChannelRack),
        "clicking the rack raised it"
    );

    // Drag the mixer box up 20 px: +5 inserts, with damage repaint matching a full frame.
    let _ = app.take_damage();
    let mb = hit_rect(&app, &Action::RackMixer(0));
    let t0 = app.state.session.project.channels[0].mixer_track;
    let step = |app: &mut App, c: &mut Canvas, f: &dyn Fn(&mut App)| {
        f(app);
        let d = app.take_damage();
        frame_damage(app, c, d);
    };
    step(&mut app, &mut a, &|ap| {
        ap.mouse_move(mb.cx(), mb.cy());
    });
    step(&mut app, &mut a, &|ap| ap.mouse_down());
    step(&mut app, &mut a, &|ap| {
        ap.mouse_move(mb.cx(), mb.cy() - 20.0);
    });
    assert_eq!(
        app.state.session.project.channels[0].mixer_track,
        t0 + 2,
        "10 px per insert (Â§12)"
    );
    step(&mut app, &mut a, &|ap| ap.mouse_up());

    // Resize from the corner: wider shows more steps, taller more room.
    let r = views::rack::rect(&app.state);
    step(&mut app, &mut a, &|ap| {
        ap.mouse_move(r.right() - 2.0, r.bottom() - 2.0);
    });
    assert_eq!(app.cursor(), Cursor::NwseResize);
    step(&mut app, &mut a, &|ap| ap.mouse_down());
    step(&mut app, &mut a, &|ap| {
        ap.mouse_move(r.right() + 318.0, r.bottom() + 58.0);
    });
    step(&mut app, &mut a, &|ap| ap.mouse_up());
    assert_eq!(
        (app.state.wins[3].rect.w, app.state.wins[3].rect.h),
        (views::rack::DEFAULT_SIZE.0 + 320.0, 306.0)
    );
    assert_eq!(views::rack::visible_steps(&app.state), 36);
    frame(&mut app, &mut b, None);
    assert_same(&a, &b, "after mixer drag and resize");

    // A dimmed step (past the one-bar pattern) extends the pattern to two bars.
    assert_eq!(crate::edit::rack::pattern_steps(&app.state.session), 16);
    let hr = hit_rect(&app, &Action::Step(0, 20));
    click(&mut app, &mut a, hr);
    assert_eq!(crate::edit::rack::pattern_steps(&app.state.session), 32);

    // Sizes snap to whole steps / rows (FL's widths plus the wider name button), down to four beats of the
    // project's signature but never under 16 steps (the title bar's buttons would collide), and one row.
    let d = crate::rack::NAME_W - crate::rack::FL_NAME_W;
    assert_eq!(
        views::rack::snap_size(&app.state, 822.0 + d, 300.0),
        (819.0 + d, 306.0)
    );
    assert_eq!(
        views::rack::snap_size(&app.state, 10.0, 10.0),
        (499.0 + d, 126.0)
    );
    let keep = (app.state.wins[3].rect.w, app.state.wins[3].rect.h);
    (app.state.wins[3].rect.w, app.state.wins[3].rect.h) = (499.0 + d, 126.0);
    assert_eq!(views::rack::visible_steps(&app.state), 16);
    (app.state.wins[3].rect.w, app.state.wins[3].rect.h) = keep;
    let bar = app.state.session.project.bar;
    app.state.session.project.project_mut_for_test().bar = Some((2, 8));
    assert_eq!(
        views::rack::snap_size(&app.state, 10.0, 10.0),
        (499.0 + d + 16.0 * views::rack::STEP_W, 126.0)
    );
    app.state.session.project.project_mut_for_test().bar = Some((6, 2));
    assert_eq!(
        views::rack::snap_size(&app.state, 10.0, 10.0),
        (499.0 + d, 126.0)
    );
    app.state.session.project.project_mut_for_test().bar = bar;

    // Piano-roll view toggle: rows become mini rolls; clicking one opens the Piano roll.
    assert!(
        !app.hits
            .iter()
            .any(|h| matches!(h.action, Action::RackRoll(_)))
    );
    let hr = hit_rect(&app, &Action::RackRollView);
    click(&mut app, &mut a, hr);
    assert!(app.state.rack_roll_view);
    assert!(
        !app.hits
            .iter()
            .any(|h| matches!(h.action, Action::Step(..))),
        "no steps in roll view"
    );
    let hr = hit_rect(&app, &Action::RackRoll(1));
    click(&mut app, &mut a, hr);
    assert_eq!(
        (app.state.z.last(), app.state.selected_channel),
        (Some(&Win::PianoRoll), 1)
    );
    app.state.rack_roll_view = false;
    app.act(Action::ToggleWin(Win::ChannelRack));
    frame(&mut app, &mut a, None);

    // Add channels until the rows overflow: a vertical scroll bar appears. "+" opens the plugin palette of generators
    // (spec: ui/plugin-menu.md Â§1, Â§6); Haze Sampler adds a sampler channel at the bottom.
    app.state.session.plugins = crate::plugins::Plugins::builtins();
    app.state.plugdb.rebuild(&app.state.session.plugins);
    let n = app.state.session.project.channels.len();
    for _ in 0..6 {
        let hr = hit_rect(&app, &Action::RackAdd);
        click(&mut app, &mut a, hr);
        let pick = crate::plugin_palette::cmd_of(&app.state, crate::plugins::HAZE_SAMPLER);
        crate::playlist::run(&mut app, pick.expect("the palette lists Haze Sampler"));
        app.close_plugin_palette();
        frame(&mut app, &mut a, None);
    }
    assert_eq!(app.state.session.project.channels.len(), n + 6);
    assert_eq!(
        app.state
            .session
            .project
            .channels
            .last()
            .unwrap()
            .mixer_track,
        11,
        "after the highest insert in use (5)"
    );
    // Auto resize (minimum height, Â§7) grows the rack with its rows; with it off the rows overflow into a scroll bar.
    assert!(
        app.bar(Scroll::RackY).is_none_or(|b| b.max == 0.0),
        "auto resize fits the rows"
    );
    app.state.rack.auto_resize = crate::rack::AutoResize::Off;
    app.state.wins[3].rect.h = 200.0;
    frame(&mut app, &mut a, None);
    assert!(app.bar(Scroll::RackY).is_some_and(|b| b.max > 0.0));
}

/// Event panel: the Repeat lane and the channel control lanes (spec: ui/piano-roll.md Â§7a, Â§7b).
#[test]
fn event_panel_repeat_and_channel_lanes() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.z = vec![Win::PianoRoll];
    app.state.selected_channel = 0;
    frame(&mut app, &mut c, None);
    let ch = piano::channel(&app.state).unwrap();
    let g = app.piano_geom().unwrap();
    let panel = app.piano_panel.unwrap();

    // A note at tick 0, then the Repeat lane: pressing at its start at 6/14 of the height sets repeat 6.
    app.mouse_move(g.x_of(0.0) + 2.0, g.y_of(60) + 8.0);
    app.mouse_down();
    app.mouse_up();
    app.state.piano.lane = piano::Lane::Repeat;
    frame(&mut app, &mut c, None);
    app.mouse_move(g.x_of(0.0) + 2.0, panel.bottom() - panel.h * 6.0 / 14.0);
    app.mouse_down();
    app.mouse_up();
    let repeat = piano::notes(&app.state.session)
        .iter()
        .find(|n| n.channel == ch)
        .map(|n| n.repeat);
    assert_eq!(repeat, Some(6));

    // Channel volume: a drag lays one point per snap step along the cursor path.
    app.state.piano.lane = piano::Lane::ChanVolume;
    frame(&mut app, &mut c, None);
    let (y0, y1) = (
        panel.bottom() - panel.h * 0.25,
        panel.bottom() - panel.h * 0.75,
    );
    app.mouse_move(g.x_of(24.0) + 1.0, y0);
    app.mouse_down();
    for i in 1..=8 {
        let k = i as f32 / 8.0;
        app.mouse_move(
            g.x_of(24.0) + 1.0 + (g.x_of(96.0) - g.x_of(24.0)) * k,
            y0 + (y1 - y0) * k,
        );
    }
    app.mouse_up();
    frame(&mut app, &mut c, None);
    let pts: Vec<(u32, i32)> = piano::controls(&app.state.session)
        .iter()
        .filter(|p| p.channel() == ch)
        .map(|p| (p.position, p.value))
        .collect();
    let at: Vec<u32> = pts.iter().map(|p| p.0).collect();
    assert_eq!(at, vec![24, 48, 72, 96], "{pts:?}");
    assert!(
        pts.windows(2).all(|w| w[0].1 < w[1].1),
        "values rise with the cursor: {pts:?}"
    );
    assert!(
        (pts[0].1 - 3200).abs() < 400 && (pts[3].1 - 9600).abs() < 400,
        "{pts:?}"
    );

    // The same drag in the pan lane adds separate points (other target), right-drag erases only this lane.
    app.state.piano.lane = piano::Lane::ChanPan;
    frame(&mut app, &mut c, None);
    app.mouse_move(g.x_of(48.0) + 1.0, y0);
    app.mouse_down();
    app.mouse_up();
    assert_eq!(piano::controls(&app.state.session).len(), 5);
    app.state.piano.lane = piano::Lane::ChanVolume;
    frame(&mut app, &mut c, None);
    app.mouse_move(g.x_of(48.0) + 1.0, y0);
    app.mouse_down_right();
    app.mouse_move(g.x_of(72.0) + 1.0, y0);
    app.mouse_up();
    let left: Vec<(u16, u32)> = piano::controls(&app.state.session)
        .iter()
        .map(|p| (p.param(), p.position))
        .collect();
    assert_eq!(left.len(), 3, "{left:?}");
    assert!(
        left.contains(&(model::ControlPoint::PAN, 48)),
        "pan point kept: {left:?}"
    );
    assert!(piano::undo(&mut app.state));
    assert_eq!(
        piano::controls(&app.state.session).len(),
        5,
        "undo restores the erased points"
    );
}

/// "Enter value..." from the toolbar's and the mixer's short menus (spec: ui/type-in-value.md Â§6, Â§8): master
/// pitch's Hz box, a mixer fader in dB, the mixer pan's menu keeps its automation part.
#[test]
fn type_in_value_toolbar_and_mixer() {
    use crate::knobs::KnobId;
    use crate::playlist::EditTarget;
    use crate::typein::Target;
    use crate::keys::{Key, NamedKey};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.z = vec![Win::Mixer];
    frame(&mut app, &mut c, None);
    let typ = |app: &mut App, text: &str| {
        for ch in text.chars() {
            let k = if ch == ' ' {
                Key::Named(NamedKey::Space)
            } else {
                Key::Character(ch.to_string())
            };
            app.key(&k, false, false);
        }
        app.key(&Key::Named(NamedKey::Enter), false, false);
    };
    // Right-click `a`, check the menu's labels, pick "Enter value...".
    let open = |app: &mut App, c: &mut Canvas, a: Action, auto: bool| {
        let r = hit_rect(app, &a);
        app.mouse_move(r.cx(), r.cy());
        app.mouse_down_right();
        app.mouse_up();
        let menu = app.state.playlist.popup.clone().expect("knob menu");
        assert_eq!(
            menu.items
                .iter()
                .any(|i| i.label == "Create automation clip"),
            auto,
            "{a:?}"
        );
        let i = menu
            .items
            .iter()
            .position(|i| i.label == "Enter value...")
            .expect("item");
        assert!(menu.items[i].enabled);
        app.act(Action::PlPopup(i));
        frame(app, c, None);
        app.state.playlist.edit.clone().expect("value box")
    };
    let pitch = Target::Knob(KnobId::MasterPitch);
    let e = open(&mut app, &mut c, Action::Knob(KnobId::MasterPitch), true);
    assert_eq!(e.target, EditTarget::TypeIn(pitch, false));
    assert_eq!(e.text, "440");
    assert_eq!(crate::typein::width(pitch), crate::typein::W_PLAIN);
    assert_eq!(
        crate::typein_ui::caption(&app.state, pitch),
        "Master pitch (Hz)"
    );
    typ(&mut app, "466.16");
    assert_eq!(
        app.state.knob_text(KnobId::MasterPitch),
        "Master pitch: +100 cents"
    );
    frame(&mut app, &mut c, None);
    open(&mut app, &mut c, Action::Knob(KnobId::MasterVol), false);
    typ(&mut app, "-6");
    assert!(
        app.state.knob_text(KnobId::MasterVol).contains("-6.0dB"),
        "{}",
        app.state.knob_text(KnobId::MasterVol)
    );
    // A mixer fader: dB through the fader law, clamped to its top.
    frame(&mut app, &mut c, None);
    let e = open(&mut app, &mut c, Action::Fader(1), true);
    assert_eq!(e.target, EditTarget::TypeIn(Target::Fader(1), false));
    assert_eq!(e.text, "0.0dB");
    assert_eq!(
        crate::typein_ui::caption(&app.state, Target::Fader(1)),
        "Value for Bus 1 - Volume"
    );
    typ(&mut app, "-6");
    let vol = |app: &App| {
        crate::edit::mixer::track(&app.state.session, 1)
            .unwrap()
            .volume
            .unwrap()
    };
    assert!(crate::mixer::level_text("Volume", vol(&app)).contains("-6.0dB"));
    frame(&mut app, &mut c, None);
    open(&mut app, &mut c, Action::Fader(1), true);
    typ(&mut app, "10");
    assert_eq!(
        crate::mixer::level_text("Volume", vol(&app)),
        "Volume: 125%  5.6dB  1.90"
    );
    // The mixer pan and stereo separation.
    frame(&mut app, &mut c, None);
    open(&mut app, &mut c, Action::Knob(KnobId::MixPan(2)), true);
    typ(&mut app, "40 left");
    assert_eq!(app.state.knob_text(KnobId::MixPan(2)), "Panning: 40% left");
    frame(&mut app, &mut c, None);
    let r = hit_rect(&app, &Action::Mix(crate::mixer::MHit::Strip(2)));
    app.mouse_move(r.cx(), r.y + 2.0);
    app.mouse_down_right();
    app.mouse_up();
    let menu = app.state.playlist.popup.take().expect("track menu");
    let stereo = menu
        .items
        .iter()
        .find(|item| item.label == "Stereo properties")
        .expect("stereo menu");
    let separation = stereo
        .children
        .iter()
        .find(|item| item.label == "Stereo separation...")
        .expect("separation");
    crate::playlist::run(&mut app, separation.cmd.clone());
    typ(&mut app, "50");
    assert!(
        app.state
            .knob_text(KnobId::MixSep(2))
            .ends_with("50% merged"),
        "{}",
        app.state.knob_text(KnobId::MixSep(2))
    );
}

/// Tall tracks scrolled part way (issue #411): a track header's row reaching above the grid takes no clicks there,
/// so the title bar's tools, the stretch switch, the ruler and the picker's tabs stay clickable; a tall picker item
/// scrolled part way leaves the tabs too. A click on the stretch switch turns stretch mode on. Alt+wheel adds up
/// fractions of a notch.
#[test]
fn tall_tracks_leave_the_title_bar_clickable() {
    use crate::playlist::{self as pl, PickKind};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.session.file = None;
    app.state.session.path = None;
    app.state.playlist.reset();
    app.state.z = vec![Win::Playlist];
    frame(&mut app, &mut c, None);
    let grid = app.pl_grid().expect("playlist grid");
    // The tallest tracks, track 2 at the top of the grid less a few pixels: track 1's row reaches far above it.
    app.state.playlist.row_h = pl::ROW_MAX;
    app.state.playlist_scroll.1 = pl::ROW_MAX * 2.0 - 10.0;
    let pitch = pl::PICK_ROW_MAX;
    app.state.playlist.pick_rows = [pitch; 3];
    app.state.playlist.pick_scroll = pitch - 10.0;
    frame(&mut app, &mut c, None);
    let mut wanted = vec![
        Action::PlStretch,
        Action::PlOptions,
        Action::PlSnap,
        Action::PlRuler,
    ];
    wanted.push(Action::PlToolMenu);
    wanted
        .extend([PickKind::Pattern, PickKind::Audio, PickKind::Automation].map(Action::PlPickTab));
    for a in wanted {
        let r = hit_rect(&app, &a);
        assert_eq!(
            app.top_hit(r.cx(), r.cy()).map(|h| &h.action),
            Some(&a),
            "{a:?} under tall tracks"
        );
    }
    // Headers still take clicks inside the grid's rows.
    let g = pl::PGeom::new(&app.state, grid);
    let head = hit_rect(&app, &Action::PlHeader(2));
    assert!(
        head.y >= grid.y
            && app
                .top_hit(head.cx(), g.y_of(2) + 20.0)
                .is_some_and(|h| h.action == Action::PlHeader(2))
    );
    assert!(
        app.top_hit(head.cx(), grid.y + 2.0)
            .is_some_and(|h| h.action == Action::PlHeader(1)),
        "the partly shown row"
    );
    assert!(!app.state.playlist.stretch);
    let r = hit_rect(&app, &Action::PlStretch);
    click(&mut app, &mut c, r);
    assert!(
        app.state.playlist.stretch,
        "the stretch switch takes the click"
    );

    // Alt+wheel from a wheel reporting quarter notches (high-resolution wheels, touchpads): four make one 6 px step,
    // and a turn the other way starts counting again.
    app.state.playlist.row_h = pl::ROW_H;
    app.state.playlist_scroll = (0.0, 0.0);
    frame(&mut app, &mut c, None);
    app.mouse_move(grid.cx(), grid.y + 100.0);
    app.alt = true;
    let mut heights = Vec::new();
    for d in [
        0.25, 0.25, 0.25, 0.25, 0.25, 0.25, -0.25, -0.25, -0.25, -0.25, 0.6, 0.6,
    ] {
        app.wheel(0.0, d, false, false);
        heights.push(app.state.playlist.row_h - pl::ROW_H);
    }
    app.alt = false;
    assert_eq!(
        heights,
        [0.0, 0.0, 0.0, 6.0, 6.0, 6.0, 6.0, 6.0, 6.0, 0.0, 0.0, 6.0]
    );
}

/// Mixer look with routing, a sidechain, slots, meters and the menus: `OS_SHOT_DIR=dir cargo test -p app
/// mixer_shots -- --ignored` writes mx_states.png, mx_menu.png and mx_slot_menu.png.
#[test]
#[ignore]
fn mixer_shots() {
    use crate::mixer as mx;
    let Some(dir) = std::env::var_os("OS_SHOT_DIR") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.z = vec![Win::Mixer];
    app.state.show_browser = false;
    app.state.session.plugins.effects =
        vec![crate::plugin_db::fake("Test Delay", host::Kind::Effect)];
    app.state.plugdb.rebuild(&app.state.session.plugins);
    mx::select(&mut app.state, 3, false);
    mx::route(&mut app.state, 5, false, false);
    mx::route(&mut app.state, 7, false, true);
    app.state.session.project.project_mut_for_test().mixer[4].polarity = true;
    app.state.session.project.project_mut_for_test().mixer[6].swap = true;
    app.state.session.project.project_mut_for_test().mixer[2].enabled = false;
    app.state.session.project.project_mut_for_test().mixer[3].name = Some("Drums".into());
    app.state.session.project.project_mut_for_test().mixer[3].slots[0] = Some(model::SlotPlugin {
        id: model::Id::NONE,
        name: "Test Delay".into(),
        state: Vec::new(),
    });
    app.state.session.project.project_mut_for_test().mixer[3].slot_on[1] = false;
    mx::select(&mut app.state, 6, true);
    mx::select(&mut app.state, 3, true);
    app.state.mixer.meters = (0..18)
        .map(|i| {
            let db = [
                crate::meters::to_db(0.12 * i as f32),
                crate::meters::to_db(0.1 * i as f32),
            ];
            crate::meters::Meter {
                db,
                hold: db.map(|d| {
                    if d > crate::meters::SILENT {
                        d + 3.0
                    } else {
                        d
                    }
                }),
                held: [0.0; 2],
            }
        })
        .collect();
    frame(&mut app, &mut c, None);
    c.pixmap.save_png(dir.join("mx_states.png")).unwrap();
    app.state.playlist.popup = Some(mx::track_menu(&app.state, 3, 500.0, 200.0));
    frame(&mut app, &mut c, None);
    c.pixmap.save_png(dir.join("mx_menu.png")).unwrap();
    app.state.playlist.popup = Some(mx::slot_menu(&app, 0, 1500.0, 150.0));
    frame(&mut app, &mut c, None);
    c.pixmap.save_png(dir.join("mx_slot_menu.png")).unwrap();
}

/// F8, the toolbar's plugin button and an empty mixer slot open the plugin palette: an effect picked from F8's goes
/// into the selected track's first empty slot, a generator to the bottom of the channel rack, an empty slot's
/// effect into that slot; F8 again closes it (spec: ui/plugin-menu.md Â§1, Â§6).
#[test]
fn plugin_palette_adds_plugins_where_they_belong() {
    use crate::plugin_palette::{self as pal, PalAct, Row};
    use crate::keys::{Key, NamedKey};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.session.plugins = crate::plugins::Plugins::builtins();
    app.state
        .session
        .plugins
        .effects
        .push(crate::plugin_db::fake("Test FX", host::Kind::Effect));
    app.state.plugdb.rebuild(&app.state.session.plugins);
    frame(&mut app, &mut c, None);
    let f8 = Key::Named(NamedKey::F8);
    // Types `label` into the search and clicks its row.
    let pick = |app: &mut App, c: &mut Canvas, label: &str| {
        for ch in label.chars() {
            let k = if ch == ' ' {
                Key::Named(NamedKey::Space)
            } else {
                Key::Character(ch.to_string())
            };
            app.key(&k, false, false);
        }
        frame(app, c, None);
        let rows = pal::rows(&app.state);
        let i = rows
                .iter()
                .position(|r| matches!(*r, Row::Plugin { effect, at } if pal::entry(&app.state, effect, at).is_some_and(|e| e.label == label)))
                .unwrap_or_else(|| panic!("{label} is listed"));
        let r = hit_rect(app, &Action::Palette(PalAct::Row(i)));
        click(app, c, r);
    };
    app.key(&f8, false, false);
    assert!(
        pal::is_open(&app.state) && app.state.playlist.popup.is_none(),
        "F8 opens the palette, not a menu"
    );
    let heads: Vec<Row> = pal::rows(&app.state)
        .into_iter()
        .filter(|r| matches!(r, Row::Head { major: true, .. }))
        .collect();
    assert_eq!(
        heads,
        [
            Row::Head {
                label: "Instruments".into(),
                major: true
            },
            Row::Head {
                label: "Effects".into(),
                major: true
            }
        ]
    );
    // An effect: the selected track's first empty slot.
    crate::mixer::select(&mut app.state, 2, false);
    app.state.session.project.project_mut_for_test().mixer[2].slots[0] = Some(model::SlotPlugin {
        id: model::Id::NONE,
        name: "Taken".into(),
        state: Vec::new(),
    });
    pick(&mut app, &mut c, "Test FX");
    assert!(!pal::is_open(&app.state), "a pick closes it");
    assert_eq!(
        crate::edit::mixer::slot_name(&app.state.session, 2, 1).as_deref(),
        Some("Test FX")
    );
    // F8 twice: open, then closed.
    app.key(&f8, false, false);
    assert!(pal::is_open(&app.state));
    app.key(&f8, false, false);
    assert!(!pal::is_open(&app.state));
    // The toolbar button opens it under the button; a generator goes to the bottom of the rack and is selected.
    frame(&mut app, &mut c, None);
    let b = hit_rect(&app, &Action::PickerOpen);
    click(&mut app, &mut c, b);
    assert!(
        pal::is_open(&app.state) && pal::rect(&app.state).y >= b.bottom(),
        "under the button"
    );
    let n = app.state.session.project.channels.len();
    pick(&mut app, &mut c, crate::osc3::LEMON_TRIO);
    assert_eq!(app.state.session.project.channels.len(), n + 1);
    assert_eq!(app.state.selected_channel, n);
    assert_eq!(
        app.state.session.pending_plugin,
        Some((
            n,
            app.state
                .session
                .plugins
                .index_of(crate::osc3::LEMON_TRIO)
                .unwrap()
        ))
    );
    // An empty mixer slot's palette: effects only, into that slot.
    app.open_plugin_palette(
        crate::plugin_menu::Target::Fx(Some(4)),
        (100.0, 100.0),
        None,
    );
    assert_eq!(pal::title(&app.state.palette), "Add effect");
    assert!(
        pal::rows(&app.state)
            .iter()
            .all(|r| !matches!(r, Row::Plugin { effect: false, .. }))
    );
    pick(&mut app, &mut c, "Test FX");
    assert_eq!(
        crate::edit::mixer::slot_name(&app.state.session, 2, 4).as_deref(),
        Some("Test FX")
    );
}

/// The menu bar dropdown's â–¸ entries (spec: ui/menus.md "Look"): a click opens the submenu, the app's popup, to the
/// right of the row over the dropdown, which stays open; a click on the entry again closes it, one elsewhere closes
/// both; a pick closes both. TOOLS > Change declicking for selected channels to â–¸ sets the mode of every selected
/// channel, in the channel and its Haze Sampler, for playback (spec: ui/channel-rack.md Â§17, audio/declick.md).
#[test]
fn dropdown_submenu_changes_declicking_of_selected_channels() {
    use views::menus::{DECLICK_LABEL, PROJECT_MENU};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.session.plugins = crate::plugins::Plugins::default();
    app.state.session.plugins.available = crate::plugins::builtin();
    app.sync_samplers(None);
    app.mark_saved();
    assert!(
        app.state.session.hosted_rows.contains(&1),
        "Haze Sampler plays the sampler channels"
    );
    app.state.rack.sel = [1, 3].into();
    let entry = views::menus::MENUS[PROJECT_MENU]
        .cols
        .iter()
        .flat_map(|(_, items)| items.iter())
        .position(|it| it.label == DECLICK_LABEL)
        .unwrap();
    frame(&mut app, &mut c, None);
    let tools = hit_rect(&app, &Action::Menu(PROJECT_MENU));
    click(&mut app, &mut c, tools);
    let row = hit_rect(&app, &Action::MenuSub(PROJECT_MENU, entry));
    click(&mut app, &mut c, row);
    let p = app.state.playlist.popup.clone().expect("the submenu opens");
    assert_eq!(
        (app.state.menu_open, app.state.menu_sub),
        (Some(PROJECT_MENU), Some(entry)),
        "over the open dropdown"
    );
    assert_eq!((p.x, p.y), (row.right(), row.y - 2.0), "right of its row");
    assert_eq!(p.items, crate::rack::declick_items(&app.state));
    // The entry again closes the submenu only; a click elsewhere closes both.
    click(&mut app, &mut c, row);
    assert!(app.state.playlist.popup.is_none() && app.state.menu_open == Some(PROJECT_MENU));
    click(&mut app, &mut c, row);
    assert!(app.state.playlist.popup.is_some());
    click(&mut app, &mut c, Rect::new(1500.0, 900.0, 4.0, 4.0));
    assert!(app.state.playlist.popup.is_none() && app.state.menu_open.is_none());
    // Generic (bleeding) = mode 3 on the selected channels only.
    click(&mut app, &mut c, tools);
    click(&mut app, &mut c, row);
    let item = hit_rect(&app, &Action::PlPopup(3));
    assert!(
        app.top_hit(item.cx(), item.cy())
            .is_some_and(|h| h.action == Action::PlPopup(3)),
        "the submenu is over the dropdown"
    );
    app.state.session.dirty = false;
    click(&mut app, &mut c, item);
    assert!(
        app.state.playlist.popup.is_none() && app.state.menu_open.is_none(),
        "a pick closes both"
    );
    let modes: Vec<u8> = app
        .state
        .session
        .project
        .channels
        .iter()
        .map(|ch| ch.sound.declick)
        .collect();
    assert_eq!(modes, [0, 3, 0, 3, 0]);
    assert!(
        app.unsaved() && app.state.session.dirty,
        "a change to the project, played at once"
    );
    // Haze Sampler plays the new mode (and a save keeps it): the change reaches it on the next UI tick.
    app.plugin_tick();
    let mut ch = app.state.session.project.channels[1].clone();
    ch.sound.declick = 0;
    crate::plugins::store_sampler(
        &crate::settings_file::store(),
        &mut ch,
        &app.state.session.plugins.state(1).unwrap(),
    );
    assert_eq!(ch.sound.declick, 3);
    // Without a selection the modes are greyed out and change nothing.
    app.state.rack.sel.clear();
    assert!(
        crate::rack::declick_items(&app.state)
            .iter()
            .all(|i| !i.enabled)
    );
    click(&mut app, &mut c, tools);
    click(&mut app, &mut c, row);
    let item = hit_rect(&app, &Action::PlPopup(5));
    click(&mut app, &mut c, item);
    assert_eq!(app.state.session.project.channels[1].sound.declick, 3);
    // The channel rack's options menu has the same submenu.
    app.state.rack.sel = [0].into();
    let rack = crate::rack::options_menu(&app.state, 0.0, 0.0);
    let sub = rack
        .items
        .iter()
        .find(|i| i.label == DECLICK_LABEL)
        .expect("in the rack's options menu");
    assert_eq!(sub.children, crate::rack::declick_items(&app.state));
    crate::playlist::run(&mut app, sub.children[4].cmd.clone());
    assert_eq!(app.state.session.project.channels[0].sound.declick, 4);
}

/// TOOLS / the channel rack's options > Switch all plugin editors to â–¸ (spec: ui/channel-rack.md Â§17, ui/plugin-window.md
/// "Docking"): every hosted instance's window, the channels' and the mixer effects', docked or detached, kept for a
/// window that is closed.
#[cfg(plugin_windows)]
#[test]
fn switch_all_plugin_editors() {
    let _native = crate::app::NativeAllowedOverride::force(true);
    use views::menus::{submenu, EDITORS_LABEL, PLUGINS_MENU};
    let mut app = App::new(None);
    app.state.session.plugins = crate::plugins::Plugins::default();
    app.state.session.plugins.available = crate::plugins::builtin();
    app.state.session.plugins.effects = crate::plugins::builtin_effects();
    app.sync_samplers(None);
    app.state
        .session
        .plugins
        .create_effect(1, 0, 0, None)
        .expect("an effect in a mixer slot");
    assert!(
        app.state.session.plugins.hosted.len() >= 2
            && app.state.editor_host.editors.values().all(|e| !e.detached)
    );
    let items = submenu(PLUGINS_MENU, EDITORS_LABEL).unwrap()(&app.state);
    let rack = crate::rack::options_menu(&app.state, 0.0, 0.0);
    assert_eq!(
        rack.items
            .iter()
            .find(|i| i.label == EDITORS_LABEL)
            .map(|i| &i.children),
        Some(&items),
        "the rack's is the same"
    );
    crate::playlist::run(&mut app, items[1].cmd.clone());
    assert!(
        app.state.session.plugins.hosted.keys().all(|k| app
            .state
            .editor_host
            .editors
            .get(k)
            .is_some_and(|e| e.detached)),
        "Detached"
    );
    crate::playlist::run(&mut app, items[0].cmd.clone());
    assert!(
        app.state.editor_host.editors.values().all(|e| !e.detached),
        "Attached"
    );
}

/// ADD > Effect â–¸: the effect plugin menu as a submenu; a pick goes into the selected mixer track's first empty
/// slot as from F8, and a full track takes nothing (spec: ui/plugin-menu.md Â§1).
#[test]
fn add_effect_submenu_fills_the_selected_track() {
    use crate::playlist::Cmd;
    use crate::plugin_menu::PlugCmd;
    use views::menus::PLUGINS_MENU;
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.session.plugins = crate::plugins::Plugins::builtins();
    app.state
        .session
        .plugins
        .effects
        .push(crate::plugin_db::fake("Test FX", host::Kind::Effect));
    app.state.plugdb.rebuild(&app.state.session.plugins);
    crate::mixer::select(&mut app.state, 2, false);
    let index = app.state.session.plugins.effects.len() - 1;
    let entry = views::menus::MENUS[PLUGINS_MENU]
        .cols
        .iter()
        .flat_map(|(_, items)| items.iter())
        .position(|it| it.label == "Effect")
        .unwrap();
    let pick = |app: &mut App, c: &mut Canvas| {
        frame(app, c, None);
        let add = hit_rect(app, &Action::Menu(PLUGINS_MENU));
        click(app, c, add);
        let row = hit_rect(app, &Action::MenuSub(PLUGINS_MENU, entry));
        click(app, c, row);
        let p = app
            .state
            .playlist
            .popup
            .clone()
            .expect("the effect menu opens");
        assert!(
            !p.items.iter().any(|i| i.label == "Generators"),
            "effects only"
        );
        assert!(p.items.iter().any(|i| i.label == "Manage plugins..."));
        let i = p
            .items
            .iter()
            .position(|i| i.cmd == Cmd::Plugin(PlugCmd::Effect { index, slot: None }))
            .expect("Test FX is listed");
        let item = hit_rect(app, &Action::PlPopup(i));
        click(app, c, item);
    };
    app.state.session.project.project_mut_for_test().mixer[2].slots[0] = Some(model::SlotPlugin {
        id: model::Id::NONE,
        name: "Taken".into(),
        state: Vec::new(),
    });
    pick(&mut app, &mut c);
    assert_eq!(
        crate::edit::mixer::slot_name(&app.state.session, 2, 1).as_deref(),
        Some("Test FX")
    );
    assert!(app.state.menu_open.is_none() && app.state.playlist.popup.is_none());
    // Every slot in use: nothing is added.
    for slot in &mut app.state.session.project.project_mut_for_test().mixer[2].slots {
        slot.get_or_insert(model::SlotPlugin {
            id: model::Id::NONE,
            name: "Taken".into(),
            state: Vec::new(),
        });
    }
    let before = app.state.session.project.mixer[2].slots.clone();
    pick(&mut app, &mut c);
    assert_eq!(app.state.session.project.mixer[2].slots, before);
    assert_eq!(
        app.state.message.as_deref(),
        Some("Every slot of this track is in use")
    );
}

/// The channel rack and time signatures (spec: ui/channel-rack.md Â§23, FL's numbers): the lit steps, the Auto
/// length and the mini roll's bars are the pattern's own bars; the step colour groups (a beat) and Set to â–¸ N bars
/// are the project's; a step past an explicit length grows it to the end of the pattern's bar holding it.
#[test]
fn rack_follows_time_signatures() {
    use crate::rack::RCmd;
    use crate::edit::rack::{bar_steps, beat_steps, pattern_bars, pattern_steps};
    use model::TimeMarker;
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.set_pattern(1);
    crate::edit::patterns::pat_mut(&mut app.state.session, 1)
        .notes
        .clear();
    let set_to = |app: &App| -> Vec<u32> {
        let items = crate::rack::length_menu(&app.state.session, 0.0, 0.0).items;
        items
            .into_iter()
            .filter_map(|it| {
                if let crate::playlist::Cmd::Rack(RCmd::SetLen(Some(v))) = it.cmd {
                    Some(v)
                } else {
                    None
                }
            })
            .collect()
    };
    // 4/4 and no marker: one 16-step bar, beats of 4.
    let s = &app.state;
    assert_eq!(
        (
            pattern_steps(&s.session),
            beat_steps(&s.session),
            bar_steps(&s.session)
        ),
        (16, 4, 16)
    );
    // A 3/8 pattern in a 4/4 project: 6 lit steps, 12 with step 8 on; the groups stay at 4; Set to counts 16-step
    // bars; the pattern's bars are 6 steps.
    let sig = TimeMarker {
        kind: TimeMarker::SIGNATURE,
        numerator: 3,
        denominator: 8,
        ..TimeMarker::new(0, "3/8")
    };
    crate::edit::patterns::pat_mut(&mut app.state.session, 1)
        .markers
        .push(sig);
    assert_eq!(
        (
            pattern_steps(&app.state.session),
            beat_steps(&app.state.session)
        ),
        (6, 4)
    );
    crate::rack::set_step(&mut app.state, 0, 7, true);
    assert_eq!(pattern_steps(&app.state.session), 12);
    assert_eq!(set_to(&app), [16, 32, 64, 128, 256, 512]);
    assert_eq!(
        pattern_bars(&app.state.session, 12 * 24),
        [(0, 144), (144, 288)]
    );
    crate::edit::rack::set_len(&mut app.state.session, Some(6));
    app.rack_step(0, 8, false);
    app.drag = None;
    assert_eq!(
        pattern_steps(&app.state.session),
        12,
        "grown to the second 3/8 bar"
    );
    // A 6/8 project: beats of 2 steps and bars of 12 (an empty pattern without a marker, Set to's 1 bar); 6/16:
    // beats of 1 and bars of 6.
    app.state.session.project.project_mut_for_test().bar = Some((6, 2));
    app.state.set_pattern(2);
    let s = &app.state;
    assert_eq!(
        (
            pattern_steps(&s.session),
            beat_steps(&s.session),
            bar_steps(&s.session)
        ),
        (12, 2, 12)
    );
    assert_eq!(set_to(&app)[0], 12);
    app.state.session.project.project_mut_for_test().bar = Some((6, 1));
    let s = &app.state;
    assert_eq!((pattern_steps(&s.session), beat_steps(&s.session)), (6, 1));

    // Drawn: in the 6/8 project the steps alternate in pairs; the 3/8 pattern's mini roll shades its two bars, each
    // half the width.
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    app.state.session.project.project_mut_for_test().bar = Some((6, 2));
    app.state.raise(Win::ChannelRack);
    frame(&mut app, &mut c, None);
    let at = |c: &Canvas, x: f32, y: f32| c.pixmap.pixel(x as u32, y as u32).unwrap();
    let face = |app: &App, c: &Canvas, k: u32| {
        let r = hit_rect(app, &Action::Step(1, k));
        at(c, r.x + 6.0, r.y + 12.0)
    };
    let f: Vec<_> = (0..5).map(|k| face(&app, &c, k)).collect();
    assert!(
        f[0] == f[1] && f[1] != f[2] && f[2] == f[3] && f[3] != f[4],
        "pairs"
    );
    app.state.set_pattern(1);
    app.state.rack_roll_view = true;
    frame(&mut app, &mut c, None);
    let b = hit_rect(&app, &Action::RackRoll(1));
    // Clear of the preview's mute button at its left end.
    let shade = |q: f32| at(&c, b.x + b.w * q, b.y + 15.0);
    assert!(
        shade(0.1) == shade(0.45) && shade(0.45) != shade(0.55) && shade(0.55) == shade(0.95),
        "two bars over the width"
    );
}

/// The rack's preview options (spec: ui/channel-rack.md Â§17): Show a mute button on the piano roll preview puts the
/// LED's switch on the preview; Show complete piano roll preview unticked lays the preview under the steps.
#[test]
fn rack_preview_mute_button_and_preview_under_the_steps() {
    let mut app = App::new(None);
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    app.state.rack_roll_view = true;
    app.state.wins[3].rect.w = views::rack::DEFAULT_SIZE.0 + 320.0;
    let ch = app.state.session.project.channels[1].index;
    let ps = crate::edit::rack::per_step(&app.state.session);
    let n = app.state.pattern().max(1);
    crate::edit::patterns::pat_mut(&mut app.state.session, n)
        .notes
        .push(model::Note {
            length: ps,
            ..model::Note::step(ch, 12 * ps)
        });
    app.state.raise(Win::ChannelRack);
    frame(&mut app, &mut c, None);
    let roll = hit_rect(&app, &Action::RackRoll(1));
    let button = hit_rect(&app, &Action::ChannelEnable(1));
    assert!(
        roll.contains(button.cx(), button.cy()),
        "the button is on the preview"
    );
    click(&mut app, &mut c, button);
    assert!(!app.state.session.project.channels[1].enabled);
    crate::rack::run(&mut app, crate::rack::RCmd::Opt(crate::rack::PREVIEW_MUTE));
    frame(&mut app, &mut c, None);
    let led = hit_rect(&app, &Action::ChannelEnable(1));
    assert!(!roll.contains(led.cx(), led.cy()), "only the LED");

    // The steps' columns, from the first row's steps (the second row, with a long note, shows its preview).
    app.state.rack_roll_view = false;
    frame(&mut app, &mut c, None);
    let x = |k: u32| (hit_rect(&app, &Action::Step(0, k)).x + 6.0) as u32;
    let (x10, x12) = (x(10), x(12));
    app.state.rack_roll_view = true;
    let column = |c: &Canvas, x: u32| {
        (roll.y as u32 + 2..roll.bottom() as u32 - 2)
            .map(|y| c.pixmap.pixel(x, y).unwrap())
            .collect::<Vec<_>>()
    };
    let both = |app: &mut App, c: &mut Canvas| {
        frame(app, c, None);
        (column(c, x10), column(c, x12))
    };
    let (a, b) = both(&mut app, &mut c);
    assert_eq!(a, b, "complete: the note is not under its step");
    crate::rack::run(
        &mut app,
        crate::rack::RCmd::Opt(crate::rack::COMPLETE_PREVIEW),
    );
    let (a, b) = both(&mut app, &mut c);
    assert_ne!(a, b, "under the steps: the note is under step 12");
}

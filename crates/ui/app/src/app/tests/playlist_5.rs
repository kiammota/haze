// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// ADD > Audio clip / Automation clip (spec: ui/add-clip-channels.md Â§3): the channel goes last, named and routed to
/// the master, alone selected, into its filter group (made before Unsorted) with the filter on it, as the
/// playlist's clip source; its window opens; the automation clip has FL's default points and no target and saves
/// so; each add is one undo step. Layer stays greyed out.
#[test]
fn add_audio_and_automation_clip_channels() {
    use crate::playlist::{self as pl, PickKind};
    use crate::rack::{Filter, Group};
    use model::{AutoMode, ClipSource};
    use views::menus::{item_at, PLUGINS_MENU};
    let entry = |label: &str| {
        (0..)
            .find(|&i| item_at(PLUGINS_MENU, i).is_some_and(|it| it.label == label))
            .unwrap()
    };
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    // A file's groups: Drums, then Unsorted.
    crate::edit::rack::set_groups(
        &mut app.state.session,
        &[Group {
            name: "Drums".into(),
            members: [0, 3].into_iter().collect(),
        }],
        Some(1),
    );
    app.state.rack.select_only(1);
    app.state.selected_channel = 1;
    let before = (app.state.playlist.source, app.state.playlist.picker);
    let clips = pl::clips(&app.state.session).len();
    let names = |app: &App| {
        crate::rack::groups(&app.state.session.project)
            .iter()
            .map(|g| g.name.clone())
            .collect::<Vec<_>>()
    };
    // Audio clip.
    app.menu_item(PLUGINS_MENU, entry("Audio clip"));
    let s = &app.state;
    let ch = s.session.project.channels.last().unwrap();
    assert_eq!(
        (
            s.session.project.channels.len(),
            ch.index,
            ch.kind,
            ch.name.as_deref()
        ),
        (6, 5, ChannelKind::AudioClip, Some("Audio Clip"))
    );
    assert_eq!(
        (ch.mixer_track, ch.sample_path.as_deref(), ch.sound),
        (0, None, Default::default())
    );
    assert_eq!(
        (
            s.rack.sel.iter().copied().collect::<Vec<_>>(),
            s.selected_channel
        ),
        (vec![5], 5)
    );
    assert_eq!(
        (
            names(&app),
            crate::rack::unsorted_at(&app.state.session.project),
            crate::rack::filter(&app.state.session.project)
        ),
        (
            vec!["Drums".into(), "Audio".into()],
            Some(2),
            Filter::Group(1)
        )
    );
    let s = &app.state;
    assert_eq!(
        crate::rack::groups(&s.session.project)[1]
            .members
            .iter()
            .copied()
            .collect::<Vec<_>>(),
        [5]
    );
    assert_eq!(
        (
            s.playlist.source,
            s.playlist.picker,
            pl::clips(&s.session).len()
        ),
        (Some(ClipSource::Channel(5)), PickKind::Audio, clips)
    );
    assert_eq!(
        s.session.pending_open,
        Some(5),
        "its settings (Haze Sampler's window) open"
    );
    assert!(app.unsaved());
    // Automation clip.
    app.state.session.pending_open = None;
    app.menu_item(PLUGINS_MENU, entry("Automation clip"));
    let s = &app.state;
    let ch = s.session.project.channels.last().unwrap();
    assert_eq!(
        (ch.index, ch.kind, ch.name.as_deref(), ch.mixer_track),
        (6, ChannelKind::Automation, Some("Automation Clip"), 0)
    );
    let a = s.session.project.automation(6).expect("its points").clone();
    let pts: Vec<_> = a
        .points
        .iter()
        .map(|p| (p.beat, p.value, p.tension, p.mode))
        .collect();
    assert_eq!(
        pts,
        [
            (0.0, 0.5, 0.0, AutoMode::Single),
            (4.0, 0.5, 0.0, AutoMode::Single)
        ]
    );
    assert!(a.targets.is_empty() && a.lfo.mode == 1);
    assert_eq!(
        (
            names(&app),
            crate::rack::unsorted_at(&app.state.session.project),
            crate::rack::filter(&app.state.session.project)
        ),
        (
            vec!["Drums".into(), "Audio".into(), "Automation".into()],
            Some(3),
            Filter::Group(2)
        )
    );
    let s = &app.state;
    assert!(
        s.shown(Win::Plugin) && s.plugin_channel == 6 && s.session.pending_open.is_none(),
        "its channel window opens"
    );
    assert_eq!(
        (s.playlist.source, s.playlist.picker),
        (Some(ClipSource::Channel(6)), PickKind::Automation)
    );
    // Another audio clip: a unique name, the same group.
    app.menu_item(PLUGINS_MENU, entry("Audio clip"));
    let s = &app.state;
    assert_eq!(
        s.session.project.channels[7].name.as_deref(),
        Some("Audio Clip #2")
    );
    assert_eq!(
        (
            crate::rack::groups(&s.session.project).len(),
            crate::rack::filter(&s.session.project)
        ),
        (3, Filter::Group(1))
    );
    assert_eq!(
        crate::rack::groups(&s.session.project)[1]
            .members
            .iter()
            .copied()
            .collect::<Vec<_>>(),
        [5, 7]
    );
    // Saved as FL stores them: types 4 and 5, the groups before Unsorted, the automation's points and no link.
    let path = std::env::temp_dir().join(format!("os_add_clips_{}.hz", std::process::id()));
    app.save_to(path.clone());
    let back = session::project_io::read(&path)
        .map(|(_, project, _)| project)
        .map_err(|(error, _)| error)
        .expect("read saved project");
    let _ = std::fs::remove_file(&path);
    assert_eq!(
        back.groups,
        ["Drums", "Audio", "Automation", model::UNSORTED_GROUP]
    );
    let kinds: Vec<_> = back.channels[5..]
        .iter()
        .map(|c| (c.kind, c.name.clone().unwrap_or_default(), c.rack.group))
        .collect();
    assert_eq!(
        kinds,
        [
            (ChannelKind::AudioClip, "Audio Clip".into(), Some(1)),
            (ChannelKind::Automation, "Automation Clip".into(), Some(2)),
            (ChannelKind::AudioClip, "Audio Clip #2".into(), Some(1))
        ]
    );
    assert_eq!(back.current_group, Some(1));
    let a2 = back.automation(6).expect("saved points");
    assert_eq!(
        (&a2.points, &a2.targets, a2.lfo.mode),
        (&a.points, &Vec::new(), 1)
    );
    // Undo (Ctrl+Z), one step each: the channel goes, the groups, filter, selection and clip source come back.
    let undo = |app: &mut App| crate::playlist::run(app, crate::playlist::Cmd::Undo);
    assert_eq!(undo(&mut app).as_deref(), Some("Undo: add audio clip"));
    assert_eq!(
        (
            app.state.session.project.channels.len(),
            crate::rack::groups(&app.state.session.project)[1]
                .members
                .len()
        ),
        (7, 1)
    );
    assert_eq!(undo(&mut app).as_deref(), Some("Undo: add automation clip"));
    let s = &app.state;
    assert_eq!(
        (
            s.session.project.channels.len(),
            s.session.project.automation(6).is_none()
        ),
        (6, true)
    );
    assert_eq!(
        (
            names(&app),
            crate::rack::filter(&app.state.session.project),
            app.state.selected_channel
        ),
        (vec!["Drums".into(), "Audio".into()], Filter::Group(1), 5)
    );
    undo(&mut app);
    let s = &app.state;
    assert_eq!(s.session.project.channels.len(), 5);
    assert_eq!(
        (
            names(&app),
            crate::rack::unsorted_at(&app.state.session.project),
            crate::rack::filter(&app.state.session.project)
        ),
        (vec!["Drums".into()], Some(1), Filter::All)
    );
    let s = &app.state;
    assert_eq!(
        (
            s.rack.sel.iter().copied().collect::<Vec<_>>(),
            s.selected_channel,
            (s.playlist.source, s.playlist.picker)
        ),
        (vec![1], 1, before)
    );
}

/// TOOLS / the channel rack's options > Switch all / selected audio clip channels to â–¸ (spec: ui/channel-switches.md
/// Â§1, Â§6): the stretch methods in two columns; a pick asks "Confirm" first; Ok sets the method on the audio clip
/// channels (all, or the selected ones) and their Haze Sampler, keeping TIME, PITCH and MUL; Cancel changes nothing;
/// with no channel concerned nothing is asked. Saving keeps the method.
#[test]
fn switch_audio_clip_channels_stretch_method() {
    use crate::dialog::DHit;
    use crate::playlist::{self as pl, Cmd, Mark};
    use model::stretch_mode as sm;
    use views::menus::{CLIPS_ALL_LABEL, CLIPS_SEL_LABEL, MENUS, PROJECT_MENU};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    let wav = std::env::temp_dir().join(format!("app-switch-{}.wav", std::process::id()));
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &[0.5; 9600],
    )
    .unwrap();
    pl::add_audio_clip(&mut app.state, &wav.to_string_lossy(), 0, 0).expect("audio clip added");
    pl::add_audio_clip(&mut app.state, &wav.to_string_lossy(), 1, 0).expect("audio clip added");
    let n = app.state.session.project.channels.len();
    let (a, b) = (n - 2, n - 1);
    // TIME 4 beats, PITCH +100 cents, MUL x1.19, Resample.
    let kept = [768f32.to_bits(), 100, 2540];
    app.state.session.project.project_mut_for_test().channels[a]
        .sound
        .stretch = [kept[0], kept[1], kept[2], 0];
    app.state.session.plugins = crate::plugins::Plugins::default();
    app.state.session.plugins.available = crate::plugins::builtin();
    app.sync_samplers(None);
    app.mark_saved();
    assert!(
        app.state.session.hosted_rows.contains(&a) && app.state.session.hosted_rows.contains(&b),
        "Haze Sampler plays the audio clips"
    );
    let sampler = |app: &App, row: usize| {
        let p = app.state.session.plugins.hosted[&row]
            .plugin
            .lock()
            .unwrap();
        let mut st = [0u32; 4];
        for i in (0..p.param_count()).filter_map(|i| p.param_info(i)) {
            crate::plugins::stretch_param(&i.name, p.param_value(i.id).unwrap(), &mut st);
        }
        st[3] as i32
    };
    let methods = |app: &App| {
        app.state
            .session
            .project
            .channels
            .iter()
            .map(|ch| ch.sound.stretch_mode())
            .collect::<Vec<_>>()
    };
    // The submenu: the methods as audio/time-stretch.md names them, the second column from Auto.
    let labels: Vec<String> = crate::rack::stretch_items(true)
        .iter()
        .map(|i| {
            if i.col {
                "|".into()
            } else {
                i.label.to_string()
            }
        })
        .collect();
    let want = "Realtime Resample Stretch Stretch Pro Elastique e3 generic e3 mono Special Slice stretch Slice map | Auto Legacy e2 generic e2 transient e2 mono e2 speech";
    assert_eq!(labels.join(" "), want);
    let items = crate::rack::stretch_items(true);
    assert!(
        items
            .iter()
            .all(|i| i.mark == Mark::None && (i.head || i.col || i.enabled)),
        "commands, no marks"
    );
    let stored: Vec<i32> = items
        .iter()
        .filter_map(|i| match i.cmd {
            Cmd::Rack(crate::rack::RCmd::StretchClips(true, m)) => Some(m),
            _ => None,
        })
        .collect();
    assert_eq!(
        stored,
        [0, -1, -2, 1, 2, 3, 4, 5, 6, 7, 8, 9],
        "event 215 int 27"
    );
    // TOOLS > Switch all audio clip channels to > Stretch Pro asks first.
    let entry = MENUS[PROJECT_MENU]
        .cols
        .iter()
        .flat_map(|(_, items)| items.iter())
        .position(|it| it.label == CLIPS_ALL_LABEL)
        .unwrap();
    let pick = |app: &mut App, c: &mut Canvas, label: &str| {
        frame(app, c, None);
        let tools = hit_rect(app, &Action::Menu(PROJECT_MENU));
        click(app, c, tools);
        let row = hit_rect(app, &Action::MenuSub(PROJECT_MENU, entry));
        click(app, c, row);
        let i = app
            .state
            .playlist
            .popup
            .as_ref()
            .expect("the submenu")
            .items
            .iter()
            .position(|it| it.label == label)
            .unwrap();
        let item = hit_rect(app, &Action::PlPopup(i));
        click(app, c, item);
    };
    pick(&mut app, &mut c, "Stretch Pro");
    let text = "All audio clip channels will be set to stretch pro mode. Some channels may need manual time adjustment.";
    assert_eq!(app.top_message(), Some(("Confirm".into(), text.into())));
    assert!(app.state.menu_open.is_none() && app.state.playlist.popup.is_none());
    let crate::dialog::Body::Msg(m) = &app.state.dialogs.last().unwrap().body else {
        panic!("a message box")
    };
    assert_eq!(
        (m.kind, &m.buttons[..]),
        (
            crate::dialog::Kind::Warning,
            &[crate::dialog::Answer::Ok, crate::dialog::Answer::Cancel][..]
        )
    );
    // Cancel changes nothing.
    let cancel = hit_rect(&app, &Action::Dlg(DHit::Button(1)));
    click(&mut app, &mut c, cancel);
    assert!(!app.modal_open() && !app.unsaved());
    assert_eq!((methods(&app)[a], methods(&app)[b]), (0, 0));
    // Ok sets it on both audio clip channels, their other stretch settings kept; the sampler channels keep theirs.
    pick(&mut app, &mut c, "Stretch Pro");
    app.state.session.dirty = false;
    let ok = hit_rect(&app, &Action::Dlg(DHit::Button(0)));
    click(&mut app, &mut c, ok);
    assert!(!app.modal_open());
    assert_eq!(
        methods(&app),
        [0, 0, 0, 0, 0, sm::STRETCH_PRO, sm::STRETCH_PRO]
    );
    assert_eq!(
        app.state.session.project.channels[a].sound.stretch[..3],
        kept
    );
    assert!(
        app.unsaved() && app.state.session.dirty,
        "a change to the project, played at once"
    );
    assert_eq!(
        (sampler(&app, a), sampler(&app, b), sampler(&app, 0)),
        (sm::STRETCH_PRO, sm::STRETCH_PRO, 0),
        "Haze Sampler follows"
    );
    // The rack's options menu: Switch selected... > e2 speech, on the selected audio clip channel only (Enter = Ok).
    app.state.rack.sel = [0, b].into();
    let rack = crate::rack::options_menu(&app.state, 0.0, 0.0);
    let all = rack
        .items
        .iter()
        .find(|i| i.label == CLIPS_ALL_LABEL)
        .expect("in the rack's options menu");
    assert_eq!(all.children, crate::rack::stretch_items(true));
    let sel = rack
        .items
        .iter()
        .find(|i| i.label == CLIPS_SEL_LABEL)
        .expect("in the rack's options menu");
    assert_eq!(sel.children, crate::rack::stretch_items(false));
    let speech = sel
        .children
        .iter()
        .find(|i| i.label == "e2 speech")
        .unwrap()
        .cmd
        .clone();
    pl::run(&mut app, speech.clone());
    let text = "Selected audio clip channels will be set to e2 speech mode. Some channels may need manual time adjustment.";
    assert_eq!(app.top_message(), Some(("Confirm".into(), text.into())));
    app.key(
        &crate::keys::Key::Named(crate::keys::NamedKey::Enter),
        false,
        false,
    );
    assert!(!app.modal_open());
    assert_eq!(
        methods(&app),
        [0, 0, 0, 0, 0, sm::STRETCH_PRO, sm::E2_SPEECH]
    );
    assert_eq!(sampler(&app, b), sm::E2_SPEECH);
    // No audio clip channel selected: nothing is asked, nothing changes.
    app.state.rack.sel = [0, 1].into();
    pl::run(&mut app, speech);
    assert!(!app.modal_open());
    assert_eq!(methods(&app)[a], sm::STRETCH_PRO);
    // A project without audio clip channels: nothing is asked.
    let mut plain = App::new(None);
    plain.state.session.project = crate::locked::Locked::new(test_project());
    pl::run(
        &mut plain,
        Cmd::Rack(crate::rack::RCmd::StretchClips(true, sm::STRETCH)),
    );
    assert!(!plain.modal_open());
    // Saving keeps the methods.
    let path = std::env::temp_dir().join(format!("app-switch-{}.hz", std::process::id()));
    app.save_to(path.clone());
    let back = session::project_io::read(&path)
        .map(|(_, project, _)| project)
        .map_err(|(error, _)| error)
        .expect("read saved project");
    let clips: Vec<[u32; 4]> = back
        .channels
        .iter()
        .filter(|c| c.kind == ChannelKind::AudioClip)
        .map(|c| c.sound.stretch)
        .collect();
    assert_eq!(
        clips,
        [
            [kept[0], kept[1], kept[2], sm::STRETCH_PRO as u32],
            [0, 0, 0, sm::E2_SPEECH as u32]
        ]
    );
    let _ = (std::fs::remove_file(&path), std::fs::remove_file(&wav));
}

/// The â–¸ menu's Quantize song jumps (spec: ui/playlist.md Â§7a): Off by default, each entry a radio; the unit is a
/// beat or 1, 2, 4 or 8 of the project's bars.
#[test]
fn playlist_quantize_song_jumps() {
    use crate::playlist::Mark;
    let mut app = App::new(None);
    let items = |app: &App| crate::playlist::jump_items(&app.state);
    let labels: Vec<String> = items(&app).iter().map(|i| i.label.to_string()).collect();
    assert_eq!(
        labels,
        ["Off", "Beats", "Bars", "2 bars", "4 bars", "8 bars"]
    );
    assert!(items(&app).iter().all(|i| i.enabled));
    assert_eq!(items(&app)[0].mark, Mark::Radio(true));
    assert_eq!(crate::playlist::jump_unit(&app.state), None);
    let ppq = u32::from(app.state.session.project.ppq);
    for (k, unit) in [(1, ppq), (2, ppq * 4), (5, ppq * 32)] {
        let c = items(&app)[k].cmd.clone();
        crate::playlist::run(&mut app, c);
        assert_eq!(items(&app)[k].mark, Mark::Radio(true));
        assert_eq!(crate::playlist::jump_unit(&app.state), Some(unit));
    }
}

/// The playlist's time markers (spec: ui/playlist.md Â§7a): the â–¸ menu's Time markers items and the marker menus,
/// what they add, Move content (FL's measured case), the actions and the time signature dialog, Delete in the
/// time selection, undo, position order, the song position on a click and on opening.
#[test]
fn playlist_time_markers() {
    use crate::playlist::{self as pl, Cmd, Mark, PlDrag};
    use model::{Arrangement, Clip, ClipSource, TimeMarker as M};
    use crate::keys::{Key, NamedKey};
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state
        .session
        .project
        .project_mut_for_test()
        .arrangements = vec![Arrangement {
        clips: (0..5)
            .map(|i| Clip::new(384 * i, 384, 0, ClipSource::Pattern(1)))
            .collect(),
        ..Default::default()
    }];
    pl::arr_mut(&mut app.state.session);
    let marks = |app: &App| {
        pl::markers(&app.state.session)
            .iter()
            .map(|m| (m.position, m.kind, m.name.clone()))
            .collect::<Vec<_>>()
    };
    let mk = |p: u32, k: u8, n: &str| (p, k, n.to_string());
    let set = |app: &mut App, list: &[(u32, u8, &str)]| {
        pl::arr_mut(&mut app.state.session).markers = list
            .iter()
            .map(|&(p, k, n)| M {
                kind: k,
                ..M::new(p, n)
            })
            .collect();
    };

    // The â–¸ menu's submenu in FL's order; Add two... is greyed without a time selection, as in FL.
    let menu = pl::options_menu(&app.state, 0.0, 0.0);
    let sub = &menu
        .items
        .iter()
        .find(|it| it.label == "Time markers")
        .expect("Time markers")
        .children;
    let want = [
        ("Add one...", true),
        ("Add auto", true),
        ("Add two...", false),
        ("Add one every…", true),
        ("Add jump to next bar", true),
        ("Add time signature change...", true),
        ("Add key marker…", true),
        ("Place loop", true),
        ("Delete", true),
        ("Change to marker loop", true),
    ];
    assert_eq!(
        sub.iter()
            .map(|it| (&*it.label, it.enabled))
            .collect::<Vec<_>>(),
        want
    );
    assert!(
        menu.items
            .iter()
            .any(|it| it.label == "Session settings…" && it.enabled)
    );
    pl::run(&mut app, Cmd::MarkerEveryMenu);
    let every = app.state.playlist.popup.take().expect("its list");
    assert_eq!(
        every
            .items
            .iter()
            .map(|it| it.cmd.clone())
            .collect::<Vec<_>>(),
        [1, 2, 4, 8].map(Cmd::MarkerEvery)
    );
    app.state.playlist.range = Some((0, 384));
    let menu = pl::options_menu(&app.state, 0.0, 0.0);
    let sub = &menu
        .items
        .iter()
        .find(|it| it.label == "Time markers")
        .expect("Time markers")
        .children;
    assert!(
        sub[2].label == "Add two..." && sub[2].enabled,
        "enabled with a time selection"
    );
    app.state.playlist.range = None;

    // Add auto and Add jump to next bar, at the song position, kept in position order; each one undo step.
    let steps = app.state.session.history.len();
    app.state.session.song_pos = 768;
    pl::run(&mut app, Cmd::AddAutoMarker);
    app.state.session.song_pos = 384;
    pl::run(&mut app, Cmd::AddJumpMarker);
    assert_eq!(
        marks(&app),
        [
            mk(384, M::SKIP, " "),
            mk(768, M::PLAIN, "Auto"),
            mk(768, M::PLAIN, " ")
        ]
    );
    assert_eq!(app.state.session.history.len(), steps + 2);
    pl::run(&mut app, Cmd::Undo);
    assert_eq!(marks(&app), [mk(768, M::PLAIN, "Auto")]);

    // Place loop: at the time selection's start, at 0 without one; a second time takes it away.
    set(&mut app, &[]);
    pl::run(&mut app, Cmd::PlaceLoop);
    assert_eq!(marks(&app), [mk(0, M::LOOP, " ")]);
    pl::run(&mut app, Cmd::PlaceLoop);
    assert_eq!(marks(&app), []);
    app.state.playlist.range = Some((792, 1560));
    pl::run(&mut app, Cmd::PlaceLoop);
    assert_eq!(marks(&app), [mk(792, M::LOOP, " ")]);

    // Add one every bar over the selection, as FL measured: "Part #1" at 792, "Part #2" at 1176.
    set(&mut app, &[]);
    pl::run(&mut app, Cmd::MarkerEvery(1));
    app.state
        .playlist
        .edit
        .as_mut()
        .expect("the base name box")
        .text = "Part".into();
    pl::commit_edit(&mut app.state);
    assert_eq!(
        marks(&app),
        [mk(792, M::PLAIN, "Part #1"), mk(1176, M::PLAIN, "Part #2")]
    );

    // Delete and Change to marker loop: the markers in the selection (start in, end out); all without one.
    set(
        &mut app,
        &[
            (384, M::PLAIN, "A"),
            (768, M::START, "B"),
            (1536, M::PLAIN, "C"),
        ],
    );
    app.state.playlist.range = Some((384, 1536));
    pl::run(&mut app, Cmd::DeleteMarkers);
    assert_eq!(marks(&app), [mk(1536, M::PLAIN, "C")]);
    set(&mut app, &[(384, M::PLAIN, "A"), (768, M::START, "B")]);
    app.state.playlist.range = None;
    pl::run(&mut app, Cmd::ToMarkerLoop);
    assert_eq!(
        marks(&app),
        [mk(384, M::MARKER_LOOP, "A"), mk(768, M::MARKER_LOOP, "B")]
    );

    // Move content right on B (FL: A 384, B 768, C 1536, clips to 1920): B's section and C's trade places.
    set(
        &mut app,
        &[
            (384, M::PLAIN, "A"),
            (768, M::PLAIN, "B"),
            (1536, M::PLAIN, "C"),
        ],
    );
    let before = app.state.session.project.arrangements[0].clone();
    pl::run(&mut app, Cmd::MoveContent(1, true));
    let starts = |app: &App| {
        pl::clips(&app.state.session)
            .iter()
            .map(|c| c.position)
            .collect::<Vec<_>>()
    };
    assert_eq!(starts(&app), [0, 384, 1152, 1536, 768]);
    assert_eq!(
        marks(&app),
        [
            mk(384, M::PLAIN, "A"),
            mk(768, M::PLAIN, "C"),
            mk(1152, M::PLAIN, "B")
        ]
    );
    // Move content left on B is its mirror: everything is back.
    pl::run(&mut app, Cmd::MoveContent(2, false));
    assert_eq!(app.state.session.project.arrangements[0], before);
    // Nothing to trade with: no change, no undo step.
    let steps = app.state.session.history.len();
    pl::run(&mut app, Cmd::MoveContent(2, true));
    pl::run(&mut app, Cmd::MoveContent(0, false));
    assert_eq!(
        (
            &app.state.session.project.arrangements[0],
            app.state.session.history.len()
        ),
        (&before, steps)
    );
    // One undo step takes a move back.
    pl::run(&mut app, Cmd::MoveContent(1, true));
    pl::run(&mut app, Cmd::Undo);
    assert_eq!(app.state.session.project.arrangements[0], before);

    // The marker menu: the row's items at the clicked tick, the header, then the actions with the marker's own.
    let m = pl::marker_menu(&app.state.session, 0, 400, 0.0, 0.0);
    let labels: Vec<&str> = m.items.iter().map(|it| &*it.label).collect();
    assert_eq!(
        labels[..10],
        [
            "Add marker...",
            "Add time signature...",
            "Place loop",
            "A at 2:01:00",
            "Delete",
            "Rename...",
            "",
            "Move content left",
            "Move content right",
            "Action"
        ]
    );
    assert_eq!(
        labels[10..],
        [
            "None",
            "Start",
            "Loop",
            "Marker loop",
            "Marker skip",
            "Marker pause",
            "Time signature",
            "Start recording",
            "Stop recording"
        ]
    );
    assert!(m.items[3].head && m.items[2].cmd == Cmd::PlaceLoopAt(400));
    assert_eq!(
        m.items[10..]
            .iter()
            .filter(|it| it.mark == Mark::Radio(true))
            .count(),
        1
    );
    assert_eq!(m.items[10].mark, Mark::Radio(true), "A is a plain marker");
    assert_eq!(pl::lane_menu(400, 0.0, 0.0).items.len(), 3);

    // An action changes the kind only; Time signature asks first and names the marker after the signature.
    pl::run(&mut app, Cmd::MarkerAction(1, M::SKIP));
    assert_eq!(marks(&app)[1], mk(768, M::SKIP, "B"));
    pl::run(&mut app, Cmd::MarkerAction(1, M::SIGNATURE));
    assert!(crate::timesig::form_open(&app.state));
    assert_eq!(marks(&app)[1].1, M::SKIP, "not before Accept");
    app.key(&Key::Named(NamedKey::Enter), false, false);
    assert_eq!(marks(&app)[1], mk(768, M::SIGNATURE, "4/4"));
    // Add time signature... from the row's menu: a new one at its tick.
    pl::run(&mut app, Cmd::MarkerSigAt(1152));
    app.key(&Key::Named(NamedKey::Enter), false, false);
    assert_eq!(marks(&app)[2], mk(1152, M::SIGNATURE, "4/4"));

    // A click on a marker moves the song position to it, and leaves no undo step.
    set(&mut app, &[(384, M::PLAIN, "A"), (768, M::START, "B")]);
    app.state.session.song_pos = 0;
    let grid = Rect::new(300.0, 200.0, 1200.0, 600.0);
    let g = pl::PGeom::new(&app.state, grid);
    app.mouse = (g.x_of(768.0) + 4.0, 190.0);
    let steps = app.state.session.history.len();
    pl::press_markers(&mut app, grid, false);
    assert_eq!(app.state.session.song_pos, 768);
    let Some(Drag::Pl(d @ PlDrag::Marker { .. })) = app.drag.take() else {
        panic!("a marker drag")
    };
    pl::drag_end(&mut app, d, grid);
    assert_eq!(app.state.session.history.len(), steps);
    // A right click away from the markers: the row's menu at the snapped tick.
    app.mouse = (g.x_of(1100.0), 190.0);
    pl::press_markers(&mut app, grid, true);
    assert!(
        app.state
            .playlist
            .popup
            .take()
            .is_some_and(|p| p.items.len() == 3)
    );

    // An opened project's song position is at its Start marker.
    app.state.session.song_pos = 0;
    pl::load_view(&mut app.state);
    assert_eq!(app.state.session.song_pos, 768);

    // Add two...: the base-name box, then FL's "<base> -  start" / "<base> -  end" (two spaces) at the time
    // selection's ends (measured: bars 7 to 9 gave 2304 and 3072); one undo step.
    set(&mut app, &[]);
    app.state.playlist.range = Some((2304, 3072));
    let steps = app.state.session.history.len();
    pl::run(&mut app, Cmd::AddTwoMarkers);
    app.state
        .playlist
        .edit
        .as_mut()
        .expect("the base name box")
        .text = "Sec".into();
    pl::commit_edit(&mut app.state);
    assert_eq!(
        marks(&app),
        [
            mk(2304, M::PLAIN, "Sec -  start"),
            mk(3072, M::PLAIN, "Sec -  end")
        ]
    );
    assert_eq!(app.state.session.history.len(), steps + 1);
    // Without a selection it does nothing.
    app.state.playlist.range = None;
    pl::run(&mut app, Cmd::AddTwoMarkers);
    assert!(app.state.playlist.edit.is_none());
    app.state.playlist.range = Some((2304, 3072));
    pl::run(&mut app, Cmd::AddTwoMarkers);
    app.state.playlist.edit.as_mut().expect("the box").text = String::new();
    pl::commit_edit(&mut app.state);
    assert_eq!(marks(&app)[1].2, "Marker -  start");
    app.state.playlist.range = None;

    // Every kind's tab paints, with the Start marker's darker pre-roll.
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let kinds = [
        M::PLAIN,
        M::MARKER_LOOP,
        M::SKIP,
        M::PAUSE,
        M::LOOP,
        M::START,
        M::SIGNATURE,
        M::PUNCH_IN,
        M::PUNCH_OUT,
        M::KEY,
    ];
    pl::arr_mut(&mut app.state.session).markers = kinds
        .iter()
        .enumerate()
        .map(|(i, &k)| M {
            kind: k,
            ..M::new(192 * i as u32, "Name")
        })
        .collect();
    frame(&mut app, &mut c, None);
}

/// Add key marker â–¸ (spec: ui/playlist.md Â§7a, flp/events/playlist.md "Key markers"): FL's two columns, a root
/// that keeps the list open, and key markers at the song position with the events FL saved for them.
#[test]
fn playlist_key_markers() {
    use crate::playlist::{self as pl, Cmd, Mark};
    use model::{Arrangement, TimeMarker as M};
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state
        .session
        .project
        .project_mut_for_test()
        .arrangements = vec![Arrangement::default()];
    pl::arr_mut(&mut app.state.session);
    // The list: Root note C â€¦ B (C checked), a column break, Scale: Default, Black notes (checked), the 37 scales.
    pl::run(&mut app, Cmd::KeyMarkerMenu);
    let list = app.state.playlist.popup.clone().expect("the list opens");
    let labels: Vec<&str> = list.items.iter().map(|it| &*it.label).collect();
    assert_eq!(labels[..3], ["Root note", "C", "C#"]);
    assert_eq!(labels[13..18], ["", "Scale", "Default", "Black notes", ""]);
    assert!(list.items[13].col && list.items[17].sep && list.items.len() == 18 + 37);
    assert_eq!(
        (labels[18], labels[54]),
        ("Major (Ionian)", "Other Whole Tone")
    );
    assert_eq!(
        (list.items[1].mark, list.items[16].mark),
        (Mark::Radio(true), Mark::Check(true))
    );
    // It paints in two columns: the scales start right of the root notes, at the top.
    {
        let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
        app.state.playlist.popup.as_mut().expect("open").y = 100.0;
        frame(&mut app, &mut c, None);
        let (root, scale) = (
            hit_rect(&app, &Action::PlPopup(1)),
            hit_rect(&app, &Action::PlPopup(15)),
        );
        assert!(
            scale.x > root.x + root.w - 1.0 && scale.y < root.y + root.h,
            "{root:?} {scale:?}"
        );
    }
    // A root note keeps the list open where it was.
    let was = app.state.playlist.popup.as_ref().map(|p| (p.x, p.y));
    app.mouse = (900.0, 900.0);
    pl::run(&mut app, Cmd::KeyRoot(2));
    let again = app.state.playlist.popup.clone().expect("still open");
    assert_eq!(
        (Some((again.x, again.y)), again.items[3].mark),
        (was, Mark::Radio(true))
    );
    // A scale adds the marker at the song position and closes the list; one undo step.
    app.state.session.song_pos = 1536;
    let steps = app.state.session.history.len();
    pl::run(&mut app, Cmd::AddKeyMarker(0));
    assert!(app.state.playlist.popup.is_none());
    assert_eq!(app.state.session.history.len(), steps + 1);
    let m = pl::markers(&app.state.session)[0].clone();
    assert_eq!(
        (
            m.position,
            m.kind,
            m.name.as_str(),
            m.root,
            m.flag,
            m.scale_index,
            m.scale
        ),
        (1536, M::KEY, "D Major (Ionian)", 2, 0, 0, 0x94A)
    );
    assert_eq!(
        pl::key_items(&app.state)[18].mark,
        Mark::Check(true),
        "the scale added is checked"
    );
    // FL's saves, each marker's events 46, 45, 168 and 101.
    let ev = |root: u8, k: i32| {
        let m = M::key(0, root, k);
        (m.name, m.root, m.flag, m.scale_index, m.scale)
    };
    assert_eq!(ev(0, 0), ("C Major (Ionian)".into(), 0, 0, 0, 1322));
    assert_eq!(ev(1, 0), ("C# Major (Ionian)".into(), 1, 0, 0, 661));
    assert_eq!(ev(4, 0), ("E Major (Ionian)".into(), 4, 0, 0, 2642));
    assert_eq!(ev(5, 0), ("F Major (Ionian)".into(), 5, 0, 0, 1321));
    assert_eq!(
        ev(0, 10),
        ("C Minor Natural (Aeolian)".into(), 0, 0, 10, 1189)
    );
    assert_eq!(ev(11, 36), ("B Other Whole Tone".into(), 11, 0, 36, 2730));
    assert_eq!(ev(0, 15), ("C Other Arabic".into(), 0, 0, 15, 806));
    assert_eq!(ev(2, -2), ("Black notes".into(), 0, 0, -2, 1322));
    assert_eq!(ev(2, -1), ("Default".into(), 2, 1, -1, 4095));
    // Undo takes it away.
    pl::run(&mut app, Cmd::Undo);
    assert!(pl::markers(&app.state.session).is_empty());
}

#[test]
fn playlist_sample_drop_highlights_hovered_clip_without_affecting_empty_grid() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.z = vec![Win::Playlist];
    frame(&mut app, &mut c, None);
    let grid = app.pl_grid().expect("Playlist grid");
    let pid = std::process::id();
    let base = std::env::temp_dir().join(format!("haze-replace-hover-base-{pid}.wav"));
    let repl = std::env::temp_dir().join(format!("haze-replace-hover-new-{pid}.wav"));
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&base).unwrap(),
        48_000,
        &[0.25; 48_000],
    )
    .unwrap();
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&repl).unwrap(),
        48_000,
        &[0.5; 24_000],
    )
    .unwrap();

    let geom = crate::playlist::PGeom::new(&app.state, grid);
    let clip_idx =
        crate::playlist::add_audio_clip(&mut app.state, base.to_str().unwrap(), 0, 96).unwrap();
    let clip = crate::playlist::clips(&app.state.session)[clip_idx];
    let rect = geom.clip_rect(&clip);
    let on_clip = (rect.cx().clamp(grid.x + 1.0, grid.right() - 2.0), rect.cy());
    let on_empty = (grid.x + 16.0, geom.y_of(4) + app.state.playlist.row_h * 0.5);

    // Dragging an OS file over an existing audio clip enters clip-replace preview mode.
    app.hover_file(repl.clone());
    app.external_drop_move(on_clip.0, on_clip.1);
    let preview = app
        .external_drop_preview
        .as_ref()
        .expect("clip hover preview");
    assert_eq!(preview.replace_clip, Some(clip_idx));
    assert!(matches!(
        app.file_drop_target(),
        Some(crate::file_drop::Target::PlaylistReplace { .. })
    ));
    frame(&mut app, &mut c, None);

    // Moving onto an empty region switches cleanly to normal new-clip insertion preview.
    app.external_drop_move(on_empty.0, on_empty.1);
    let empty_preview = app
        .external_drop_preview
        .as_ref()
        .expect("empty grid preview");
    assert_eq!(empty_preview.replace_clip, None);
    assert!(matches!(
        app.file_drop_target(),
        Some(crate::file_drop::Target::Playlist { .. })
    ));

    // Moving via Browser single-sample drag targets the hovered clip just like OS drops.
    app.cancel_hovered_file();
    let item = views::browser::Item::Sample(repl.to_string_lossy().into_owned());
    app.drag = Some(Drag::Transfer {
        item: item.clone(),
        label: "repl".into(),
        m0: on_clip,
        started: true,
    });
    app.mouse_move(on_clip.0, on_clip.1);
    assert_eq!(
        app.external_drop_preview
            .as_ref()
            .and_then(|p| p.replace_clip),
        Some(clip_idx),
        "browser sample drag over clip must enter replace mode"
    );
    app.browser_cancel();

    let _ = std::fs::remove_file(base);
    let _ = std::fs::remove_file(repl);
}

#[test]
fn playlist_global_sample_replacement_preserves_properties_and_undoes() {
    use crate::history_ui::{ctrl_alt_z, ctrl_z};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.z = vec![Win::Playlist];
    frame(&mut app, &mut c, None);

    let pid = std::process::id();
    let orig = std::env::temp_dir().join(format!("haze-repl-orig-{pid}.wav"));
    let other = std::env::temp_dir().join(format!("haze-repl-other-{pid}.wav"));
    let longer = std::env::temp_dir().join(format!("haze-repl-long-{pid}.wav"));
    let shorter = std::env::temp_dir().join(format!("haze-repl-short-{pid}.wav"));
    // 1.0s @ 48kHz, unrelated sample, 1.5s @ 44.1kHz, 0.15s @ 48kHz.
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&orig).unwrap(),
        48_000,
        &[0.2; 96_000],
    )
    .unwrap();
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&other).unwrap(),
        48_000,
        &[0.3; 48_000],
    )
    .unwrap();
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&longer).unwrap(),
        44_100,
        &[0.4; 132_300],
    )
    .unwrap();
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&shorter).unwrap(),
        48_000,
        &[0.6; 14_400],
    )
    .unwrap();

    // Place primary sample twice (track 0 + track 1) and an unrelated sample sharing mixer track 2.
    let i0 =
        crate::playlist::add_audio_clip_in(&mut app.state, orig.to_str().unwrap(), 0, 0, Some(2))
            .unwrap();
    let other_i =
        crate::playlist::add_audio_clip_in(&mut app.state, other.to_str().unwrap(), 2, 0, Some(2))
            .unwrap();
    let ch_index = match crate::playlist::clips(&app.state.session)[i0].source {
        model::ClipSource::Channel(idx) => idx,
        _ => panic!("expected audio clip source"),
    };
    let row = app
        .state
        .session
        .project
        .channels
        .iter()
        .position(|ch| ch.index == ch_index)
        .unwrap();
    crate::control_ui::settle_ids(&mut app.state);
    let ch_id = app.state.session.project.channels[row].id.0;
    let other_row = match crate::playlist::clips(&app.state.session)[other_i].source {
        model::ClipSource::Channel(idx) => app
            .state
            .session
            .project
            .channels
            .iter()
            .position(|ch| ch.index == idx)
            .unwrap(),
        _ => panic!("expected unrelated channel"),
    };

    // Configure channel tuning/stretch, Piano Roll MIDI notes, mixer routing, effect, and automation.
    {
        let p = app.state.session.project.project_mut_for_test();
        p.channels[row].pitch_cents = 250;
        p.channels[row].sound.stretch = [0, 100, 10_000, model::stretch_mode::AUTO as u32];
        p.channels[row].misc.root = 64;
        if let Some(pat) = p.patterns.iter_mut().find(|pat| pat.number == 1) {
            let mut note = model::Note::step(ch_index, 48);
            note.length = 48;
            note.key = 65;
            note.velocity = 92;
            pat.notes.push(note);
        }
        p.automations.push(model::Automation {
            channel: ch_index,
            targets: vec![u32::from(model::target::CHANNEL_PITCH) | (u32::from(ch_index) << 16)],
            points: vec![
                model::AutoPoint {
                    beat: 0.0,
                    value: 0.5,
                    tension: 0.0,
                    mode: model::AutoMode::Hold,
                    flag: 0,
                    id: model::Id::NONE,
                },
                model::AutoPoint {
                    beat: 4.0,
                    value: 0.8,
                    tension: 0.0,
                    mode: model::AutoMode::Single,
                    flag: 0,
                    id: model::Id::NONE,
                },
            ],

            lfo: Default::default(),
        });
        let arr = p.arrangement_mut().unwrap();
        // Customize clip 0 fades & gain.
        arr.clips[i0].set_gain(0.65);
        arr.clips[i0].set_fade_in(Some((25.0, 0.25)));
        arr.clips[i0].set_fade_out(Some((30.0, -0.25)));
        // Clip 1: cropped valid window (100..400ms) + clip pitch +3st/-15c.
        let mut cropped = model::Clip::new(384, 58, 1, model::ClipSource::Channel(ch_index));
        cropped.window = Some((100.0, 400.0));
        cropped.set_pitch_semitones(3);
        cropped.set_fine_cents(-15);
        cropped.set_gain(0.8);
        arr.clips.push(cropped);
        // Clip 2: cropped past shorter replacement (500..700ms).
        let mut tail_crop = model::Clip::new(576, 38, 1, model::ClipSource::Channel(ch_index));
        tail_crop.window = Some((500.0, 700.0));
        arr.clips.push(tail_crop);
    }
    let i1 = crate::playlist::clips(&app.state.session).len() - 2;
    let i2 = crate::playlist::clips(&app.state.session).len() - 1;
    crate::control_ui::settle_ids(&mut app.state);

    let grid = app.pl_grid().expect("Playlist grid");
    let geom = crate::playlist::PGeom::new(&app.state, grid);
    let r0 = geom.clip_rect(&crate::playlist::clips(&app.state.session)[i0]);
    let steps_before = app.state.session.history.len();

    // Step 1: Drop a longer 44.1kHz sample over clip 0 -> all crops & properties remain intact.
    app.mouse_move(r0.cx().clamp(grid.x + 1.0, grid.right() - 2.0), r0.cy());
    app.drop_file(longer.clone());
    assert_eq!(
        app.state.session.history.len(),
        steps_before + 1,
        "global replace is one undo step"
    );
    {
        let p = &app.state.session.project;
        assert_eq!(p.channels[row].id.0, ch_id);
        assert_eq!(p.channels[row].sample_path.as_deref(), longer.to_str());
        assert_eq!(
            p.channels[other_row].sample_path.as_deref(),
            other.to_str(),
            "shared mixer sibling untouched"
        );
        assert_eq!(p.channels[row].mixer_track, 2);
        assert_eq!(p.channels[row].pitch_cents, 250);
        assert_eq!(
            p.channels[row].sound.stretch[3],
            model::stretch_mode::AUTO as u32
        );
        assert_eq!(p.channels[row].misc.root, 64);
        assert_eq!(
            p.pattern(1)
                .unwrap()
                .notes
                .last()
                .map(|n| (n.key, n.velocity)),
            Some((65, 92))
        );
        assert_eq!(p.automations.len(), 1);
        let clips = crate::playlist::clips(&app.state.session);
        assert_eq!(
            (clips[i0].position, clips[i0].track, clips[i0].gain()),
            (0, 0, 0.65)
        );
        assert_eq!(
            (clips[i0].stored_fade_in(), clips[i0].stored_fade_out()),
            (Some((25.0, 0.25)), Some((30.0, -0.25)))
        );
        assert_eq!(
            (
                clips[i1].position,
                clips[i1].track,
                clips[i1].window,
                clips[i1].props.semitones,
                clips[i1].props.cents
            ),
            (384, 1, Some((100.0, 400.0)), 3, -15)
        );
        assert_eq!(clips[i2].window, Some((500.0, 700.0)));
        let wave = app
            .state
            .session
            .samples
            .display_wave(&app.state.session.settings, longer.to_str().unwrap());
        assert_eq!(wave.map(|w| w.rate), Some(44_100));
    }

    // Step 2: Drop a shorter 150ms sample over clip 1 -> invalid crop offsets clamp safely into [0, 150].
    let r1 = geom.clip_rect(&crate::playlist::clips(&app.state.session)[i1]);
    app.mouse_move(r1.cx().clamp(grid.x + 1.0, grid.right() - 2.0), r1.cy());
    app.drop_file(shorter.clone());
    assert_eq!(app.state.session.history.len(), steps_before + 2);
    {
        let clips = crate::playlist::clips(&app.state.session);
        assert_eq!(
            clips[i1].window,
            Some((100.0, 150.0)),
            "start offset preserved, end clamped to EOF"
        );
        assert_eq!(
            clips[i2].window,
            Some((0.0, 150.0)),
            "out-of-bounds offset shifted cleanly to [0, duration]"
        );
        assert_eq!(
            app.state.session.project.channels[row]
                .sample_path
                .as_deref(),
            shorter.to_str()
        );
    }

    // Step 3: Single Undo restores both longer sample AND previous crop windows atomically.
    assert!(ctrl_z(&mut app.state).is_some());
    {
        let clips = crate::playlist::clips(&app.state.session);
        assert_eq!(
            app.state.session.project.channels[row]
                .sample_path
                .as_deref(),
            longer.to_str()
        );
        assert_eq!(clips[i1].window, Some((100.0, 400.0)));
        assert_eq!(clips[i2].window, Some((500.0, 700.0)));
    }
    assert!(ctrl_z(&mut app.state).is_some());
    assert_eq!(
        app.state.session.project.channels[row]
            .sample_path
            .as_deref(),
        orig.to_str()
    );
    assert!(ctrl_alt_z(&mut app.state).is_some());
    assert_eq!(
        app.state.session.project.channels[row]
            .sample_path
            .as_deref(),
        longer.to_str()
    );

    for path in [orig, other, longer, shorter] {
        let _ = std::fs::remove_file(path);
    }
}

#[test]
fn playlist_consecutive_replacements_during_playback_and_failed_load_preserves_sample() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.z = vec![Win::Playlist];
    frame(&mut app, &mut c, None);
    let grid = app.pl_grid().expect("Playlist grid");
    let geom = crate::playlist::PGeom::new(&app.state, grid);

    let pid = std::process::id();
    let wav1 = std::env::temp_dir().join(format!("haze-play-repl-1-{pid}.wav"));
    let wav2 = std::env::temp_dir().join(format!("haze-play-repl-2-{pid}.wav"));
    let wav3 = std::env::temp_dir().join(format!("haze-play-repl-3-{pid}.wav"));
    let bad = std::env::temp_dir().join(format!("haze-play-repl-bad-{pid}.wav"));
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav1).unwrap(),
        48_000,
        &[0.2; 48_000],
    )
    .unwrap();
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav2).unwrap(),
        44_100,
        &[0.3; 44_100],
    )
    .unwrap();
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav3).unwrap(),
        48_000,
        &[0.4; 24_000],
    )
    .unwrap();
    std::fs::write(&bad, b"not a valid wave file payload").unwrap();

    let clip_idx =
        crate::playlist::add_audio_clip(&mut app.state, wav1.to_str().unwrap(), 0, 0).unwrap();
    let ch_index = match crate::playlist::clips(&app.state.session)[clip_idx].source {
        model::ClipSource::Channel(idx) => idx,
        _ => panic!("expected audio clip"),
    };
    let row = app
        .state
        .session
        .project
        .channels
        .iter()
        .position(|ch| ch.index == ch_index)
        .unwrap();
    let clip_rect = geom.clip_rect(&crate::playlist::clips(&app.state.session)[clip_idx]);
    let pt = (
        clip_rect.cx().clamp(grid.x + 1.0, grid.right() - 2.0),
        clip_rect.cy(),
    );

    app.state.set_song_mode(true);
    let _ = crate::rack::sync_playback(&mut app.state.session);

    // Failed replacement preserves the existing sample completely.
    let history_before = app.state.session.history.len();
    app.mouse_move(pt.0, pt.1);
    app.drop_file(bad.clone());
    assert_eq!(
        app.state.session.project.channels[row]
            .sample_path
            .as_deref(),
        wav1.to_str()
    );
    assert_eq!(app.state.session.history.len(), history_before);

    // Consecutive valid replacements update channel & waveform cleanly without resetting clips.
    for next in [&wav2, &wav3] {
        app.mouse_move(pt.0, pt.1);
        app.drop_file(next.clone());
        assert_eq!(
            app.state.session.project.channels[row]
                .sample_path
                .as_deref(),
            next.to_str()
        );
        assert!(
            app.state
                .session
                .samples
                .display_wave(&app.state.session.settings, next.to_str().unwrap())
                .is_some()
        );
    }
    app.state.session.transport.stop();

    for path in [wav1, wav2, wav3, bad] {
        let _ = std::fs::remove_file(path);
    }
}

#[test]
fn playlist_tempo_grid_preserves_snap_and_round_trips() {
    use crate::playlist::Snap;
    use crate::snap::EditorSnap;

    let mut app = App::new(None);
    let original_tempo = app.state.session.tempo();
    app.state.playlist.snap = EditorSnap::Grid(Snap::Bar);
    assert!(app.state.playlist.tempo_grid);
    app.act(Action::PlaylistTempoGrid);
    assert_eq!(crate::playlist::grid_snap(&app.state), Snap::None);
    assert_eq!(app.state.session.tempo(), original_tempo);
    assert_eq!(app.state.playlist.snap, EditorSnap::Grid(Snap::Bar));

    let path = std::env::temp_dir().join(format!("haze-tempo-grid-{}.hz", std::process::id()));
    app.save_to(path.clone());
    let (manifest, _) = hz::read_manifest_and_index(&path).expect("read manifest");
    assert_eq!(manifest.haze_version, session::version::VERSION);
    let (_, project, _) = session::project_io::read(&path).expect("read project");
    assert_eq!(
        project.playlist_view.and_then(|view| view.tempo_grid),
        Some(false)
    );
    app.open(path.clone());
    assert!(!app.state.playlist.tempo_grid);
    app.act(Action::PlaylistTempoGrid);
    assert_eq!(crate::playlist::grid_snap(&app.state), Snap::Bar);
    assert_eq!(app.state.session.tempo(), original_tempo);
    let _ = std::fs::remove_file(path);
}

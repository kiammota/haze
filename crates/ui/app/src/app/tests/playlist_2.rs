// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// Audio clips follow their channel (spec: ui/playlist.md Â§9c): the length is worked out from the trims and the
/// channel's stretch, pitch and the tempo, each trim point rounded on its own. The numbers are FL 26's for a 6.4 s
/// sample at 130 BPM, PPQ 96: untrimmed, trimmed to 0..3200 ms and to 1600..4800 ms.
#[test]
fn audio_clips_follow_their_channel() {
    use crate::playlist as pl;
    use model::{Clip, ClipSource};
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.session.project.project_mut_for_test().ppq = 96;
    app.state.set_tempo(130.0);
    app.state.playlist.reset();
    app.state.session.song_pos = 0;
    let wav = std::env::temp_dir().join(format!("app-fit-{}.wav", std::process::id()));
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        44100,
        &vec![0.25; 2 * 282240],
    )
    .unwrap();
    pl::add_audio_clip(&mut app.state, &wav.to_string_lossy(), 0, 0).expect("audio clip added");
    let row = app.state.session.project.channels.len() - 1;
    let src = ClipSource::Channel(app.state.session.project.channels[row].index);
    for (track, w) in [(1, (0.0, 3200.0)), (2, (1600.0, 4800.0))] {
        pl::arr_mut(&mut app.state.session).clips.push(Clip {
            window: Some(w),
            ..Clip::new(0, 1, track, src)
        });
    }
    let check =
        |app: &mut App, stretch: [u32; 4], pitch: i32, tempo: f64, want: [u32; 3], what: &str| {
            app.state.session.project.project_mut_for_test().channels[row]
                .sound
                .stretch = stretch;
            app.state.session.project.project_mut_for_test().channels[row].pitch_cents = pitch;
            app.state.set_tempo(tempo);
            pl::fit_audio(&mut app.state.session);
            let got: Vec<u32> = pl::clips(&app.state.session)
                .iter()
                .filter(|c| c.source == src)
                .map(|c| c.length)
                .collect();
            assert_eq!(got, want, "{what}");
            // An untrimmed clip shows the whole sample.
            if let Some(whole) = pl::clips(&app.state.session)
                .iter()
                .find(|c| c.source == src && c.window.is_none())
                .copied()
            {
                assert!(
                    (pl::window(&app.state.session, &whole).1 - 6400.0).abs() < 6.0,
                    "{what}: {:?}",
                    pl::window(&app.state.session, &whole)
                );
            }
        };
    let t = |units: f32| units.to_bits();
    check(&mut app, [0; 4], 0, 130.0, [1331, 666, 665], "plain");
    check(
        &mut app,
        [0, 0, 2540, 0],
        0,
        130.0,
        [1587, 794, 794],
        "Resample, MUL 119.25 %",
    );
    check(
        &mut app,
        [0, 0, 2540, 0],
        10,
        130.0,
        [1578, 789, 789],
        "and the channel pitch +10 cents",
    );
    check(
        &mut app,
        [0, 100, 2540, 5],
        0,
        130.0,
        [1587, 794, 794],
        "Auto, PITCH +100: the length stays",
    );
    check(
        &mut app,
        [t(2662.0), 0, 2540, (-1i32) as u32],
        10,
        130.0,
        [1587, 794, 793],
        "Stretch: TIME, no channel pitch",
    );
    check(
        &mut app,
        [t(488.0), 0, 0, 0],
        0,
        130.0,
        [244, 122, 122],
        "Resample, TIME 0:10:04",
    );
    check(
        &mut app,
        [t(2662.0), 0, 0, (-1i32) as u32],
        0,
        130.0,
        [1331, 666, 665],
        "Stretch, TIME 2662: a point on half a tick rounds up",
    );
    check(
        &mut app,
        [0; 4],
        0,
        522.0,
        [5345, 2673, 2673],
        "the tempo without a TIME",
    );
    check(
        &mut app,
        [t(2662.0), 0, 0, (-1i32) as u32],
        0,
        522.0,
        [1331, 666, 665],
        "the tempo with a TIME",
    );
    // A clip resized in the playlist keeps its new end (it gets a trim end), refitted alike.
    let i = pl::clips(&app.state.session)
        .iter()
        .position(|c| c.source == src && c.window.is_none())
        .unwrap();
    check(&mut app, [0; 4], 0, 130.0, [1331, 666, 665], "plain again");
    let orig = pl::clips(&app.state.session)[i];
    pl::resize_right(&mut app.state.session, i, &orig, 1000);
    assert!(
        !pl::fit_audio(&mut app.state.session),
        "a resize already fits"
    );
    check(
        &mut app,
        [0, 0, 10000, 0],
        0,
        130.0,
        [2000, 1331, 1331],
        "x2 after the resize",
    );
    // The tick fits them. A fit alone is not an unsaved change (a project opens with other lengths); an edit is.
    for c in &mut pl::arr_mut(&mut app.state.session).clips {
        c.length = 100;
    }
    app.mark_saved();
    app.tick();
    let got: Vec<u32> = pl::clips(&app.state.session)
        .iter()
        .filter(|c| c.source == src)
        .map(|c| c.length)
        .collect();
    assert_eq!(got, [2000, 1331, 1331], "fitted by the tick");
    assert!(!app.unsaved(), "a fit is not an edit");
    app.state.session.project.project_mut_for_test().channels[row]
        .sound
        .stretch = [0; 4];
    app.tick();
    assert!(app.unsaved(), "a stretch edit is");
    let _ = std::fs::remove_file(&wav);
}

/// The tempo counts the bar's beats (spec: audio/timing.md "The tempo counts the bar's beats"): FL 26 gives a 4 s
/// sample at 140 BPM and PPQ 96 a clip of 448 ticks in 3/8, 896 in 4/4 (4 s Ã— 140 / 60 Ã— 96 Ã— steps / 4). A
/// stretch TIME is in quarter notes and keeps its ticks.
#[test]
fn audio_clips_fit_the_bars_beat() {
    use crate::playlist as pl;
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.session.project.project_mut_for_test().ppq = 96;
    app.state.set_tempo(140.0);
    app.state.playlist.reset();
    app.state.session.song_pos = 0;
    let wav = std::env::temp_dir().join(format!("app-fit-bar-{}.wav", std::process::id()));
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        44100,
        &vec![0.25; 2 * 176400],
    )
    .unwrap();
    app.state.session.project.project_mut_for_test().bar = Some((3, 2));
    pl::add_audio_clip(&mut app.state, &wav.to_string_lossy(), 0, 0).expect("audio clip added");
    let row = app.state.session.project.channels.len() - 1;
    let len = |app: &App| pl::clips(&app.state.session).last().unwrap().length;
    assert_eq!(len(&app), 448, "3/8");
    for (bar, want) in [
        (Some((4, 4)), 896),
        (Some((3, 8)), 1792),
        (Some((5, 3)), 672),
        (Some((3, 2)), 448),
    ] {
        app.state.session.project.project_mut_for_test().bar = bar;
        pl::fit_audio(&mut app.state.session);
        assert_eq!(len(&app), want, "{bar:?}");
    }
    app.state.session.project.project_mut_for_test().channels[row]
        .sound
        .stretch = [488f32.to_bits(), 0, 0, 0];
    pl::fit_audio(&mut app.state.session);
    assert_eq!(len(&app), 244, "TIME 0:10:04 in 3/8");
    let _ = std::fs::remove_file(&wav);
}

/// The playlist draws with a 3/8 project bar and a time-signature marker (bars of another length): no panic, the
/// ruler and grid repaint after a scroll the same as a fresh paint.
#[test]
fn playlist_paints_other_bars() {
    use crate::playlist as pl;
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let (mut app, _, _, _) = ruler_app(&mut c);
    app.state.session.project.project_mut_for_test().bar = Some((3, 2));
    pl::add_marker(
        &mut app.state.session,
        model::TimeMarker {
            kind: model::TimeMarker::SIGNATURE,
            numerator: 5,
            denominator: 4,
            ..model::TimeMarker::new(1000, "5/4")
        },
    );
    frame(&mut app, &mut c, None);
    app.state.playlist_scroll.0 = 700.0;
    frame(&mut app, &mut c, None);
    let g = app.pl_grid.expect("playlist shown");
    assert!(g.w > 0.0);
}

/// Export all playlist tracks and Consolidate play hosted plugins: a plugin channel's track is not silent in its
/// file, and Consolidate's new clip carries the plugin's sound (it used to render with a bare engine).
#[test]
fn playlist_renders_play_hosted_plugins() {
    use crate::playlist as pl;
    let loud = |s: &engine::sample::Sample| s.left.iter().any(|v| v.abs() > 0.01);
    let (mut app, ppq) = plugin_clip_app();
    // The old render: an engine with no hosted instruments leaves the plugin channel silent.
    let mut bare = engine::Engine::new(
        &crate::rack::play_project(&app.state),
        &mut engine::SampleLibrary::default(),
        44100,
        PlayMode::Song,
    );
    assert!(
        bare.render_all(512).iter().all(|v| v.abs() < 1e-6),
        "a bare engine is silent for a plugin channel"
    );
    pl::run(&mut app, pl::Cmd::ExportTracks).unwrap();
    let m = finish_playlist_render(&mut app);
    let dir = std::env::temp_dir()
        .join("Rendered")
        .join(format!("os-plugin-render-{} tracks", std::process::id()));
    assert!(m.starts_with("Exported 1 track"), "{m}");
    let t1 = engine::sample::load(&dir.join("01 Track 1.wav")).expect("track file");
    assert!(loud(&t1), "the plugin channel's track is not silent");
    let _ = std::fs::remove_dir_all(&dir);
    // Consolidate: the clip is muted, a new audio clip carries the sound. The project's Rendered folder has a gap in
    // its numbering (an earlier render was deleted): the new file takes the gap and neither earlier file changes.
    let project = std::env::temp_dir().join(format!("os-consolidate-{}", std::process::id()));
    let rendered = project.join("Rendered");
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&rendered).unwrap();
    app.state.session.path = Some(project.join("Song.flp"));
    let (first, third) = (
        rendered.join("Consolidated 1.wav"),
        rendered.join("Consolidated 3.wav"),
    );
    std::fs::write(&first, b"first render").unwrap();
    std::fs::write(&third, b"third render").unwrap();
    app.state.playlist.sel = vec![0];
    pl::run(&mut app, pl::Cmd::Consolidate).unwrap();
    let m = finish_playlist_render(&mut app);
    assert!(m.starts_with("Consolidated to"), "{m}");
    let clips = pl::clips(&app.state.session).to_vec();
    assert_eq!(clips.len(), 2);
    assert!(
        clips[0].muted && !clips[1].muted,
        "source muted, render audible"
    );
    assert_eq!(clips[1].length, 4 * ppq);
    let path = m.trim_start_matches("Consolidated to ").to_string();
    assert_eq!(
        std::fs::read(&first).unwrap(),
        b"first render",
        "an earlier render was overwritten"
    );
    assert_eq!(
        std::fs::read(&third).unwrap(),
        b"third render",
        "an earlier render was overwritten"
    );
    assert_eq!(
        std::path::Path::new(&path),
        rendered.join("Consolidated 2.wav")
    );
    let r = engine::sample::load(std::path::Path::new(&path)).expect("render file");
    assert!(loud(&r), "the consolidated file is not silent");
    let _ = std::fs::remove_dir_all(&project);
}

/// Tools menu (spec: ui/playlist.md Â§10): quick quantize moves clip starts onto the snap grid (one undo step);
/// export renders every playing track to its own file, all as long as the song.
#[test]
fn playlist_quantize_and_export_tracks() {
    use crate::playlist as pl;
    use model::{Clip, ClipSource};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let (mut app, _, _, bar) = ruler_app(&mut c);
    let ppq = u32::from(app.state.session.project.ppq);
    app.state.playlist.snap = crate::snap::EditorSnap::Grid(pl::Snap::Step);
    let step = ppq / 4;
    let a = pl::arr_mut(&mut app.state.session);
    a.clips = vec![
        Clip::new(step + 5, bar, 0, ClipSource::Pattern(1)),
        Clip::new(2 * bar - 3, bar, 2, ClipSource::Pattern(1)),
    ];
    // Each channel plays a note so the tracks make sound.
    let ch = app.state.session.project.channels[0].index;
    app.state.session.project.project_mut_for_test().patterns[0].notes = vec![model::Note {
        length: ppq,
        ..model::Note::step(ch, 0)
    }];
    let m = pl::run(&mut app, pl::Cmd::QuantizeStarts).unwrap();
    assert!(m.contains("moved 2"), "{m}");
    let starts: Vec<u32> = pl::clips(&app.state.session)
        .iter()
        .map(|c| c.position)
        .collect();
    assert_eq!(starts, vec![step, 2 * bar], "nearest steps");
    app.key(&crate::keys::Key::Character("z".into()), true, false);
    assert_eq!(
        pl::clips(&app.state.session)[0].position,
        step + 5,
        "one undo step"
    );
    // Export: two files (tracks 1 and 3), the same length, each with sound only where its clip is.
    app.state.session.path =
        Some(std::env::temp_dir().join(format!("os-export-{}.flp", std::process::id())));
    pl::run(&mut app, pl::Cmd::ExportTracks).unwrap();
    let m = finish_playlist_render(&mut app);
    let dir = std::env::temp_dir()
        .join("Rendered")
        .join(format!("os-export-{} tracks", std::process::id()));
    assert!(m.starts_with("Exported 2 tracks"), "{m}");
    let read = |name: &str| engine::sample::load(&dir.join(name)).expect(name);
    let (t1, t3) = (read("01 Track 1.wav"), read("03 Track 3.wav"));
    assert!(
        t1.frames()
            >= engine::laws::tick_to_frame(f64::from(3 * bar - 3), 96, app.state.tempo(), 44100)
                as usize
    );
    let loud = |s: &engine::sample::Sample, a: usize, b: usize| {
        s.left[a..b.min(s.frames())].iter().any(|v| v.abs() > 0.01)
    };
    let f =
        |t: u32| engine::laws::tick_to_frame(f64::from(t), 96, app.state.tempo(), 44100) as usize;
    assert!(
        loud(&t1, f(step), f(step + ppq)) && !loud(&t3, f(step), f(step + ppq)),
        "track 1's clip only in its file"
    );
    assert!(
        loud(&t3, f(2 * bar), f(2 * bar + ppq)),
        "track 3's clip in its file"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Arrangements (spec: ui/playlist.md Â§12): add, rename, clone, merge, delete, switch; saved and read back with
/// the shown one.
#[test]
fn playlist_arrangements() {
    use crate::playlist as pl;
    use model::{Clip, ClipSource};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let (mut app, _, _, bar) = ruler_app(&mut c);
    pl::place(&mut app.state, 0, 0);
    let first = app.state.session.project.arrangement().unwrap().number;
    // The title's arrangement name opens the menu.
    frame(&mut app, &mut c, None);
    let title = hit_rect(&app, &Action::PlArrangement);
    click(&mut app, &mut c, title);
    assert!(app.state.playlist.popup.is_some(), "arrangement menu");
    app.state.playlist.popup = None;
    // Add one, named through the box.
    pl::run(&mut app, pl::Cmd::ArrAdd);
    assert_eq!(app.state.session.project.arrangements.len(), 2);
    let added = app.state.session.project.arrangement().unwrap().number;
    assert_ne!(added, first);
    assert!(
        pl::clips(&app.state.session).is_empty(),
        "a new arrangement is empty"
    );
    app.state.playlist.edit.as_mut().unwrap().text = "Verse".into();
    pl::commit_edit(&mut app.state);
    assert_eq!(pl::arrangement_name(&app.state.session), "Verse");
    app.state
        .session
        .project
        .project_mut_for_test()
        .arrangement_mut()
        .unwrap()
        .clips
        .push(Clip::new(bar, bar, 1, ClipSource::Pattern(1)));
    // Clone it, then merge the first arrangement's clips into the clone.
    pl::run(&mut app, pl::Cmd::ArrClone);
    pl::commit_edit(&mut app.state);
    assert_eq!(pl::arrangement_name(&app.state.session), "Verse #2");
    pl::run(&mut app, pl::Cmd::ArrMerge(first));
    assert_eq!(
        pl::clips(&app.state.session).len(),
        2,
        "its own clip and the merged one"
    );
    // Delete the clone: the one before it shows.
    pl::run(&mut app, pl::Cmd::ArrDelete);
    assert_eq!(
        (
            app.state.session.project.arrangements.len(),
            app.state.session.project.arrangement().unwrap().number
        ),
        (2, added)
    );
    // Saved and read back with "Verse" shown.
    let path = std::env::temp_dir().join(format!("app-arrangements-{}.hz", std::process::id()));
    app.save_to(path.clone());
    let back = (session::project_io::read(&path).unwrap()).1;
    let names: Vec<_> = back
        .arrangements
        .iter()
        .map(|a| a.name.clone().unwrap_or_default())
        .collect();
    assert_eq!(names, vec!["Arrangement".to_string(), "Verse".to_string()]);
    assert_eq!(back.arrangement().unwrap().name.as_deref(), Some("Verse"));
    // Edits to a file that already has arrangements: add one more, delete the first, save again.
    let mut app2 = App::new(None);
    app2.open_for_test(path.clone());
    pl::run(&mut app2, pl::Cmd::ArrSelect(first));
    pl::run(&mut app2, pl::Cmd::ArrDelete);
    pl::run(&mut app2, pl::Cmd::ArrAdd);
    pl::commit_edit(&mut app2.state);
    app2.save_to(path.clone());
    let back = (session::project_io::read(&path).unwrap()).1;
    let names: Vec<_> = back
        .arrangements
        .iter()
        .map(|a| a.name.clone().unwrap_or_default())
        .collect();
    assert_eq!(
        names,
        vec!["Verse".to_string(), "Arrangement 2".to_string()],
        "removed and added in an existing file"
    );
    assert!(
        back.arrangements[0].clips.iter().any(|c| c.position == bar),
        "the kept arrangement keeps its clips"
    );
    let _ = std::fs::remove_file(&path);
}

/// An audio clip's handles fade in over 120 ms as the mouse comes over the clip and out over 200 ms as it leaves
/// (spec: ui/animations.md Â§4.6); each frame repaints as a whole frame would.
#[test]
fn clip_handles_fade_in_and_out() {
    use crate::playlist as pl;
    let (mut c, mut whole) = (
        Canvas::new(1920, 1080, 1.0).expect("create test canvas"),
        Canvas::new(1920, 1080, 1.0).expect("create test canvas"),
    );
    let (mut app, _, _, _) = ruler_app(&mut c);
    app.state.playlist_bar_w = 400.0;
    let wav = std::env::temp_dir().join(format!("app-handle-fades-{}.wav", std::process::id()));
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &[0.5; 96000],
    )
    .unwrap();
    pl::add_audio_clip(&mut app.state, &wav.to_string_lossy(), 0, 0).expect("audio clip added");
    let ci = pl::clips(&app.state.session).len() - 1;
    frame(&mut app, &mut c, None);
    let g = pl::PGeom::new(&app.state, app.pl_grid().unwrap());
    let body = g.body(&pl::clips(&app.state.session)[ci]);
    // How bright the gain handle's spot is.
    let spot = |c: &Canvas| {
        c.pixmap
            .pixel(body.cx() as u32, (body.bottom() - 1.5) as u32)
            .map_or(0, |p| {
                u32::from(p.red()) + u32::from(p.green()) + u32::from(p.blue())
            })
    };
    let off = spot(&c);
    crate::anim::set_clock(true);
    let mut fade = |app: &mut App, c: &mut Canvas, (x, y): (f32, f32), what: &str| {
        app.mouse_move(x, y);
        let d = app.take_damage();
        frame_damage(app, c, d);
        let mut seen = vec![spot(c)];
        while app.animating() {
            crate::anim::advance(16);
            app.tick();
            let d = app.take_damage();
            frame_damage(app, c, d);
            frame(app, &mut whole, None);
            assert_same(c, &whole, what);
            seen.push(spot(c));
            assert!(seen.len() < 40, "{what} ends");
        }
        seen
    };
    let seen = fade(
        &mut app,
        &mut c,
        (body.cx() + 40.0, body.cy()),
        "a frame of the fade-in",
    );
    let on = *seen.last().unwrap();
    assert!(on > off + 100, "the handle shows: {seen:?}");
    assert!((7..=10).contains(&seen.len()), "about 120 ms: {seen:?}");
    assert!(
        seen.windows(2).all(|w| w[1] >= w[0]) && seen[3] > off && seen[3] < on,
        "it fades in: {seen:?}"
    );
    let seen = fade(
        &mut app,
        &mut c,
        (body.cx() + 40.0, body.bottom() + 60.0),
        "a frame of the fade-out",
    );
    assert!((12..=15).contains(&seen.len()), "about 200 ms: {seen:?}");
    assert!(
        seen.windows(2).all(|w| w[1] <= w[0]) && seen[5] < on && seen[5] > off,
        "it fades out: {seen:?}"
    );
    assert_eq!(*seen.last().unwrap(), off);
    crate::anim::set_clock(false);
    let _ = std::fs::remove_file(&wav);
}

/// While a project's samples load, its audio clips show a highlight sweeping across them left to right every
/// 1.2 s, each frame repainted as a whole frame would; at Off there is none (spec: ui/animations.md Â§4.8).
#[test]
fn loading_clips_sweep() {
    use crate::playlist as pl;
    let (mut c, mut whole) = (
        Canvas::new(1920, 1080, 1.0).expect("create test canvas"),
        Canvas::new(1920, 1080, 1.0).expect("create test canvas"),
    );
    let (mut app, _, _, _) = ruler_app(&mut c);
    app.state.playlist_bar_w = 400.0;
    let wav = std::env::temp_dir().join(format!("app-loading-sweep-{}.wav", std::process::id()));
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &[0.5; 96000],
    )
    .unwrap();
    pl::add_audio_clip(&mut app.state, &wav.to_string_lossy(), 0, 0).expect("audio clip added");
    let ci = pl::clips(&app.state.session).len() - 1;
    app.state.session.samples.wait = true;
    frame(&mut app, &mut c, None);
    let g = pl::PGeom::new(&app.state, app.pl_grid().unwrap());
    let body = g.body(&pl::clips(&app.state.session)[ci]);
    let still = c.pixmap.clone();
    // Where along the body's middle row the frame is brightest above the still one.
    let lit_x = |c: &Canvas| {
        let y = body.cy() as u32;
        (body.x as u32..body.right() as u32)
            .map(|x| {
                let (a, b) = (c.pixmap.pixel(x, y).unwrap(), still.pixel(x, y).unwrap());
                (u32::from(a.red()).saturating_sub(u32::from(b.red())), x)
            })
            .max()
            .filter(|(d, _)| *d > 0)
            .map(|(_, x)| x)
    };
    crate::anim::set_clock(true);
    app.invalidate();
    frame(&mut app, &mut c, None);
    let mut seen = Vec::new();
    for _ in 0..75 {
        crate::anim::advance(16);
        assert!(app.tick(), "each tick repaints it");
        let d = app.take_damage();
        frame_damage(&mut app, &mut c, d);
        frame(&mut app, &mut whole, None);
        assert_same(&c, &whole, "a frame of the sweep");
        seen.push(lit_x(&c));
    }
    assert!(
        seen.iter().filter(|x| x.is_some()).count() > 55,
        "it shows most of the time: {seen:?}"
    );
    assert!(
        seen[10] < seen[30] && seen[30] < seen[50],
        "left to right: {seen:?}"
    );
    assert!(seen[74] < seen[50], "and round again: {seen:?}");
    crate::anim::set_level(crate::anim::Level::Off);
    app.invalidate();
    frame(&mut app, &mut c, None);
    assert!(!app.animating() && lit_x(&c).is_none(), "none at Off");
    crate::anim::set_level(crate::anim::Level::Playful);
    crate::anim::set_clock(false);
    app.state.session.samples.wait = false;
    let _ = std::fs::remove_file(&wav);
}

/// Audio clip handles (spec: ui/playlist.md Â§9a): dragging the fade triangles sets the fades, the tension ring
/// bends the curve, the gain half-circle changes the gain; one undo step each.
#[test]
fn audio_clip_fade_handles() {
    use crate::playlist as pl;
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let (mut app, _, _, _) = ruler_app(&mut c);
    app.state.playlist_bar_w = 400.0;
    let wav = std::env::temp_dir().join(format!("app-clip-fades-{}.wav", std::process::id()));
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &[0.5; 96000],
    )
    .unwrap();
    pl::add_audio_clip(&mut app.state, &wav.to_string_lossy(), 0, 0).expect("audio clip added");
    let ci = pl::clips(&app.state.session).len() - 1;
    assert_eq!(
        pl::clips(&app.state.session)[ci].gain(),
        1.0,
        "a new audio clip stores gain 1.0"
    );
    frame(&mut app, &mut c, None);
    let g = pl::PGeom::new(&app.state, app.pl_grid().unwrap());
    let body = g.body(&pl::clips(&app.state.session)[ci]);
    let drag = |app: &mut App, c: &mut Canvas, (x0, y0): (f32, f32), (x1, y1): (f32, f32)| {
        app.mouse_move(x0, y0);
        app.mouse_down();
        for k in 1..=8 {
            let f = k as f32 / 8.0;
            app.mouse_move(x0 + (x1 - x0) * f, y0 + (y1 - y0) * f);
        }
        app.mouse_up();
        frame(app, c, None);
    };
    // Fade-in: the top-left triangle dragged 100 px right.
    drag(
        &mut app,
        &mut c,
        (body.x + 2.0, body.y + 2.0),
        (body.x + 102.0, body.y + 2.0),
    );
    let clip = pl::clips(&app.state.session)[ci];
    let ms_per_tick = pl::to_src(&app.state.session, clip.source, 1.0);
    let ms = |px: f32| f64::from(px / g.ppt) * ms_per_tick;
    let (fin, t) = clip.fade_in().expect("a fade-in");
    // The fade ends under the mouse.
    assert!(
        (f64::from(fin) - ms(102.0)).abs() < 2.0,
        "fade-in {fin} ms vs {}",
        ms(102.0)
    );
    assert_eq!(t, 0.0);
    // Fade-out: the top-right triangle dragged 60 px left.
    drag(
        &mut app,
        &mut c,
        (body.right() - 2.0, body.y + 2.0),
        (body.right() - 62.0, body.y + 2.0),
    );
    let (fout, _) = pl::clips(&app.state.session)[ci]
        .fade_out()
        .expect("a fade-out");
    assert!(
        (f64::from(fout) - ms(62.0)).abs() < 2.0,
        "fade-out {fout} ms"
    );
    // Tension: the fade-in's ring dragged up 10 px.
    let (mx, my) = pl::fade_mid(
        body,
        body.x,
        pl::fade_xs(&app.state.session, &g, &pl::clips(&app.state.session)[ci]).0,
        0.0,
        false,
    );
    app.mouse_move(mx, my);
    assert_eq!(app.state.playlist.hover_handle, Some(pl::Handle::TensionIn));
    drag(&mut app, &mut c, (mx, my), (mx, my - 10.0));
    let t = pl::clips(&app.state.session)[ci].fade_in().unwrap().1;
    assert!((t - 2.8).abs() < 0.01, "tension {t}");
    // Gain: the half-circle dragged up 20 px = +3 dB.
    drag(
        &mut app,
        &mut c,
        (body.cx(), body.bottom() - 2.0),
        (body.cx(), body.bottom() - 22.0),
    );
    let gain = pl::clips(&app.state.session)[ci].gain();
    assert!((20.0 * gain.log10() - 3.0).abs() < 0.01, "gain {gain}");
    // Each drag is one undo step.
    app.key(&crate::keys::Key::Character("z".into()), true, false);
    assert_eq!(pl::clips(&app.state.session)[ci].gain(), 1.0);
    app.key(&crate::keys::Key::Character("z".into()), true, false);
    assert_eq!(pl::clips(&app.state.session)[ci].fade_in().unwrap().1, 0.0);
    let _ = std::fs::remove_file(&wav);
}

/// Automatic crossfades (spec: audio/audio-clips.md "Automatic crossfades", ui/playlist.md Â§9a): with the switch
/// on, two overlapping audio clips get the overlap as the earlier clip's fade-out and the later clip's fade-in,
/// without their bits. They follow a move and the tempo, undo and redo with the edit that made them, go to 0 when
/// the switch is turned off (tensions kept) and come back when it is turned on; the crossfade's handle sets both
/// tensions in one undo step; an opened project's crossfades are not a change and save as they were read.
#[test]
fn automatic_crossfades_follow_the_clips() {
    use crate::playlist as pl;
    use crate::views::settings::{SAct, CROSSFADES_CHECK};
    use model::crossfade::{ms, tension_for_mid};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let (mut app, _, _, _) = ruler_app(&mut c);
    app.state.playlist_bar_w = 400.0;
    app.state
        .session
        .project
        .project_mut_for_test()
        .auto_crossfades = Some(true);
    app.state.set_tempo(130.0);
    let wav = std::env::temp_dir().join(format!("app-crossfades-{}.wav", std::process::id()));
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &vec![0.5; 2 * 96000],
    )
    .unwrap();
    // Two 2 s clips (416 ticks at 130 BPM), the second from tick 192: 224 ticks of overlap.
    let path = wav.to_string_lossy().into_owned();
    pl::add_audio_clip(&mut app.state, &path, 0, 0).expect("audio clip added");
    pl::add_audio_clip(&mut app.state, &path, 0, 192).expect("audio clip added");
    let srcs: Vec<_> = pl::clips(&app.state.session)
        .iter()
        .map(|c| c.source)
        .collect();
    let (sa, sb) = (srcs[srcs.len() - 2], srcs[srcs.len() - 1]);
    let idx = |app: &App, src| {
        pl::clips(&app.state.session)
            .iter()
            .position(|c| c.source == src)
            .unwrap()
    };
    let get = |app: &App, src| pl::clips(&app.state.session)[idx(app, src)];
    // (the earlier clip's fade-out, the later clip's fade-in), as stored.
    let xf = |app: &App| {
        (
            get(app, sa).stored_fade_out().map(|f| f.0),
            get(app, sb).stored_fade_in().map(|f| f.0),
        )
    };
    app.tick();
    assert_eq!(get(&app, sb).length, 416);
    assert_eq!(
        xf(&app),
        (Some(ms(224, 130.0, 96)), Some(ms(224, 130.0, 96)))
    );
    assert_eq!(
        (
            (get(&app, sa).fade_in_set(), get(&app, sa).fade_out_set()),
            (get(&app, sb).fade_in_set(), get(&app, sb).fade_out_set())
        ),
        ((false, false), (false, false)),
        "without their bits"
    );
    assert_eq!(
        (
            get(&app, sa).stored_fade_in(),
            get(&app, sb).stored_fade_out()
        ),
        (None, None)
    );

    // Moved a beat right with the mouse: 128 ticks of overlap. Undone and redone with the move.
    frame(&mut app, &mut c, None);
    let g = pl::PGeom::new(&app.state, app.pl_grid().unwrap());
    let body = g.body(&get(&app, sb));
    let (x0, y0) = (body.x + body.w * 0.75, body.y + body.h * 0.4);
    app.mouse_move(x0, y0);
    app.mouse_down();
    for k in 1..=8 {
        app.mouse_move(x0 + 96.0 * g.ppt * k as f32 / 8.0, y0);
    }
    app.mouse_up();
    app.tick();
    assert_eq!(get(&app, sb).position, 288);
    assert_eq!(
        xf(&app),
        (Some(ms(128, 130.0, 96)), Some(ms(128, 130.0, 96)))
    );
    crate::history_ui::undo(&mut app.state);
    assert_eq!(
        (get(&app, sb).position, xf(&app)),
        (192, (Some(ms(224, 130.0, 96)), Some(ms(224, 130.0, 96)))),
        "undone with the move"
    );
    crate::history_ui::redo(&mut app.state);
    assert_eq!(
        (get(&app, sb).position, xf(&app)),
        (288, (Some(ms(128, 130.0, 96)), Some(ms(128, 130.0, 96))))
    );
    crate::history_ui::undo(&mut app.state);
    app.tick();

    // The tempo halved: the clips keep their sample's 2 s, now 208 ticks (Â§9c), so 16 ticks overlap, in
    // milliseconds at the new tempo.
    app.set_tempo(65.0);
    app.tick();
    assert_eq!((get(&app, sa).length, get(&app, sb).position), (208, 192));
    assert_eq!(xf(&app), (Some(ms(16, 65.0, 96)), Some(ms(16, 65.0, 96))));
    app.set_tempo(130.0);
    app.tick();

    // The crossfade's handle, hit where it is drawn at every scale: dragged up 18 px it moves the later clip's
    // gain at the middle by 18/120; the earlier clip's fade-out takes the negative tension; one undo step.
    for k in [1.0f32, 1.5, 2.0] {
        let mut ck =
            Canvas::new((1920.0 * k) as u32, (1080.0 * k) as u32, k).expect("create test canvas");
        app.invalidate();
        frame(&mut app, &mut ck, None);
        let g = pl::PGeom::new(&app.state, app.pl_grid().unwrap());
        let xfade =
            pl::crossfade(&app.state.session, &g, idx(&app, sb)).expect("a crossfade to draw");
        assert_eq!(xfade.a, idx(&app, sa));
        let (hx, hy, ry) = pl::xfade_handle(&g, &get(&app, sb), &xfade);
        assert_eq!(hy, ry, "at tension 0 both gains are 1/2 in the middle");
        app.mouse_move(hx, hy);
        assert_eq!(
            app.state.playlist.hover_handle,
            Some(pl::Handle::Crossfade),
            "at {k}"
        );
        frame(&mut app, &mut ck, None);
        let p = ck
            .pixmap
            .pixel((hx * k) as u32, (hy * k - pl::XFADE_R * k * 0.6) as u32)
            .unwrap();
        assert!(
            p.red() > 200 && p.green() > 200 && p.blue() > 200,
            "the big circle drawn there at {k}: {p:?}"
        );
        app.mouse_move(hx + 40.0, hy - 30.0);
    }
    let g = pl::PGeom::new(&app.state, app.pl_grid().unwrap());
    let xfade = pl::crossfade(&app.state.session, &g, idx(&app, sb)).unwrap();
    let (hx, hy, _) = pl::xfade_handle(&g, &get(&app, sb), &xfade);
    app.mouse_move(hx, hy);
    app.mouse_down();
    for k in 1..=6 {
        app.mouse_move(hx, hy - 3.0 * k as f32);
    }
    app.mouse_up();
    let t = tension_for_mid(0.5 + 18.0 / 120.0) as f32;
    assert_eq!(
        (
            get(&app, sb).fade_in_tension(),
            get(&app, sa).fade_out_tension()
        ),
        (t, -t)
    );
    assert_eq!(
        (
            (get(&app, sa).fade_in_set(), get(&app, sa).fade_out_set()),
            (get(&app, sb).fade_in_set(), get(&app, sb).fade_out_set())
        ),
        ((false, false), (false, false)),
        "still the crossfade's"
    );
    assert!(
        app.hint.contains("Crossfade tension: +2.45"),
        "{}",
        app.hint
    );
    app.tick();
    assert_eq!(
        (
            get(&app, sb).fade_in_tension(),
            get(&app, sa).fade_out_tension()
        ),
        (t, -t),
        "as the overlaps make them"
    );
    crate::history_ui::undo(&mut app.state);
    assert_eq!(
        (
            get(&app, sb).fade_in_tension(),
            get(&app, sa).fade_out_tension()
        ),
        (0.0, 0.0),
        "one step"
    );
    crate::history_ui::redo(&mut app.state);

    // Switched off: the lengths go to 0, the tensions stay, and no edit sets them; switched on: set again.
    app.settings_act(SAct::Check(CROSSFADES_CHECK));
    assert_eq!(app.state.session.project.auto_crossfades, Some(false));
    assert_eq!(xf(&app), (None, None));
    assert_eq!(
        (
            get(&app, sb).fade_in_tension(),
            get(&app, sa).fade_out_tension()
        ),
        (t, -t)
    );
    app.tick();
    assert_eq!(xf(&app), (None, None));
    app.settings_act(SAct::Check(CROSSFADES_CHECK));
    app.tick();
    assert_eq!(
        xf(&app),
        (Some(ms(224, 130.0, 96)), Some(ms(224, 130.0, 96)))
    );

    // Saved and opened again: worked out on opening, nothing changes; saved again, the same bytes.
    let flp = std::env::temp_dir().join(format!("app-crossfades-{}.hz", std::process::id()));
    app.save_to(flp.clone());
    let bytes = |p: &Project| {
        p.arrangements
            .iter()
            .flat_map(|a| a.clips.iter().map(|c| c.playback))
            .collect::<Vec<_>>()
    };
    let mut opened = App::new(None);
    opened.open_for_test(flp.clone());
    let read = bytes(&opened.state.session.project);
    opened.tick();
    assert!(
        !opened.unsaved(),
        "an opened project's crossfades are not a change"
    );
    assert_eq!(bytes(&opened.state.session.project), read);
    opened.save_to(flp.clone());
    let back = (session::project_io::read(&flp).unwrap()).1;
    assert_eq!(bytes(&back), read);
    assert_eq!(back.auto_crossfades, Some(true));
    let _ = std::fs::remove_file(&flp);
    let _ = std::fs::remove_file(&wav);
}

/// Track groups (spec: ui/playlist.md Â§6a): grouped tracks follow their group track; a collapsed group's members
/// become strips; the group track's arrow expands it again.
#[test]
fn playlist_track_groups() {
    use crate::playlist as pl;
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let (mut app, _, _, _) = ruler_app(&mut c);
    pl::run(&mut app, pl::Cmd::TrackGroup(1));
    pl::run(&mut app, pl::Cmd::TrackGroup(2));
    assert!(pl::is_group_track(&app.state.session, 0));
    assert_eq!(
        (
            pl::group_track(&app.state.session, 2),
            pl::group_track(&app.state.session, 3)
        ),
        (Some(0), None)
    );
    assert_eq!(pl::Rows::new(&app.state).top(3), 3.0 * pl::ROW_H);
    // A member collapses its group.
    pl::run(&mut app, pl::Cmd::GroupCollapse(2));
    let rows = pl::Rows::new(&app.state);
    assert!(rows.strip(1) && rows.strip(2) && !rows.strip(0) && !rows.strip(3));
    assert_eq!(rows.top(3), pl::ROW_H + 2.0 * pl::STRIP_H);
    frame(&mut app, &mut c, None);
    let g = pl::PGeom::new(&app.state, app.pl_grid().unwrap());
    assert_eq!(
        g.track_at(g.y_of(3) + 1.0),
        3,
        "rows below the strips map back to their tracks"
    );
    let arrow = hit_rect(&app, &Action::PlGroupArrow(0));
    click(&mut app, &mut c, arrow);
    assert!(
        !pl::Rows::new(&app.state).strip(1),
        "the arrow expands the group"
    );
    // Undo brings the collapse back.
    app.key(&crate::keys::Key::Character("z".into()), true, false);
    assert!(pl::Rows::new(&app.state).strip(1));
}

#[test]
fn playlist_track_transparency_menu_is_undoable() {
    use crate::playlist as pl;
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let (mut app, _, _, _) = ruler_app(&mut c);
    pl::arr_mut(&mut app.state.session);
    let menu = pl::track_menu(&app.state, 2, 500.0, 200.0);
    let transparency = menu
        .items
        .iter()
        .find(|item| item.label == "Transparency")
        .expect("transparency menu");
    assert_eq!(
        transparency
            .children
            .iter()
            .map(|item| item.label.as_ref())
            .collect::<Vec<_>>(),
        ["Solid", "75%", "50%", "25%", "Transparent"]
    );
    assert_eq!(transparency.children[0].mark, pl::Mark::Radio(true));
    pl::run(&mut app, pl::Cmd::TrackOpacity(2, 50));
    assert_eq!(
        app.state.session.project.arrangement().unwrap().tracks[2].opacity,
        50
    );
    crate::history_ui::undo(&mut app.state).unwrap();
    assert_eq!(
        app.state.session.project.arrangement().unwrap().tracks[2].opacity,
        100
    );
    crate::history_ui::redo(&mut app.state).unwrap();
    assert_eq!(
        app.state.session.project.arrangement().unwrap().tracks[2].opacity,
        50
    );
}

/// Alt+click on a grouped track's LED mutes its whole group, Alt+right-click solos it; again undoes each.
#[test]
fn playlist_alt_led_takes_the_group() {
    use crate::playlist as pl;
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let (mut app, _, _, _) = ruler_app(&mut c);
    pl::run(&mut app, pl::Cmd::TrackGroup(1));
    pl::run(&mut app, pl::Cmd::TrackGroup(2));
    frame(&mut app, &mut c, None);
    let on = |app: &App| {
        (0..5)
            .map(|t| pl::track_on(&app.state.session, t))
            .collect::<Vec<_>>()
    };
    let led = hit_rect(&app, &Action::PlLed(1));
    app.alt = true;
    click(&mut app, &mut c, led);
    assert_eq!(
        on(&app),
        [false, false, false, true, true],
        "the group track and its members"
    );
    click(&mut app, &mut c, led);
    assert_eq!(on(&app), [true; 5]);
    app.mouse_move(led.cx(), led.cy());
    app.mouse_down_right();
    app.mouse_up_from(None);
    assert_eq!(
        on(&app),
        [true, true, true, false, false],
        "solo: the group alone"
    );
    app.mouse_down_right();
    app.mouse_up_from(None);
    assert_eq!(on(&app), [true; 5]);
    // A track in no group: Alt changes nothing.
    let led = hit_rect(&app, &Action::PlLed(4));
    click(&mut app, &mut c, led);
    assert_eq!(on(&app), [true, true, true, true, false]);
    app.alt = false;
}

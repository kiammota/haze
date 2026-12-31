// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

/// A sample Tesla sends becomes an audio clip at the song position on the first track free there, or the
/// selected sampler channel's sample (spec: plugins/tesla/README.md "Version 1").
#[test]
fn a_sent_sample_lands_on_the_playlist_or_the_channel() {
    let path = std::env::temp_dir().join(format!("haze-sent-{}.wav", std::process::id()));
    let s = haze_wave::sample::Sample::from_channels(
        44100,
        vec![vec![0.5; 44100]],
        haze_wave::sample::Format::Int16,
    );
    std::fs::write(&path, haze_wave::wav::write(&s, haze_wave::wav::Depth::Own)).unwrap();
    let p = path.to_string_lossy().into_owned();
    let mut a = App::new(None);
    a.state.session.project = crate::locked::Locked::new(test_project());
    a.state.session.song_pos = 384;
    let before = a.state.session.project.channels.len();
    a.sample_from_plugin(p.clone(), hostlink::AudioTo::Playlist);
    assert_eq!(a.state.session.project.channels.len(), before + 1);
    let clips = crate::edit::playlist::clips(&a.state.session);
    let i = *a
        .state
        .playlist
        .sel
        .first()
        .expect("the new clip, selected");
    let clip = clips[i];
    assert_eq!(clip.position, 384);
    assert!(clip.end() > clip.position + 100, "a second long");
    let overlaps = |c: &model::Clip| {
        c.track == clip.track && c.position < clip.end() && c.end() > clip.position
    };
    assert_eq!(
        clips.iter().filter(|c| overlaps(c)).count(),
        1,
        "alone on its track"
    );
    // To the selected channel: a sampler takes it.
    let row = a
        .state
        .session
        .project
        .channels
        .iter()
        .position(|c| c.kind.is_sampler())
        .unwrap();
    a.state.selected_channel = row;
    a.sample_from_plugin(p.clone(), hostlink::AudioTo::Channel);
    assert!(
        a.state.session.project.channels[row]
            .sample_path
            .as_deref()
            .is_some_and(|s| s.ends_with(".wav"))
    );
    let _ = std::fs::remove_file(&path);
}

// spec: ui/settings-choices.md "Miscellaneous: seven more checks, Default template and Startup project"
/// Settings > General â–¸ Miscellaneous: "Alternate meter scale" (off by default) and "Create automation clips at
/// the playback position" (on) switch with a click. The alternate scale is live on the mixer: the "C" column's
/// read-out at the height where the default scale has âˆ’45 dB reads âˆ’30 dB.
#[test]
fn misc_settings_meter_scale_and_automation_clips() {
    use crate::mixer::MHit;
    use crate::prefs::{self, ALTERNATE_METER_SCALE as ALT, AUTOMATION_AT_PLAYBACK_POSITION as AT_POS};
    use crate::views::settings::{SAct, GENERAL};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    assert_eq!(
        (prefs::check(&ALT), prefs::check(&AT_POS)),
        (false, true),
        "the defaults"
    );
    let mut app = App::new(None);
    app.open_settings(GENERAL);
    let above = [
        "Display",
        "Language",
        "Input",
        "Undo history",
        "Hints and warnings",
        "System",
        "Updates",
    ];
    app.state.settings.folded.extend(above);
    frame(&mut app, &mut c, None);
    for (check, said) in [
        (&ALT, "Alternate meter scale: on"),
        (
            &AT_POS,
            "Create automation clips at the playback position: off",
        ),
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
    assert_eq!((prefs::check(&ALT), prefs::check(&AT_POS)), (true, false));
    // The mixer's level scale reads levels through the alternate scale while it is on.
    app.state.settings.open = false;
    app.state.z = vec![Win::Mixer];
    let floor = app.state.mixer.meter_cfg.v[crate::meters::k::FLOOR_DB];
    let read = |app: &mut App, c: &mut Canvas| -> f32 {
        frame(app, c, None);
        let r = hit_rect(app, &Action::Mix(MHit::Scale));
        let scale = views::mixer::level_scale(r);
        app.mouse_move(
            r.cx(),
            scale.bottom() - crate::meters::frac(-45.0, floor, false) * scale.h,
        );
        frame(app, c, None);
        let h = app
            .hits
            .iter()
            .rev()
            .find(|h| h.action == Action::Mix(MHit::Scale))
            .map(|h| h.hint.to_string())
            .unwrap();
        h.split_whitespace()
            .nth(1)
            .and_then(|v| v.trim_end_matches("dB").parse().ok())
            .unwrap_or_else(|| panic!("{h}"))
    };
    assert!((read(&mut app, &mut c) + 30.0).abs() < 0.05, "alternate");
    prefs::set_check(&ALT, false);
    assert!((read(&mut app, &mut c) + 45.0).abs() < 0.05, "default");
}

// spec: ui/settings-choices.md "Miscellaneous: seven more checks, Default template and Startup project"
/// "Create automation clips at the playback position", the measured run on an empty playlist: on at bar 5 the clip
/// covers bars 5â€“6 (the song is empty: the pattern's length, 1 bar); off, bars 1â€“6 on the next track; on at bar
/// 2, bars 2â€“6 on the track after that. A muted clip does not count for the song's end; a time selection sets
/// the clip either way.
#[test]
fn automation_clips_start_at_the_playback_position() {
    use crate::playlist as pl;
    use crate::prefs::{self, AUTOMATION_AT_PLAYBACK_POSITION as AT_POS};
    let mut app = App::new(None);
    let s = &mut app.state;
    pl::arr_mut(&mut s.session).clips.clear();
    let current = s.pattern();
    if let Some(p) = s
        .session
        .project
        .project_mut_for_test()
        .patterns
        .iter_mut()
        .find(|p| p.number == current)
    {
        (p.notes, p.length) = (Vec::new(), None);
    }
    let bar = s.session.project.bar_ticks();
    // The clip just made (the playlist keeps clips in position order): the selected one.
    let last = |s: &State| {
        s.playlist
            .sel
            .first()
            .and_then(|&i| pl::clips(&s.session).get(i))
            .map(|c| (c.position / bar, c.end() / bar, c.track))
            .unwrap()
    };
    s.session.song_pos = 4 * bar;
    pl::create_automation(s, 0, "Auto", 0.5);
    assert_eq!(last(s), (4, 5, 0), "on, at bar 5");
    prefs::set_check(&AT_POS, false);
    pl::create_automation(s, 0, "Auto", 0.5);
    assert_eq!(last(s), (0, 5, 1), "off: from bar 1 to the song's end");
    prefs::set_check(&AT_POS, true);
    s.session.song_pos = bar;
    pl::create_automation(s, 0, "Auto", 0.5);
    assert_eq!(last(s), (1, 5, 2), "on, at bar 2");
    // A muted clip ending at bar 11 does not count; from bar 7 the song has ended: one pattern length.
    pl::arr_mut(&mut s.session).clips.push(model::Clip {
        muted: true,
        ..model::Clip::new(0, 10 * bar, 6, model::ClipSource::Pattern(1))
    });
    s.session.song_pos = 6 * bar;
    pl::create_automation(s, 0, "Auto", 0.5);
    assert_eq!(last(s), (6, 7, 7));
    // A time selection sets the clip, whatever the check.
    for on in [true, false] {
        prefs::set_check(&AT_POS, on);
        s.playlist.range = Some((bar, 3 * bar));
        pl::create_automation(s, 0, "Auto", 0.5);
        assert_eq!(last(s).0..last(s).1, 1..3, "time selection, check {on}");
    }
}

/// Scrolling the playlist moves the pixels drawn for it and paints only what scrolled in (`App::playlist_scrolled`).
/// Every step equals a full repaint, at 100 % and 150 %: with notes, an audio clip (fades, a waveform changing
/// every column), an automation clip, markers, a time selection, a track group, a zoom off the pixel grid, song
/// playback, windows over the playlist, drags, a popup (no move: the window repaints) and random steps.
#[test]
fn playlist_scroll_moves_pixels() {
    let wav = std::env::temp_dir().join(format!("os-scroll-move-{}.wav", std::process::id()));
    let audio: Vec<f32> = (0..480_000)
        .map(|i| {
            let t = (i / 2) as f32 / 48000.0;
            (t * 2.0).sin() * (t * 900.0 * (1.0 + t)).sin()
        })
        .collect();
    engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 48000, &audio)
        .unwrap();
    for scale in [1.0, 1.5] {
        scroll_moves_at(&wav, scale);
    }
    let _ = std::fs::remove_file(&wav);
}

/// When the palette's list rearranges, what stays slides to its place, what is new fades in and what went fades out
/// in 160 ms; rows take clicks at their places from the first frame; a scroll doesn't set them off (spec:
/// ui/animations.md Â§4.3).
#[test]
fn the_palettes_rows_go_to_a_new_arrangement() {
    use crate::anim::Level;
    use crate::plugin_db as db;
    use crate::plugin_menu::Target;
    use crate::plugin_palette::{Kind, PalAct};
    let size = (1280, 800);
    let (mut c, mut whole, mut want) = (
        Canvas::new(size.0, size.1, 1.0).expect("create test canvas"),
        Canvas::new(size.0, size.1, 1.0).expect("create test canvas"),
        Canvas::new(size.0, size.1, 1.0).expect("create test canvas"),
    );
    let mut app = App::new(None);
    for name in ["Alpha Synth", "Beta Synth"] {
        app.state
            .session
            .plugins
            .available
            .push(db::fake(name, host::Kind::Instrument));
    }
    for name in ["Gamma Delay", "Delta Reverb"] {
        app.state
            .session
            .plugins
            .effects
            .push(db::fake(name, host::Kind::Effect));
    }
    app.state.plugdb.rebuild(&app.state.session.plugins);
    app.mouse_move(5.0, 790.0);
    frame(&mut app, &mut c, None);
    crate::anim::set_clock(true);
    crate::anim::set_level(Level::Polished);
    app.open_plugin_palette(Target::All, (300.0, 100.0), None);
    let d = app.take_damage();
    frame_damage(&mut app, &mut c, d);
    fn settle(app: &mut App, c: &mut Canvas, whole: &mut Canvas, what: &str) -> usize {
        let mut frames = 0;
        while app.state.motion.borrow().moving() {
            crate::anim::advance(16);
            app.tick();
            let d = app.take_damage();
            frame_damage(app, c, d);
            frame(app, whole, None);
            assert_same(c, whole, what);
            frames += 1;
            assert!(frames < 60, "{what} ends");
        }
        frames
    }
    settle(&mut app, &mut c, &mut whole, "opening");
    assert!(
        !app.state.motion.borrow().list_moving(),
        "opening isn't a new arrangement"
    );
    let pos = |app: &App, effect: bool| {
        let rows = crate::plugin_palette::rows(&app.state);
        rows.iter()
            .position(|r| matches!(r, crate::plugin_palette::Row::Plugin { effect: e, .. } if *e == effect))
            .expect("a row")
    };
    // Effects only: an effect row moves up from where it is, and takes clicks at its new place at once.
    let was = hit_rect(&app, &Action::Palette(PalAct::Row(pos(&app, true))));
    app.palette_act(PalAct::Kind(Kind::Effects));
    app.invalidate();
    let d = app.take_damage();
    frame_damage(&mut app, &mut c, d);
    assert!(app.state.motion.borrow().list_moving(), "it goes");
    let now = hit_rect(&app, &Action::Palette(PalAct::Row(pos(&app, true))));
    assert!(
        now.y < was.y,
        "the effect's new place is higher: {} from {}",
        now.y,
        was.y
    );
    let frames = settle(&mut app, &mut c, &mut whole, "the rows on their way");
    assert!((9..=11).contains(&frames), "about 160 ms: {frames} frames");
    assert!(!app.state.motion.borrow().list_moving(), "and arrives");
    let t = crate::anim::now();
    crate::anim::set_clock(false);
    frame(&mut app, &mut want, None);
    assert_same(&c, &want, "there, it is the settled list");
    crate::anim::set_clock_at(t);
    // At Off it is there at once.
    crate::anim::set_level(Level::Off);
    app.palette_act(PalAct::Kind(Kind::All));
    app.invalidate();
    let d = app.take_damage();
    frame_damage(&mut app, &mut c, d);
    assert!(!app.state.motion.borrow().list_moving(), "at once at Off");
    crate::anim::set_level(Level::Polished);
    crate::anim::set_clock(false);
}

/// Audio-clip channels (dropped audio, FL's audio clips) are hosted and opened by Haze Sampler, never the info
/// window (spec: plugins/lemon-sampler.md Â§7).
#[test]
fn audio_clip_channels_use_haze_sampler() {
    let mut app = App::new(None);
    app.state.session.plugins = crate::plugins::Plugins::default();
    app.state.session.plugins.available = crate::plugins::builtin();
    let wav =
        std::env::temp_dir().join(format!("app-audio-clip-channel-{}.wav", std::process::id()));
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &[0.5; 9600],
    )
    .unwrap();
    let path = wav.to_string_lossy().into_owned();
    crate::playlist::add_audio_clip(&mut app.state, &path, 0, 0).expect("audio clip added");
    let row = app.state.session.project.channels.len() - 1;
    assert_eq!(
        app.state.session.project.channels[row].kind,
        ChannelKind::AudioClip
    );
    app.plugin_tick();
    assert!(
        app.state.session.hosted_rows.contains(&row),
        "Haze Sampler hosts the audio clip channel"
    );
    assert_eq!(
        app.state.session.plugins.sampler_path(row).as_deref(),
        Some(path.as_str())
    );
    app.toggle_channel_window(row);
    assert!(!app.state.shown(Win::Plugin), "no information window");
    assert_eq!(
        app.state.session.pending_open,
        Some(row),
        "Haze Sampler's window opens"
    );
}

/// An M4A (AAC or ALAC) dropped on the playlist becomes an audio clip there, as a WAV does.
#[test]
fn dropped_m4a_becomes_an_audio_clip() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.z = vec![Win::Playlist];
    frame(&mut app, &mut c, None);
    let g = app.pl_grid.expect("playlist shown");
    let data =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../audio/engine/tests/data");
    for name in ["sine_aac_itunes.m4a", "sine_alac.m4a"] {
        let channels = app.state.session.project.channels.len();
        app.mouse_move(g.x + 40.0, g.y + 10.0);
        app.drop_file(data.join(name));
        let message = app.state.message.clone().unwrap_or_default();
        assert!(message.starts_with("Added audio clip"), "{name}: {message}");
        assert_eq!(
            app.state.session.project.channels.len(),
            channels + 1,
            "{name}"
        );
        let ch = app.state.session.project.channels.last().unwrap();
        assert_eq!(ch.kind, ChannelKind::AudioClip, "{name}");
        assert_eq!(
            ch.sample_path.as_deref().map(|p| p.ends_with(name)),
            Some(true),
            "{name}"
        );
    }
}

/// The external file-drop ghost and the committed clip use the same snapped Playlist destination.
#[test]
fn external_audio_drag_preview_matches_the_committed_clip_position() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.z = vec![Win::Playlist];
    frame(&mut app, &mut c, None);
    let grid = app.pl_grid.expect("Playlist grid");
    let path = std::env::temp_dir().join(format!(
        "haze-external-drop-preview-{}.wav",
        std::process::id()
    ));
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&path).unwrap(),
        48000,
        &[0.25; 9600],
    )
    .unwrap();

    let (x, y) = (grid.x + 83.0, grid.y + app.state.playlist.row_h * 2.25);
    app.hover_file(path.clone());
    app.external_drop_move(x, y);
    let preview = app
        .external_drop_preview
        .clone()
        .expect("audio drag should show a Playlist ghost");
    let geom = crate::playlist::PGeom::new(&app.state, grid);
    assert_eq!(preview.track, geom.track_at(y));
    assert_eq!(
        preview.tick,
        crate::playlist::snap_place(&app.state, &geom, geom.tick_at(x), app.alt)
    );

    app.drop_file(path.clone());
    let clip = crate::playlist::clips(&app.state.session)
        .last()
        .expect("drop should create an audio clip");
    assert_eq!(clip.track, preview.track);
    assert_eq!(clip.position, preview.tick);
    assert!(
        app.external_drop_preview.is_none(),
        "the ghost must disappear on release"
    );
    let _ = std::fs::remove_file(path);
}

/// A compositor `text/uri-list` payload decodes to paths, then traverses the same batch import entry point used by
/// Wayland, X11, and Windows drops and creates playable Audio Clips with cached waveforms.
#[cfg(target_os = "linux")]
#[test]
fn wayland_uri_payload_reaches_playlist_audio_clip_import() {
    let mut canvas = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.z = vec![Win::Playlist];
    frame(&mut app, &mut canvas, None);
    let grid = app.pl_grid.expect("Playlist grid");

    let paths = [
        std::env::temp_dir().join(format!("haze-dnd-{}-café take.wav", std::process::id())),
        std::env::temp_dir().join(format!("haze-dnd-{}-音 second.wav", std::process::id())),
    ];
    for path in &paths {
        engine::wav::write_f32_stereo(
            &mut std::fs::File::create(path).unwrap(),
            48000,
            &[0.25; 9600],
        )
        .unwrap();
    }
    let payload = paths
        .iter()
        .map(|path| {
            let path = path.to_str().expect("test paths are UTF-8");
            let mut uri = String::from("file://");
            for byte in path.bytes() {
                if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
                    uri.push(char::from(byte));
                } else {
                    uri.push_str(&format!("%{byte:02X}"));
                }
            }
            uri
        })
        .collect::<Vec<_>>()
        .join("\r\n");
    let decoded = shell::file_transfer::decode_uri_list(payload.as_bytes())
        .expect("Wayland URI-list payload");
    assert_eq!(decoded, paths);

    let (x, y) = (grid.x + 83.0, grid.y + app.state.playlist.row_h * 2.25);
    let geom = crate::playlist::PGeom::new(&app.state, grid);
    let first_track = geom.track_at(y);
    let first_tick = crate::playlist::snap_place(&app.state, &geom, geom.tick_at(x), app.alt);
    app.hover_file(decoded[0].clone());
    app.external_drop_move(x, y);
    assert!(
        app.external_drop_preview.is_some(),
        "audio payload shows the Playlist placement preview"
    );
    let preview_sample = crate::file_drop::validate_audio(&paths[0]).unwrap();
    let preview_wave = crate::file_drop::waveform_shared(&preview_sample);
    app.complete_audio_preview(crate::file_drop::PreviewReady {
        path: paths[0].clone(),
        generation: app.external_preview_generation,
        result: Ok((preview_sample, preview_wave)),
    });
    let preview = app
        .external_drop_preview
        .as_ref()
        .expect("decoded Audio Clip preview");
    assert!(
        preview.len_ticks.is_some(),
        "the preview uses the decoded file duration"
    );
    assert!(
        preview
            .wave
            .as_ref()
            .is_some_and(|wave| !wave.peaks.is_empty()),
        "the preview includes waveform peaks"
    );
    frame(&mut app, &mut canvas, None);
    app.drop_files_at(decoded, Some((x, y)));

    let clips = crate::playlist::clips(&app.state.session);
    assert_eq!(
        clips.len(),
        2,
        "every URI in the compositor payload imports"
    );
    assert_eq!(clips[0].track, first_track);
    assert_eq!(
        clips[1].track,
        first_track + 1,
        "multiple files fan out onto adjacent Playlist tracks"
    );
    assert_eq!(clips[0].position, first_tick);
    assert_eq!(clips[1].position, first_tick);
    for (clip, path) in clips.iter().zip(&paths) {
        let channel = app
            .state
            .session
            .project
            .channels
            .iter()
            .find(|channel| channel.sample_path.as_deref() == path.to_str())
            .expect("the imported sample channel");
        assert_eq!(clip.source, model::ClipSource::Channel(channel.index));
        assert!(
            clip.end() > clip.position,
            "the decoded sample has a playable duration"
        );
        assert!(
            app.state
                .session
                .samples
                .waves
                .borrow()
                .get(&path.to_string_lossy().into_owned())
                .is_some_and(Option::is_some)
        );
    }
    assert!(
        app.external_drop_preview.is_none(),
        "release clears drag feedback"
    );
    for path in paths {
        let _ = std::fs::remove_file(path);
    }
}

/// A minute-long audio clip whose file has a `smpl` loop (as FL's exports write), exported as the whole song: the
/// clip plays the file through once, frame for frame to its end, without jumping back at the loop's end (FL's
/// clip channels never use loop points: sampler flags 258, spec: audio/audio-clips.md). Also for a clip channel
/// without sampler flags (made before they were set).
#[test]
fn a_long_audio_clip_exports_once() {
    use std::time::Duration;
    let mut a = App::new(None);
    a.state.session.plugins = crate::plugins::Plugins::default();
    a.state.session.plugins.available = crate::plugins::builtin();
    a.state.session.plugins.set_rate(48000);
    let n = 60 * 48000;
    let level = |f: usize| 0.1 + 0.8 * f as f32 / n as f32;
    let wav = std::env::temp_dir().join(format!("app-long-clip-{}.wav", std::process::id()));
    let src: Vec<f32> = (0..n).flat_map(|f| [level(f), level(f)]).collect();
    let mut bytes = Vec::new();
    engine::wav::write_f32_stereo(&mut bytes, 48000, &src).unwrap();
    // A `smpl` chunk with one loop over the first 50 seconds.
    let words: [u32; 15] = [0, 0, 20833, 60, 0, 0, 0, 1, 0, 0, 0, 0, 50 * 48000, 0, 0];
    bytes.extend_from_slice(b"smpl");
    bytes.extend_from_slice(&60u32.to_le_bytes());
    bytes.extend(words.iter().flat_map(|w| w.to_le_bytes()));
    let riff = (bytes.len() - 8) as u32;
    bytes[4..8].copy_from_slice(&riff.to_le_bytes());
    std::fs::write(&wav, &bytes).unwrap();
    crate::playlist::add_audio_clip(&mut a.state, &wav.to_string_lossy(), 0, 0)
        .expect("audio clip added");
    let ch = a
        .state
        .session
        .project
        .project_mut_for_test()
        .channels
        .last_mut()
        .unwrap();
    assert_eq!(
        ch.sound.sampler_flags,
        Some(model::ChannelSound::AUDIO_CLIP_FLAGS),
        "FL's clip channel flags"
    );
    ch.sound.sampler_flags = None;
    a.plugin_tick();
    a.state
        .session
        .transport
        .set_instruments(a.state.session.plugins.instruments());
    let p = crate::rack::play_project(&a.state);
    let out = std::env::temp_dir().join(format!("app-long-clip-{}-export.wav", std::process::id()));
    a.state.session.plugins.set_offline(true);
    a.state
        .session
        .transport
        .export(&p, PlayMode::Song, 48000, crate::export::Job::wav(&out));
    let t0 = std::time::Instant::now();
    loop {
        match a.state.session.transport.export_status() {
            crate::transport::Export::Done(r) => break assert!(r.is_ok(), "{r:?}"),
            _ if t0.elapsed() > Duration::from_secs(120) => panic!("export did not finish"),
            _ => std::thread::sleep(Duration::from_millis(10)),
        }
    }
    let bytes = std::fs::read(&out).expect("file written");
    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&wav);
    let left: Vec<f32> = bytes[44..]
        .as_chunks::<8>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect();
    // Every quarter second: the sample's level while it plays, silence after it.
    let wrong: Vec<(f32, f32, f32)> = (0..left.len())
        .step_by(12000)
        .filter_map(|f| {
            let want = if f < n - 100 {
                level(f)
            } else if f > n + 100 {
                0.0
            } else {
                return None;
            };
            ((left[f] - want).abs() > 0.01).then_some((f as f32 / 48000.0, left[f], want))
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "{} of {} frames: {:?}",
        wrong.len(),
        left.len(),
        &wrong[..wrong.len().min(8)]
    );
}

/// One sample on one playlist track twice, the copy starting half way through the first, with Project â–¸ Automatic
/// crossfades on, exported as FILE â–¸ Export audio does it (one audio clip channel, played by Haze Sampler): the
/// level stays flat through the overlap and the second clip plays to its own end (spec: audio/audio-clips.md
/// "Automatic crossfades").
#[test]
fn overlapping_clips_of_one_sample_export_flat() {
    use std::time::Duration;
    let mut a = App::new(None);
    a.state.session.plugins = crate::plugins::Plugins::default();
    a.state.session.plugins.available = crate::plugins::builtin();
    a.state.session.plugins.set_rate(48000);
    let wav = std::env::temp_dir().join(format!("app-crossfade-{}.wav", std::process::id()));
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &vec![0.25; 2 * 96000],
    )
    .unwrap();
    crate::playlist::add_audio_clip(&mut a.state, &wav.to_string_lossy(), 0, 0)
        .expect("audio clip added");
    let row = a.state.session.project.channels.len() - 1;
    a.plugin_tick();
    assert!(
        a.state.session.hosted_rows.contains(&row),
        "Haze Sampler hosts the audio clip channel"
    );
    a.state
        .session
        .transport
        .set_instruments(a.state.session.plugins.instruments());
    let first = *crate::edit::playlist::arr_mut(&mut a.state.session)
        .clips
        .last()
        .unwrap();
    let second = model::Clip {
        position: first.position + first.length / 2,
        ..first
    };
    crate::edit::playlist::arr_mut(&mut a.state.session)
        .clips
        .push(second);
    // On (a new project takes the switch from the preferences); the next tick sets the crossfades from the overlap.
    if !model::crossfade::on(&a.state.session.project) {
        a.toggle_auto_crossfades();
    }
    let tempo = a.state.tempo();
    assert!(
        model::crossfade::derive(a.state.session.project.project_mut_for_test(), tempo),
        "the overlap makes a crossfade"
    );
    let p = crate::rack::play_project(&a.state);
    let out = std::env::temp_dir().join(format!("app-crossfade-{}-export.wav", std::process::id()));
    a.state.session.plugins.set_offline(true);
    a.state
        .session
        .transport
        .export(&p, PlayMode::Song, 48000, crate::export::Job::wav(&out));
    let t0 = std::time::Instant::now();
    loop {
        match a.state.session.transport.export_status() {
            crate::transport::Export::Done(r) => break assert!(r.is_ok(), "{r:?}"),
            _ if t0.elapsed() > Duration::from_secs(60) => panic!("export did not finish"),
            _ => std::thread::sleep(Duration::from_millis(10)),
        }
    }
    let bytes = std::fs::read(&out).expect("file written");
    let _ = std::fs::remove_file(&out);
    let _ = std::fs::remove_file(&wav);
    let left: Vec<f32> = bytes[44..]
        .as_chunks::<8>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .collect();
    let at =
        |t: u32| engine::Clock::frame_of_tick(48000, p.ppq, a.state.tempo(), u64::from(t)) as usize;
    let level = left[at(first.length / 4)];
    assert!(level > 0.1, "the first clip sounds: {level}");
    // From the first clip's start to the second's end.
    let end = at(second.position + second.length);
    let (worst, f) = (0..end)
        .map(|f| ((left[f] - level).abs(), f))
        .fold((0.0f32, 0), |m, x| if x.0 > m.0 { x } else { m });
    assert!(
        worst < 1e-3 * level,
        "flat: off by {worst} at frame {f} of {end} (level {level})"
    );
}

/// With Snap PR notes to scale on, a note drawn on a row out of the scale lands on the scale (spec:
/// ui/piano-scale-snap.md Â§2).
#[test]
fn snap_to_scale_puts_drawn_notes_on_the_scale() {
    let (mut app, mut c) = piano_with_note(100);
    piano::pattern_mut(&mut app.state.session).notes.clear();
    crate::edit::notes::put_scale_highlight(
        &mut app.state.session,
        model::ScaleHighlight { mode: 0, root: 0 },
    );
    app.act(Action::PianoScaleSnap);
    assert!(app.state.piano.scale_snap.notes);
    frame(&mut app, &mut c, None);
    let g = app.piano_geom().unwrap();
    let row = |hi: bool| {
        (0..800)
            .map(|d| 300.0 + d as f32 / 2.0)
            .find(|&y| {
                g.key_at(y).rem_euclid(12) == 1
                    && if hi {
                        g.key_frac(y) > 0.8
                    } else {
                        g.key_frac(y) < 0.2
                    }
            })
            .unwrap()
    };
    for (x, y, d) in [(500.0, row(true), 1), (800.0, row(false), -1)] {
        let key = g.key_at(y);
        app.mouse_move(x, y);
        app.mouse_down();
        app.mouse_up();
        let n = *piano::notes(&app.state.session).last().unwrap();
        assert_eq!(
            i32::from(n.key),
            key + d,
            "the top of a C# row gives D, its bottom C"
        );
    }
    // Without the grid's highlights (Alt+B) the scale still snaps.
    app.state.piano.highlights = false;
    let y = row(true);
    app.mouse_move(1100.0, y);
    app.mouse_down();
    app.mouse_up();
    assert_eq!(
        i32::from(piano::notes(&app.state.session).last().unwrap().key),
        g.key_at(y) + 1
    );
}

/// SONG mode: a click in the piano roll's ruler moves the song position to where that tick of the pattern plays
/// (the clip under the current position first, else the next, else the first); the piano roll's playhead maps
/// the song position back into the pattern while a clip of it plays. A tick no clip shows keeps the old
/// behaviour (the play-start marker).
#[test]
fn piano_ruler_in_song_mode_seeks_the_song() {
    use crate::playlist as pl;
    use model::{Clip, ClipSource};
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.set_pattern(1);
    app.state.set_song_mode(true);
    // Pattern 1 at bar 2 (window 0..384) and at bar 5 showing its second half only (window 192..384).
    let mut cut = Clip::new(4 * 384, 192, 0, ClipSource::Pattern(1));
    cut.window = Some((192.0, 384.0));
    let mut whole = Clip::new(384, 384, 0, ClipSource::Pattern(1));
    whole.window = Some((0.0, 384.0));
    pl::arr_mut(&mut app.state.session).clips = vec![whole, cut];
    assert_eq!(
        piano::song_tick_of(&app.state.session, 96, 0),
        Some(480),
        "before both clips: the first that shows it"
    );
    assert_eq!(
        piano::song_tick_of(&app.state.session, 96, 1000),
        Some(480),
        "only the first clip shows tick 96"
    );
    assert_eq!(
        piano::song_tick_of(&app.state.session, 240, 1600),
        Some(1584),
        "the clip under the position"
    );
    assert_eq!(
        piano::song_tick_of(&app.state.session, 240, 800),
        Some(1584),
        "the next clip after the position"
    );
    assert_eq!(
        piano::pattern_tick_in_song(&app.state.session, 1584.0),
        Some(240.0)
    );
    assert_eq!(
        piano::pattern_tick_in_song(&app.state.session, 1000.0),
        None,
        "between the clips"
    );
    // Stopped: the press moves the song position.
    assert!(app.piano_song_seek(96, true));
    assert_eq!(app.state.session.song_pos, 480);
    // A tick no clip shows: nothing moves.
    pl::arr_mut(&mut app.state.session).clips.truncate(1);
    assert!(!app.piano_song_seek(500, true));
    assert_eq!(app.state.session.song_pos, 480);
}

/// Shortening a pattern clip that plays its whole pattern cuts it: it gets a window and plays only that.
#[test]
fn a_resized_pattern_clip_plays_only_its_window() {
    use crate::playlist as pl;
    use model::{Clip, ClipSource};
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    pl::arr_mut(&mut app.state.session).clips = vec![Clip::new(0, 384, 0, ClipSource::Pattern(1))];
    let i = 0;
    let orig = pl::clips(&app.state.session)[i];
    assert_eq!(
        orig.window, None,
        "a new pattern clip plays its whole pattern"
    );
    pl::resize_right(&mut app.state.session, i, &orig, 48);
    let c = pl::clips(&app.state.session)[i];
    assert_eq!((c.length, c.window), (48, Some((0.0, 48.0))));
}

/// Create automation clip on an effect slot's mix knob, a stereo separation knob, a send knob and the master pitch
/// knob (issue #383; spec flp/events/automation.md "Targets", measured 2026-11-21): the right-click menu offers it, and
/// the clip is named as the original names it, on the control's target, at the control's level.
#[test]
fn mixer_knobs_and_master_pitch_create_automation_clips() {
    use crate::knobs::KnobId;
    use crate::playlist::{self as pl, Cmd};
    use model::target;
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let mut app = App::new(None);
    app.state.session.project = crate::locked::Locked::new(test_project());
    app.state.session.project.project_mut_for_test().mixer[3].name = Some("Delay".into());
    app.state.session.project.project_mut_for_test().mixer[3].slots[0] = Some(model::SlotPlugin {
        id: model::Id::NONE,
        name: "Test Delay".into(),
        state: Vec::new(),
    });
    app.state.session.project.project_mut_for_test().mixer[3].slot_mix[0] = 0.75;
    app.state.session.project.project_mut_for_test().mixer[3].stereo_separation = Some(-0.5);
    app.state.session.project.project_mut_for_test().mixer[3]
        .routes
        .push(5);
    app.state.session.project.project_mut_for_test().mixer[3].send_levels = vec![(5, 0.4)];
    app.state.session.project.project_mut_for_test().main_pitch = Some(600);
    app.state.selected_mixer = 3;
    app.state.z = vec![Win::Mixer];
    frame(&mut app, &mut c, None);
    let cases = [
        (
            KnobId::SlotMix(3, 0),
            target::slot(3, 0, target::SLOT_MIX),
            "Test Delay (Delay) - Mix level",
            0.75,
        ),
        (
            KnobId::SlotMix(3, 1),
            target::slot(3, 1, target::SLOT_MIX),
            "Slot 2 (Delay) - Mix level",
            1.0,
        ),
        (
            KnobId::MixSep(3),
            target::mixer(3, target::MIXER_SEPARATION),
            "Delay - Stereo separation",
            0.25,
        ),
        (
            KnobId::Send(3, 5),
            target::send(3, 5),
            "Delay - To Bus 5",
            0.4,
        ),
        (
            KnobId::Send(3, 0),
            target::send(3, 0),
            "Delay - To Master",
            0.8,
        ),
        (
            KnobId::MasterPitch,
            target::MAIN_PITCH,
            "Master pitch",
            0.75,
        ),
    ];
    for (k, tgt, name, v) in cases {
        let auto = app
            .automation_target(&Action::Knob(k))
            .unwrap_or_else(|| panic!("{k:?} has a target"));
        assert_eq!((auto.0, auto.1.as_str()), (tgt, name), "{k:?}");
        assert!((auto.2 - v).abs() < 1e-6, "{k:?}: {}", auto.2);
        let made = pl::create_automation(&mut app.state, tgt, &auto.1, auto.2);
        assert_eq!(
            app.state
                .session
                .project
                .channels
                .iter()
                .find(|c| c.index == made)
                .and_then(|c| c.name.as_deref()),
            Some(name)
        );
        let clip = app.state.session.project.automation(made).unwrap();
        assert_eq!(clip.target(), Some(tgt));
        assert!((clip.points[0].value - v).abs() < 1e-6);
    }
    // The main volume has no automation (its menu: Reset, Copy value, Paste value, Type in value...).
    assert!(
        app.automation_target(&Action::Knob(KnobId::MasterVol))
            .is_none()
    );
    // A right click on the slot's mix knob in the mixer offers the entry.
    frame(&mut app, &mut c, None);
    let r = hit_rect(&app, &Action::Knob(KnobId::SlotMix(3, 0)));
    app.mouse_move(r.cx(), r.cy());
    app.mouse_down_right();
    app.mouse_up();
    let menu = app.state.playlist.popup.clone().expect("knob menu");
    let item = menu
        .items
        .iter()
        .find(|i| i.label == "Create automation clip")
        .expect("Create automation clip");
    assert!(
        matches!(&item.cmd, Cmd::CreateAutomation(t, n, _) if *t == target::slot(3, 0, target::SLOT_MIX) && n == "Test Delay (Delay) - Mix level")
    );
}

/// Alt + the right button plays a clip, it doesn't delete it; the plain right button still does (#305).
#[test]
fn alt_right_on_a_clip_keeps_it() {
    let mut c = Canvas::new(1920, 1080, 1.0).unwrap();
    let (mut app, _, g, bar) = ruler_app(&mut c);
    app.state.playlist.tool = crate::playlist::PlTool::Draw;
    app.mouse_move(g.x_of(bar as f32) + 10.0, g.y_of(1) + 30.0);
    app.mouse_down();
    app.mouse_up();
    frame(&mut app, &mut c, None);
    let n = crate::edit::playlist::clips(&app.state.session).len();
    assert!(n > 0, "a clip was drawn");
    let clip = crate::edit::playlist::clips(&app.state.session)[0];
    let body = g.body(&clip);
    let (x, y) = (body.x + body.w / 2.0, body.y + body.h / 2.0);
    app.mouse_move(x, y);
    app.alt = true;
    app.mouse_down_right();
    app.mouse_up();
    app.alt = false;
    assert_eq!(
        crate::edit::playlist::clips(&app.state.session).len(),
        n,
        "Alt+right kept the clip"
    );
    frame(&mut app, &mut c, None);
    app.mouse_move(x, y);
    app.mouse_down_right();
    app.mouse_up();
    assert_eq!(
        crate::edit::playlist::clips(&app.state.session).len(),
        n - 1,
        "the plain right button deletes it"
    );
}

/// Moving the song position in the playlist ruler switches to SONG mode without starting playback; a time
/// selection (right-drag) keeps PAT (spec: ui/playlist.md Â§7, as FL does).
#[test]
fn ruler_click_switches_to_song_mode() {
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let (mut app, ruler, g, bar) = ruler_app(&mut c);
    assert!(!app.state.song_mode());
    ruler_press(
        &mut app,
        &mut c,
        g.x_of(bar as f32) + 1.0,
        g.x_of(3.0 * bar as f32),
        ruler.cy(),
        true,
    );
    assert!(app.state.playlist.range.is_some(), "a time selection");
    assert!(!app.state.song_mode(), "a time selection keeps PAT");
    // The project's initial values follow the move (spec: ui/settings-choices.md "Advanced: Initialize controls
    // automatically").
    app.state
        .session
        .project
        .project_mut_for_test()
        .init_controls = vec![model::InitControl {
        head: 0,
        target: model::target::TEMPO,
        value: 140_000,
    }];
    app.state.set_tempo(90.0);
    ruler_press(
        &mut app,
        &mut c,
        g.x_of(4.0 * bar as f32) + 1.0,
        g.x_of(4.0 * bar as f32) + 1.0,
        ruler.cy(),
        false,
    );
    assert!(
        app.state.song_mode(),
        "a click on the ruler switches to SONG"
    );
    assert_eq!(app.state.session.song_pos, 4 * bar);
    assert!(
        !app.state.session.transport.playing(),
        "and does not start playback"
    );
    assert_eq!(app.state.tempo(), 140.0, "the initial tempo");
}

/// Stretch mode (spec: ui/playlist.md Â§9b): Shift+M on, then dragging an audio clip's end to twice its length
/// doubles its channel's resample multiplier and keeps the part of the sample it shows; undo restores both; the
/// multiplier is saved with a new audio clip channel.
#[test]
fn playlist_stretch_mode() {
    use crate::playlist as pl;
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let (mut app, _, _, _) = ruler_app(&mut c);
    app.state.playlist_bar_w = 200.0;
    app.state.playlist.snap = crate::snap::EditorSnap::Grid(pl::Snap::None);
    let wav = std::env::temp_dir().join(format!("app-stretch-{}.wav", std::process::id()));
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &[0.5; 96000],
    )
    .unwrap();
    pl::add_audio_clip(&mut app.state, &wav.to_string_lossy(), 0, 0).expect("audio clip added");
    let ci = pl::clips(&app.state.session).len() - 1;
    let row = app.state.session.project.channels.len() - 1;
    let before = pl::clips(&app.state.session)[ci];
    pl::run(&mut app, pl::Cmd::StretchMode);
    assert!(app.state.playlist.stretch);
    frame(&mut app, &mut c, None);
    let g = pl::PGeom::new(&app.state, app.pl_grid().unwrap());
    let r = g.clip_rect(&before);
    let y = r.y + r.h - 6.0;
    app.mouse_move(r.right() - 1.0, y);
    app.mouse_down();
    app.mouse_move(r.right() - 1.0 + r.w, y);
    app.mouse_up();
    let after = pl::clips(&app.state.session)[ci];
    // The time becomes the whole sample's length (1 s at the project tempo) times two; the multiplier stays at 1.
    let sound = app.state.session.project.channels[row].sound;
    let want = app.state.tempo() / 60.0 * 2.0;
    let beats = sound.stretch_time().expect("a stretch time");
    assert!(
        (beats - want).abs() < 0.02 * want,
        "time {beats} beats, want {want}"
    );
    assert_eq!(
        (sound.stretch[2], sound.stretch_mode()),
        (0, 0),
        "multiplier 1, method kept"
    );
    assert!(
        (f64::from(after.length) / f64::from(before.length) - 2.0).abs() < 0.02,
        "twice as long"
    );
    assert_eq!(after.window, before.window, "the same part of the sample");
    app.key(&crate::keys::Key::Character("z".into()), true, false);
    assert_eq!(
        app.state.session.project.channels[row].sound.stretch, [0; 4],
        "undo restores the channel"
    );
    // Saved with a new project's audio clip channel.
    app.key(&crate::keys::Key::Character("y".into()), true, false);
    app.state.session.project.project_mut_for_test().channels[row]
        .sound
        .set_stretch_multiplier(2.0);
    let path = std::env::temp_dir().join(format!("app-stretch-{}.hz", std::process::id()));
    app.save_to(path.clone());
    let back = flp::project::load(&session::project_io::read(&path).unwrap().0).unwrap();
    let ch = back
        .channels
        .iter()
        .find(|c| c.kind == ChannelKind::AudioClip)
        .expect("the audio clip channel");
    assert_eq!(ch.sound.stretch, [0, 0, 10000, 0]);
    // And changed in that existing file (its event 215 patched).
    let mut app2 = App::new(None);
    app2.open_for_test(path.clone());
    let row2 = app2
        .state
        .session
        .project
        .channels
        .iter()
        .position(|c| c.kind == ChannelKind::AudioClip)
        .unwrap();
    app2.state.session.project.project_mut_for_test().channels[row2]
        .sound
        .set_stretch_multiplier(0.5);
    app2.save_to(path.clone());
    let back = flp::project::load(&session::project_io::read(&path).unwrap().0).unwrap();
    assert_eq!(
        back.channels[row2].sound.stretch,
        [0, 0, (-10000i32) as u32, 0]
    );
    let _ = (std::fs::remove_file(&path), std::fs::remove_file(&wav));
}

#[test]
fn stretching_one_shared_audio_clip_keeps_the_others_unchanged() {
    use crate::playlist as pl;

    let mut canvas = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let (mut app, _, _, _) = ruler_app(&mut canvas);
    app.state.playlist_bar_w = 200.0;
    app.state.playlist.snap = crate::snap::EditorSnap::Grid(pl::Snap::None);
    let wav = std::env::temp_dir().join(format!("haze-shared-stretch-{}.wav", std::process::id()));
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &[0.5; 96000],
    )
    .unwrap();
    let first = pl::add_audio_clip(&mut app.state, &wav.to_string_lossy(), 0, 0).unwrap();
    let original = pl::clips(&app.state.session)[first];
    let mut second = original;
    second.set_id(0);
    second.position = original.length * 3;
    pl::arr_mut(&mut app.state.session).clips.push(second);
    let second_index = pl::clips(&app.state.session).len() - 1;
    let model::ClipSource::Channel(channel) = original.source else {
        panic!("expected an audio clip");
    };
    pl::run(&mut app, pl::Cmd::StretchMode);
    frame(&mut app, &mut canvas, None);
    let geometry = pl::PGeom::new(&app.state, app.pl_grid().unwrap());
    let rect = geometry.clip_rect(&original);
    let y = rect.y + rect.h - 6.0;
    app.mouse_move(rect.right() - 1.0, y);
    app.mouse_down();
    app.mouse_move(rect.right() - 1.0 + rect.w, y);
    app.mouse_up();

    let changed = pl::clips(&app.state.session)[first];
    assert_ne!(changed.source, original.source);
    assert_eq!(
        pl::clips(&app.state.session)[second_index].source,
        original.source
    );
    assert_eq!(
        app.state
            .session
            .project
            .channels
            .iter()
            .find(|c| c.index == channel)
            .unwrap()
            .sound
            .stretch,
        [0; 4],
    );
    assert!(crate::history::undo_in(&mut app.state.session).is_some());
    assert_eq!(pl::clips(&app.state.session)[first].source, original.source);
    assert!(crate::history::redo_in(&mut app.state.session).is_some());
    assert_eq!(pl::clips(&app.state.session)[first].source, changed.source);
    assert_eq!(pl::clips(&app.state.session)[first].length, changed.length);
    let _ = std::fs::remove_file(wav);
}

// spec: ui/settings-choices.md "Display: Colorful waveforms (2026-10-16)"
/// Colorful waveforms colour a playlist audio clip's waveform at once (a 100 Hz sine: Multiband's orange-red), in
/// the same shape; back to Off, the clip is drawn exactly as before.
#[test]
fn playlist_colorful_waveforms() {
    use crate::playlist as pl;
    use crate::prefs::{set_choice, COLORFUL_WAVEFORMS};
    let mut c = Canvas::new(1920, 1080, 1.0).expect("create test canvas");
    let (mut app, _, _, _) = ruler_app(&mut c);
    app.state.playlist_bar_w = 200.0;
    let wav = std::env::temp_dir().join(format!("app-colorful-{}.wav", std::process::id()));
    let sine: Vec<f32> = (0..48000)
        .flat_map(|i| {
            let v = (2.0 * std::f32::consts::PI * 100.0 * i as f32 / 48000.0).sin() * 0.3;
            [v, v]
        })
        .collect();
    engine::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 48000, &sine).unwrap();
    let path = wav.to_string_lossy().into_owned();
    assert!(
        app.state
            .session
            .samples
            .wave(&app.state.session.settings, &path)
            .is_some(),
        "prepare the waveform"
    );
    assert!(
        app.state
            .session
            .samples
            .tones(&app.state.session.settings, &path)
            .is_some(),
        "prepare the colours"
    );
    pl::add_audio_clip(&mut app.state, &wav.to_string_lossy(), 0, 0).expect("audio clip added");
    let clip = *pl::clips(&app.state.session).last().unwrap();
    let (w, h) = (1920, 1080);
    let shot = |app: &mut App, c: &mut Canvas| {
        frame(app, c, None);
        let g = pl::PGeom::new(&app.state, app.pl_grid().unwrap());
        let body = g.body(&clip);
        let mut px = vec![0u32; w * h];
        c.copy_to_xrgb(&mut px);
        let (x0, x1) = (body.x.max(0.0) as usize, (body.right() as usize).min(w));
        let (y0, y1) = (body.y.max(0.0) as usize, (body.bottom() as usize).min(h));
        (y0..y1)
            .flat_map(|y| px[y * w + x0..y * w + x1].to_vec())
            .collect::<Vec<u32>>()
    };
    let orange = |px: &[u32]| {
        px.iter()
            .filter(|&&p| {
                let (r, g, b) = ((p >> 16) & 0xff, (p >> 8) & 0xff, p & 0xff);
                r > g + 60 && r > b + 100
            })
            .count()
    };
    let off = shot(&mut app, &mut c);
    assert!(!off.is_empty());
    set_choice(&COLORFUL_WAVEFORMS, 2);
    let multiband = shot(&mut app, &mut c);
    assert_eq!(multiband.len(), off.len());
    assert!(
        orange(&multiband) > orange(&off) + 200,
        "orange-red: {} before, {} after",
        orange(&off),
        orange(&multiband)
    );
    // The same shape: only the waveform's own pixels (a band through the middle, at this level) change colour.
    let changed = off.iter().zip(&multiband).filter(|(a, b)| a != b).count();
    assert!(
        changed > 200 && changed < off.len() / 2,
        "{changed} of {} pixels",
        off.len()
    );
    set_choice(&COLORFUL_WAVEFORMS, 1);
    let map = shot(&mut app, &mut c);
    assert_ne!(map, multiband, "Color map has colours of its own");
    set_choice(&COLORFUL_WAVEFORMS, 0);
    assert!(shot(&mut app, &mut c) == off, "Off: as before");
    let _ = std::fs::remove_file(&wav);
}

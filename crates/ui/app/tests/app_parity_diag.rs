// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! End-to-end App UI playback vs ExportForm/start_export parity diagnostic.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use app::app::App;
use model::target;
use model::{
    Arrangement, Channel, ChannelKind, Clip, ClipSource, Id, InitControl, MixerTrack, Note,
    Pattern, Project,
};
use session::export::{Options, Tail};
use session::parity_diag::{SessionSignalProbe, decode_audio_stats, format_comparison_report};

fn sim_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

#[test]
fn app_ui_play_in_vs_start_export_init_controls_parity_diag() {
    let _sim_lock = sim_lock();
    let dir = std::env::temp_dir().join(format!("haze-app-parity-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    session::device::sim::set(Some(session::device::sim::Config {
        block: 512,
        rate: 48_000,
    }));
    struct SimGuard;
    impl Drop for SimGuard {
        fn drop(&mut self) {
            session::device::sim::set(None);
        }
    }
    let _guard = SimGuard;

    let ppq = 96u16;
    let ch0 = Channel {
        id: Id(1),
        index: 0,
        kind: ChannelKind::Plugin,
        name: Some("Trio".into()),
        plugin: Some("3x Osc".into()),
        plugin_state: None,
        color: None,
        enabled: true,
        volume: 1.0,
        pan: 0.0,
        pitch_cents: 0,
        mixer_track: 1,
        sample_path: None,
        layer_children: Vec::new(),
        envelopes: Default::default(),
        rack: Default::default(),
        misc: Default::default(),
        sound: Default::default(),
        lemon_icon: None,
    };
    let mut mixer: Vec<MixerTrack> = (0..2u16).map(MixerTrack::new).collect();
    mixer[1].routes = vec![0];
    // Model has MainVolume = 12800 (100%) and Track 1 volume = 0.8 (100%),
    // while project init_controls has MainVolume = 6400 (-12 dB) and Track 1 volume = 6400 (-12 dB)!
    let pat = Pattern {
        id: Id(10),
        number: 1,
        length: Some(u32::from(ppq) * 4),
        notes: vec![Note {
            position: 0,
            length: u32::from(ppq) * 4,
            channel: 0,
            key: 60,
            velocity: 110,
            ..Note::step(0, 0)
        }],
        ..Pattern::default()
    };
    let proj = Project {
        ppq,
        tempo: Some(120.0),
        main_volume: Some(12800),
        current_pattern: Some(1),
        channels: vec![ch0],
        patterns: vec![pat],
        mixer,
        arrangements: vec![Arrangement {
            number: 1,
            clips: vec![Clip::new(0, u32::from(ppq) * 4, 0, ClipSource::Pattern(1))],
            ..Default::default()
        }],
        current_arrangement: Some(0),
        init_controls: vec![
            InitControl {
                head: 0,
                target: InitControl::MAIN_VOLUME,
                value: 6400,
            },
            InitControl {
                head: 0,
                target: target::mixer(1, target::MIXER_VOLUME),
                value: 6400,
            },
        ],
        ..Default::default()
    };

    let mut app = App::new(None);
    app.state.session.plugins = session::plugins::Plugins::builtins();
    app.state.session.plugins.set_rate(48_000);
    app.state.session.project = app::locked::Locked::new(proj);
    app.state.set_song_mode(true);
    for _ in 0..30 {
        app.plugin_tick();
        std::thread::sleep(Duration::from_millis(2));
    }

    let live_probe = Arc::new(SessionSignalProbe::new());
    let export_probe = Arc::new(SessionSignalProbe::new());
    app.state
        .session
        .transport
        .set_live_probe(Some(live_probe.clone()));
    app.state
        .session
        .transport
        .set_export_probe(Some(export_probe.clone()));

    // First export via REAL App::start_export BEFORE ever pressing Play (exact workflow when opening a project and exporting!):
    let opts = Options {
        hq: true,
        formats: [true, false, false, false],
        wav_depth: 2,
        tail: Tail::Cut,
        ..Default::default()
    };
    let job = session::export::Job {
        options: opts,
        folder: dir.clone(),
        name: "app_export".into(),
        span: Some((0, u64::from(ppq) * 4)),
        markers: Vec::new(),
        loop_frames: None,
        tempo: (120.0, 4.0),
        track_names: vec!["Master".into(), "Insert 1".into()],
        tracks: Vec::new(),
        stems: Vec::new(),
    };
    app.start_export(job, true);
    let t0 = Instant::now();
    while app.state.session.export.is_some() {
        app.export_tick();
        assert!(t0.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(5));
    }
    let out_wav = dir.join("app_export.wav");
    if let Ok((_, stats)) = decode_audio_stats(&out_wav) {
        export_probe.record_decoded_stats("app_export.wav".into(), stats);
    }

    // Bound live probe to the exact exported frame count for clean RMS comparison.
    let exp_snap = export_probe.snapshot();
    live_probe.set_max_frames(Some(exp_snap.stages.master_post_gain.frames));

    // Now start real UI playback via App::start_playback (play_in):
    app.state.session.song_pos = 0;
    app.start_playback();
    let p0 = Instant::now();
    while p0.elapsed() < Duration::from_secs(6) {
        if app.state.session.transport.tick() >= f64::from(ppq) * 4.0
            && live_probe.engine.snapshot().engine_delivered.frames
                >= exp_snap.stages.master_post_gain.frames
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(20));
    app.state.session.transport.stop();
    let live_snap = live_probe.snapshot();

    let report = format_comparison_report(
        "App UI play_in vs start_export (init_controls)",
        &live_snap,
        &exp_snap,
    );
    println!("\n{report}");
    let lp = &live_snap.stages.engine_delivered;
    let ep = &exp_snap.stages.master_post_gain;
    let (dp, dr, _) = lp.delta_db(ep);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        dp.abs() < 0.25 && dr.abs() < 0.25,
        "App UI start_export diverged from start_playback! dPeak={dp:+.2} dB dRMS={dr:+.2} dB\n{report}"
    );
}

#[test]
fn app_ui_pattern_mode_and_mixer_clip_meters_parity_diag() {
    let _sim_lock = sim_lock();
    let dir = std::env::temp_dir().join(format!("haze-app-meter-parity-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    session::device::sim::set(Some(session::device::sim::Config {
        block: 512,
        rate: 48_000,
    }));
    struct SimGuard;
    impl Drop for SimGuard {
        fn drop(&mut self) {
            session::device::sim::set(None);
        }
    }
    let _guard = SimGuard;

    let ppq = 96u16;
    let ch0 = Channel {
        id: Id(1),
        index: 0,
        kind: ChannelKind::Plugin,
        name: Some("HotTrio".into()),
        plugin: Some("3x Osc".into()),
        plugin_state: None,
        color: None,
        enabled: true,
        volume: 1.0,
        pan: 0.0,
        pitch_cents: 0,
        mixer_track: 1,
        sample_path: None,
        layer_children: Vec::new(),
        envelopes: Default::default(),
        rack: Default::default(),
        misc: Default::default(),
        sound: Default::default(),
        lemon_icon: None,
    };
    let mut mixer: Vec<MixerTrack> = (0..2u16).map(MixerTrack::new).collect();
    mixer[1].routes = vec![0];
    mixer[1].volume = Some(1.0); // +5.6 dB over 0.8 default -> drives Master over 0 dBFS!
    mixer[0].volume = Some(1.0);

    let pat = Pattern {
        id: Id(10),
        number: 1,
        length: Some(u32::from(ppq) * 4),
        notes: vec![Note {
            position: 0,
            length: u32::from(ppq) * 4,
            channel: 0,
            key: 60,
            velocity: 127,
            ..Note::step(0, 0)
        }],
        ..Pattern::default()
    };
    let proj = Project {
        ppq,
        tempo: Some(120.0),
        main_volume: Some(16000), // 125% master gain -> ensures > 0 dBFS peak for clip meter verification
        current_pattern: Some(1),
        channels: vec![ch0],
        patterns: vec![pat],
        mixer,
        arrangements: vec![Arrangement {
            number: 1,
            ..Default::default()
        }],
        current_arrangement: Some(0),
        ..Default::default()
    };

    let mut app = App::new(None);
    app.state.session.plugins = session::plugins::Plugins::builtins();
    app.state.session.plugins.set_rate(48_000);
    app.state.session.project = app::locked::Locked::new(proj);
    app.state.set_song_mode(false);
    for _ in 0..30 {
        app.plugin_tick();
        std::thread::sleep(Duration::from_millis(2));
    }

    let live_probe = Arc::new(SessionSignalProbe::new());
    let export_probe = Arc::new(SessionSignalProbe::new());
    app.state
        .session
        .transport
        .set_live_probe(Some(live_probe.clone()));
    app.state
        .session
        .transport
        .set_export_probe(Some(export_probe.clone()));

    let opts = Options {
        hq: true,
        formats: [true, false, false, false],
        wav_depth: 2,
        tail: Tail::Cut,
        ..Default::default()
    };
    let job = session::export::Job {
        options: opts,
        folder: dir.clone(),
        name: "pat_export".into(),
        span: Some((0, u64::from(ppq) * 4)),
        markers: Vec::new(),
        loop_frames: None,
        tempo: (120.0, 4.0),
        track_names: vec!["Master".into(), "Insert 1".into()],
        tracks: Vec::new(),
        stems: Vec::new(),
    };
    app.start_export(job, false);
    let t0 = Instant::now();
    while app.state.session.export.is_some() {
        app.export_tick();
        assert!(t0.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(5));
    }
    let exp_snap = export_probe.snapshot();
    live_probe.set_max_frames(Some(exp_snap.stages.master_post_gain.frames));

    // Play in Pattern mode and poll UI meters every frame via monitor/take_track_peaks.
    app.state.session.song_pos = 0;
    app.start_playback();
    let mut max_master_peak = 0.0f32;
    let mut max_true_peak = 0.0f32;
    let mut clip_triggered = false;
    let p0 = Instant::now();
    while p0.elapsed() < Duration::from_secs(6) {
        let now = Instant::now();
        let tp_snap = app.state.session.transport.take_true_peaks();
        max_true_peak = max_true_peak.max(tp_snap.0).max(tp_snap.1);
        let peaks = app.state.session.transport.take_track_peaks();
        if let Some(m) = peaks.first() {
            max_master_peak = max_master_peak.max(m[0]).max(m[1]);
        }
        let tp = &app.state.session.transport;
        app.state
            .monitor
            .update(now, 48_000, || tp.take_peaks(), |buf| tp.tap(buf));
        if app.state.monitor.clip[0].is_some() || app.state.monitor.clip[1].is_some() {
            clip_triggered = true;
        }
        if app.state.session.transport.tick() >= f64::from(ppq) * 4.0
            && live_probe.engine.snapshot().engine_delivered.frames
                >= exp_snap.stages.master_post_gain.frames
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(20));
    app.state.session.transport.stop();
    let live_snap = live_probe.snapshot();

    let report =
        format_comparison_report("App UI Pattern + Clip Meter Parity", &live_snap, &exp_snap);
    println!("\n{report}");
    println!(
        "Observed UI meters: max_master_peak={max_master_peak:.4}, max_true_peak={max_true_peak:.4}, clip_triggered={clip_triggered}"
    );
    let lp = &live_snap.stages.engine_delivered;
    let ep = &exp_snap.stages.master_post_gain;
    let (dp, dr, _) = lp.delta_db(ep);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        dp.abs() < 0.25 && dr.abs() < 0.25,
        "Pattern export diverged from playback! dPeak={dp:+.2} dRMS={dr:+.2}\n{report}"
    );
    assert!(
        max_master_peak > 1.0,
        "Master peak meter must report > 0 dBFS: {max_master_peak}"
    );
    assert!(
        clip_triggered,
        "Monitor clip indicator must latch when Master > 0 dBFS"
    );
}

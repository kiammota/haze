// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Transport state, playback, and device regression tests.

use super::*;
use super::feeder::margin;

#[test]
fn inline_feeding_is_limited_to_requested_simulation() {
    assert!(Stream::inline_feeder(true, crate::device::sim::HOST));
    assert!(!Stream::inline_feeder(false, crate::device::sim::HOST));
    for host in ["CoreAudio", "WASAPI", "ALSA", "ASIO"] {
        assert!(
            !Stream::inline_feeder(true, host),
            "{host} must use the audio feeder thread"
        );
    }
}

#[test]
fn repeating_the_same_instrument_list_does_not_rebuild_the_graph() {
    struct Silent;
    impl engine::Instrument for Silent {
        fn note_on(&mut self, _: u32, _: u8, _: f32) {}
        fn note_off(&mut self, _: u32, _: u8) {}
        fn process(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
    }
    let mut transport = Transport::new(None);
    let (tx, rx) = mpsc::channel();
    drop(std::mem::replace(&mut transport.tx, tx));
    let first: SharedInstrument = Arc::new(Mutex::new(Silent));
    let second: SharedInstrument = Arc::new(Mutex::new(Silent));
    transport.set_instruments(vec![(0, first.clone())]);
    assert!(matches!(rx.try_recv(), Ok(Cmd::Instruments)));
    for _ in 0..100 {
        transport.set_instruments(vec![(0, first.clone())]);
    }
    assert!(matches!(rx.try_recv(), Err(mpsc::TryRecvError::Empty)));
    transport.set_instruments(vec![(1, first.clone())]);
    assert!(matches!(rx.try_recv(), Ok(Cmd::Instruments)));
    transport.set_instruments(vec![(1, second)]);
    assert!(matches!(rx.try_recv(), Ok(Cmd::Instruments)));
    transport.set_instruments(Vec::new());
    assert!(matches!(rx.try_recv(), Ok(Cmd::Instruments)));
}

#[cfg(feature = "stock-hazeum")]
#[test]
fn opening_a_live_target_during_hazeum_sustain_keeps_the_playing_graph() {
    let _sim = Sim::new();
    let settings = crate::settings_file::SettingsStore::memory();
    let mut project = crate::projects::test_project();
    let row = crate::projects::add_plugin_channel(&mut project, crate::plugins::HAZEUM);
    let channel = project.channels[row].index;
    project.patterns[0].length = Some(96 * 32);
    project.patterns[0].notes = vec![model::Note {
        length: 96 * 32,
        key: 60,
        velocity: 100,
        ..model::Note::step(channel, 0)
    }];
    let mut plugins = crate::plugins::Plugins::builtins();
    let index = plugins.index_of(crate::plugins::HAZEUM).unwrap();
    plugins.create(row, index).unwrap();
    // A session-only build omits the editor feature. Model the presence of
    // the inline editor here without creating a window.
    plugins
        .hosted
        .get_mut(&row)
        .unwrap()
        .inline
        .get_or_insert_with(|| {
            Arc::new(crate::plugins::inline_editor::EditorFactory(Arc::new(
                || panic!("the headless test must not open an editor"),
            )))
        });
    let mut session = crate::session::Session::new(project, Transport::new(None), settings);
    session.plugins = plugins;
    session.plugins.editors_open.insert(row);
    crate::params::params_in(&mut session);
    session
        .transport
        .set_instruments(session.plugins.instruments());
    let play = crate::edit::rack::play_project_in(&session);
    session.transport.play(&play, PlayMode::Pattern(1), 0.0);
    wait_for(|| session.transport.peaks().0 > 0.01);
    assert!(session.transport.peaks().0 > 0.01, "Hazeum is sounding");
    let drops_before = session.transport.drops().plugin;
    session.transport.start_signal_check();
    for _ in 0..200 {
        // Opening a channel editor asks for live notes, and host sync can repeat on every tick.
        session.sync_live();
        session
            .transport
            .set_instruments(session.plugins.instruments());
        session.transport.listen(true);
        crate::params::params_in(&mut session);
        let hosted = session.plugins.hosted.get_mut(&row).unwrap();
        crate::plugins::Plugins::tick_row(hosted, row, true, |_| None, |_| {});
        std::thread::sleep(Duration::from_millis(2));
    }
    commands_applied(&session.transport);
    let (blocks, silent) = session.transport.finish_signal_check();
    assert_eq!(
        session.transport.updates_for_tests(),
        0,
        "the running graph was not resubmitted"
    );
    assert!(blocks >= 8, "observed {blocks} sustained blocks");
    assert_eq!(silent, 0, "the note remains audible");
    assert_eq!(
        session.transport.drops().plugin,
        drops_before,
        "no plugin tick was skipped"
    );
    session.transport.stop();
}

#[test]
fn unchanged_track_order_borrows_the_project_and_rejects_ambiguous_ids() {
    let mut project = Project {
        mixer: (0..3).map(model::MixerTrack::new).collect(),
        ..Project::default()
    };
    for (i, track) in project.mixer.iter_mut().enumerate() {
        track.id = model::Id(i as u32 + 1);
    }
    let previous = project.clone();
    let (ordered, indices) = audio_track_order(&project, &previous).unwrap();
    assert!(matches!(ordered, Cow::Borrowed(p) if std::ptr::eq(p, &project)));
    assert_eq!(indices, [0, 1, 2]);

    project.mixer[2].id = project.mixer[1].id;
    assert!(audio_track_order(&project, &previous).is_none());
    assert!(audio_track_order(&project, &project).is_none());
    project.mixer[2].id = model::Id::NONE;
    assert!(audio_track_order(&project, &previous).is_none());
}

#[test]
fn shutdown_discards_queued_commands() {
    let (tx, rx) = mpsc::channel();
    let (barrier, acknowledged) = mpsc::channel();
    tx.send(Cmd::Barrier(barrier)).unwrap();
    let shared = Arc::new(Shared::default());
    shared.shutdown.store(true, Ordering::Release);
    audio_thread(
        rx,
        shared,
        Arc::default(),
        Arc::default(),
        host_library(None),
    );
    assert!(matches!(
        acknowledged.try_recv(),
        Err(mpsc::TryRecvError::Disconnected)
    ));
}

#[test]
fn moving_tracks_during_playback_keeps_the_audio_graph() {
    struct Constant;
    impl engine::Instrument for Constant {
        fn note_on(&mut self, _: u32, _: u8, _: f32) {}
        fn note_off(&mut self, _: u32, _: u8) {}
        fn process(&mut self, _: u32, l: &mut [f32], r: &mut [f32]) {
            l.fill(0.2);
            r.fill(0.2);
        }
        fn active(&self) -> bool {
            true
        }
    }
    let (_, mut original) = looping_engine();
    original.mixer = (0..3).map(model::MixerTrack::new).collect();
    for (i, m) in original.mixer.iter_mut().enumerate() {
        m.id = model::Id(i as u32 + 1);
    }
    for c in &mut original.channels {
        c.mixer_track = 0;
    }
    original.channels[0].mixer_track = 1;
    original.mixer[1].routes = vec![0, 2];
    original.mixer[1].send_levels = vec![(0, 0.8), (2, 0.4)];
    original.mixer[2].routes = vec![0];
    let mut moved = original.clone();
    moved.mixer.swap(1, 2);
    let swap = |t| match t {
        1 => 2,
        2 => 1,
        _ => t,
    };
    for (i, m) in moved.mixer.iter_mut().enumerate() {
        m.index = i as u16;
        for r in &mut m.routes {
            *r = swap(*r);
        }
        for (r, _) in &mut m.send_levels {
            *r = swap(*r);
        }
    }
    for c in &mut moved.channels {
        c.mixer_track = swap(c.mixer_track);
    }
    moved.remap_link_mixers(|t| Some(swap(t)));
    moved.follow_mixer_places(&|t| Some(swap(t)), &|t, k| Some((swap(t), k)));
    let (normalized, order) = audio_track_order(&moved, &original).unwrap();
    assert_eq!(order, vec![0, 2, 1]);
    assert_eq!(normalized.as_ref(), &original);

    // Render across the move with the same running engine and compare against uninterrupted playback.
    original.channels[0].kind = model::ChannelKind::Plugin;
    let mut lib = SampleLibrary::default();
    let mut playing = Engine::new(&original, &mut lib, 48000, PlayMode::Pattern(1));
    let mut reference = Engine::new(&original, &mut lib, 48000, PlayMode::Pattern(1));
    playing.set_instrument(0, Arc::new(Mutex::new(Constant)));
    reference.set_instrument(0, Arc::new(Mutex::new(Constant)));
    let (mut actual, mut expected) = (Vec::new(), Vec::new());
    playing.render_ticks(24, &mut actual);
    reference.render_ticks(24, &mut expected);
    assert_eq!(actual, expected);
    let (restored, _) = audio_track_order(&moved, &normalized).unwrap();
    assert_eq!(restored.as_ref(), normalized.as_ref());
    actual.clear();
    expected.clear();
    playing.render_ticks(48, &mut actual);
    reference.render_ticks(48, &mut expected);
    assert!(actual.iter().any(|v| v.abs() > 0.01));
    assert_eq!(actual, expected, "no discontinuity across the move");

    moved.channels[0].kind = original.channels[0].kind;
    let transport = Transport::new(None);
    transport.play(&original, PlayMode::Pattern(1), 0.0);
    transport.update(&original);
    let rev = transport.sent.lock().unwrap().rev;
    transport.update(&moved);
    assert_eq!(transport.sent.lock().unwrap().rev, rev, "no engine rebuild");
    transport.update(&original);
    assert_eq!(
        transport.sent.lock().unwrap().rev,
        rev,
        "moving back also keeps the graph"
    );
    transport.stop();
}

fn looping_engine() -> (Engine, Project) {
    let mut project = crate::projects::test_project();
    let ch = project.channels[0].index;
    project.patterns = vec![model::Pattern {
        number: 1,
        notes: (0..8)
            .map(|i| model::Note {
                length: 24,
                key: 60,
                ..model::Note::step(ch, i * 48)
            })
            .collect(),
        ..Default::default()
    }];
    project.tempo = Some(130.0);
    let mut library = SampleLibrary::default();
    let mut e = Engine::new(&project, &mut library, 48000, PlayMode::Pattern(1));
    e.set_looping(true);
    (e, project)
}

/// A stream's callback with its queue filled in the callback (no feeder thread).
fn renderer(e: Engine) -> (Renderer, Arc<Ctl>, Arc<Shared>) {
    renderer_with(Some(e), Instruments::default())
}

fn renderer_with(e: Option<Engine>, hosts: Instruments) -> (Renderer, Arc<Ctl>, Arc<Shared>) {
    let ctl = Arc::new(Ctl {
        report: AtomicBool::new(true),
        ..Ctl::default()
    });
    let shared = Arc::new(Shared::default());
    shared.state.store(PLAYING, Ordering::Release);
    let queue = Arc::new(Queue::new(2));
    let slot = Arc::new(SlotLock::new(
        Slot {
            engine: e,
            epoch: 0,
            fade_in: false,
            reset: 0,
        },
        shared.slot_timing.clone(),
    ));
    let mut r = Renderer::new(queue.clone(), ctl.clone(), shared.clone(), 48000);
    r.inline = Some(Feeder::new(
        slot,
        queue,
        shared.clone(),
        ctl.clone(),
        48000,
        hosts,
    ));
    (r, ctl, shared)
}

#[test]
fn previous_playback_cannot_publish_after_a_new_start() {
    let (engine, _) = looping_engine();
    let (mut renderer, ctl, shared) = renderer(engine);
    let mut audio = vec![0.0; 960];
    renderer.render(&mut audio);

    // The UI has requested a new start, but the old callback still has audio queued.
    shared.generation.store(1, Ordering::Release);
    shared.rewind(384.0);
    renderer.render(&mut audio);
    shared.refresh_pace();
    assert_eq!(f64::from_bits(shared.tick.load(Ordering::Relaxed)), 384.0);
    assert!(shared.pace.lock().unwrap().at(Instant::now()).is_none());

    // Even after the next epoch is authorized, the old queue must remain silent
    // as a position source until the callback actually reaches the new epoch.
    ctl.publish_position_for(1, 1);
    renderer.render(&mut audio);
    shared.refresh_pace();
    assert_eq!(f64::from_bits(shared.tick.load(Ordering::Relaxed)), 384.0);
    let (mut next, _) = looping_engine();
    next.seek_tick(96);
    hand(&renderer, Some(next), false, 0);
    for _ in 0..4 {
        renderer.render(&mut audio);
    }
    shared.refresh_pace();
    assert!(f64::from_bits(shared.tick.load(Ordering::Relaxed)) >= 96.0);
    assert!(shared.pace.lock().unwrap().at(Instant::now()).is_some());
}

#[test]
fn device_reports_do_not_wait_for_the_display_clock() {
    let (engine, _) = looping_engine();
    let (mut renderer, _, shared) = renderer(engine);
    let display = shared.pace.lock().unwrap();
    let mut audio = vec![0.0; 960];
    for _ in 0..100 {
        renderer.render(&mut audio);
    }
    assert_eq!(
        shared.pace_reports.0.len(),
        shared.pace_reports.0.capacity(),
        "the device keeps publishing into the bounded queue while the UI is delayed"
    );
    drop(display);
    shared.refresh_pace();
    assert!(shared.pace.lock().unwrap().at(Instant::now()).is_some());
    assert!(shared.position.load(Ordering::Relaxed) > 480);
}

#[test]
fn delayed_reports_cannot_replace_a_newer_transport_position() {
    let shared = Shared::default();
    shared.state.store(PLAYING, Ordering::Release);
    shared.generation.store(2, Ordering::Release);
    let at = Instant::now();
    let current = Pace {
        from: (480, 10.0),
        to: (960, 20.0),
        read: (480, 960),
        frames: 480,
        at: at + Duration::from_millis(10),
        rate: 48_000,
    };
    let _ = shared.pace_reports.0.force_push(PaceReport {
        generation: 2,
        block: current,
    });
    let old = Pace {
        from: (0, 0.0),
        to: (480, 10.0),
        at,
        ..current
    };
    for _ in 0..40 {
        let _ = shared.pace_reports.0.force_push(PaceReport {
            generation: 2,
            block: old,
        });
    }
    shared.refresh_pace();
    assert_eq!(f64::from_bits(shared.tick.load(Ordering::Relaxed)), 20.0);

    shared.generation.store(3, Ordering::Release);
    shared.rewind(384.0);
    let _ = shared.pace_reports.0.force_push(PaceReport {
        generation: 2,
        block: current,
    });
    shared.refresh_pace();
    assert_eq!(f64::from_bits(shared.tick.load(Ordering::Relaxed)), 384.0);
    assert!(shared.pace.lock().unwrap().at(Instant::now()).is_none());
}

#[test]
fn restarting_at_another_position_never_displays_the_previous_playback() {
    let _sim = Sim::new();
    let (_, project) = looping_engine();
    let transport = Transport::new(None);
    transport.play(&project, PlayMode::Pattern(1), 0.0);
    wait_for(|| transport.tick() > 10.0);
    transport.stop();
    transport.play(&project, PlayMode::Pattern(1), 192.0);
    let until = Instant::now() + Duration::from_millis(100);
    while Instant::now() < until {
        assert!(
            transport.tick() >= 192.0,
            "audio position returned to the old playback: {}",
            transport.tick()
        );
        assert!(
            transport.display_tick() >= 192.0,
            "playhead returned to the old playback"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    transport.stop();
}

#[test]
fn display_position_follows_play_pause_seek_and_stop() {
    let _sim = Sim::new();
    let (_, project) = looping_engine();
    let transport = Transport::new(None);
    transport.play(&project, PlayMode::Pattern(1), 96.0);
    wait_for(|| transport.display_tick() > 100.0);

    transport.pause();
    let held = transport.display_tick();
    assert_eq!(transport.display_tick(), held);
    transport.resume();
    wait_for(|| transport.display_tick() > held);

    // A seek starts a new generation, even when Play is pressed again immediately.
    transport.play(&project, PlayMode::Pattern(1), 192.0);
    transport.play(&project, PlayMode::Pattern(1), 240.0);
    assert!(transport.display_tick() >= 240.0);
    transport.stop();
    assert_eq!(transport.display_tick(), 0.0);
}

/// `Stream::swap` on a test renderer's slot.
fn hand(r: &Renderer, e: Option<Engine>, fade_in: bool, reset: u8) {
    let slot = r.inline.as_ref().unwrap().slot.clone();
    let mut s = slot.lock().unwrap();
    s.epoch += 1;
    (s.fade_in, s.reset, s.engine) = (fade_in, s.reset | reset, e);
    r.ctl.want.store(s.epoch, Ordering::Release);
    r.ctl
        .publish_position_for(s.epoch, r.ctl.position_generation.load(Ordering::Acquire));
}

/// `Stream::follow` on a test renderer's slot.
fn hand_on(r: &Renderer, e: Engine) {
    let slot = r.inline.as_ref().unwrap().slot.clone();
    let mut s = slot.lock().unwrap();
    s.epoch += 1;
    (s.fade_in, s.engine) = (false, Some(e));
    r.ctl.follow.store(s.epoch, Ordering::Release);
    r.ctl.want.store(s.epoch, Ordering::Release);
    r.ctl
        .publish_position_for(s.epoch, r.ctl.position_generation.load(Ordering::Acquire));
}

/// The engine in a test renderer's slot.
fn with_engine<R>(r: &Renderer, f: impl FnOnce(&mut Engine) -> R) -> R {
    f(r.inline
        .as_ref()
        .unwrap()
        .slot
        .lock()
        .unwrap()
        .engine
        .as_mut()
        .unwrap())
}

/// Device tests: waits up to 3 s for `ready`, as a device opening for the first time may take a while. Wait on
/// something only a running device does (the position, peaks, the tap): a stream's first block is rendered before
/// its device opens, so voices and sounding notes show up early.
fn wait_for(mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() && start.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Wait for commands already sent to the audio thread, independent of device scheduling.
fn commands_applied(t: &Transport) {
    let (tx, rx) = mpsc::channel();
    t.tx.send(Cmd::Barrier(tx))
        .expect("audio thread is running");
    rx.recv_timeout(Duration::from_secs(10))
        .expect("audio thread applied commands");
}

/// Wait for a condition on the simulated device without assuming its callback follows wall time exactly.
fn wait_for_device(mut ready: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !ready() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    ready()
}

/// Tests that play on the simulated device (`device::sim`) take turns: there is one for the program.
static SIM: Mutex<()> = Mutex::new(());

/// The simulated device while it lives.
struct Sim {
    _guard: std::sync::MutexGuard<'static, ()>,
}

impl Sim {
    fn new() -> Sim {
        Self::with_block(256)
    }

    fn with_block(block: u32) -> Sim {
        let g = SIM.lock().unwrap_or_else(|e| e.into_inner());
        crate::device::sim::set(Some(crate::device::sim::Config { block, rate: 48000 }));
        Sim { _guard: g }
    }
}

impl Drop for Sim {
    fn drop(&mut self) {
        crate::device::sim::set(None);
    }
}

fn sleep(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

/// Software output timing on the simulated device. Hardware latency requires a loopback measurement.
#[test]
#[ignore]
fn profile_play_after_idle() {
    let _sim = Sim::new();
    let (_, mut project) = looping_engine();
    let path = std::env::temp_dir().join(format!("haze-play-profile-{}.wav", std::process::id()));
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&path).unwrap(),
        48000,
        &vec![0.4; 96000],
    )
    .unwrap();
    project.channels[0].sample_path = Some(path.to_string_lossy().into_owned());
    let t = Transport::new(None);
    t.update(&project);
    let mut times = Vec::new();
    for _ in 0..8 {
        sleep(750);
        let start = Instant::now();
        t.play(&project, PlayMode::Pattern(1), 0.0);
        while (t.seconds() <= 0.0 || t.peaks().0 <= 0.0) && start.elapsed() < Duration::from_secs(3)
        {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(
            t.seconds() > 0.0 && t.peaks().0 > 0.0,
            "no output: {:?}",
            t.take_error()
        );
        times.push(start.elapsed().as_secs_f64() * 1000.0);
        t.stop();
        sleep(100);
    }
    times.sort_by(f64::total_cmp);
    println!(
        "simulated output, 256 frames at 48 kHz, Play-to-signal ms: {times:?}; underruns {}",
        t.underruns()
    );
    drop(t);
    let _ = std::fs::remove_file(path);
}

#[test]
fn idle_play_uses_prepared_graph_and_keeps_the_device_open() {
    let _sim = Sim::new();
    let (_, mut project) = looping_engine();
    let t = Transport::new(None);
    t.update(&project);
    wait_for(|| t.shared.prepared_ready.load(Ordering::Acquire) > 0);
    assert!(t.shared.prepared_ready.load(Ordering::Acquire) > 0);
    let opens = t.device_opens();
    project.channels[0].volume = 0.5;
    t.update(&project);
    t.play(&project, PlayMode::Pattern(1), 0.0);
    wait_for(|| t.shared.prepared_hits.load(Ordering::Acquire) > 0);
    assert_eq!(t.shared.prepared_hits.load(Ordering::Acquire), 1);
    assert_eq!(t.device_opens(), opens);
    t.stop();
}

#[test]
fn cold_play_during_project_load_uses_prepared_graph_and_subsequent_play_reuses_it() {
    let _sim = Sim::new();
    let (_, project) = looping_engine();
    let t = Transport::new(None);
    let mut latest = t.latest.lock().unwrap();
    *latest = Some((1, Arc::new(project.clone())));
    t.tx.send(Cmd::Update).unwrap();

    // Keep the audio thread behind the project update until Play has marked
    // the transport active, reproducing an immediate first Play on open.
    t.play(&project, PlayMode::Pattern(1), 0.0);
    drop(latest);

    wait_for(|| t.shared.prepared_hits.load(Ordering::Acquire) > 0);
    assert_eq!(t.shared.prepared_hits.load(Ordering::Acquire), 1);
    wait_for(|| t.shared.feed_ready.load(Ordering::Acquire) > 0);
    wait_for(|| t.has_master_signal());
    assert!(t.has_master_signal(), "cold playback reached the output");

    let feed_ready = t.shared.feed_ready.load(Ordering::Acquire);
    t.stop();
    let prepared = t.shared.prepared_ready.load(Ordering::Acquire);
    wait_for(|| {
        t.shared.prepared_ready.load(Ordering::Acquire) > prepared
            && t.shared.feed_ready.load(Ordering::Acquire) > feed_ready
    });
    let feed_ready = t.shared.feed_ready.load(Ordering::Acquire);
    let block = t.shared.master_block.load(Ordering::Acquire);
    t.play(&project, PlayMode::Pattern(1), 0.0);
    wait_for(|| t.shared.prepared_hits.load(Ordering::Acquire) > 1);
    wait_for(|| t.shared.feed_ready.load(Ordering::Acquire) > feed_ready);
    wait_for(|| t.shared.master_block.load(Ordering::Acquire) > block && t.has_master_signal());
    assert_eq!(t.shared.prepared_hits.load(Ordering::Acquire), 2);
    assert!(
        t.has_master_signal(),
        "subsequent playback reached the output"
    );
    t.stop();
}

#[test]
fn new_empty_projects_run_in_both_modes_after_replacement() {
    let _sim = Sim::new();
    let settings = crate::settings_file::SettingsStore::memory();
    let project = crate::projects::default_project(&settings);
    let mut session = crate::session::Session::new(project.clone(), Transport::new(None), settings);
    session.sync_live();
    for mode in [PlayMode::Pattern(1), PlayMode::Song] {
        // Exercise the same leave, replace and sync sequence as File > New.
        crate::project_io::leave_in(&mut session);
        session.project = crate::locked::Locked::new(project.clone());
        session.sync_live();
        let p = crate::edit::rack::play_project_in(&session);
        session.transport.play(&p, mode, 0.0);
        wait_for(|| session.transport.seconds() > 0.05);
        assert_eq!(session.transport.state(), State::Playing);
        assert!(
            session.transport.seconds() > 0.05,
            "empty {mode:?} must advance"
        );
        assert!(session.transport.take_error().is_none());
        session.transport.stop();
    }
}

#[test]
fn editing_after_a_live_preview_prepares_the_sample_for_playback() {
    let _sim = Sim::new();
    let (_, mut project) = looping_engine();
    let path = std::env::temp_dir().join(format!("haze-preview-edit-{}.wav", std::process::id()));
    engine::wav::write_f32_stereo(
        &mut std::fs::File::create(&path).unwrap(),
        48000,
        &vec![0.25; 96000],
    )
    .unwrap();
    project.channels[0].sample_path = Some(path.to_string_lossy().into_owned());
    let t = Transport::new(None);
    t.update(&project);
    wait_for(|| t.shared.prepared_ready.load(Ordering::Acquire) > 0);
    t.note_on(0, 67, 100);
    wait_for(|| t.engine_voices() > 0);
    assert!(t.engine_voices() > 0, "the sample preview started");
    let prepared = t.shared.prepared_ready.load(Ordering::Acquire);
    project.patterns[0].notes[0].key = 62;
    t.update(&project);
    wait_for(|| t.shared.prepared_ready.load(Ordering::Acquire) > prepared);
    assert!(t.shared.prepared_ready.load(Ordering::Acquire) > prepared);
    t.play(&project, PlayMode::Pattern(1), 0.0);
    wait_for(|| t.shared.prepared_hits.load(Ordering::Acquire) > 0);
    assert_eq!(t.shared.prepared_hits.load(Ordering::Acquire), 1);
    wait_for(|| t.sounding().contains(&(0, 62)));
    assert!(t.sounding().contains(&(0, 62)), "the edited note played");
    drop(t);
    let _ = std::fs::remove_file(path);
}

#[test]
fn starting_away_from_zero_reuses_the_prepared_graph() {
    let _sim = Sim::new();
    let (_, project) = looping_engine();
    let t = Transport::new(None);
    t.update(&project);
    wait_for(|| t.shared.prepared_ready.load(Ordering::Acquire) > 0);
    let opens = t.device_opens();
    t.play(&project, PlayMode::Pattern(1), 96.0);
    wait_for(|| t.shared.prepared_hits.load(Ordering::Acquire) > 0);
    assert_eq!(t.device_opens(), opens);
    t.stop();
}

mod keyboard_preview;

/// Patterns 2 (3 bars) and 4 (5 bars) of the test project, a note on each beat; a bar is 384 ticks.
fn switch_project() -> Project {
    let mut project = crate::projects::test_project();
    let ch = project.channels[0].index;
    let pattern = |number, bars: u32| model::Pattern {
        number,
        length: Some(bars * 384),
        notes: (0..bars * 4)
            .map(|i| model::Note {
                length: 24,
                key: 60,
                ..model::Note::step(ch, i * 96)
            })
            .collect(),
        ..Default::default()
    };
    project.patterns = vec![pattern(2, 3), pattern(4, 5)];
    project.tempo = Some(130.0);
    project
}

/// Pattern `from`'s engine played from `at` for a few ticks, then pattern `to`'s taking over as a switch does:
/// the tick the new one plays next.
fn switched_tick(project: &Project, from: u16, to: u16, at: u64) -> f64 {
    let mut library = SampleLibrary::default();
    let mut old = Engine::new(project, &mut library, 48000, PlayMode::Pattern(from));
    old.set_looping(true);
    old.seek_tick(at);
    for _ in 0..4 {
        old.next_tick();
    }
    let played = old.tick_position();
    let mut e = Engine::new(project, &mut library, 48000, PlayMode::Pattern(to));
    e.set_looping(true);
    e.continue_from(&mut old);
    e.pattern_switched(|tick| bar_start(project, from, tick));
    let (_, tick, ..) = e.next_tick().unwrap();
    assert!(tick >= 0.0 && played >= at as f64, "{played}");
    tick
}

/// Switching patterns while playing (spec: audio/transport.md "Switching patterns while playing"): within the new
/// pattern's length playback goes on where it was; past it, at the same place in the bar, in the first bar.
#[test]
fn a_pattern_switch_keeps_the_place_in_the_bar() {
    let project = switch_project();
    // Bar 2 beat 2 of pattern 4 (5 bars) into pattern 2 (3 bars): goes on in bar 2.
    let t = switched_tick(&project, 4, 2, 384 + 96);
    assert!(
        (384.0 + 96.0..384.0 + 96.0 + 8.0).contains(&t),
        "within the length: {t}"
    );
    // Bar 5 beat 3 of pattern 4 into pattern 2: bar 1 beat 3 (not 5 bars modulo 3 = bar 2).
    let t = switched_tick(&project, 4, 2, 4 * 384 + 192);
    assert!((192.0..192.0 + 8.0).contains(&t), "past the end: {t}");
    // Bar 3 of pattern 2 into pattern 4: still bar 3.
    let t = switched_tick(&project, 2, 4, 2 * 384 + 300);
    assert!(
        (2.0 * 384.0 + 300.0..2.0 * 384.0 + 308.0).contains(&t),
        "longer pattern: {t}"
    );
}

/// The bar a tick is in follows the playing pattern's own time signatures.
#[test]
fn a_pattern_switch_counts_bars_on_the_old_patterns_grid() {
    let mut project = switch_project();
    // Pattern 4 in 3/4 from its start: bars of 288 ticks.
    let marker = model::TimeMarker {
        id: model::Id::NONE,
        position: 0,
        kind: model::TimeMarker::SIGNATURE,
        name: String::new(),
        numerator: 3,
        denominator: 4,
        scale: 0,
        root: 0,
        flag: 0,
        scale_index: -1,
    };
    project.patterns[1].markers.push(marker);
    assert_eq!(bar_start(&project, 4, 4 * 288 + 50), 4 * 288);
    assert_eq!(bar_start(&project, 2, 4 * 288 + 50), 3 * 384);
    let t = switched_tick(&project, 4, 2, 5 * 288 + 100);
    assert!((100.0..108.0).contains(&t), "{t}");
}

/// `switch_pattern` while a pattern plays: playback goes on (no restart) with the new pattern.
#[test]
fn the_transport_switches_patterns_while_playing() {
    let _sim = Sim::new();
    let project = switch_project();
    let t = Transport::new(None);
    t.update(&project);
    assert_eq!(t.pattern(), None, "stopped");
    t.play(&project, PlayMode::Pattern(4), 0.0);
    wait_for(|| t.tick() > 400.0);
    assert_eq!(t.pattern(), Some(4));
    let before = t.tick();
    t.switch_pattern(2);
    assert_eq!(t.pattern(), Some(2));
    sleep(100);
    let after = t.tick();
    assert!(t.playing(), "goes on");
    // Pattern 2 is 3 bars (1152 ticks): within them playback goes on where it was, past them at the same place in
    // the first bar. What played since the switch is then a short way on from there (a slow machine may lag, or
    // catch up in a burst), where a restart would be a whole loop less the place it left.
    let kept = if before < 1152.0 {
        before
    } else {
        before % 384.0
    };
    let since = (after - kept).rem_euclid(1152.0);
    assert!(
        since < 400.0 || !(100.0..=752.0).contains(&kept),
        "goes on from {kept} (was {before}), now {after}"
    );
    t.stop();
    sleep(50);
    assert_eq!(t.pattern(), None);
}

/// Play, Stop, a live note, an editor opened, Pause and Resume with it open, a preview, Stop again: all on one
/// stream that stays on the device, which opens once (on the simulated device: no sound card needed).
#[test]
fn the_transport_keeps_one_stream_on_one_device() {
    let _sim = Sim::new();
    let (_, project) = looping_engine();
    let t = Transport::new(None);
    t.update(&project);
    let opens = t.device_opens();
    t.play(&project, PlayMode::Pattern(1), 0.0);
    wait_for(|| t.seconds() > 0.2);
    assert!(t.playing() && t.seconds() > 0.2, "playing: {}", t.seconds());
    assert!(t.sounding().len() <= 8);
    t.stop();
    sleep(100);
    assert!(
        !t.playing() && t.tick() == 0.0 && t.seconds() == 0.0,
        "stopped and rewound"
    );
    t.note_on(0, 60, 100);
    sleep(100);
    t.note_off(0, 60);
    t.listen(true);
    sleep(50);
    t.play(&project, PlayMode::Pattern(1), 0.0);
    wait_for(|| t.seconds() > 0.2);
    assert!(
        t.playing() && t.seconds() > 0.2,
        "playing again: {}",
        t.seconds()
    );
    t.pause();
    // The device first plays out what was queued before the pause; then the position holds (a slow machine can
    // take more than a few blocks to get there).
    let mut held = t.tick();
    wait_for(|| {
        sleep(100);
        std::mem::replace(&mut held, t.tick()) == held
    });
    sleep(200);
    assert!(
        t.paused() && t.tick() == held,
        "paused at {held}: {}",
        t.tick()
    );
    t.resume();
    sleep(300);
    assert!(
        t.playing() && !t.paused() && t.tick() != held,
        "resumed from {held}"
    );
    t.preview(project.clone());
    sleep(50);
    t.stop();
    t.listen(false);
    sleep(100);
    assert_eq!(t.take_error(), None);
    assert_eq!(
        t.device_opens(),
        opens + 1,
        "the device opened once and stayed open"
    );
    assert_eq!(t.streams(), 2, "the stream that plays and the previews'");
}

/// Stopped with nothing ringing, the device stays open and silent (spec: audio/devices.md §2.3), and the next
/// Play starts on it at once.
#[test]
fn the_device_stays_open_when_nothing_plays() {
    let _sim = Sim::new();
    let (_, project) = looping_engine();
    let t = Transport::new(None);
    let opens = t.device_opens();
    t.play(&project, PlayMode::Pattern(1), 0.0);
    wait_for(|| t.seconds() > 0.1);
    t.stop();
    sleep(300);
    assert_eq!(
        (t.streams(), t.engine_voices()),
        (1, 0),
        "open, nothing sounding"
    );
    assert_eq!(t.peaks(), (0.0, 0.0));
    let t0 = Instant::now();
    t.play(&project, PlayMode::Pattern(1), 0.0);
    wait_for(|| t.seconds() > 0.0);
    // Loose on purpose: shared CI runners (macOS above all) took up to 239 ms here. The device count below is
    // what proves the stream was reused; this only catches a Play that waits on something.
    assert!(
        t0.elapsed() < Duration::from_millis(1000),
        "plays at once: {:?}",
        t0.elapsed()
    );
    t.stop();
    sleep(50);
    assert_eq!(t.device_opens(), opens + 1);
}

/// The queue hands out exactly what the engine renders, tick after tick, whatever the device's block size; the
/// published position is that of the sample being heard.
#[test]
fn queued_ticks_play_the_engine_sample_for_sample() {
    let (mut want_engine, _) = looping_engine();
    let mut want = vec![0.0f32; 2 * 48000];
    want_engine.process(&mut want);
    let (e, _) = looping_engine();
    let (mut r, _, shared) = renderer(e);
    let mut got = Vec::new();
    let mut at = 0u64;
    for n in [480usize, 441, 1024, 7, 2048, 333].iter().cycle() {
        if got.len() >= want.len() {
            break;
        }
        let mut block = vec![0.0f32; 2 * n];
        r.render(&mut block);
        shared.refresh_pace();
        got.extend_from_slice(&block);
        at += *n as u64;
        assert_eq!(
            shared.position.load(Ordering::Relaxed),
            at,
            "position of the next sample heard"
        );
    }
    assert_eq!(&got[..want.len()], &want[..], "same samples as the engine");
    assert_eq!(shared.underruns.load(Ordering::Relaxed), 0);
    // The queue keeps the largest block, the margin and less than a tick, not more.
    let queued = r.queue.queued() / 2;
    assert!(
        queued < 2048 + margin(2048, 48000) + 300,
        "{queued} frames queued"
    );
}

/// One more block, but 3 to 6 ms (spec: audio/devices.md "Render-ahead").
#[test]
fn the_margin_is_a_block_from_3_to_6_ms() {
    assert_eq!(
        [64, 128, 256, 512, 2048].map(|b| margin(b, 44100)),
        [132, 132, 256, 264, 264]
    );
    assert_eq!(
        [64, 128, 256, 512].map(|b| margin(b, 96000)),
        [288, 288, 288, 512]
    );
}

/// When the device asks for a block, the queue holds that block and the margin, and less than one tick more
/// (ticks are whole): never less (no dropout while the feeder keeps up), never a few ticks more (live edits and
/// notes wait for it).
#[test]
fn the_device_finds_a_block_and_the_margin_queued() {
    // 130 BPM at PPQ 96 and 48 kHz: ticks of 230 or 231 frames.
    let tick = 231;
    for n in [64usize, 128, 256, 1024] {
        let (e, _) = looping_engine();
        let (mut r, _, shared) = renderer(e);
        r.tap = true;
        r.stats = true;
        let mut block = vec![0.0f32; 2 * n];
        for _ in 0..(48000 / n) {
            r.render(&mut block);
        }
        let a = shared.ahead.take().expect("blocks recorded");
        let least = n as u64 + margin(n as u64, 48000);
        assert!(
            a.min >= least && a.max < least + tick,
            "blocks of {n}: {}..{} frames, want {least}..{}",
            a.min,
            a.max,
            least + tick
        );
        assert_eq!(shared.underruns.load(Ordering::Relaxed), 0);
    }
}

#[test]
fn locked_ui_meters_do_not_block_the_feeder() {
    let (engine, _) = looping_engine();
    let (mut renderer, _, shared) = renderer(engine);
    let mut feeder = renderer.inline.take().unwrap();
    let tracks = shared.tracks.lock().unwrap();
    let sounding = shared.sounding.lock().unwrap();
    let peaks = shared.playlist_peaks.lock().unwrap();
    let (done, received) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        feeder.fill(256);
        done.send(()).unwrap();
    });
    let result = received.recv_timeout(Duration::from_secs(2));
    drop((tracks, sounding, peaks));
    worker.join().unwrap();
    assert!(result.is_ok(), "UI telemetry blocked the audio feeder");
}

/// Playback publishes the tempo it plays at, so the toolbar follows a tempo automation clip (spec: audio/timing.md
/// "Tempo that changes").
#[test]
fn playback_publishes_the_automated_tempo() {
    use model::{AutoPoint, Automation, Channel, ChannelKind, Clip, ClipSource, target};
    let mut project = crate::projects::test_project();
    project.tempo = Some(130.0);
    let index = project
        .channels
        .iter()
        .map(|c| c.index + 1)
        .max()
        .unwrap_or(0);
    project.channels.push(Channel {
        index,
        kind: ChannelKind::Automation,
        pan: -1.0,
        volume: 1.0,
        ..project.channels[0].clone()
    });
    // 0.25: (10000 + Round(0.25 * 512000)) / 1000 = 138 BPM.
    project.automations.push(Automation {
        channel: index,
        targets: vec![target::TEMPO],
        points: vec![AutoPoint::new(0.0, 0.25), AutoPoint::new(16.0, 0.25)],

        lfo: Default::default(),
    });
    project.arrangements = vec![model::Arrangement {
        clips: vec![Clip::new(0, 384 * 4, 0, ClipSource::Channel(index))],
        ..Default::default()
    }];
    let e = Engine::new(
        &project,
        &mut SampleLibrary::default(),
        48000,
        PlayMode::Song,
    );
    let (mut r, _, shared) = renderer(e);
    r.render(&mut vec![0.0f32; 2 * 4800]);
    assert_eq!(f64::from_bits(shared.tempo.load(Ordering::Relaxed)), 138.0);
    shared.rewind(0.0);
    assert_eq!(shared.tempo.load(Ordering::Relaxed), 0, "none once rewound");
}

/// Streams that publish no position (live notes, previews) still free the tick records they have played: a live
/// stream used to stop taking ticks after `QUEUE_TICKS` of them (about 18 s), every block after that a dropout.
#[test]
fn streams_without_a_position_play_on_past_the_tick_records() {
    let (e, _) = looping_engine();
    let (mut r, ctl, shared) = renderer(e);
    ctl.report.store(false, Ordering::Relaxed);
    let mut block = vec![0.0f32; 2 * 512];
    let mut blocks = 0;
    while r.queue.ticks_written.load(Ordering::Relaxed) < 2 * QUEUE_TICKS as u64 {
        r.render(&mut block);
        blocks += 1;
        assert!(
            blocks < 100_000,
            "the queue stopped taking ticks at {}",
            r.queue.ticks_written.load(Ordering::Relaxed)
        );
    }
    assert_eq!(shared.underruns.load(Ordering::Relaxed), 0);
}

/// A feeder that cannot keep up shows as underruns, never as a stall of the callback.
#[test]
fn an_empty_queue_counts_an_underrun() {
    let (e, _) = looping_engine();
    let (mut r, _, shared) = renderer(e);
    r.inline = None;
    let mut block = vec![1.0f32; 2 * 256];
    r.render(&mut block);
    assert!(block.iter().all(|v| *v == 0.0));
    assert_eq!(shared.underruns.load(Ordering::Relaxed), 1);
}

/// Issue #507: an engine that renders slower than the device plays never fills the queue; one fill still returns
/// after the queue's worth, letting go of the slot (Stop and closing the app wait on it), instead of rendering on
/// for as long as the device drains the queue.
#[test]
fn an_overloaded_fill_returns() {
    // Stands in for the device: every block the instrument renders, all that is queued is played at once.
    struct Drain(Arc<Queue>, Arc<AtomicU64>);
    impl engine::Instrument for Drain {
        fn note_on(&mut self, _offset: u32, _key: u8, _velocity: f32) {}
        fn note_off(&mut self, _offset: u32, _key: u8) {}
        fn process(&mut self, _rate: u32, _l: &mut [f32], _r: &mut [f32]) {
            // A bound, so the test ends without the fix as well.
            if self.1.fetch_add(1, Ordering::Relaxed) < 20_000 {
                self.0
                    .read
                    .store(self.0.written.load(Ordering::Acquire), Ordering::Release);
            }
        }
    }
    let (mut e, _) = looping_engine();
    let ctl = Arc::new(Ctl {
        report: AtomicBool::new(true),
        ..Ctl::default()
    });
    let shared = Arc::new(Shared::default());
    let queue = Arc::new(Queue::new(2));
    let calls = Arc::new(AtomicU64::new(0));
    e.set_instrument(
        0,
        Arc::new(std::sync::Mutex::new(Drain(queue.clone(), calls.clone()))),
    );
    let slot = Arc::new(SlotLock::new(
        Slot {
            engine: Some(e),
            epoch: 0,
            fade_in: false,
            reset: 0,
        },
        shared.slot_timing.clone(),
    ));
    let mut f = Feeder::new(
        slot,
        queue.clone(),
        shared,
        ctl,
        48000,
        Instruments::default(),
    );
    f.fill(256);
    let want = 256 + margin(256, 48000);
    let frames = queue.written.load(Ordering::Relaxed) / 2;
    assert!(
        frames < want + 4096,
        "one fill rendered {frames} frames for {want} wanted ({} blocks)",
        calls.load(Ordering::Relaxed)
    );
}

/// A block the queue could not fill counts as a dropout every time; as one heard only when sound was playing: the
/// block before it, or what it did get, not silent.
#[test]
fn only_gaps_in_sound_are_heard() {
    let ctl = Arc::new(Ctl {
        report: AtomicBool::new(true),
        ..Ctl::default()
    });
    let shared = Arc::new(Shared::default());
    let queue = Arc::new(Queue::new(2));
    let mut r = Renderer::new(queue.clone(), ctl, shared.clone(), 48000);
    let mut block = vec![0.0f32; 2 * 256];
    // Over silence: counted, not heard.
    queue.push(&vec![0.0; 2 * 100], 0.0, 0, false, 100);
    r.render_block(&mut block);
    assert_eq!(
        (
            shared.underruns.load(Ordering::Relaxed),
            shared.heard.load(Ordering::Relaxed)
        ),
        (1, 0)
    );
    // Cutting into sound: heard.
    queue.push(&vec![0.5; 2 * 100], 0.0, 0, false, 100);
    r.render_block(&mut block);
    assert_eq!(
        (
            shared.underruns.load(Ordering::Relaxed),
            shared.heard.load(Ordering::Relaxed)
        ),
        (2, 1)
    );
    // Right after sound, even an empty block is heard; after a silent one, not.
    r.render_block(&mut block);
    assert_eq!(shared.heard.load(Ordering::Relaxed), 2);
    r.render_block(&mut block);
    assert_eq!(
        (
            shared.underruns.load(Ordering::Relaxed),
            shared.heard.load(Ordering::Relaxed)
        ),
        (4, 2)
    );
}

#[test]
fn a_new_engine_tick_is_not_visible_until_its_epoch_is_ready() {
    let queue = Queue::new(2);
    queue.push_staged(&[0.25, -0.25], 0.0, 0, false, 1);
    let mut out = [0.0; 2];
    assert_eq!(queue.pop(&mut out, None), 0);
    assert_eq!(queue.heard(), None);

    queue.begin(1, 0, false);
    assert_eq!(queue.start_of(1), Some(0));
    assert_eq!(queue.pop(&mut out, None), 2);
    assert_eq!(out, [0.25, -0.25]);
}

/// Dropping the transport waits for the audio thread: once it is gone, nothing but the app holds a hosted effect,
/// even one the thread was processing (here in an export) as the transport went. At exit the app then destroys
/// every instance itself, while the plugin files are still loaded.
#[test]
fn dropping_the_transport_lets_go_of_hosted_plugins() {
    struct Slow(Arc<AtomicBool>);
    impl engine::HostedEffect for Slow {
        fn process_fx(&mut self, _rate: u32, _left: &mut [f32], _right: &mut [f32]) {
            if !self.0.swap(true, Ordering::AcqRel) {
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    }
    let (_, project) = looping_engine();
    let entered = Arc::new(AtomicBool::new(false));
    let fx: SharedEffect = Arc::new(Mutex::new(Slow(entered.clone())));
    let t = Transport::new(None);
    t.set_effects(vec![(0, 0, fx.clone())]);
    let path = std::env::temp_dir().join(format!("haze-drop-test-{}.wav", std::process::id()));
    t.export(
        &project,
        PlayMode::Pattern(1),
        48000,
        crate::export::Job::wav(&path),
    );
    let t0 = Instant::now();
    while !entered.load(Ordering::Acquire) {
        assert!(
            t0.elapsed() < Duration::from_secs(10),
            "the export processes the effect"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    drop(t);
    assert_eq!(
        Arc::strong_count(&fx),
        1,
        "the audio thread let go of the effect"
    );
    let _ = std::fs::remove_file(path);
}

/// An export renders one pass of the pattern (not a loop) on the audio thread, with progress, into a WAV file.
#[test]
fn export_writes_a_wav_file() {
    let (_, project) = looping_engine();
    let t = Transport::new(None);
    let path = std::env::temp_dir().join(format!("haze-export-test-{}.wav", std::process::id()));
    t.export(
        &project,
        PlayMode::Pattern(1),
        48000,
        crate::export::Job::wav(&path),
    );
    assert!(
        matches!(t.export_status(), Export::Running(_) | Export::Done(_)),
        "running at once"
    );
    let t0 = Instant::now();
    let secs = loop {
        match t.export_status() {
            Export::Done(r) => break r.expect("export").0,
            _ if t0.elapsed() > Duration::from_secs(30) => panic!("export did not finish"),
            _ => std::thread::sleep(Duration::from_millis(5)),
        }
    };
    assert_eq!(
        t.export_status(),
        Export::Idle,
        "the result is handed out once"
    );
    assert_eq!(t.state(), State::Stopped);
    // One bar at 130 BPM is about 1.85 s; the sampler's ring-out adds a little, a loop would never end.
    assert!(secs > 1.8 && secs < 8.0, "length {secs}");
    let bytes = std::fs::read(&path).expect("file written");
    let _ = std::fs::remove_file(&path);
    assert_eq!(&bytes[..4], b"RIFF");
    let frames = (bytes.len() - 44) / 8;
    assert!(
        (frames as f64 / 48000.0 - secs).abs() < 0.01,
        "file holds {frames} frames"
    );
    let samples = bytes[44..]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b).abs());
    assert!(samples.fold(0.0f32, f32::max) > 0.01, "the notes are heard");
}

/// Abort stops a running export at its next block; the file keeps what was rendered, under its own name, as a
/// valid WAV (spec: audio/export.md §1d).
#[test]
fn an_aborted_export_keeps_what_it_rendered() {
    struct Slow(Arc<AtomicBool>);
    impl engine::HostedEffect for Slow {
        fn process_fx(&mut self, _rate: u32, _left: &mut [f32], _right: &mut [f32]) {
            self.0.store(true, Ordering::Release);
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    let (_, project) = looping_engine();
    let entered = Arc::new(AtomicBool::new(false));
    let t = Transport::new(None);
    t.set_effects(vec![(
        0,
        0,
        Arc::new(Mutex::new(Slow(entered.clone()))) as SharedEffect,
    )]);
    let path = std::env::temp_dir().join(format!("haze-abort-test-{}.wav", std::process::id()));
    t.export(
        &project,
        PlayMode::Pattern(1),
        48000,
        crate::export::Job::wav(&path),
    );
    let t0 = Instant::now();
    while !entered.load(Ordering::Acquire) {
        assert!(t0.elapsed() < Duration::from_secs(10), "the export runs");
        std::thread::sleep(Duration::from_millis(1));
    }
    t.abort_export();
    let r = loop {
        match t.export_status() {
            Export::Done(r) => break r,
            _ if t0.elapsed() > Duration::from_secs(30) => panic!("export did not end"),
            _ => std::thread::sleep(Duration::from_millis(2)),
        }
    };
    let e = r.expect_err("aborted");
    assert!(
        e.starts_with(crate::export::ABORTED)
            && e.contains(&*path.file_name().unwrap().to_string_lossy()),
        "{e}"
    );
    let bytes = std::fs::read(&path).expect("the part rendered is kept");
    let _ = std::fs::remove_file(&path);
    assert_eq!(&bytes[..4], b"RIFF");
    assert_eq!(
        u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize,
        bytes.len() - 8
    );
    let secs = (bytes.len() - 44) as f64 / 8.0 / 48000.0;
    assert!(secs < 1.8, "cut short: {secs} s");
    assert_eq!(t.state(), State::Stopped);
}

/// Playback started in the middle of the song comes in from silence over the fade, then at full level.
#[test]
fn a_stream_that_starts_from_silence_fades_in() {
    let (e, _) = looping_engine();
    let (mut full, _, _) = renderer(e);
    let (e, _) = looping_engine();
    let (mut r, _, _) = renderer(e);
    r.gain = 0.0;
    let (mut a, mut b) = (vec![0.0f32; 512 * 2], vec![0.0f32; 512 * 2]);
    full.render(&mut a);
    r.render(&mut b);
    assert!(
        b[0].abs() <= a[0].abs() * r.step * 2.0 + 1e-6,
        "from silence: {} against {}",
        b[0],
        a[0]
    );
    full.render(&mut a);
    r.render(&mut b);
    assert_eq!(r.gain, 1.0, "over within two blocks");
    assert_eq!(a, b, "then as it plays");
}

/// Another engine handed to the stream (a Play, live notes after Stop): what the one before left queued fades out,
/// then the new one plays from its first sample, as it would on a stream of its own; the time between is no
/// dropout.
#[test]
fn a_new_engine_follows_the_fade_of_the_one_before() {
    let (e, _) = looping_engine();
    let (mut r, _, shared) = renderer(e);
    let (fresh, _) = looping_engine();
    let (mut alone, _, _) = renderer(fresh);
    let mut block = vec![0.0f32; 512 * 2];
    for _ in 0..20 {
        r.render(&mut block);
    }
    assert!(block.iter().any(|v| v.abs() > 0.0), "audible");
    let (next, _) = looping_engine();
    hand(&r, Some(next), false, 0);
    let mut got = Vec::new();
    for _ in 0..12 {
        r.render(&mut block);
        got.extend_from_slice(&block);
    }
    let mut want = Vec::new();
    for _ in 0..12 {
        alone.render(&mut block);
        want.extend_from_slice(&block);
    }
    // The fade (6 ms) is over within the first block of 512 frames; the new engine starts on a block's start.
    let n = 512 * 2;
    let at = (1..3)
        .find(|&b| got[b * n..] == want[..got.len() - b * n])
        .expect("the new engine plays as it would alone");
    assert!(
        got[..n].iter().zip(&want[..n]).any(|(a, b)| a != b),
        "what was queued before is faded out first"
    );
    assert!(
        got[n * (at - 1)..n * at]
            .iter()
            .rev()
            .take(64)
            .all(|v| v.abs() < 0.05),
        "faded out: {at}"
    );
    assert_eq!(shared.underruns.load(Ordering::Relaxed), 0, "no dropout");
    // One that asks to come in from silence fades in.
    let (next, _) = looping_engine();
    hand(&r, Some(next), true, 0);
    for _ in 0..3 {
        r.render(&mut block);
    }
    assert_eq!(r.gain, 1.0, "faded in");
}

/// An engine that carries on from the one before (a Play while a Stop's tails ring): everything the
/// one before queued plays as it was, unfaded, and the new one's first frame comes right after its last, with no
/// silence between (a fade and a gap there cut a ringing tail and bring it back: a click).
#[test]
fn an_engine_carried_on_plays_right_after_the_one_before() {
    let (e, _) = looping_engine();
    let (mut r, _, shared) = renderer(e);
    let (twin, _) = looping_engine();
    let (mut before, _, _) = renderer(twin);
    let (fresh, _) = looping_engine();
    let (mut alone, _, _) = renderer(fresh);
    let mut block = vec![0.0f32; 512 * 2];
    for _ in 0..20 {
        r.render(&mut block);
        before.render(&mut block);
    }
    let (next, _) = looping_engine();
    hand_on(&r, next);
    let (mut got, mut old, mut want) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..12 {
        r.render(&mut block);
        got.extend_from_slice(&block);
        before.render(&mut block);
        old.extend_from_slice(&block);
        alone.render(&mut block);
        want.extend_from_slice(&block);
    }
    // Where the new engine starts: the frames before are the old one's as it would have played them.
    let at = (2..got.len() / 2)
        .step_by(2)
        .find(|&k| got[..k] == old[..k] && got[k..] == want[..got.len() - k])
        .expect("the old engine's frames, then the new one's");
    assert!(
        old[..at].iter().any(|v| v.abs() > 0.0),
        "what was queued plays out"
    );
    assert_eq!(r.gain, 1.0, "never faded");
    assert_eq!(shared.underruns.load(Ordering::Relaxed), 0, "no dropout");
}

/// A stream that has just opened (silent, nothing played yet) starts its first engine at a device block longer
/// than the margin: the feeder renders that block ahead, which the engine's start waits for.
#[test]
fn a_new_stream_starts_its_first_engine() {
    let (mut r, _, shared) = renderer_with(None, Instruments::default());
    r.gain = 0.0;
    let mut block = vec![0.0f32; 2048 * 2];
    r.render(&mut block);
    let (e, _) = looping_engine();
    hand(&r, Some(e), false, 0);
    r.render(&mut block);
    shared.refresh_pace();
    assert!(block.iter().any(|v| v.abs() > 0.0), "playing");
    assert!(
        shared.position.load(Ordering::Relaxed) > 0,
        "the position moves"
    );
    assert_eq!(shared.underruns.load(Ordering::Relaxed), 0);
}

/// Nothing handed in (stopped, the tails rung out): silence, no dropout, nothing for the monitor tap, no voices.
#[test]
fn a_stream_with_nothing_to_play_is_silent() {
    let (e, _) = looping_engine();
    let (mut r, _, shared) = renderer(e);
    r.tap = true;
    let mut block = vec![0.0f32; 256 * 2];
    for _ in 0..10 {
        r.render(&mut block);
    }
    hand(&r, None, false, 0);
    for _ in 0..4 {
        r.render(&mut block);
    }
    let tapped = shared.tap.lock().unwrap().total;
    for _ in 0..20 {
        r.render(&mut block);
        assert!(block.iter().all(|v| *v == 0.0), "silent");
    }
    assert_eq!(
        shared.tap.lock().unwrap().total,
        tapped,
        "the monitor shows what played last"
    );
    assert_eq!(shared.underruns.load(Ordering::Relaxed), 0);
    assert_eq!(r.inline.as_ref().unwrap().voices.load(Ordering::Relaxed), 0);
    assert!(r.ctl.done.load(Ordering::Relaxed) > 0, "played out");
}

/// The resets an engine asks for are made before its first tick, by the feeder that processes the plugins: never
/// while another thread does.
#[test]
fn the_feeder_resets_the_plugins_before_the_next_engine() {
    let (synth, fx) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
    let hosts: Instruments = Arc::new(Mutex::new(Hosts {
        inst: vec![(
            0,
            Arc::new(Mutex::new(Counted(synth.clone()))) as SharedInstrument,
        )],
        fx: vec![(
            1,
            0,
            Arc::new(Mutex::new(Counted(fx.clone()))) as SharedEffect,
        )],
    }));
    let counts = || (synth.load(Ordering::Relaxed), fx.load(Ordering::Relaxed));
    let (e, _) = looping_engine();
    let (mut r, _, _) = renderer_with(Some(e), hosts);
    let mut block = vec![0.0f32; 256 * 2];
    r.render(&mut block);
    let (next, _) = looping_engine();
    hand(&r, Some(next), false, RESET_INST);
    assert_eq!(counts(), (0, 0), "not before the feeder takes it");
    r.render(&mut block);
    assert_eq!(counts(), (1, 0), "the instruments (a Play)");
    hand(&r, None, false, RESET_INST | RESET_FX);
    hand(&r, None, false, 0);
    r.render(&mut block);
    assert_eq!(
        counts(),
        (2, 1),
        "both (a Stop), once, also when another engine followed at once"
    );
}

/// Pause in the engine (the stream runs on, ringing out the effects): once the channels are held, the published
/// position stays exactly where they are held, block after block; resume goes on from there.
#[test]
fn a_paused_engine_holds_the_published_position() {
    let (e, _) = looping_engine();
    let (mut r, _, shared) = renderer(e);
    let at = |s: &Shared| {
        s.refresh_pace();
        (
            s.position.load(Ordering::Relaxed),
            f64::from_bits(s.tick.load(Ordering::Relaxed)),
        )
    };
    let mut block = vec![0.0f32; 512 * 2];
    for _ in 0..20 {
        r.render(&mut block);
    }
    with_engine(&r, |e| e.pause());
    // What was queued before the pause and the fade play out first (under 2000 frames).
    for _ in 0..8 {
        r.render(&mut block);
    }
    let held = at(&shared);
    for _ in 0..10 {
        r.render(&mut block);
        assert_eq!(at(&shared), held, "position held");
    }
    // Once the held ticks already queued have played, it goes on from there (no jump).
    with_engine(&r, |e| e.resume());
    for _ in 0..4 {
        r.render(&mut block);
    }
    let (frame, tick) = at(&shared);
    assert!(
        frame > held.0 && frame < held.0 + 4 * 512 && tick > held.1,
        "continues from {held:?}, got {frame}, {tick}"
    );
}

/// The tick published to the UI follows the engine (a looping pattern wraps with it).
#[test]
fn tick_wraps_with_the_loop() {
    let (e, _) = looping_engine();
    let (mut r, _, shared) = renderer(e);
    let mut block = vec![0.0f32; 4096 * 2];
    let mut last = -1.0f64;
    let mut wrapped = false;
    // One bar at 130 bpm is about 1.85 s = 88_800 frames at 48 kHz.
    for _ in 0..40 {
        r.render(&mut block);
        shared.refresh_pace();
        let t = f64::from_bits(shared.tick.load(Ordering::Relaxed));
        assert!(
            (0.0..384.0 + 1.0).contains(&t),
            "tick {t} stays inside the one-bar pattern"
        );
        wrapped |= t < last;
        last = t;
    }
    assert!(wrapped, "the tick wrapped at the loop point");
}

/// Runs on the simulated audio device.
#[test]
fn deleted_notes_stop_playing() {
    let _sim = Sim::new();
    let mut project = crate::projects::test_project();
    let ch = project.channels[0].index;
    let pat = model::Pattern {
        number: 1,
        notes: (0..8)
            .map(|i| model::Note {
                length: 24,
                key: 60,
                ..model::Note::step(ch, i * 48)
            })
            .collect(),
        ..Default::default()
    };
    project.patterns = vec![pat];
    project.tempo = Some(130.0);
    let t = Transport::new(None);
    t.play(&project, PlayMode::Pattern(1), 0.0);
    assert!(
        wait_for_device(|| t.seconds() > 0.0 && t.has_master_signal()),
        "playing"
    );
    project.patterns[0].notes.clear();
    t.update(&project);
    commands_applied(&t);
    // The sampler's 1.5 s fallback tone can ring after its note is deleted. Count this transport's
    // device frames, since the simulated device's global capture also receives other transports.
    let start = t.paced().expect("the device has played a block").read.1;
    let rate = u64::from(t.sample_rate());
    let tail_end = start + rate * 16 / 10;
    let played = |frame| t.paced().is_some_and(|p| p.read.1 >= frame);
    assert!(
        wait_for_device(|| played(tail_end)),
        "the device played through the tail"
    );
    // The master peak accumulators retain every block, including when this test thread is delayed.
    let peak = || {
        f32::from_bits(t.shared.mixer_master_l.swap(0, Ordering::AcqRel)).max(f32::from_bits(
            t.shared.mixer_master_r.swap(0, Ordering::AcqRel),
        ))
    };
    peak();
    assert!(
        wait_for_device(|| played(tail_end + rate * 2)),
        "the device played a full pattern loop"
    );
    assert!(
        t.sounding().is_empty(),
        "deleted notes still sounding: {:?}",
        t.sounding()
    );
    let after_tail = peak();
    assert!(
        after_tail <= 1e-5,
        "deleted notes produced audio after the release: peak {after_tail}"
    );
}

/// A mixer fader edit silences a ringing note within a few blocks on the simulated device.
#[test]
fn fader_edit_is_heard_at_once() {
    let _sim = Sim::new();
    let mut project = crate::projects::test_project();
    let ch = project.channels[4].index;
    project.patterns = vec![model::Pattern {
        number: 1,
        notes: vec![model::Note {
            length: 384,
            key: 60,
            ..model::Note::step(ch, 0)
        }],
        ..Default::default()
    }];
    let t = Transport::new(None);
    t.play(&project, PlayMode::Pattern(1), 0.0);
    wait_for(|| t.peaks().0 > 0.01);
    assert!(t.peaks().0 > 0.01, "pluck rings: {:?}", t.peaks());
    let track = project.channels[4].mixer_track;
    project
        .mixer
        .iter_mut()
        .find(|m| m.index == track)
        .unwrap()
        .volume = Some(0.0);
    t.update(&project);
    commands_applied(&t);
    // The device may run fewer callbacks than wall time suggests on a busy runner. Measure queued audio in
    // device frames after the edit reaches the audio thread, then require sustained silence within 100 ms.
    crate::device::sim::record(Vec::new());
    let at = t.seconds();
    let advanced = wait_for_device(|| t.seconds() >= at + 0.15);
    let recording = crate::device::sim::take();
    assert!(
        advanced,
        "the simulated device continued after the fader edit"
    );
    let silent_from = recording
        .blocks
        .iter()
        .rposition(|block| block.peak > 0.0)
        .map_or(0, |i| i + 1);
    assert!(
        silent_from <= (48_000 * 100 / 1_000usize).div_ceil(256),
        "fader at zero was not silent within 100 ms of device output: {silent_from} blocks"
    );
    assert!(
        recording.blocks.len() >= silent_from + 4,
        "silence persisted for at least four device blocks"
    );
}

/// Live notes: into the live engine while stopped, into the playback while playing; note off
/// releases them (needs an audio device).
#[test]
fn live_notes_play_and_release() {
    let _sim = Sim::new();
    let mut project = crate::projects::test_project();
    project.patterns = vec![model::Pattern {
        number: 1,
        ..Default::default()
    }];
    let t = Transport::new(None);
    t.update(&project);
    t.note_on(4, 60, 100);
    // The live engine feeds the monitor tap once it plays.
    let mut b = vec![0.0f32; 64];
    assert!(wait_for_device(|| t.tap(&mut b) > 0), "live engine plays");
    t.note_off(4, 60);
    commands_applied(&t);
    assert_eq!(t.take_error(), None, "live engine started");
    assert!(t.tap(&mut b) > 0, "live engine plays");
    t.play(&project, PlayMode::Pattern(1), 0.0);
    assert!(wait_for_device(|| t.seconds() > 0.0), "playback started");
    t.note_on(4, 67, 100);
    commands_applied(&t);
    assert!(
        wait_for_device(|| t.sounding().contains(&(4, 67)) && t.peaks().0 > 0.01),
        "held and heard while playing: {:?}, {:?}",
        t.sounding(),
        t.peaks()
    );
    crate::device::sim::capture_audio(true);
    t.note_off(4, 67);
    commands_applied(&t);
    let _ = crate::device::sim::take_audio();
    let mut audio = Vec::new();
    let collected = wait_for_device(|| {
        audio.extend(crate::device::sim::take_audio());
        audio.len() >= 48_000 * 2 / 5
    });
    crate::device::sim::capture_audio(false);
    assert!(collected, "the simulated device continued after note off");
    assert!(
        audio[48_000 * 2 / 10..].iter().all(|v| v.abs() <= 1e-5),
        "released audio stayed silent"
    );
    assert!(
        wait_for_device(|| t.sounding().is_empty() && t.peaks() == (0.0, 0.0)),
        "released: {:?}, {:?}",
        t.sounding(),
        t.peaks()
    );
}

/// Linux: while a project plays, the feeder and the device callback run at real-time priority (`crate::rt`; needs an
/// audio device and rtkit or an rtprio limit): `hidden-tests cargo test -p session --lib
/// transport::tests::audio_threads_run_realtime -- --ignored --exact --nocapture`.
#[cfg(target_os = "linux")]
#[test]
#[ignore]
fn audio_threads_run_realtime() {
    crate::rt::enable_in_tests();
    let mut project = crate::projects::test_project();
    let ch = project.channels[0].index;
    project.patterns = vec![model::Pattern {
        number: 1,
        notes: vec![model::Note {
            length: 24,
            key: 60,
            ..model::Note::step(ch, 0)
        }],
        ..Default::default()
    }];
    let t = Transport::new(None);
    t.play(&project, PlayMode::Pattern(1), 0.0);
    wait_for(|| t.seconds() >= 0.5);
    std::thread::sleep(Duration::from_millis(300));
    let threads: Vec<(i32, String, bool)> = std::fs::read_dir("/proc/self/task")
        .unwrap()
        .flatten()
        .filter_map(|e| {
            let tid: i32 = e.file_name().to_str()?.parse().ok()?;
            let name = std::fs::read_to_string(e.path().join("comm"))
                .ok()?
                .trim()
                .to_string();
            Some((tid, name, crate::rt::is_realtime(tid)))
        })
        .collect();
    t.stop();
    let rt: Vec<&str> = threads
        .iter()
        .filter(|t| t.2)
        .map(|t| t.1.as_str())
        .collect();
    let (promoted, demoted) = crate::rt::counts();
    println!(
        "real-time threads now: {rt:?}; promoted {promoted}, demoted by the safety cap {demoted}"
    );
    // A device that paces playback keeps both real-time; one that does not (the null device) lets them spin, and the
    // safety cap puts them back to normal priority instead of the kernel killing the program.
    assert!(
        promoted >= 2,
        "the feeder and the device callback were promoted: {threads:?}"
    );
    assert!(
        rt.len() + demoted >= 2,
        "each is real-time still, or was demoted: {rt:?}"
    );
}

/// Pause holds the position silently; resume continues from it; Stop rewinds.
#[test]
fn pace_history_tracks_the_block_reaching_the_device() {
    let start = Instant::now();
    let mut history = PaceHistory::default();
    let first = Pace {
        from: (0, 0.0),
        to: (480, 1.0),
        read: (0, 480),
        frames: 480,
        at: start,
        rate: 48_000,
    };
    history.push(first);
    history.push(Pace {
        from: first.to,
        to: (960, 2.0),
        read: (480, 960),
        at: start + Duration::from_millis(10),
        ..first
    });
    assert_eq!(
        history
            .at(start - Duration::from_millis(1))
            .unwrap()
            .at(start)
            .0,
        0
    );
    assert_eq!(
        history
            .at(start + Duration::from_millis(5))
            .unwrap()
            .at(start + Duration::from_millis(5))
            .0,
        240
    );
    assert_eq!(
        history
            .at(start + Duration::from_millis(15))
            .unwrap()
            .at(start + Duration::from_millis(15))
            .0,
        720
    );
    history.clear();
    assert!(history.at(start).is_none());
}

#[test]
fn display_clock_does_not_stutter_when_device_block_timestamps_jitter() {
    let start = Instant::now();
    let mut history = PaceHistory::default();
    let jitter = [0_i64, 3, -2, 2, -3];
    let mut next = 0_u64;
    let mut previous = None;
    for ms in (0..=200).step_by(4) {
        while next < 21 {
            let at_ms = (next as i64 * 10 + jitter[next as usize % jitter.len()]).max(0) as u64;
            // The callback can publish a block before it reaches the device.
            if at_ms > ms + 2 {
                break;
            }
            let tick = (next * 10) as f64;
            let frame = next * 480;
            history.push(Pace {
                from: (frame, tick),
                to: (frame + 480, tick + 10.0),
                read: (frame, frame + 480),
                frames: 480,
                at: start + Duration::from_millis(at_ms),
                rate: 48_000,
            });
            next += 1;
        }
        let position = history.display_position(start + Duration::from_millis(ms), 0.0);
        assert!(
            (position - ms as f64).abs() <= 5.0,
            "at {ms} ms: visual clock drifted to {position}"
        );
        if let Some(previous) = previous {
            let advance = position - previous;
            assert!(
                (2.5..=5.5).contains(&advance),
                "at {ms} ms: advanced {advance} ticks"
            );
        }
        previous = Some(position);
    }
}

#[test]
fn display_clock_stops_after_a_device_stall_and_respects_a_loop() {
    let start = Instant::now();
    let mut history = PaceHistory::default();
    let block = Pace {
        from: (0, 100.0),
        to: (480, 110.0),
        read: (0, 480),
        frames: 480,
        at: start,
        rate: 48_000,
    };
    history.push(block);
    assert_eq!(history.display_position(start, 0.0), 100.0);
    assert_eq!(
        history.display_position(start + Duration::from_millis(10), 0.0),
        110.0
    );
    let held = history.display_position(start + Duration::from_millis(30), 0.0);
    assert_eq!(
        held, 120.0,
        "extrapolation is bounded when blocks stop arriving"
    );
    assert_eq!(
        history.display_position(start + Duration::from_millis(40), 0.0),
        held
    );
    history.push(Pace {
        from: (480, 110.0),
        to: (960, 105.0),
        at: start + Duration::from_millis(40),
        ..block
    });
    assert_eq!(
        history.display_position(start + Duration::from_millis(40), 0.0),
        105.0,
        "a loop is a real jump"
    );
    history.push(Pace {
        from: (960, 105.0),
        to: (1440, 115.0),
        at: start + Duration::from_millis(50),
        ..block
    });
    assert_eq!(
        history.display_position(start + Duration::from_millis(50), 0.0),
        105.0
    );
    assert_eq!(
        history.display_position(start + Duration::from_millis(55), 0.0),
        110.0
    );
}

#[test]
fn display_start_moves_immediately_and_converges_with_audio_progress() {
    let at = Instant::now();
    let mut start = DisplayStart::new(at, 96.0, 1000.0);
    let device_at = at + Duration::from_millis(30);
    assert_eq!(
        start.position(at + Duration::from_millis(10), None, 96.0),
        (106.0, false)
    );
    assert_eq!(
        start.position(device_at, Some(device_at), 96.0),
        (126.0, false)
    );
    assert_eq!(
        start.position(
            device_at + Duration::from_millis(10),
            Some(device_at),
            106.0
        ),
        (131.0, false)
    );
    // A stalled device must not decay the lead and pull the playhead backwards.
    assert_eq!(
        start.position(
            device_at + Duration::from_millis(100),
            Some(device_at),
            106.0
        ),
        (131.0, false)
    );
    assert_eq!(
        start.position(
            device_at + Duration::from_millis(130),
            Some(device_at),
            156.0
        ),
        (156.0, true)
    );
    assert_eq!(
        start.position(
            device_at + Duration::from_millis(140),
            Some(device_at),
            10.0
        ),
        (10.0, true)
    );
}

#[test]
fn late_first_timestamp_does_not_jump_the_playhead() {
    let at = Instant::now();
    let mut start = DisplayStart::new(at, 0.0, 1000.0);
    assert_eq!(
        start.position(at + Duration::from_millis(45), None, 0.0),
        (45.0, false)
    );

    // The device reports a timestamp older than the last displayed frame.
    let device_at = at + Duration::from_millis(10);
    assert_eq!(
        start.position(at + Duration::from_millis(46), Some(device_at), 36.0),
        (45.0, false)
    );
    assert_eq!(
        start.position(at + Duration::from_millis(50), Some(device_at), 40.0),
        (45.0, false)
    );
    assert_eq!(
        start.position(at + Duration::from_millis(55), Some(device_at), 45.0),
        (45.0, true)
    );
}

#[test]
fn late_device_progress_is_caught_up_without_a_visible_jump() {
    let at = Instant::now();
    let mut start = DisplayStart::new(at, 0.0, 1000.0);
    assert_eq!(
        start.position(at + Duration::from_millis(10), None, 0.0),
        (10.0, false)
    );
    let device_at = at + Duration::from_millis(5);
    assert_eq!(
        start.position(at + Duration::from_millis(11), Some(device_at), 100.0),
        (12.0, false)
    );
    assert_eq!(
        start.position(at + Duration::from_millis(27), Some(device_at), 100.0),
        (44.0, false)
    );
}

#[test]
fn display_start_tracks_delayed_device_blocks_without_reversing() {
    let at = Instant::now();
    let device_at = at + Duration::from_millis(10);
    let mut pace = PaceHistory {
        display_start: Some(DisplayStart::new(at, 0.0, 1000.0)),
        ..Default::default()
    };
    let mut previous = 0.0;
    let mut next_block = 0;

    for ms in (0..=200).step_by(4) {
        let now = at + Duration::from_millis(ms);
        // The first timestamp is delivered late, then blocks arrive ahead of playback.
        while ms >= 40
            && device_at + Duration::from_millis(next_block * 10) <= now + Duration::from_millis(5)
        {
            let tick = (next_block * 10) as f64;
            let frame = next_block * 480;
            pace.push(Pace {
                from: (frame, tick),
                to: (frame + 480, tick + 10.0),
                read: (frame, frame + 480),
                frames: 480,
                at: device_at + Duration::from_millis(next_block * 10),
                rate: 48_000,
            });
            next_block += 1;
        }
        let position = pace.display_position(now, 0.0);
        assert!(
            position >= previous,
            "playhead reversed at {ms} ms: {previous} -> {position}"
        );
        assert!(
            position - previous <= 8.0 + 1e-9,
            "playhead jumped at {ms} ms: {previous} -> {position}"
        );
        previous = position;
    }
    assert!(
        pace.display_start.is_none(),
        "the device clock takes over after convergence"
    );
    assert_eq!(previous, 190.0);
}

#[test]
fn rapid_pause_and_resume_preserve_the_visible_position() {
    let at = Instant::now();
    let mut pace = PaceHistory {
        display_start: Some(DisplayStart::new(at, 96.0, 1000.0)),
        ..Default::default()
    };

    // Pause before the first device block arrives, while the visual lead is active.
    pace.pause_display(at + Duration::from_millis(10), 96.0);
    assert_eq!(pace.display_paused, Some(106.0));
    pace.resume_display(at + Duration::from_millis(100), 96.0);
    assert_eq!(
        pace.display_position(at + Duration::from_millis(100), 96.0),
        106.0
    );

    let block = Pace {
        from: (0, 96.0),
        to: (4800, 196.0),
        read: (0, 4800),
        frames: 4800,
        at: at + Duration::from_millis(130),
        rate: 48_000,
    };
    pace.push(block);
    assert_eq!(
        pace.display_position(block.at, 96.0),
        106.0,
        "waiting for audio does not rewind"
    );
    assert_eq!(
        pace.display_position(block.at + Duration::from_millis(10), 96.0),
        111.0
    );
    pace.pause_display(block.at + Duration::from_millis(10), 96.0);
    assert_eq!(
        pace.display_paused,
        Some(111.0),
        "a second pause freezes the displayed position"
    );
    pace.resume_display(block.at + Duration::from_millis(10), 96.0);
    assert_eq!(
        pace.display_position(block.at + Duration::from_millis(10), 96.0),
        111.0
    );
    assert_eq!(
        pace.display_position(block.at + Duration::from_millis(40), 96.0),
        136.0
    );
    assert!(
        pace.display_resume.is_none(),
        "the device clock takes over after convergence"
    );
}

#[test]
fn resume_reconciles_when_audio_advanced_during_pause_or_the_song_wrapped() {
    let resume = DisplayResume {
        audio_tick: 120.0,
        visual_tick: 106.0,
    };
    assert_eq!(resume.position(120.0), (106.0, false));
    assert_eq!(resume.position(134.0), (127.0, false));
    assert_eq!(resume.position(148.0), (148.0, true));
    assert_eq!(
        resume.position(5.0),
        (5.0, true),
        "a loop or seek resets the visual correction"
    );
}

#[test]
fn pause_holds_position() {
    let _sim = Sim::new();
    let mut project = crate::projects::test_project();
    let ch = project.channels[0].index;
    project.patterns = vec![model::Pattern {
        number: 1,
        notes: vec![model::Note {
            length: 24,
            key: 60,
            ..model::Note::step(ch, 0)
        }],
        ..Default::default()
    }];
    let t = Transport::new(None);
    t.play(&project, PlayMode::Pattern(1), 0.0);
    wait_for(|| t.seconds() >= 0.2);
    assert!(t.seconds() >= 0.2, "playing: {}", t.seconds());
    t.pause();
    commands_applied(&t);
    // Pause fades the engine, then its held ticks must reach the device's queue. The UI state changes
    // immediately, so waiting on `paused()` alone cannot establish that the position has settled.
    let held_at_device = || {
        t.shared.refresh_pace();
        t.shared
            .pace
            .lock()
            .is_ok_and(|p| p.at(Instant::now()).is_some_and(|p| p.from == p.to))
    };
    assert!(
        wait_for_device(held_at_device),
        "the device reached a held tick"
    );
    let at = t.seconds();
    let tick = t.tick();
    let block = t.shared.master_block.load(Ordering::Acquire);
    assert!(
        wait_for_device(
            || t.shared.master_block.load(Ordering::Acquire) >= block.saturating_add(20)
        ),
        "the device continued processing held ticks"
    );
    assert!(
        t.paused() && (t.seconds() - at).abs() < 1e-9 && (t.tick() - tick).abs() < 1e-9,
        "position held"
    );
    assert_eq!(t.peaks(), (0.0, 0.0), "silent");
    t.resume();
    assert!(
        wait_for_device(|| t.seconds() > at + 0.1),
        "the device resumed from the held position"
    );
    assert!(
        !t.paused() && t.playing() && t.seconds() > at + 0.1,
        "resumed from {at}: {}",
        t.seconds()
    );
    t.pause();
    t.stop();
    std::thread::sleep(Duration::from_millis(150));
    assert!(
        !t.playing() && t.seconds() == 0.0 && t.tick() == 0.0 && t.peaks() == (0.0, 0.0),
        "stopped = rewound"
    );
}

/// The tap sums the streams of one device block and appends the next; what is heard moves through the last block
/// with the time since the device took it.
#[test]
fn the_tap_is_heard_through_the_block() {
    let mut t = Tap::default();
    let t0 = Instant::now();
    t.push(&[0.5; 2 * 4800], 2, 1, t0, 48000);
    assert_eq!((t.total, t.heard(t0)), (4800, 0), "taken, not heard yet");
    assert_eq!(
        t.heard(t0 + Duration::from_millis(50)),
        2400,
        "half way through 100 ms"
    );
    assert_eq!(
        t.heard(t0 + Duration::from_secs(1)),
        4800,
        "not past its end"
    );
    // Live notes in the same device block: summed, not after it.
    t.push(&[0.25; 2 * 4800], 2, 1, t0, 48000);
    assert_eq!((t.total, t.l[10], t.r[4799]), (4800, 0.75, 0.75));
    t.push(
        &[0.0; 2 * 4800],
        2,
        2,
        t0 + Duration::from_millis(100),
        48000,
    );
    assert_eq!(
        (t.total, t.start, t.heard(t0 + Duration::from_millis(125))),
        (9600, 4800, 6000)
    );
    // Without a rate (no stream opened yet), everything written is heard.
    let mut u = Tap::default();
    u.push(&[0.0; 8], 2, 0, t0, 0);
    assert_eq!(u.heard(t0), 4);
}

/// The playback's position moves through the device's block over its length; a pattern that wrapped is at the end.
#[test]
fn the_position_moves_through_the_block() {
    let t0 = Instant::now();
    let p = Pace {
        from: (1000, 10.0),
        to: (5800, 14.0),
        read: (0, 4800),
        frames: 4800,
        at: t0,
        rate: 48000,
    };
    assert_eq!(p.at(t0), (1000, 10.0));
    assert_eq!(p.at(t0 + Duration::from_millis(25)), (2200, 11.0));
    assert_eq!(p.played(t0 + Duration::from_millis(25)), 1200);
    assert_eq!(
        p.at(t0 + Duration::from_millis(500)),
        (5800, 14.0),
        "held at the end until the next block"
    );
    let wrapped = Pace {
        to: (5800, 1.0),
        ..p
    };
    assert_eq!(wrapped.at(t0 + Duration::from_millis(10)).1, 1.0);
}

/// The playback's track peaks are read once the position gets to their tick; with nothing playing, all at once.
#[test]
fn track_peaks_wait_to_be_heard() {
    let mut t = TrackPeaks::default();
    t.ticks.push_back((0, vec![[0.5, 0.25]]));
    t.ticks.push_back((1000, vec![[0.75, 0.0], [0.1, 0.1]]));
    assert_eq!(t.take(Some(500)), vec![[0.5, 0.25]], "only the tick heard");
    assert_eq!(t.take(Some(900)), vec![[0.0, 0.0]], "nothing new heard");
    assert_eq!(t.take(Some(1000)), vec![[0.75, 0.0], [0.1, 0.1]]);
    t.ticks.push_back((2000, vec![[0.3, 0.3]]));
    merge(&mut t.now, &[[0.0, 0.9]]);
    assert_eq!(
        t.take(None),
        vec![[0.3, 0.9], [0.0, 0.0]],
        "stopped: everything, live notes' too"
    );
    assert_eq!(t.spare.len(), 3, "their vectors are used again");
}

#[test]
fn waveforms_follow_display_track_order() {
    let mut bins = vec![
        (48, vec![[0.1, 0.2], [0.3, 0.4], [0.5, 0.6]]),
        (96, vec![[0.0, 0.1]]),
    ];
    display_waveforms(&mut bins, &[0, 2, 1]);
    assert_eq!(bins[0].1, [[0.1, 0.2], [0.5, 0.6], [0.3, 0.4]]);
    assert_eq!(
        bins[1].1,
        [[0.0, 0.1]],
        "an old graph with a different size is left intact"
    );
}

#[test]
fn mixer_waveforms_follow_live_fader_on_simulated_output() {
    let _sim = Sim::new();
    let mut project = crate::projects::test_project();
    let channel = &project.channels[4];
    let (ch, track) = (channel.index, usize::from(channel.mixer_track));
    project.patterns = vec![model::Pattern {
        number: 1,
        notes: vec![model::Note {
            length: 384,
            key: 60,
            ..model::Note::step(ch, 0)
        }],
        ..Default::default()
    }];
    let t = Transport::new(None);
    t.set_waveforms(true);
    t.play(&project, PlayMode::Pattern(1), 0.0);
    let read_peak = || {
        let (_, _, bins) = t.take_waveforms();
        let peak = bins
            .iter()
            .filter_map(|(_, p)| p.get(track))
            .fold(0.0_f32, |v, p| v.max(p[0].abs()).max(p[1].abs()));
        t.recycle_waveforms(bins);
        peak
    };
    let mut peak = 0.0_f32;
    assert!(
        wait_for_device(|| {
            peak = peak.max(read_peak());
            peak > 0.01
        }),
        "the routed track publishes waveform peaks"
    );
    project
        .mixer
        .iter_mut()
        .find(|m| usize::from(m.index) == track)
        .unwrap()
        .volume = Some(0.0);
    t.update(&project);
    commands_applied(&t);
    let at = t.seconds();
    assert!(
        wait_for_device(|| t.seconds() >= at + 0.15),
        "the fader change reached the device"
    );
    read_peak();
    let mut saw_silence = false;
    assert!(
        wait_for_device(|| {
            if saw_silence {
                return true;
            }
            let (_, _, bins) = t.take_waveforms();
            saw_silence = !bins.is_empty()
                && bins
                    .iter()
                    .filter_map(|(_, p)| p.get(track))
                    .all(|p| p[0].abs().max(p[1].abs()) < 1e-5);
            t.recycle_waveforms(bins);
            saw_silence
        }),
        "the post-fader waveform becomes silent"
    );
    t.stop();
}

#[test]
fn channel_peaks_wait_for_the_device_and_keep_each_channel_separate() {
    let mut peaks = ChannelPeaks::default();
    peaks.tick(0, &[0.25, 0.0]);
    peaks.tick(1000, &[0.1, 0.75]);
    assert_eq!(peaks.take(Some(500)), vec![0.25, 0.0]);
    assert_eq!(peaks.take(Some(900)), vec![0.0, 0.0]);
    assert_eq!(peaks.take(Some(1000)), vec![0.1, 0.75]);
    assert_eq!(peaks.spare.len(), 2);
}

/// Linux shared mode on a sound server that takes long blocks (a tenth of a second and more at a 4096-frame
/// buffer): the position and the meter move every UI frame, not once a block (issue #160). Needs a sound server.
#[cfg(target_os = "linux")]
#[test]
#[ignore]
fn long_blocks_play_smoothly() {
    let _restore = DefaultAudio;
    crate::audio_cfg::AudioCfg {
        buffer: Some(4096),
        ..Default::default()
    }
    .apply();
    let mut project = crate::projects::test_project();
    let ch = project.channels[0].index;
    project.patterns = vec![model::Pattern {
        number: 1,
        notes: (0..16)
            .map(|i| model::Note {
                length: 12,
                key: 60,
                ..model::Note::step(ch, i * 24)
            })
            .collect(),
        ..Default::default()
    }];
    let t = Transport::new(None);
    t.play(&project, PlayMode::Pattern(1), 0.0);
    wait_for(|| t.seconds() > 0.3);
    let o = t.opened().expect("opened");
    println!("{} at {} Hz, blocks of {}", o.host, o.rate, t.block());
    // Two seconds of 60 Hz UI frames.
    let (mut ticks, mut meters, mut master) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..120 {
        std::thread::sleep(Duration::from_millis(16));
        ticks.push(t.tick());
        meters.push(t.take_peaks().0);
        master.push(t.take_track_peaks().first().map_or(0.0, |p| p[0]));
    }
    t.stop();
    let steps: Vec<f64> = ticks
        .windows(2)
        .map(|w| w[1] - w[0])
        .filter(|d| *d > -100.0)
        .collect();
    let still = steps.iter().filter(|d| **d == 0.0).count();
    let silent = meters.iter().filter(|m| **m == 0.0).count();
    let master_silent = master.iter().filter(|m| **m == 0.0).count();
    println!(
        "frames the position stood still: {still} of {}; meter readings at 0: {silent} of {}; master track's: {master_silent}",
        steps.len(),
        meters.len()
    );
    assert!(
        t.block() > 2048,
        "the server took long blocks: {}",
        t.block()
    );
    assert!(
        still <= steps.len() / 10,
        "the position moves every frame: {ticks:?}"
    );
    assert!(
        silent <= meters.len() / 10,
        "the meter reads every frame: {meters:?}"
    );
    assert!(
        master_silent <= master.len() / 10,
        "the mixer's meters read every frame: {master:?}"
    );
}

/// A device that fails while in use (unplugged, an ASIO driver asking to be reset) opens again: the playback goes on
/// from where it was heard, saying nothing when it is the same device; paused stays paused (needs an audio device).
#[test]
#[ignore]
fn a_failed_device_opens_again_and_playback_goes_on() {
    let mut project = crate::projects::test_project();
    let ch = project.channels[0].index;
    project.patterns = vec![model::Pattern {
        number: 1,
        notes: (0..8)
            .map(|i| model::Note {
                length: 24,
                key: 60,
                ..model::Note::step(ch, i * 48)
            })
            .collect(),
        ..Default::default()
    }];
    let t = Transport::new(None);
    t.play(&project, PlayMode::Pattern(1), 0.0);
    // A device opening for the first time may take a while.
    let start = Instant::now();
    while t.seconds() < 0.2 && start.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(20));
    }
    let before = t.seconds();
    assert!(before >= 0.2, "playing: {before}");
    t.fail_device();
    std::thread::sleep(Duration::from_millis(400));
    assert!(t.playing() && !t.paused(), "still playing");
    assert!(
        t.seconds() > before + 0.2,
        "goes on from {before}: {}",
        t.seconds()
    );
    assert_eq!(
        t.take_error(),
        None,
        "the same device opened again: nothing to say"
    );
    assert_eq!(t.streams(), 1, "the playback only");
    // Paused, it fails and comes back paused, at the same place.
    t.pause();
    std::thread::sleep(Duration::from_millis(150));
    let at = t.tick();
    t.fail_device();
    std::thread::sleep(Duration::from_millis(300));
    assert!(t.paused(), "paused stays paused");
    assert!((t.tick() - at).abs() < 1.0, "held at {at}: {}", t.tick());
    t.resume();
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        t.tick() > at || t.tick() < at - 1.0,
        "resumed from {at}: {}",
        t.tick()
    );
    t.stop();
}

/// An ASIO driver plays the playback at its own buffer length, and stays open once nothing plays (needs a driver:
/// `LEMON_TEST_ASIO` names it, else FL Studio ASIO or the first one installed).
#[cfg(windows)]
#[test]
#[ignore]
fn an_asio_driver_plays() {
    use crate::audio_cfg::{AudioCfg, Set};
    let drivers = crate::device::asio_drivers();
    let pick = std::env::var("LEMON_TEST_ASIO").ok().or_else(|| {
        drivers
            .iter()
            .find(|d| d.as_str() == "FL Studio ASIO")
            .or(drivers.first())
            .cloned()
    });
    let Some(name) = pick else { return };
    let _restore = DefaultAudio;
    AudioCfg::default().with(Set::Asio(name.clone())).apply();
    let mut project = crate::projects::test_project();
    let ch = project.channels[0].index;
    project.patterns = vec![model::Pattern {
        number: 1,
        notes: (0..8)
            .map(|i| model::Note {
                length: 24,
                key: 60,
                ..model::Note::step(ch, i * 48)
            })
            .collect(),
        ..Default::default()
    }];
    let t = Transport::new(None);
    // It opens before anything plays.
    let start = Instant::now();
    while t.opened().is_none() && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        t.opened().is_some_and(|o| o.host == crate::device::ASIO),
        "opened at once: {:?} {:?}",
        t.opened(),
        t.take_error()
    );
    t.play(&project, PlayMode::Pattern(1), 0.0);
    let start = Instant::now();
    while t.seconds() < 0.3 && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(20));
    }
    let error = t.take_error();
    let o = t.opened().expect("opened");
    assert_eq!(error, None);
    assert!(t.seconds() >= 0.3, "playing: {}", t.seconds());
    assert_eq!(
        (o.host, o.name.as_str()),
        (crate::device::ASIO, name.as_str())
    );
    assert!(o.fixed.is_some_and(|b| b > 0) && o.rate > 0, "{o:?}");
    assert_eq!(
        t.block(),
        o.fixed.unwrap(),
        "blocks of the driver's buffer length"
    );
    // The driver asks to be reset (a buffer length changed in its panel): it opens anew and the playback goes on.
    let (opens, before) = (t.device_opens(), t.seconds());
    t.fail_device();
    let reset = Instant::now();
    while t.seconds() < before + 0.2 && reset.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(t.device_opens() > opens, "opened anew");
    assert!(
        t.playing() && t.seconds() > before + 0.2,
        "goes on from {before}: {}",
        t.seconds()
    );
    assert_eq!(t.take_error(), None, "the same driver: nothing to say");
    // Another buffer length it takes, chosen on the Audio page: it opens at that length, and then at its own again.
    let o = t.opened().expect("opened");
    eprintln!(
        "{name}: {} Hz, {:?} frames; takes {:?} Hz and {:?} frames",
        o.rate, o.fixed, o.rates, o.sizes
    );
    assert!(
        o.rates.contains(&o.rate) || !crate::audio_cfg::RATES.contains(&o.rate),
        "its rate is among those it takes: {o:?}"
    );
    for b in [o.sizes.iter().copied().find(|&b| Some(b) != o.fixed), None] {
        if o.sizes.is_empty() {
            break;
        }
        AudioCfg::current().with(Set::Buffer(b)).apply();
        t.reopen();
        let (want, start) = (b.or(o.fixed), Instant::now());
        while t.opened().and_then(|o| o.fixed) != want && start.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(t.opened().and_then(|o| o.fixed), want, "at {b:?}");
    }
    // Its panel opens on the audio thread (a window shows: only when asked for, and kept that many seconds).
    if let Ok(s) = std::env::var("LEMON_TEST_ASIO_PANEL") {
        t.asio_panel();
        std::thread::sleep(Duration::from_millis(1500));
        assert_eq!(t.take_error(), None, "the panel opened");
        eprintln!("{name}'s panel is open");
        std::thread::sleep(Duration::from_secs_f64(s.parse().unwrap_or(0.0)));
    }
    t.stop();
}

/// Puts the default audio settings back when dropped (a test that chose others ends, or fails).
#[cfg(any(target_os = "linux", windows))]
struct DefaultAudio;

#[cfg(any(target_os = "linux", windows))]
impl Drop for DefaultAudio {
    fn drop(&mut self) {
        crate::audio_cfg::AudioCfg::default().apply();
    }
}

/// An ASIO driver that does not open gives way to the system's default device, saying so (needs an audio device).
#[cfg(windows)]
#[test]
#[ignore]
fn a_missing_asio_driver_plays_on_the_default_device() {
    use crate::audio_cfg::{AudioCfg, Set};
    let _restore = DefaultAudio;
    AudioCfg::default()
        .with(Set::Asio("No Such ASIO Driver".into()))
        .apply();
    let mut project = crate::projects::test_project();
    let ch = project.channels[0].index;
    project.patterns = vec![model::Pattern {
        number: 1,
        notes: vec![model::Note {
            length: 96,
            key: 60,
            ..model::Note::step(ch, 0)
        }],
        ..Default::default()
    }];
    let t = Transport::new(None);
    t.play(&project, PlayMode::Pattern(1), 0.0);
    let start = Instant::now();
    let mut error = None;
    while error.is_none() && start.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(20));
        error = t.take_error();
    }
    let o = t.opened();
    t.stop();
    let error = error.expect("says so");
    assert!(
        error.starts_with("Couldn't open No Such ASIO Driver: not installed; using "),
        "{error}"
    );
    let o = o.expect("opened");
    assert!(o.host != crate::device::ASIO, "a Windows device");
    assert_eq!(o.instead.as_ref(), Some(&error), "the status says so too");
}

/// Play from a position: what is heard starts there (nothing from the start is queued before the seek). New audio
/// settings move the playback to a new stream at the position heard; paused stays paused (needs an audio device).
#[test]
#[ignore]
fn playback_starts_at_its_position_and_moves_to_new_settings() {
    let mut project = crate::projects::test_project();
    let ch = project.channels[0].index;
    let bar = u32::from(project.ppq) * 4;
    let notes = (0..16)
        .map(|b| model::Note {
            length: 24,
            key: 60,
            ..model::Note::step(ch, b * bar)
        })
        .collect();
    project.patterns = vec![model::Pattern {
        number: 1,
        notes,
        ..Default::default()
    }];
    let start = f64::from(4 * bar);
    let t = Transport::new(None);
    t.play(&project, PlayMode::Pattern(1), start);
    // Every position published until it has played on a little (the device may take a while to open).
    let t0 = Instant::now();
    let mut seen = vec![t.tick()];
    while seen.last().is_some_and(|&k| k <= start + 10.0) && t0.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(1));
        seen.push(t.tick());
    }
    assert!(
        seen.iter().all(|&k| k >= start),
        "heard before the start: {:?}",
        seen.iter().find(|&&k| k < start)
    );
    assert!(seen.last().is_some_and(|&k| k > start + 10.0), "playing on");
    // A longer buffer: playback goes on from where it was, on a stream with that buffer.
    crate::audio_cfg::AudioCfg {
        buffer: Some(2048),
        ..Default::default()
    }
    .apply();
    let before = t.tick();
    t.reopen();
    std::thread::sleep(Duration::from_millis(300));
    assert!(t.playing() && !t.paused());
    assert!(t.tick() > before, "went on from {before}: {}", t.tick());
    assert_eq!(t.opened().map(|o| o.fixed), Some(Some(2048)));
    // Paused: the new stream holds the same position, silent.
    t.pause();
    std::thread::sleep(Duration::from_millis(100));
    let held = t.tick();
    crate::audio_cfg::AudioCfg::default().apply();
    t.reopen();
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        t.paused() && (t.tick() - held).abs() < 1.0,
        "held at {held}: {}",
        t.tick()
    );
    assert_eq!(t.peaks(), (0.0, 0.0), "silent");
    assert_eq!(t.opened().map(|o| o.fixed), Some(None));
    t.resume();
    std::thread::sleep(Duration::from_millis(200));
    assert!(t.tick() > held, "resumed");
    t.stop();
}

// spec: ui/settings-choices.md "Input / output: Auto close; CPU and Mixer: Smart disable, Align tick lengths,
// Resampling quality (2026-10-16)"
/// Auto close: closing the device holds a paused playback at its place with no stream open, and live notes open
/// none; opening it again goes on from there on a new stream (needs an audio device; the pattern is silent).
#[test]
#[ignore]
fn closing_the_device_holds_the_playback() {
    let mut project = crate::projects::test_project();
    project.patterns = vec![model::Pattern {
        number: 1,
        ..Default::default()
    }];
    let t = Transport::new(None);
    t.play(&project, PlayMode::Pattern(1), 0.0);
    wait_for(|| t.seconds() > 0.0);
    assert_eq!((t.take_error(), t.streams()), (None, 1), "playing");
    t.pause();
    t.close_device();
    std::thread::sleep(Duration::from_millis(200));
    let held = t.tick();
    assert!(t.paused() && held > 0.0, "paused at {held}");
    assert_eq!(t.streams(), 0, "no stream open");
    t.note_on(0, 60, 100);
    t.preview(project.clone());
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(t.streams(), 0, "a live note or a preview opens none");
    t.note_off(0, 60);
    assert!((t.tick() - held).abs() < 1e-9, "held");
    t.open_device();
    t.resume();
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        t.playing() && !t.paused() && t.tick() > held,
        "went on from {held}: {}",
        t.tick()
    );
    assert_eq!(t.streams(), 1);
    // Closed while stopped, a Play opens the output again.
    t.stop();
    t.close_device();
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(t.streams(), 0);
    t.play(&project, PlayMode::Pattern(1), 0.0);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(t.streams(), 1);
    t.stop();
}

/// The monitor tap carries what is played and goes quiet (count stops) when stopped.
#[test]
fn tap_follows_playback() {
    let _sim = Sim::new();
    let mut project = crate::projects::test_project();
    let ch = project.channels[4].index;
    project.patterns = vec![model::Pattern {
        number: 1,
        notes: vec![model::Note {
            length: 96,
            key: 60,
            ..model::Note::step(ch, 0)
        }],
        ..Default::default()
    }];
    let t = Transport::new(None);
    t.play(&project, PlayMode::Pattern(1), 0.0);
    let mut b = vec![0.0f32; 2048];
    wait_for(|| t.tap(&mut b) > 0 && b.iter().any(|v| v.abs() > 0.01));
    let n1 = t.tap(&mut b);
    assert!(n1 > 0 && b.iter().any(|v| v.abs() > 0.01), "tap has audio");
    assert!(t.sample_rate() > 0);
    t.stop();
    std::thread::sleep(Duration::from_millis(150));
    let n2 = t.tap(&mut b);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(t.tap(&mut b), n2, "no more samples after stop");
}

/// A hosted instrument with a release (and no effect behind it): Stop lets the note go and the release ring out, as
/// in FL (spec: audio/transport.md "Tails after Pause and Stop"); a Play while it rings carries it on; it is reset
/// once quiet, and nothing comes back with the next Play (on the simulated device).
#[test]
fn stop_lets_an_instruments_release_ring() {
    let _sim = Sim::new();
    use crate::prefs::RESET_PLUGINS_ON_TRANSPORT;
    use engine::Instrument;
    struct Releaser {
        level: f32,
        on: bool,
        calls: Arc<AtomicU32>,
        resets: Arc<AtomicU32>,
    }
    impl Instrument for Releaser {
        fn note_on(&mut self, _o: u32, _k: u8, _v: f32) {
            (self.level, self.on) = (0.3, true);
        }
        fn note_off(&mut self, _o: u32, _k: u8) {
            self.on = false;
        }
        fn process(&mut self, _r: u32, l: &mut [f32], r: &mut [f32]) {
            self.calls.fetch_add(1, Ordering::Relaxed);
            // Once let go of, it falls by half every 50 ms or so.
            if !self.on {
                self.level *= 0.5f32.powf(l.len() as f32 / 2400.0);
            }
            l.fill(self.level);
            r.fill(self.level);
        }
        fn active(&self) -> bool {
            self.level > 1e-6
        }
        fn reset(&mut self) {
            (self.level, self.on) = (0.0, false);
            self.resets.fetch_add(1, Ordering::Relaxed);
        }
    }
    let mut project = crate::projects::test_project();
    let ch = project.channels[0].index;
    project.channels[0].kind = model::ChannelKind::Plugin;
    project.patterns = vec![model::Pattern {
        number: 1,
        notes: vec![model::Note {
            length: 96 * 8,
            key: 60,
            ..model::Note::step(ch, 0)
        }],
        ..Default::default()
    }];
    let (calls, resets) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
    let inst = Arc::new(Mutex::new(Releaser {
        level: 0.0,
        on: false,
        calls: calls.clone(),
        resets: resets.clone(),
    }));
    let t = Transport::new(None);
    t.settings().set_check(&RESET_PLUGINS_ON_TRANSPORT, false);
    t.set_instruments(vec![(0, inst.clone() as SharedInstrument)]);
    t.play(&project, PlayMode::Pattern(1), 0.0);
    wait_for(|| t.peaks().0 > 0.05);
    assert!(inst.lock().unwrap().on, "the note is held");
    let before = resets.load(Ordering::Relaxed);
    t.stop();
    std::thread::sleep(Duration::from_millis(40));
    let (c0, ringing) = (calls.load(Ordering::Relaxed), inst.lock().unwrap().level);
    std::thread::sleep(Duration::from_millis(100));
    assert!(!inst.lock().unwrap().on, "Stop let the note go");
    assert!(
        calls.load(Ordering::Relaxed) > c0,
        "still processed after Stop"
    );
    assert!(
        ringing > 0.0 && inst.lock().unwrap().level < ringing,
        "the release falls: {ringing}"
    );
    assert_eq!(
        resets.load(Ordering::Relaxed),
        before,
        "not reset while it rings"
    );
    assert_eq!((t.state(), t.tick()), (State::Stopped, 0.0), "rewound");
    // Play while it rings: not reset (the setting is off), the pattern's note starts it again.
    t.play(&project, PlayMode::Pattern(1), 0.0);
    wait_for(|| t.seconds() > 0.0);
    assert_eq!(
        resets.load(Ordering::Relaxed),
        before,
        "Play while it rings"
    );
    t.stop();
    let t0 = Instant::now();
    while resets.load(Ordering::Relaxed) == before && t0.elapsed() < Duration::from_secs(8) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        resets.load(Ordering::Relaxed),
        before + 1,
        "reset once rung out"
    );
    assert!(!inst.lock().unwrap().active(), "no tail left to come back");
}

#[test]
fn restarting_the_same_snapshot_reuses_the_ringing_graph() {
    let _sim = Sim::new();
    use crate::prefs::RESET_PLUGINS_ON_TRANSPORT;
    struct Sustained(Arc<AtomicU32>);
    impl engine::Instrument for Sustained {
        fn note_on(&mut self, _: u32, _: u8, _: f32) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
        fn note_off(&mut self, _: u32, _: u8) {}
        fn process(&mut self, _: u32, left: &mut [f32], right: &mut [f32]) {
            left.fill(0.2);
            right.fill(0.2);
        }
        fn active(&self) -> bool {
            true
        }
    }
    let mut project = crate::projects::test_project();
    project.channels[0].kind = model::ChannelKind::Plugin;
    let ch = project.channels[0].index;
    project.patterns[0].notes = vec![model::Note {
        length: 192,
        ..model::Note::step(ch, 0)
    }];
    let project = Arc::new(project);
    let notes = Arc::new(AtomicU32::new(0));
    let t = Transport::new(None);
    t.settings().set_check(&RESET_PLUGINS_ON_TRANSPORT, false);
    t.set_instruments(vec![(0, Arc::new(Mutex::new(Sustained(notes.clone()))))]);
    t.play_shared_counted(project.clone(), PlayMode::Pattern(1), 0.0, 0);
    wait_for(|| notes.load(Ordering::Relaxed) > 0 && t.peaks().0 > 0.05);
    let before = notes.load(Ordering::Relaxed);
    t.stop();
    // The stream keeps the graph alive for its plugin tails.
    commands_applied(&t);
    t.play_shared_counted(project, PlayMode::Pattern(1), 0.0, 0);
    wait_for(|| t.shared.ringing_reuses.load(Ordering::Acquire) == 1);
    assert_eq!(t.shared.ringing_reuses.load(Ordering::Acquire), 1);
    wait_for(|| notes.load(Ordering::Relaxed) > before);
    assert!(
        notes.load(Ordering::Relaxed) > before,
        "the restarted note was sent"
    );
    t.stop();
}

/// With an editor open, the stopped playback keeps the stream while its tails ring (no live engine takes its
/// plugins over): the release goes on unbroken, with no fade and no silent gap. A key typed then plays on it, and
/// held, it keeps the plugins from being reset as quiet; let go of, they are, once quiet (on the simulated device).
#[test]
fn the_stopped_playback_keeps_the_stream_while_its_tails_ring() {
    let _sim = Sim::new();
    use crate::prefs::RESET_PLUGINS_ON_TRANSPORT;
    use engine::Instrument;
    /// A release that falls by half every 50 ms or so; any key but the song's makes no sound (a slow attack).
    struct Releaser {
        level: f32,
        on: bool,
        keys: Arc<AtomicU32>,
        resets: Arc<AtomicU32>,
    }
    impl Instrument for Releaser {
        fn note_on(&mut self, _o: u32, key: u8, _v: f32) {
            self.keys.fetch_add(1, Ordering::Relaxed);
            if key == 60 {
                (self.level, self.on) = (0.3, true);
            }
        }
        fn note_off(&mut self, _o: u32, _k: u8) {
            self.on = false;
        }
        fn process(&mut self, _r: u32, l: &mut [f32], r: &mut [f32]) {
            for (a, b) in l.iter_mut().zip(r.iter_mut()) {
                if !self.on {
                    self.level *= 0.5f32.powf(1.0 / 2400.0);
                    if self.level < 1e-7 {
                        self.level = 0.0;
                    }
                }
                (*a, *b) = (self.level, self.level);
            }
        }
        fn active(&self) -> bool {
            self.level > 0.0
        }
        fn reset(&mut self) {
            (self.level, self.on) = (0.0, false);
            self.resets.fetch_add(1, Ordering::Relaxed);
        }
    }
    let mut project = crate::projects::test_project();
    let ch = project.channels[0].index;
    project.channels[0].kind = model::ChannelKind::Plugin;
    project.patterns = vec![model::Pattern {
        number: 1,
        notes: vec![model::Note {
            length: 96 * 8,
            key: 60,
            ..model::Note::step(ch, 0)
        }],
        ..Default::default()
    }];
    let (keys, resets) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
    let inst = Arc::new(Mutex::new(Releaser {
        level: 0.0,
        on: false,
        keys: keys.clone(),
        resets: resets.clone(),
    }));
    let t = Transport::new(None);
    t.settings().set_check(&RESET_PLUGINS_ON_TRANSPORT, false);
    t.set_instruments(vec![(0, inst.clone() as SharedInstrument)]);
    // An editor is open: the live engine would take the instruments over whenever nothing holds the stream.
    t.listen(true);
    t.play(&project, PlayMode::Pattern(1), 0.0);
    wait_for(|| t.peaks().0 > 0.05);
    let before = resets.load(Ordering::Relaxed);
    crate::device::sim::capture_audio(true);
    t.stop();
    std::thread::sleep(Duration::from_millis(400));
    let heard = crate::device::sim::take_audio();
    crate::device::sim::capture_audio(false);
    // From the release's start: every frame sounds, and none jumps (it only falls, a little at a time).
    let left: Vec<f32> = heard.as_chunks::<2>().0.iter().map(|f| f[0]).collect();
    let from = left
        .iter()
        .position(|&v| v > 0.0 && v < 0.29)
        .expect("the release");
    let rest = &left[from..left.len() - 256];
    assert!(
        rest.iter().all(|&v| v > 0.0),
        "no silent frame while it rings"
    );
    let jump = rest
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0f32, f32::max);
    assert!(jump < 1e-3, "no fade or gap: a jump of {jump}");
    // A key typed now plays on the stopped playback; held, the plugins are not reset, however long it is quiet.
    let k0 = keys.load(Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(3000));
    t.note_on(0, 64, 100);
    wait_for(|| keys.load(Ordering::Relaxed) > k0);
    std::thread::sleep(RING_QUIET + Duration::from_millis(1500));
    assert_eq!(
        resets.load(Ordering::Relaxed),
        before,
        "not reset while a key is held"
    );
    t.note_off(0, 64);
    let t0 = Instant::now();
    while resets.load(Ordering::Relaxed) == before && t0.elapsed() < Duration::from_secs(8) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(
        resets.load(Ordering::Relaxed),
        before + 1,
        "reset once let go of and quiet"
    );
    t.listen(false);
}

/// The CPU panel's voices while a pattern plays and after Stop (spec: audio/voices.md §4-§5): the engine's own
/// voices (a sampler channel without a hosted instrument) and a hosted Lemon Trio's are counted; Stop leaves none.
#[test]
fn stop_ends_every_voice() {
    let _sim = Sim::new();
    let mut project = crate::projects::test_project();
    let (synth, own) = (project.channels[0].index, project.channels[1].index);
    project.channels[0].kind = model::ChannelKind::Plugin;
    let note = |ch: u16, key: u16| model::Note {
        length: 384,
        key,
        ..model::Note::step(ch, 0)
    };
    project.patterns = vec![model::Pattern {
        number: 1,
        notes: vec![note(synth, 48), note(synth, 55), note(own, 60)],
        ..Default::default()
    }];
    let mut pl = crate::plugins::Plugins::default();
    pl.available = crate::plugins::builtin();
    let osc = pl.index_of(crate::osc3::LEMON_TRIO).unwrap();
    pl.create_with(0, osc, None).unwrap();
    let t = Transport::new(None);
    t.set_instruments(vec![(0, pl.hosted[&0].plugin.clone() as SharedInstrument)]);
    t.play(&project, PlayMode::Pattern(1), 0.0);
    wait_for(|| t.seconds() > 0.0 && pl.voices() == 2 && t.engine_voices() > 0);
    assert!(t.seconds() > 0.0, "playing");
    assert_eq!(pl.voices(), 2, "the synth's chord");
    assert!(t.engine_voices() >= 1, "the engine's own voice");
    t.stop();
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        (t.engine_voices(), pl.voices()),
        (0, 0),
        "Stop ends every voice"
    );
}

/// A hosted plugin (instrument or effect) that counts its resets.
struct Counted(Arc<AtomicU32>);

impl engine::HostedEffect for Counted {
    fn process_fx(&mut self, _rate: u32, _l: &mut [f32], _r: &mut [f32]) {}
    fn reset_fx(&mut self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

impl engine::Instrument for Counted {
    fn note_on(&mut self, _o: u32, _k: u8, _v: f32) {}
    fn note_off(&mut self, _o: u32, _k: u8) {}
    fn process(&mut self, _r: u32, _l: &mut [f32], _rr: &mut [f32]) {}
    fn reset(&mut self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

/// A start of playback (Play, a jump while playing) resets the hosted instruments, and the hosted effects only
/// with "Reset plugins on transport" (spec: ui/settings-choices.md "Transport: Play truncated notes and Reset
/// plugins"); Stop sound, and the end of the tails a Stop let ring, reset both.
#[test]
fn a_start_resets_hosted_effects_only_with_the_setting() {
    let (synth, fx) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
    let hosts: Instruments = Arc::new(Mutex::new(Hosts {
        inst: vec![(
            0,
            Arc::new(Mutex::new(Counted(synth.clone()))) as SharedInstrument,
        )],
        fx: vec![(
            1,
            0,
            Arc::new(Mutex::new(Counted(fx.clone()))) as SharedEffect,
        )],
    }));
    let counts = || (synth.load(Ordering::Relaxed), fx.load(Ordering::Relaxed));
    reset_hosts(&hosts, false);
    assert_eq!(counts(), (1, 0), "off: the effect rings on");
    reset_hosts(&hosts, true);
    assert_eq!(counts(), (2, 1), "on: every hosted plugin");
    reset_instruments(&hosts);
    assert_eq!(counts(), (3, 2), "Stop");
}

/// The tails a Stop lets ring are over once the output has been quiet (below -96 dB) for `RING_QUIET`, a peak
/// starting the wait again, or after `RING_MAX` whatever they do (spec: audio/transport.md "Stop").
#[test]
fn stopped_tails_ring_until_quiet() {
    let t0 = Instant::now();
    let at = |ms: u64| t0 + Duration::from_millis(ms);
    let mut r = Ringing::new(t0);
    assert!(!r.over(0.2, at(10)), "a reverb's tail");
    assert!(!r.over(1e-6, at(20)), "quiet from here");
    assert!(!r.over(1e-6, at(20 + 2900)));
    assert!(!r.over(0.01, at(2950)), "an echo: the wait starts again");
    assert!(!r.over(0.0, at(3000)));
    assert!(!r.over(0.0, at(5900)));
    assert!(r.over(0.0, at(6000)), "quiet for {RING_QUIET:?}");
    let mut r = Ringing::new(t0);
    assert!(!r.over(0.5, at(29_990)));
    assert!(
        r.over(0.5, at(30_000)),
        "an endless feedback stops after {RING_MAX:?}"
    );
}

#[test]
fn stopping_a_builtin_reverb_rings_without_hosted_plugins() {
    let _sim = Sim::new();
    let (_, mut project) = looping_engine();
    project.mixer[0].slots[0] = Some(model::SlotPlugin {
        id: model::Id::NONE,
        name: "Fruity Reeverb 2".into(),
        state: engine::effects::reverb::Settings::default().to_state(),
    });
    let t = Transport::new(None);
    t.play(&project, PlayMode::Pattern(1), 0.0);
    assert!(
        wait_for_device(|| t.seconds() >= 0.25 && t.has_master_signal()),
        "the reverb was fed"
    );
    crate::device::sim::capture_audio(true);
    t.stop();
    commands_applied(&t);
    // Discard any samples captured before Stop was applied. Count the device's output frames instead of
    // sleeping for 200 ms, since a busy CI runner may schedule fewer callbacks during that interval.
    let _ = crate::device::sim::take_audio();
    let mut audio = Vec::new();
    let collected = wait_for_device(|| {
        audio.extend(crate::device::sim::take_audio());
        audio.len() >= 48_000 * 2 / 5
    });
    crate::device::sim::capture_audio(false);
    assert!(collected, "the simulated device continued after Stop");
    // Skip the queued playback and channel fade. The reverb should still sound on its own.
    let after_fade = audio
        .get(48_000 * 2 / 10..)
        .expect("simulated output continued");
    assert!(
        after_fade.iter().any(|v| v.abs() > 1e-5),
        "built-in reverb rings after Stop"
    );
}

#[test]
fn long_builtin_echoes_extend_the_quiet_interval() {
    let t0 = Instant::now();
    let mut ringing = Ringing::new(t0);
    ringing.quiet_for = Duration::from_secs(8);
    assert!(!ringing.over(0.0, t0));
    assert!(!ringing.over(0.0, t0 + Duration::from_secs(7)));
    assert!(
        !ringing.over(0.2, t0 + Duration::from_secs(8)),
        "an echo restarts the wait"
    );
    assert!(!ringing.over(0.0, t0 + Duration::from_secs(9)));
    assert!(ringing.over(0.0, t0 + Duration::from_secs(17)));
}

/// The same through the audio thread (needs an audio device: `cargo test -p session -- --ignored a_jump_resets`):
/// Play and a jump while playing (a Stop and a Play, as the playlist ruler and the song position slider make it,
/// or a Play while playing, as the piano roll's marker does) reset a hosted effect with "Reset plugins on
/// transport" on, not with it off; pause and resume never do; Stop does either way.
#[test]
#[ignore]
fn a_jump_resets_hosted_effects_only_with_the_setting() {
    use crate::prefs::RESET_PLUGINS_ON_TRANSPORT;
    let (_, project) = looping_engine();
    for on in [false, true] {
        let fx = Arc::new(AtomicU32::new(0));
        let t = Transport::new(None);
        t.settings().set_check(&RESET_PLUGINS_ON_TRANSPORT, on);
        t.set_effects(vec![(
            0,
            0,
            Arc::new(Mutex::new(Counted(fx.clone()))) as SharedEffect,
        )]);
        let resets = |n: u32| if on { n } else { 0 };
        t.play(&project, PlayMode::Pattern(1), 0.0);
        wait_for(|| t.seconds() > 0.0);
        assert!(t.playing() && t.take_error().is_none(), "playing");
        assert_eq!(fx.load(Ordering::Relaxed), resets(1), "Play, setting {on}");
        t.stop();
        t.play(&project, PlayMode::Pattern(1), 192.0);
        std::thread::sleep(Duration::from_millis(300));
        assert!(t.playing() && t.tick() >= 192.0, "jumped: {}", t.tick());
        assert_eq!(
            fx.load(Ordering::Relaxed),
            resets(2),
            "a jump, setting {on}"
        );
        t.play(&project, PlayMode::Pattern(1), 96.0);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(
            fx.load(Ordering::Relaxed),
            resets(3),
            "a Play while playing, setting {on}"
        );
        t.pause();
        std::thread::sleep(Duration::from_millis(100));
        t.resume();
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(
            fx.load(Ordering::Relaxed),
            resets(3),
            "pause and resume, setting {on}"
        );
        t.stop();
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(
            fx.load(Ordering::Relaxed),
            resets(3),
            "Stop lets the tail ring, setting {on}"
        );
        // The effect is silent: it is reset once it has been quiet for `RING_QUIET`.
        let t0 = Instant::now();
        while fx.load(Ordering::Relaxed) == resets(3)
            && t0.elapsed() < RING_QUIET + Duration::from_secs(2)
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(
            fx.load(Ordering::Relaxed),
            resets(3) + 1,
            "reset once quiet, setting {on}"
        );
        assert!(
            t0.elapsed() + Duration::from_millis(250) >= RING_QUIET,
            "not before"
        );
        // Stop sound, and a second Stop while tails ring, reset at once.
        t.play(&project, PlayMode::Pattern(1), 0.0);
        wait_for(|| t.seconds() > 0.0);
        t.silence();
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(
            fx.load(Ordering::Relaxed),
            resets(4) + 2,
            "Stop sound, setting {on}"
        );
        t.play(&project, PlayMode::Pattern(1), 0.0);
        wait_for(|| t.seconds() > 0.0);
        t.stop();
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(
            fx.load(Ordering::Relaxed),
            resets(5) + 2,
            "ringing, setting {on}"
        );
        t.stop();
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(
            fx.load(Ordering::Relaxed),
            resets(5) + 3,
            "a second Stop, setting {on}"
        );
    }
}

/// A delay-like effect whose tail rings on after its input: Stop lets it ring (it is processed, its output heard
/// on the monitor), Play with "Reset plugins on transport" off carries it on, and it is reset once quiet (needs an
/// audio device: `cargo test -p session -- --ignored stop_lets`).
#[test]
#[ignore]
fn stop_lets_effect_tails_ring() {
    use crate::prefs::RESET_PLUGINS_ON_TRANSPORT;
    struct Tail {
        level: f32,
        calls: Arc<AtomicU32>,
        resets: Arc<AtomicU32>,
    }
    impl engine::HostedEffect for Tail {
        fn process_fx(&mut self, _rate: u32, l: &mut [f32], r: &mut [f32]) {
            self.calls.fetch_add(1, Ordering::Relaxed);
            let input = l.iter().chain(r.iter()).fold(0.0f32, |m, s| m.max(s.abs()));
            // Rings at 0.25 while fed, then falls by half every 50 ms or so.
            self.level = if input > 1e-3 {
                0.25
            } else {
                self.level * 0.5f32.powf(l.len() as f32 / 2400.0)
            };
            l.fill(self.level);
            r.fill(self.level);
        }
        fn reset_fx(&mut self) {
            self.level = 0.0;
            self.resets.fetch_add(1, Ordering::Relaxed);
        }
    }
    let (_, project) = looping_engine();
    let (calls, resets) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
    let fx = Arc::new(Mutex::new(Tail {
        level: 0.0,
        calls: calls.clone(),
        resets: resets.clone(),
    }));
    let t = Transport::new(None);
    t.settings().set_check(&RESET_PLUGINS_ON_TRANSPORT, false);
    t.set_effects(vec![(0, 0, fx.clone() as SharedEffect)]);
    t.play(&project, PlayMode::Pattern(1), 0.0);
    wait_for(|| t.seconds() > 0.3 && fx.lock().unwrap().level > 0.2);
    assert!(fx.lock().unwrap().level > 0.2, "fed");
    t.stop();
    std::thread::sleep(Duration::from_millis(40));
    let (c0, ringing) = (calls.load(Ordering::Relaxed), fx.lock().unwrap().level);
    std::thread::sleep(Duration::from_millis(100));
    assert!(
        calls.load(Ordering::Relaxed) > c0,
        "still processed after Stop"
    );
    assert!(
        ringing > 0.0 && fx.lock().unwrap().level < ringing,
        "the tail falls: {ringing}"
    );
    assert_eq!(
        resets.load(Ordering::Relaxed),
        0,
        "not reset while it rings"
    );
    assert_eq!((t.state(), t.tick()), (State::Stopped, 0.0), "rewound");
    // Play while it rings: the tail carries on (the setting is off), fed again by the pattern.
    t.play(&project, PlayMode::Pattern(1), 0.0);
    wait_for(|| t.seconds() > 0.0);
    assert_eq!(
        resets.load(Ordering::Relaxed),
        0,
        "Play with the setting off"
    );
    t.stop();
    let t0 = Instant::now();
    while resets.load(Ordering::Relaxed) == 0 && t0.elapsed() < Duration::from_secs(8) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(resets.load(Ordering::Relaxed), 1, "reset once rung out");
    std::thread::sleep(Duration::from_millis(100));
    let c1 = calls.load(Ordering::Relaxed);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(calls.load(Ordering::Relaxed), c1, "no longer processed");
    assert_eq!(t.streams(), 1, "the stream stays, silent");
}

/// A coalesced full `Cmd::Update` (P3) jumps ahead of an earlier `Cmd::LiveEdits` (e2) in `latest`: the stale
/// live edits from before P3 must be ignored rather than clobbering P3, while later live edits (e4) still apply.
#[test]
fn coalesced_update_is_not_clobbered_by_stale_live_edits() {
    let (tx, rx) = mpsc::channel();
    let sent = Mutex::default();
    let latest = Arc::new(Mutex::new(None));
    let mut audio = Audio {
        shared: Arc::new(Shared::default()),
        latest: latest.clone(),
        applied_rev: 0,
        inst: Arc::new(Mutex::new(Hosts::default())),
        library: SampleLibrary::default(),
        prefetch: residency::Prefetch::default(),
        main: None,
        pre: None,
        preview_until: None,
        role: Role::Idle,
        parked: None,
        live_project: None,
        prepared: None,
        pend: 0,
        dirty: false,
        listen: false,
        listen_retry: false,
        closed: false,
        closing: None,
        held: None,
        rewind_at: None,
        lost: None,
        open_asio: None,
        device: OutputDevice::default(),
    };

    let mut p1 = crate::projects::test_project();
    p1.channels[0].volume = 0.5;
    let mut p2 = p1.clone();
    p2.channels[0].volume = 0.2; // live-editable level change -> Cmd::LiveEdits(rev=1, e2)
    let mut p3 = p1.clone();
    p3.tempo = Some(160.0); // structural change -> full Cmd::Update(rev=2) overwriting `latest`
    p3.channels[0].volume = 0.9;

    // Queue all three before the audio thread drains any commands (exact interleaving that raced).
    enqueue_update(&sent, &latest, &tx, &Arc::new(p1));
    enqueue_update(&sent, &latest, &tx, &Arc::new(p2));
    enqueue_update(&sent, &latest, &tx, &Arc::new(p3.clone()));

    while let Ok(cmd) = rx.try_recv() {
        audio.command(cmd);
    }
    let got = audio.live_project.as_ref().expect("P3 loaded");
    assert_eq!(got.tempo, Some(160.0));
    assert_eq!(
        got.channels[0].volume, 0.9,
        "P3 must not be clobbered by stale LiveEdits from P2"
    );

    // Subsequent live edits based on P3 (rev=2) still apply normally.
    let mut p4 = p3.clone();
    p4.channels[0].volume = 0.75;
    enqueue_update(&sent, &latest, &tx, &Arc::new(p4));
    while let Ok(cmd) = rx.try_recv() {
        audio.command(cmd);
    }
    assert_eq!(
        audio.live_project.as_ref().unwrap().channels[0].volume,
        0.75
    );
}

/// File Browser / clip audition (`preview_for`) routes through the unified Master Bus so toolbar meters,
/// scope/analyzer tap, and Mixer Master track peaks respond without starting main transport.
#[test]
fn preview_feeds_master_monitor_without_moving_transport() {
    let _sim = Sim::new();
    let mut project = crate::projects::test_project();
    let ch = project.channels[0].index;
    project.patterns = vec![model::Pattern {
        number: 1,
        notes: (0..4)
            .map(|i| model::Note {
                length: 24,
                key: 60,
                ..model::Note::step(ch, i * 24)
            })
            .collect(),
        ..Default::default()
    }];
    let t = Transport::new(None);
    t.preview_for(project, Some(Duration::from_millis(250)));
    let mut buf = [0.0f32; 512];
    // Peaks describe only the latest device block. The tap retains older audible blocks.
    let mut monitored = false;
    let mut preview_peak = 0.0f32;
    wait_for(|| {
        let (pl, pr) = t.take_peaks();
        preview_peak = preview_peak.max(t.take_preview_peak());
        monitored =
            (pl > 0.0 || pr > 0.0) && t.tap(&mut buf) > 0 && buf.iter().any(|v| v.abs() > 1e-4);
        monitored && preview_peak > 0.0
    });
    assert!(monitored, "Master monitor peaks must reflect preview audio");
    assert!(
        preview_peak > 0.0,
        "browser activity must use the delivered preview signal"
    );
    let track_peaks = t.take_track_peaks();
    assert!(
        track_peaks
            .first()
            .is_some_and(|p| p[0] > 0.0 || p[1] > 0.0),
        "Mixer Master track must reflect preview audio"
    );
    assert!(!t.playing(), "audition must not start main transport");
    assert_eq!(t.tick(), 0.0, "audition must not move main playhead");
}

#[test]
fn master_telemetry_publishes_lock_free_without_delay() {
    use crate::device::MasterTap;
    let t = Transport::new(None);
    let tap = MasterBusTap(t.shared.clone());
    tap.on_block(&[0.5, -0.25, 0.5, -0.25], 2, 1, Instant::now());
    assert!(t.has_master_signal());
    let (pl, pr) = t.take_peaks();
    let (rl, rr) = t.rms_peaks();
    assert!((pl - 0.5).abs() < 1e-6 && (pr - 0.25).abs() < 1e-6);
    assert!((rl - 0.5).abs() < 1e-6 && (rr - 0.25).abs() < 1e-6);
    tap.on_block(&[0.0, 0.0, 0.0, 0.0], 2, 2, Instant::now());
    assert!(!t.has_master_signal());
    assert_eq!(t.take_peaks(), (0.0, 0.0));
    assert_eq!(t.rms_peaks(), (0.0, 0.0));
}

#[test]
fn master_telemetry_preserves_transient_clips_and_detects_inter_sample_peaks() {
    use crate::device::MasterTap;
    let t = Transport::new(None);
    let tap = MasterBusTap(t.shared.clone());

    // Block 1 has a brief > 0 dBFS transient; block 2 is quiet before UI reads `take_peaks()`.
    tap.on_block(&[1.4, -0.5, 0.2, 0.1], 2, 1, Instant::now());
    tap.on_block(&[0.15, 0.1, 0.1, 0.05], 2, 2, Instant::now());
    let (pl, pr) = t.take_peaks();
    assert!(
        (pl - 1.4).abs() < 1e-6,
        "transient > 0 dBFS peak lost: {pl}"
    );
    assert!((pr - 0.5).abs() < 1e-6, "transient R peak lost: {pr}");
    assert_eq!(t.take_master_clipped_samples(), 1);

    // Phase-shifted fs/4 sine at amplitude 1.2: sample values are +/-0.8485 (< 0 dBFS),
    // while inter-sample true peak exceeds 1.0 (> 0 dBTP).
    let s = 1.2 * std::f32::consts::FRAC_1_SQRT_2;
    let isp_block: Vec<f32> = (0..16)
        .flat_map(|i| {
            let v = match i % 4 {
                0 | 1 => s,
                _ => -s,
            };
            [v, v]
        })
        .collect();
    tap.on_block(&isp_block, 2, 3, Instant::now());
    let (sp_l, _) = t.take_peaks();
    let (tp_l, _) = t.take_true_peaks();
    assert!(sp_l < 0.9, "sample peak should stay below 0 dBFS: {sp_l}");
    assert!(
        tp_l > 1.05,
        "4x oversampled true peak must detect inter-sample > 0 dBTP crest: {tp_l}"
    );
    assert_eq!(
        t.master_clipped_samples(),
        0,
        "no individual sample exceeded 1.0"
    );

    let mut mon = crate::monitor::Monitor::default();
    let now = Instant::now();
    mon.update(now, 48_000, || (sp_l, sp_l), |_| 1);
    assert!(!mon.clipped(0), "sample peak alone is below 0 dBFS");
    assert!(mon.note_true_peaks(now, (tp_l, tp_l)));
    assert!(
        mon.clipped(0),
        "inter-sample peak > 1.0 must trip Master clip indicator"
    );
}

#[test]
fn mixer_master_meter_reflects_main_volume_and_master_mute() {
    let mut project = crate::projects::test_project();
    let ch = project.channels[0].index;
    project.patterns = vec![model::Pattern {
        number: 1,
        notes: vec![model::Note {
            length: 96,
            key: 60,
            ..model::Note::step(ch, 0)
        }],
        ..Default::default()
    }];
    let render_peaks = |main_volume: u16, master_on: bool| -> [f32; 2] {
        let mut p = project.clone();
        p.main_volume = Some(main_volume);
        p.mixer[0].enabled = master_on;
        let mut lib = SampleLibrary::new(None);
        let mut e = Engine::new(&p, &mut lib, 48_000, PlayMode::Pattern(1));
        let mut out = vec![0.0f32; 4096 * 2];
        e.process(&mut out);
        let mut peaks = Vec::new();
        e.take_track_peaks(&mut peaks);
        peaks[0]
    };
    let unity = render_peaks(model::Project::MAIN_VOLUME_DEFAULT, true);
    let half = render_peaks(6400, true);
    let muted = render_peaks(model::Project::MAIN_VOLUME_DEFAULT, false);
    let g = dsp::level::curve(6400.0 * dsp::level::R12800);
    assert!(unity[0] > 0.01);
    assert!(
        (half[0] - unity[0] * g).abs() < 1e-4,
        "Master meter must reflect main_volume ({half:?} vs {unity:?})"
    );
    assert_eq!(
        muted,
        [0.0, 0.0],
        "Master meter must read 0.0 when Master is muted"
    );
}

/// Real-time playback stress test: rapid parameter/EQ edits, structural clip moves / undo-like updates,
/// and live MIDI note triggering complete without engine underruns or stuck notes.
#[test]
fn live_edits_eq_channel_switch_and_undo_keep_audio_running_without_engine_underruns_or_stuck_notes()
 {
    let _sim = Sim::with_block(1024);
    let mut project = crate::projects::test_project();
    let tpl = project.channels[0].clone();
    project.channels.push(model::Channel { index: 1, ..tpl });
    project.patterns = vec![model::Pattern {
        number: 1,
        notes: vec![model::Note {
            length: 192,
            key: 60,
            ..model::Note::step(0, 0)
        }],
        ..Default::default()
    }];
    if project.arrangements.is_empty() {
        project.arrangements.push(model::default_arrangement());
    }
    project.arrangements[0]
        .clips
        .push(model::Clip::new(0, 384, 0, model::ClipSource::Pattern(1)));
    let initial = project.clone();

    let t = Transport::new(None);
    t.update(&project);
    wait_for(|| t.shared.prepared_ready.load(Ordering::Acquire) > 0);
    t.play(&project, PlayMode::Song, 0.0);
    wait_for(|| t.playing() && t.tick() > 4.0);
    assert!(t.playing() && t.tick() > 4.0, "playback started");
    crate::device::sim::record(Vec::new());
    let drops_before = t.drops();

    // Rapid live EQ, mixer volume, and pan updates during playback.
    for step in 0..8 {
        let mut edited = project.clone();
        edited.mixer[0].volume = Some(0.5 + f64::from(step) * 0.04);
        edited.mixer[0].pan = Some(-0.2 + f64::from(step) * 0.05);
        edited.mixer[0].eq[0][1] = 200 * step - 600;
        t.update(&edited);
        std::thread::sleep(Duration::from_millis(8));
    }

    // Structural clip move followed by revert (simulating live Undo during playback).
    let mut moved = project.clone();
    moved.arrangements[0].clips[0].position = 96;
    t.update(&moved);
    std::thread::sleep(Duration::from_millis(20));
    t.update(&initial);
    std::thread::sleep(Duration::from_millis(20));

    // Trigger live notes on channel 0 and channel 1, then release cleanly (no stuck notes).
    t.note_on(0, 64, 100);
    t.note_on(1, 67, 100);
    std::thread::sleep(Duration::from_millis(30));
    t.note_off(0, 64);
    t.note_off(1, 67);
    std::thread::sleep(Duration::from_millis(60));

    commands_applied(&t);
    let recording = crate::device::sim::take();
    let drops = t.drops();
    assert_eq!(
        drops.feeder, drops_before.feeder,
        "the feeder must keep the device queue filled"
    );
    assert_eq!(
        drops.plugin, drops_before.plugin,
        "hosted plugins must not miss ticks"
    );
    assert!(
        !t.plugin_late(),
        "live edits/EQ/undo must not trigger missed plugin deadlines"
    );
    let config = recording.config.expect("simulated device configuration");
    let period =
        Duration::from_nanos(u64::from(config.block) * 1_000_000_000 / u64::from(config.rate));
    assert!(
        recording.blocks.iter().any(|block| block.peak > SILENT),
        "the device must receive audible output"
    );
    for block in recording.blocks.iter().filter(|block| block.xrun) {
        // Hosted runners can wake the simulated device late. A callback that
        // itself takes a full block period is still a processing failure.
        assert!(
            block.took < period && block.late.saturating_add(block.took) > period,
            "simulated callback exceeded its processing budget: {block:?}, period {period:?}"
        );
    }
    t.stop();
    wait_for(|| !t.playing());
    wait_for(|| t.sounding().is_empty());
    assert!(
        t.sounding().is_empty(),
        "all live and sequence notes must release without stuck voices"
    );
}

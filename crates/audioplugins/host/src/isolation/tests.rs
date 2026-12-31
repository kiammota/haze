// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;
use crate::{Kind, MenuItem};

#[test]
fn offline_blocks_wait_for_control_but_live_blocks_do_not() {
    let plugin = Mutex::new(());
    let shutdown = AtomicU32::new(0);
    let control = plugin.lock().unwrap();
    assert!(lock_plugin_for_block(&plugin, false, &shutdown, Duration::from_secs(1)).is_none());
    assert!(lock_plugin_for_block(&plugin, true, &shutdown, Duration::from_millis(1)).is_none());
    drop(control);
    assert!(lock_plugin_for_block(&plugin, true, &shutdown, Duration::from_secs(1)).is_some());
}

#[test]
fn offline_block_resumes_after_control_releases_the_plugin() {
    let plugin = Mutex::new(());
    let shutdown = AtomicU32::new(0);
    std::thread::scope(|scope| {
        let control = plugin.lock().unwrap();
        let (started, ready) = mpsc::channel();
        let plugin = &plugin;
        let shutdown = &shutdown;
        let waiter = scope.spawn(move || {
            started.send(()).unwrap();
            lock_plugin_for_block(plugin, true, shutdown, Duration::from_secs(1)).is_some()
        });
        ready.recv().unwrap();
        drop(control);
        assert!(waiter.join().unwrap());
    });
}

fn test_state(stopped: bool) -> Arc<ProcessState> {
    Arc::new(ProcessState {
        format: Format::Clap,
        audio: Arc::new(SharedMemory::create("test").unwrap()),
        remote: Mutex::new(RemoteState::default()),
        parameters: Mutex::new(ParamBridge::default()),
        editor: Mutex::new(RemoteEditor::default()),
        attention: Arc::new(Attention::default()),
        status: AtomicU8::new(if stopped {
            STATUS_CRASHED
        } else {
            STATUS_RUNNING
        }),
        stopped: AtomicBool::new(stopped),
        exit_code: AtomicU32::new(STOPPED_CODE),
        pending_since_ms: AtomicU64::new(0),
        last_response_ms: AtomicU64::new(now_ms()),
        worker_rss_kb: AtomicU64::new(0),
        worker_pid: AtomicU32::new(0),
        request_lock: Mutex::new(()),
        request_inflight: AtomicBool::new(false),
        snapshot_pending: AtomicBool::new(false),
        snapshot_dirty: AtomicBool::new(true),
        text_pending: AtomicBool::new(false),
        text_cache: Mutex::new(HashMap::new()),
        reply: Mutex::new(None),
        reply_ready: Condvar::new(),
        latency: AtomicU32::new(0),
        tail: AtomicU32::new(0),
        instance_id: 1,
        started: Instant::now(),
        config: IsolationConfig::default(),
        stderr_tail: Mutex::new(String::new()),
    })
}

fn test_plugin(process: ProcessControl) -> IsolatedPlugin {
    let attention = process.state.attention.clone();
    IsolatedPlugin::new(
        Format::Clap,
        PathBuf::new(),
        Descriptor {
            format: Format::Clap,
            id: "test".into(),
            name: "test".into(),
            vendor: "Haze".into(),
            version: "1".into(),
            features: Vec::new(),
            kind: Kind::Instrument,
            path: PathBuf::new(),
        },
        process,
        IsolationConfig::default(),
        attention,
    )
}

#[test]
fn remote_values_follow_metadata_replacement_and_unknown_ids() {
    let mut remote = RemoteState::default();
    remote.replace_values(vec![(42, 0.1), (7, 0.2)]);
    assert_eq!(remote.set_value(42, 0.3), Some(true));
    assert_eq!(remote.set_value(42, 0.3), Some(false));
    assert_eq!(remote.set_value(99, 0.5), None);
    remote.replace_values(vec![(7, 0.4), (99, 0.5)]);
    assert_eq!(remote.value(42), None);
    assert_eq!(remote.value(7), Some(0.4));
    assert_eq!(remote.set_value(99, 0.6), Some(true));
    assert_eq!(remote.value(99), Some(0.6));
}

fn check_preset_event_bursts(cycles: usize) {
    let state = test_state(false);
    state.audio.header().shutdown.store(1, Ordering::Release);
    state
        .remote
        .lock()
        .unwrap()
        .replace_values((0..2983).map(|id| (id, 0.0)).collect());
    state.parameters.lock().unwrap().submitted(17, 1);
    let mut frames = Vec::new();
    for cycle in 0..cycles {
        let value = if cycle % 2 == 0 { 0.25 } else { 0.75 };
        let events: Vec<_> = (0..2983).map(|id| ParamEvent::Value(id, value)).collect();
        write_frame(
            &mut frames,
            MSG_PARAM_EVENTS,
            &param_bridge::encode_events(&events),
        )
        .unwrap();
    }
    let start = Instant::now();
    control_reader(frames.as_slice(), state.clone());
    let remote = state.remote.lock().unwrap();
    let expected = if cycles.is_multiple_of(2) { 0.75 } else { 0.25 };
    assert_eq!(
        remote.value(17),
        Some(0.0),
        "pending host edits take precedence"
    );
    assert_eq!(remote.value(2982), Some(expected));
    assert_eq!(remote.edited_values.len(), 2982);
    eprintln!("{cycles} batches of 2983 events in {:?}", start.elapsed());
}

#[test]
fn preset_events_update_remote_values() {
    check_preset_event_bursts(3);
}

#[test]
#[ignore = "preset burst stress test"]
fn preset_event_burst_stress() {
    check_preset_event_bursts(300);
}

#[test]
fn timed_out_requests_do_not_kill_the_worker_or_consume_a_later_reply() {
    let state = test_state(false);
    let (tx, rx) = mpsc::sync_channel(4);
    let control = ProcessControl {
        tx: Some(tx),
        state: state.clone(),
        monitor: None,
        writer: None,
        reader: None,
    };
    assert!(
        control
            .request_with_timeout(ControlCommand::Activate(48_000), Duration::from_millis(10))
            .is_none()
    );
    assert!(!state.stopped.load(Ordering::Acquire));
    assert!(matches!(
        rx.try_recv(),
        Ok(ControlCommand::Activate(48_000))
    ));
    assert!(control.request(ControlCommand::Activate(44_100)).is_none());
    assert!(rx.try_recv().is_err());

    // Feed the abandoned reply before allowing another request.
    state.audio.header().shutdown.store(1, Ordering::Release);
    let mut response = Vec::new();
    write_frame(&mut response, MSG_REQUEST_FAILED, &[]).unwrap();
    control_reader(response.as_slice(), state.clone());
    assert!(!state.request_inflight.load(Ordering::Acquire));
    let reader_state = state.clone();
    let worker = std::thread::spawn(move || {
        assert!(matches!(
            rx.recv().unwrap(),
            ControlCommand::Activate(44_100)
        ));
        let mut response = Vec::new();
        write_frame(&mut response, MSG_COMPLETE, &[]).unwrap();
        control_reader(response.as_slice(), reader_state);
    });
    assert!(matches!(
        control.request(ControlCommand::Activate(44_100)),
        Some(ControlReply::Complete)
    ));
    worker.join().unwrap();
}

#[test]
fn offline_mode_waits_for_the_configured_control_deadline() {
    let state = test_state(false);
    let (tx, rx) = mpsc::sync_channel(1);
    let mut plugin = test_plugin(ProcessControl {
        tx: Some(tx),
        state: state.clone(),
        monitor: None,
        writer: None,
        reader: None,
    });
    plugin.config.control_timeout = Duration::from_secs(2);
    let worker = std::thread::spawn(move || {
        assert!(matches!(rx.recv().unwrap(), ControlCommand::RenderMode(_)));
        std::thread::sleep(Duration::from_millis(300));
        state.audio.header().shutdown.store(1, Ordering::Release);
        let mut response = Vec::new();
        write_frame(&mut response, MSG_COMPLETE, &[]).unwrap();
        control_reader(response.as_slice(), state);
    });
    let offline = engine::RenderMode::Offline { high_quality: true };
    plugin.set_plugin_render_mode(offline);
    assert_eq!(plugin.render_mode, offline);
    worker.join().unwrap();
}

#[test]
fn cached_state_is_returned_without_waiting_for_the_worker() {
    let state = test_state(false);
    state.remote.lock().unwrap().state = vec![1, 2, 3];
    let (tx, rx) = mpsc::sync_channel(1);
    let plugin = test_plugin(ProcessControl {
        tx: Some(tx),
        state,
        monitor: None,
        writer: None,
        reader: None,
    });
    assert_eq!(plugin.cached_state(), Some(vec![1, 2, 3]));
    assert!(matches!(rx.try_recv(), Ok(ControlCommand::Snapshot)));
    assert_eq!(plugin.cached_state(), Some(vec![1, 2, 3]));
    assert!(rx.try_recv().is_err());
}

#[test]
fn control_pause_rejects_new_audio_and_releases_on_timeout() {
    let state = test_state(false);
    let mut plugin = test_plugin(ProcessControl {
        tx: None,
        state: state.clone(),
        monitor: None,
        writer: None,
        reader: None,
    });
    let pause = pause_audio(&state.audio, Duration::from_millis(10)).unwrap();
    assert!(!plugin.submit_audio((0, 0), 48_000, &[0.0; 8], &[0.0; 8], None, false));
    drop(pause);
    assert!(plugin.submit_audio((0, 0), 48_000, &[0.0; 8], &[0.0; 8], None, false));
    state.audio.header().slots[0]
        .state
        .store(PROCESSING, Ordering::Release);
    assert!(pause_audio(&state.audio, Duration::ZERO).is_err());
    assert_eq!(
        state.audio.header().control_paused.load(Ordering::Acquire),
        0
    );
}

#[test]
fn worker_activity_is_cleared_after_callback() {
    let audio = SharedMemory::create("activity-test").unwrap();
    {
        let _activity = WorkerActivity::enter(&audio, ACTIVITY_EDITOR);
        assert_eq!(
            audio.header().main_activity.load(Ordering::Acquire),
            ACTIVITY_EDITOR
        );
    }
    assert_eq!(audio.header().main_activity.load(Ordering::Acquire), 0);
}

#[test]
fn background_flush_can_be_polled_while_audio_is_busy() {
    let audio = SharedMemory::create("background-flush-test").unwrap();
    let (work, receiver) = mpsc::sync_channel(1);
    let done = start_audio_task(&audio, &work, AudioTask::Flush)
        .unwrap()
        .unwrap();
    let (task, finished) = receiver.try_recv().unwrap();
    assert!(matches!(task, AudioTask::Flush));
    assert!(matches!(done.try_recv(), Err(mpsc::TryRecvError::Empty)));
    // The message thread can continue dispatching callbacks before audio completes.
    finished.send(()).unwrap();
    assert!(done.try_recv().is_ok());
    drop(receiver);
    assert!(start_audio_task(&audio, &work, AudioTask::Flush).is_err());
}

#[test]
fn shared_audio_mapping_validates_protocol_and_has_bounded_slots() {
    let mapping = SharedMemory::create("unit").unwrap();
    assert_eq!(mapping.header().magic, shm::MAGIC);
    assert_eq!(mapping.header().version, shm::VERSION);
    assert_eq!(mapping.header().slots.len(), SLOT_COUNT);
    assert!(
        mapping
            .header()
            .slots
            .iter()
            .all(|slot| slot.state.load(Ordering::Relaxed) == EMPTY)
    );
    let helper_mapping = SharedMemory::open(&mapping.path).unwrap();
    mapping.header().shutdown.store(1, Ordering::Release);
    assert_eq!(helper_mapping.header().shutdown.load(Ordering::Acquire), 1);
}

#[test]
fn fallback_smoother_fades_instruments_to_silence_and_effects_to_bypass_without_clicks() {
    let mut inst = FallbackSmoother::new(8);
    let mut l = [1.0f32; 16];
    let mut r = [-1.0f32; 16];
    inst.apply_wet(&mut l, &mut r, None);
    // Sudden crash -> instrument fades smoothly from 1.0 -> 0.0 over 8 frames
    let mut l2 = [0.0f32; 16];
    let mut r2 = [0.0f32; 16];
    inst.apply_fallback(&mut l2, &mut r2, false);
    assert!(
        l2[0] > 0.8 && l2[0] < 1.0,
        "first sample ramps smoothly: {}",
        l2[0]
    );
    assert!(l2[3] > 0.4 && l2[3] < 0.6);
    assert_eq!(l2[7], 0.0);
    assert_eq!(l2[15], 0.0);
    assert_eq!(r2[15], 0.0);

    // Effect crossfade from wet 0.0 to dry 1.0 over 8 frames
    let mut fx = FallbackSmoother::new(8);
    let mut wet_l = [0.0f32; 8];
    let mut wet_r = [0.0f32; 8];
    fx.apply_wet(&mut wet_l, &mut wet_r, None);
    let mut dry_l = [1.0f32; 16];
    let mut dry_r = [1.0f32; 16];
    fx.apply_fallback(&mut dry_l, &mut dry_r, true);
    assert!((dry_l[0] - 0.125).abs() < 1e-5);
    assert!((dry_l[7] - 1.0).abs() < 1e-5);
    assert_eq!(dry_l[15], 1.0);
}

#[test]
fn restart_tracker_blocks_infinite_restart_loops() {
    let mut tracker = RestartTracker::new(3, Duration::from_secs(30));
    assert!(tracker.try_record_restart().is_ok());
    assert!(tracker.try_record_restart().is_ok());
    assert!(tracker.try_record_restart().is_ok());
    let blocked = tracker.try_record_restart();
    assert!(blocked.is_err());
    assert!(tracker.blocked_for_secs().is_some());
    assert_eq!(tracker.total_restarts(), 3);
}

#[test]
fn protocol_frames_descriptors_and_menus_round_trip() {
    let mut bytes = Vec::new();
    write_frame(&mut bytes, CMD_LOAD_STATE, b"state").unwrap();
    assert_eq!(
        read_frame(&mut bytes.as_slice()).unwrap(),
        (CMD_LOAD_STATE, b"state".to_vec())
    );
    bytes[4] = 99;
    assert!(read_frame(&mut bytes.as_slice()).is_err());

    let descs = vec![Descriptor {
        format: Format::Vst3,
        id: "0123456789ABCDEF0123456789ABCDEF".into(),
        name: "TestSynth".into(),
        vendor: "Haze".into(),
        version: "1.0".into(),
        features: vec!["Instrument".into(), "Synth".into()],
        kind: Kind::Instrument,
        path: PathBuf::from("/plugins/test.vst3"),
    }];
    let enc = encode_descriptors(&descs).unwrap();
    assert_eq!(decode_descriptors(&enc).unwrap(), descs);

    let menu = Menu {
        id: 7,
        at: (100, 200),
        items: vec![
            MenuItem::Entry {
                label: "Automate".into(),
                pick: 1,
                enabled: true,
                checked: false,
            },
            MenuItem::Separator,
            MenuItem::Sub {
                label: "More".into(),
                items: vec![MenuItem::Entry {
                    label: "Reset".into(),
                    pick: 2,
                    enabled: true,
                    checked: true,
                }],
            },
        ],
    };
    let enc_menu = encode_menu(&menu).unwrap();
    assert_eq!(decode_menu(&enc_menu).unwrap(), menu);
}

#[test]
fn param_bridge_rejects_stale_replies_and_invalid_values() {
    let mut bridge = ParamBridge::default();
    let first = bridge.next_request();
    bridge.submitted(9, first);
    let second = bridge.next_request();
    bridge.submitted(9, second);
    let stale = ParamResult {
        request: first,
        id: 9,
        accepted: true,
        value: Some(0.1),
    };
    assert!(!bridge.complete(&stale));
    assert!(!bridge.receive(ParamEvent::Value(9, 0.1)));
    let fresh = ParamResult {
        request: second,
        ..stale
    };
    assert!(bridge.complete(&fresh));
    assert!(bridge.receive(ParamEvent::Value(9, 0.8)));
    assert_eq!(bridge.take_events(), vec![ParamEvent::Value(9, 0.8)]);

    assert!(
        param_bridge::decode_events(&param_bridge::encode_events(&[ParamEvent::Value(
            1,
            f64::NAN
        )]))
        .is_err()
    );
}

#[test]
fn stopped_helper_uses_nonblocking_instrument_and_effect_fallbacks() {
    let mut plugin = test_plugin(ProcessControl {
        tx: None,
        state: test_state(true),
        monitor: None,
        writer: None,
        reader: None,
    });
    let mut left = [1.0; 128];
    let mut right = [1.0; 128];
    plugin.render(48_000, &mut left, &mut right, &mut [], None, false, false);
    assert_eq!(left[127], 0.0);
    assert_eq!(right[127], 0.0);

    left.fill(0.5);
    right.fill(-0.5);
    plugin.render(48_000, &mut left, &mut right, &mut [], None, true, false);
    assert_eq!(left[127], 0.5);
    assert_eq!(right[127], -0.5);
    assert!(matches!(plugin.health(), PluginHealth::Crashed { .. }));
}

#[test]
fn isolated_editor_opens_resizes_and_closes_without_blocking_host() {
    let state = test_state(false);
    state.editor.lock().unwrap().supported = true;
    let (tx, rx) = mpsc::sync_channel(4);
    let mut plugin = test_plugin(ProcessControl {
        tx: Some(tx),
        state: state.clone(),
        monitor: None,
        writer: None,
        reader: None,
    });
    let parent = std::ptr::dangling_mut::<c_void>();
    assert!(plugin.open_editor(parent, 1.0).is_ok());
    assert!(plugin.editor_open());
    assert_eq!(plugin.editor_size(), None);
    assert!(matches!(rx.try_recv().unwrap(), ControlCommand::Snapshot));
    assert!(matches!(
        rx.try_recv().unwrap(),
        ControlCommand::OpenEditor { .. }
    ));

    let mut response = Vec::new();
    let mut size = 640u32.to_le_bytes().to_vec();
    size.extend_from_slice(&480u32.to_le_bytes());
    write_frame(&mut response, MSG_EDITOR_OPENED, &size).unwrap();
    state.audio.header().shutdown.store(1, Ordering::Release);
    control_reader(response.as_slice(), state.clone());
    assert_eq!(plugin.editor_size(), Some((640, 480)));

    plugin.close_editor();
    assert!(plugin.editor_open());
    assert!(matches!(
        rx.try_recv().unwrap(),
        ControlCommand::CloseEditor
    ));
    response.clear();
    write_frame(&mut response, MSG_EDITOR_CLOSED, &[]).unwrap();
    control_reader(response.as_slice(), state);
    assert!(!plugin.editor_open());
    assert_eq!(plugin.editor_size(), None);
}

#[test]
fn transport_round_trips_loop_and_playing_flags() {
    let original = TransportInfo {
        playing: true,
        tempo: 128.0,
        frame: 33,
        beats: 4.5,
        bar_start: 4.0,
        bar: 2,
        numerator: 7,
        denominator: 8,
        looping: Some((4.0, 8.0)),
    };
    assert_eq!(TransportInfo::from(WireTransport::from(original)), original);
}

#[test]
fn pipeline_delay_scales_without_fixed_512_floor_and_is_monotonic() {
    // 48 kHz: 32/64/128f use 2 blocks (< 4.5ms period); 256/512f use 1 block (>= 4.5ms period).
    assert_eq!(compute_pipeline_delay(32, 48_000), 64);
    assert_eq!(compute_pipeline_delay(64, 48_000), 128);
    assert_eq!(compute_pipeline_delay(128, 48_000), 256);
    assert_eq!(compute_pipeline_delay(256, 48_000), 256);
    assert_eq!(compute_pipeline_delay(512, 48_000), 512);

    // 96 kHz: 256f period is 2.67ms (< 4.5ms) -> 2 blocks (512f); 512f period is 5.33ms -> 1 block (512f).
    assert_eq!(compute_pipeline_delay(64, 96_000), 128);
    assert_eq!(compute_pipeline_delay(256, 96_000), 512);
    assert_eq!(compute_pipeline_delay(512, 96_000), 512);
}

#[test]
fn isolated_plugin_tracks_wrapper_levels_for_engine() {
    let mut plugin = test_plugin(ProcessControl {
        tx: None,
        state: test_state(true),
        monitor: None,
        writer: None,
        reader: None,
    });
    assert!(!engine::Instrument::wrapper_levels(&plugin));
    assert!(HostPlugin::use_wrapper_levels(&mut plugin));
    assert!(engine::Instrument::wrapper_levels(&plugin));
}

/// Simulate a worker that completes submitted blocks between host callbacks.
fn complete_test_slots(plugin: &IsolatedPlugin) {
    complete_test_audio(&plugin.process.state.audio);
}

fn complete_test_audio(audio: &SharedMemory) {
    for (index, slot) in audio.header().slots.iter().enumerate() {
        if slot
            .state
            .compare_exchange(READY, PROCESSING, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            continue;
        }
        // SAFETY: the test worker owns the PROCESSING slot.
        let data = unsafe { &mut *audio.data_ptr(index) };
        for frame in 0..data.frames as usize {
            data.output[0][frame] = (data.frame + frame as u64 + 1) as f32;
            data.output[1][frame] = -data.output[0][frame];
        }
        data.output_valid = 1;
        slot.state.store(DONE, Ordering::Release);
    }
}

#[test]
fn buffered_render_reclaims_the_current_block_without_pipeline_delay() {
    use std::sync::atomic::AtomicBool;
    use std::sync::Barrier;

    let state = test_state(false);
    state.latency.store(37, Ordering::Relaxed);
    let mut plugin = test_plugin(ProcessControl {
        tx: None,
        state: state.clone(),
        monitor: None,
        writer: None,
        reader: None,
    });
    plugin.pipeline_delay = 2048;
    plugin.pipeline_latched = true;
    assert_eq!(engine::Instrument::reported_delay_buffered(&plugin), 37);
    assert_eq!(engine::Instrument::reported_delay(&plugin), 2085);

    let stopped = AtomicBool::new(false);
    let ready = Barrier::new(2);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            ready.wait();
            while !stopped.load(Ordering::Acquire) {
                complete_test_audio(&state.audio);
                std::thread::yield_now();
            }
        });
        ready.wait();
        for block in 0..4 {
            let (mut left, mut right) = ([0.0; 128], [0.0; 128]);
            engine::Instrument::process_buffered(&mut plugin, 48_000, &mut left, &mut right);
            assert_eq!(left[0], (block * 128 + 1) as f32);
            assert_eq!(right[0], -left[0]);
        }
        stopped.store(true, Ordering::Release);
    });
    assert_eq!(state.audio.header().underruns.load(Ordering::Relaxed), 0);
}

#[test]
fn live_history_recycles_slots_before_delayed_output_is_due() {
    let state = test_state(false);
    let mut plugin = test_plugin(ProcessControl {
        tx: None,
        state: state.clone(),
        monitor: None,
        writer: None,
        reader: None,
    });
    // More one-frame callbacks than there are shared slots, with variable sizes.
    plugin.pipeline_delay = (SLOT_COUNT + 20) as u32;
    plugin.pipeline_latched = true;
    let mut cursor = 0usize;
    for size in [1usize, 1, 2, 1, 3].into_iter().cycle().take(120) {
        let (mut left, mut right) = (vec![0.0; size], vec![0.0; size]);
        plugin.render(48_000, &mut left, &mut right, &mut [], None, false, false);
        for i in 0..size {
            let expected = (cursor + i + 1).saturating_sub(plugin.pipeline_delay as usize) as f32;
            assert_eq!(left[i], expected, "frame {}", cursor + i);
            assert_eq!(right[i], -expected, "frame {}", cursor + i);
        }
        cursor += size;
        complete_test_slots(&plugin);
    }
    assert_eq!(
        state.audio.header().dropped_blocks.load(Ordering::Relaxed),
        0
    );
    assert_eq!(state.audio.header().underruns.load(Ordering::Relaxed), 0);
}

#[test]
fn event_overflow_resets_instead_of_losing_note_offs() {
    let state = test_state(false);
    let mut plugin = test_plugin(ProcessControl {
        tx: None,
        state: state.clone(),
        monitor: None,
        writer: None,
        reader: None,
    });
    for _ in 0..MAX_EVENTS {
        plugin.note_on(0, 60, 1.0);
    }
    plugin.note_off(0, 60);
    plugin.note_on(0, 61, 1.0);
    assert_eq!(plugin.events.len(), 1);
    assert_eq!(plugin.events[0].kind, event_kind::RESET);
    assert!(!plugin.sounding);
    let (mut left, mut right) = ([0.0; 16], [0.0; 16]);
    plugin.process(48_000, &mut left, &mut right);
    assert!(!plugin.events_overflowed);
    assert_eq!(
        state.audio.header().dropped_events.load(Ordering::Relaxed),
        (MAX_EVENTS + 2) as u32
    );
}

struct EventProbe {
    descriptor: Descriptor,
    instrument_params: usize,
    effect_params: usize,
    instrument_resets: usize,
    effect_resets: usize,
}

impl Instrument for EventProbe {
    fn note_on(&mut self, _: u32, _: u8, _: f32) {}
    fn note_off(&mut self, _: u32, _: u8) {}
    fn process(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
    fn param(&mut self, _: u32, _: u32, _: f64) {
        self.instrument_params += 1;
    }
    fn reset(&mut self) {
        self.instrument_resets += 1;
    }
}

impl HostedEffect for EventProbe {
    fn process_fx(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
    fn param_fx(&mut self, _: u32, _: u32, _: f64) {
        self.effect_params += 1;
    }
    fn reset_fx(&mut self) {
        self.effect_resets += 1;
    }
}

impl crate::Plugin for EventProbe {
    fn desc(&self) -> &Descriptor {
        &self.descriptor
    }
    fn activate(&mut self, _: u32) -> bool {
        true
    }
    fn idle(&mut self) {}
    fn has_editor(&self) -> bool {
        false
    }
    fn editor_open(&self) -> bool {
        false
    }
    fn open_editor(&mut self, _: *mut c_void, _: f32) -> Result<(u32, u32), String> {
        Err("No editor".into())
    }
    fn editor_size(&self) -> Option<(u32, u32)> {
        None
    }
    fn close_editor(&mut self) {}
    fn save_state(&self) -> Option<Vec<u8>> {
        None
    }
    fn load_state(&mut self, _: &[u8]) -> bool {
        false
    }
}

fn event_probe() -> EventProbe {
    EventProbe {
        descriptor: Descriptor {
            format: Format::Clap,
            id: "probe".into(),
            name: "Probe".into(),
            vendor: String::new(),
            version: String::new(),
            features: Vec::new(),
            kind: Kind::Instrument,
            path: PathBuf::new(),
        },
        instrument_params: 0,
        effect_params: 0,
        instrument_resets: 0,
        effect_resets: 0,
    }
}

#[test]
fn parameter_and_reset_events_reach_only_the_active_processing_path() {
    let mut probe = event_probe();
    let param = make_event(event_kind::PARAM, 4, 7, 0, [0.5; 8]);
    let reset = make_event(event_kind::RESET, 0, 0, 0, [0.0; 8]);
    shm::apply_event(&mut probe, param, false);
    shm::apply_event(&mut probe, reset, false);
    assert_eq!((probe.instrument_params, probe.effect_params), (1, 0));
    assert_eq!((probe.instrument_resets, probe.effect_resets), (1, 0));
    shm::apply_event(&mut probe, param, true);
    shm::apply_event(&mut probe, reset, true);
    assert_eq!((probe.instrument_params, probe.effect_params), (1, 1));
    assert_eq!((probe.instrument_resets, probe.effect_resets), (1, 1));
}

#[test]
fn worker_does_not_wait_for_control_lock_and_resets_after_a_missed_block() {
    let audio = Arc::new(SharedMemory::create("contention").unwrap());
    let probe = Arc::new(Mutex::new(event_probe()));
    let held = probe.lock().unwrap();
    let processor: SharedPlugin = probe.clone();
    let worker_audio = audio.clone();
    let (_work_tx, work_rx) = mpsc::sync_channel(1);
    let worker = std::thread::spawn(move || audio_loop(processor, worker_audio, work_rx));
    let submit = |index: usize| {
        // SAFETY: the test owns this empty slot until publishing READY.
        let data = unsafe { &mut *audio.data_ptr(index) };
        data.sequence = index as u64;
        data.frames = 16;
        data.rate = 48_000;
        data.effect = 0;
        data.event_count = 0;
        data.transport_valid = 0;
        audio.header().slots[index]
            .state
            .store(READY, Ordering::Release);
        audio.signal_work();
    };
    let wait_done = |index: usize| {
        let deadline = Instant::now() + Duration::from_secs(2);
        while audio.header().slots[index].state.load(Ordering::Acquire) != DONE {
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::yield_now();
        }
        true
    };
    submit(0);
    let first_done = wait_done(0);
    drop(held);
    submit(1);
    let second_done = wait_done(1);
    audio.header().shutdown.store(1, Ordering::Release);
    audio.signal_work();
    worker.join().unwrap();
    assert!(first_done && second_done);
    // SAFETY: the worker has joined and cannot change the slots.
    unsafe {
        assert_eq!(audio.data(0).output_valid, 0);
        assert_eq!(audio.data(1).output_valid, 1);
    }
    assert_eq!(audio.header().dropped_blocks.load(Ordering::Relaxed), 1);
    assert_eq!(probe.lock().unwrap().instrument_resets, 1);
}

#[test]
fn editor_close_with_disconnected_channel_does_not_deadlock() {
    let state = test_state(false);
    state.editor.lock().unwrap().status = EditorStatus::Open;
    let (tx, rx) = mpsc::sync_channel(1);
    drop(rx);
    let mut plugin = test_plugin(ProcessControl {
        tx: Some(tx),
        state: state.clone(),
        monitor: None,
        writer: None,
        reader: None,
    });
    let (done, received) = mpsc::channel();
    std::thread::spawn(move || {
        plugin.close_editor();
        let _ = done.send(());
    });
    received
        .recv_timeout(Duration::from_secs(2))
        .expect("editor close must return");
    assert!(state.stopped.load(Ordering::Acquire));
}

#[test]
fn editor_close_retries_when_the_control_queue_is_full() {
    let state = test_state(false);
    state.editor.lock().unwrap().status = EditorStatus::Open;
    let (tx, rx) = mpsc::sync_channel(1);
    assert!(tx.try_send(ControlCommand::Snapshot).is_ok());
    let mut plugin = test_plugin(ProcessControl {
        tx: Some(tx),
        state: state.clone(),
        monitor: None,
        writer: None,
        reader: None,
    });
    plugin.close_editor();
    assert!(!state.stopped.load(Ordering::Acquire));
    assert!(state.editor.lock().unwrap().status == EditorStatus::Closing);
    assert!(matches!(rx.try_recv(), Ok(ControlCommand::Snapshot)));
    plugin.idle();
    assert!(matches!(rx.try_recv(), Ok(ControlCommand::CloseEditor)));
}

#[test]
fn worker_resolution_handles_production_env_and_test_runners() {
    let root = std::env::temp_dir().join(format!("haze-worker-res-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let debug_dir = root.join("target").join("debug");
    let deps_dir = debug_dir.join("deps");
    let out_dir = debug_dir
        .join("build")
        .join("vst3")
        .join("0123456789abcdef")
        .join("out");
    std::fs::create_dir_all(&deps_dir).unwrap();
    std::fs::create_dir_all(&out_dir).unwrap();

    let haze_bin = debug_dir.join(WORKER_BIN_NAME);
    std::fs::write(&haze_bin, b"worker").unwrap();
    let custom_bin = root.join("custom-worker");
    std::fs::write(&custom_bin, b"custom").unwrap();
    let deps_test = deps_dir.join("vst3-0123456789abcdef");
    let out_test = out_dir.join("clap-fedcba9876543210");
    std::fs::write(&deps_test, b"test").unwrap();
    std::fs::write(&out_test, b"test").unwrap();

    // Production binaries resolve to themselves directly.
    assert_eq!(
        resolve_worker_executable(None, &haze_bin, None, None, None).unwrap(),
        haze_bin
    );

    // Explicit HAZE_PLUGIN_WORKER overrides executable resolution; missing path fails loudly.
    assert_eq!(
        resolve_worker_executable(Some(&custom_bin), &deps_test, None, None, None).unwrap(),
        custom_bin
    );
    let missing = root.join("missing-worker");
    assert!(resolve_worker_executable(Some(&missing), &haze_bin, None, None, None).is_err());

    // Cargo test binaries resolve centrally to the built haze binary without skipping tests.
    assert_eq!(
        resolve_worker_executable(None, &deps_test, None, None, None).unwrap(),
        haze_bin
    );
    assert_eq!(
        resolve_worker_executable(None, &out_test, None, None, None).unwrap(),
        haze_bin
    );

    std::fs::remove_file(&haze_bin).unwrap();
    assert!(resolve_worker_executable(None, &deps_test, None, None, None).is_err());

    let _ = std::fs::remove_dir_all(&root);
}

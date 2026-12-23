// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;
use crate::{Kind, MenuItem};

fn test_state(stopped: bool) -> Arc<ProcessState> {
    Arc::new(ProcessState {
        format: Format::Clap,
        audio: Arc::new(SharedMemory::create("test").unwrap()),
        remote: Mutex::new(RemoteState::default()),
        parameters: Mutex::new(ParamBridge::default()),
        editor: Mutex::new(RemoteEditor::default()),
        attention: Arc::new(Attention::default()),
        status: AtomicU8::new(if stopped { STATUS_CRASHED } else { STATUS_RUNNING }),
        stopped: AtomicBool::new(stopped),
        exit_code: AtomicU32::new(STOPPED_CODE),
        pending_since_ms: AtomicU64::new(0),
        last_response_ms: AtomicU64::new(now_ms()),
        worker_rss_kb: AtomicU64::new(0),
        worker_pid: AtomicU32::new(0),
        request_lock: Mutex::new(()),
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
fn shared_audio_mapping_validates_protocol_and_has_bounded_slots() {
    let mapping = SharedMemory::create("unit").unwrap();
    assert_eq!(mapping.header().magic, shm::MAGIC);
    assert_eq!(mapping.header().version, shm::VERSION);
    assert_eq!(mapping.header().slots.len(), SLOT_COUNT);
    assert!(mapping.header().slots.iter().all(|slot| slot.state.load(Ordering::Relaxed) == EMPTY));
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
    assert!(l2[0] > 0.8 && l2[0] < 1.0, "first sample ramps smoothly: {}", l2[0]);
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
    assert_eq!(read_frame(&mut bytes.as_slice()).unwrap(), (CMD_LOAD_STATE, b"state".to_vec()));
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
            MenuItem::Entry { label: "Automate".into(), pick: 1, enabled: true, checked: false },
            MenuItem::Separator,
            MenuItem::Sub {
                label: "More".into(),
                items: vec![MenuItem::Entry { label: "Reset".into(), pick: 2, enabled: true, checked: true }],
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
    let stale = ParamResult { request: first, id: 9, accepted: true, value: Some(0.1) };
    assert!(!bridge.complete(&stale));
    assert!(!bridge.receive(ParamEvent::Value(9, 0.1)));
    let fresh = ParamResult { request: second, ..stale };
    assert!(bridge.complete(&fresh));
    assert!(bridge.receive(ParamEvent::Value(9, 0.8)));
    assert_eq!(bridge.take_events(), vec![ParamEvent::Value(9, 0.8)]);

    assert!(param_bridge::decode_events(&param_bridge::encode_events(&[ParamEvent::Value(1, f64::NAN)])).is_err());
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
    plugin.render(48_000, &mut left, &mut right, &mut [], None, false);
    assert_eq!(left[127], 0.0);
    assert_eq!(right[127], 0.0);

    left.fill(0.5);
    right.fill(-0.5);
    plugin.render(48_000, &mut left, &mut right, &mut [], None, true);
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
    assert!(matches!(rx.try_recv().unwrap(), ControlCommand::OpenEditor { .. }));

    let mut response = Vec::new();
    let mut size = 640u32.to_le_bytes().to_vec();
    size.extend_from_slice(&480u32.to_le_bytes());
    write_frame(&mut response, MSG_EDITOR_OPENED, &size).unwrap();
    state.audio.header().shutdown.store(1, Ordering::Release);
    control_reader(response.as_slice(), state.clone());
    assert_eq!(plugin.editor_size(), Some((640, 480)));

    plugin.close_editor();
    assert!(plugin.editor_open());
    assert!(matches!(rx.try_recv().unwrap(), ControlCommand::CloseEditor));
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

#[test]
fn worker_resolution_handles_production_env_and_test_runners() {
    let root = std::env::temp_dir().join(format!("haze-worker-res-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let debug_dir = root.join("target").join("debug");
    let deps_dir = debug_dir.join("deps");
    let out_dir = debug_dir.join("build").join("vst3").join("0123456789abcdef").join("out");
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
    assert_eq!(resolve_worker_executable(None, &haze_bin, None, None, None).unwrap(), haze_bin);

    // Explicit HAZE_PLUGIN_WORKER overrides executable resolution; missing path fails loudly.
    assert_eq!(resolve_worker_executable(Some(&custom_bin), &deps_test, None, None, None).unwrap(), custom_bin);
    let missing = root.join("missing-worker");
    assert!(resolve_worker_executable(Some(&missing), &haze_bin, None, None, None).is_err());

    // Cargo test binaries resolve centrally to the built haze binary without skipping tests.
    assert_eq!(resolve_worker_executable(None, &deps_test, None, None, None).unwrap(), haze_bin);
    assert_eq!(resolve_worker_executable(None, &out_test, None, None, None).unwrap(), haze_bin);

    std::fs::remove_file(&haze_bin).unwrap();
    assert!(resolve_worker_executable(None, &deps_test, None, None, None).is_err());

    let _ = std::fs::remove_dir_all(&root);
}

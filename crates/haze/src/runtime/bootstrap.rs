// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Application bootstrap, CLI/helper-process routing, subsystem startup ordering,
//! and orderly shutdown.
//!
//! Startup order (interactive GUI mode):
//! 1. Platform process prep (Linux audio streams, Windows console attach).
//! 2. Early child-process dispatch (`plugin_scan`, `fl-native` check, macOS `--plugin-window-check`).
//! 3. Settings migration, panic logger, and audio mixing thread pool (`mix_threads`).
//! 4. Headless CLI dispatch (`--render`, `--screenshot`, `--serve`).
//! 5. Dev-only plugin rebuild (`plugin_rebuild::run`, skipped outside `cargo run --release`).
//! 6. Event loop creation and coalesced UI waker registration (`wake::install_proxy`).
//! 7. Supervised Linux sound-server heal task, `App` construction, startup project & layout restore.
//! 8. MIDI I/O initialization, Windows modal-loop watchdog, Unix signal handlers, and event loop execution.
//! 9. Shutdown: plugin guard check, `Runtime` drop, retired plugin sweep, and optional restart.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use ::app::app::App;
use ::app::*;
use winit::event_loop::EventLoop;
use winit::keyboard::ModifiersState;

#[cfg(plugin_windows)]
use crate::frames;
#[cfg(all(target_os = "macos", feature = "plugin-windows"))]
use crate::window_check;
use crate::{gfx, plugin_rebuild};

use super::config::RuntimeConfig;
use super::diagnostics::{process_rss_bytes, FrameLog, StartupTimings};
use super::screenshot;
use super::threads::ThreadSupervisor;
use super::wake::{self, wake_ui, wake_ui_nonblocking};
use super::Runtime;

/// Runs the `haze` application from process arguments through clean shutdown.
pub(crate) fn run() {
    let mut startup = StartupTimings::start();
    let config = RuntimeConfig::from_env();

    #[cfg(target_os = "linux")]
    shell::platform::linux::prepare_audio_streams();
    #[cfg(windows)]
    shell::platform::windows::attach_console();

    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if dispatch_helper_processes(&args) {
        return;
    }

    ::app::app::move_old_settings();
    panic_log::install();
    mix_threads::start(&::app::settings_file::store());
    startup.mark("process_init");

    if args.first().map(String::as_str) == Some("--render") {
        std::process::exit(render::cli(&args[1..]));
    }
    if args.first().map(String::as_str) == Some("--diagnose-parity") {
        std::process::exit(render::diagnose_parity_cli(&args[1..]));
    }
    if args.iter().any(|a| a == "--screenshot") {
        screenshot::run(&args);
        return;
    }

    let control = control::server::Flags::take(&mut args).unwrap_or_else(|e| {
        eprintln!("Haze: {e}");
        std::process::exit(2);
    });
    let level = control.level.unwrap_or(control::Level::Edit);
    if let Some(at) = &control.serve {
        control::server::serve_headless(
            at,
            level,
            control.token.clone(),
            args.first().map(PathBuf::from),
            control.midi,
        );
    }

    plugin_rebuild::run();

    let path = args.first().map(PathBuf::from);
    let mut builder = EventLoop::<()>::with_user_event();
    shell::platform::configure_event_loop(&mut builder);
    let event_loop = builder.build().unwrap_or_else(|error| {
        #[cfg(target_os = "linux")]
        shell::platform::linux::retry_display_after_failure();
        panic!("event loop: {error}");
    });
    startup.mark("event_loop");

    wire_wakers(&event_loop);

    let threads = ThreadSupervisor::new();
    #[cfg(target_os = "linux")]
    {
        let _ = threads.spawn_task("haze-audio-heal", device::heal_sound_server);
    }

    let start = path.is_none();
    let mut app = App::new(path);
    #[cfg(plugin_windows)]
    {
        app.state.editor_host.frames = Box::new(frames::NativeFrames);
    }
    if start {
        app.startup_project();
        app.startup_form();
    }
    if !app.loading() {
        app.sync_live();
    }
    startup.mark("app_project");

    start_control_plane(&mut app, &control, level);
    layout::restore(&mut app.state);
    app.update_startup();

    init_midi(&mut app);
    startup.mark("midi_init");

    let watchdog = stall::Watchdog::new(stall::LATE);
    #[cfg(windows)]
    watchdog.start(wake_ui);

    let now = Instant::now();
    let mut runtime = Runtime {
        app,
        window: None,
        surface: None,
        #[cfg(any(target_os = "linux", test))]
        gpu: None,
        canvas: None,
        mods: ModifiersState::default(),
        last_click: now - Duration::from_secs(10),
        lock: None,
        pointer_locked: false,
        lock_on: None,
        cursor: shell::cursor::CursorManager::default(),
        inset: (0, 0, 0, 0),
        edge: None,
        grab: None,
        unmax: None,
        gfx: gfx::GraphicsBackend::new(now),
        shown: false,
        occluded: false,
        deferred_redraw: false,
        frames: FrameLog::open(),
        startup,
        config,
        threads,
        watchdog,
        ctrl_click: false,
        main_win: layout::main_win(),
        detached: Vec::new(),
        cross_drag_rects: Vec::new(),
        #[cfg(target_os = "linux")]
        file_transfer: None,
        clipboard: None,
        pending_paste: std::collections::HashMap::new(),
        input_sequence: 0,
        cache_trim_at: None,
        cache_trimmed_since_activity: false,
        key_on: None,
        touch: None,
        #[cfg(target_os = "macos")]
        last_menu_bar_sync: now - Duration::from_secs(1),
    };

    #[cfg(unix)]
    wake::stop_signal::install();

    event_loop.run_app(&mut runtime).expect("run");

    shutdown(runtime);
}

/// Handles single-purpose helper subprocess invocations before initializing UI or audio threads.
fn dispatch_helper_processes(args: &[String]) -> bool {
    if args.first().map(String::as_str) == Some(plugin_scan::ARG) {
        plugin_scan::child_main(&args[1..]);
    }
    #[cfg(feature = "fl-native")]
    if args.first().map(String::as_str) == Some(native::check::CHECK_ARG) {
        host::guard::exit(native::check::run(&args[1..]));
    }
    #[cfg(all(target_os = "macos", feature = "plugin-windows"))]
    if args.first().map(String::as_str) == Some("--plugin-window-check") {
        std::process::exit(window_check::run(&args[1..]));
    }
    false
}

/// Connects all non-UI subsystems to the single coalesced UI wake gate.
fn wire_wakers(event_loop: &EventLoop<()>) {
    #[cfg(target_os = "macos")]
    shell::platform::macos::hook_app(wake_ui);

    wake::install_proxy(event_loop.create_proxy());
    clap::set_waker(wake_ui);
    ::app::set_waker(wake_ui);
    ::app::ui_events::set_ui_waker(wake_ui_nonblocking);
    ::app::transport::set_master_waker(wake_ui_nonblocking);
    clap::set_main_thread();
    #[cfg(not(windows))]
    hostlink::set_host_waker(wake_ui);
}

fn start_control_plane(app: &mut App, control: &control::server::Flags, level: control::Level) {
    let Some(at) = &control.control else { return };
    app.state.message = Some(match control::server::start(at, level, wake_ui) {
        Ok(mut server) => {
            if control.token.is_some() {
                server.token = control.token.clone();
            }
            let m = format!("Control plane: {}", server.describe());
            eprintln!("Haze: {m}");
            app.listen(server);
            m
        }
        Err(e) => format!("Control plane: could not listen at {at}: {e}"),
    });
}

fn init_midi(app: &mut App) {
    app.state.session.midi = midi_in::MidiIn::open(&::app::settings_file::store(), wake_ui);
    app.state.session.midi_out = midi_out::MidiOut::start(app.state.session.transport.watch());
    let message = app.state.message.clone();
    app.midi_refresh(false);
    if message.is_some() {
        app.state.message = message;
    }
}

/// Tears down runtime resources in deterministic order and optionally relaunches the process.
fn shutdown(runtime: Runtime) {
    let restart_requested = runtime.app.restart_requested;
    let diag_enabled = runtime.config.diagnostics_stderr;
    let mem = runtime.gfx.resources.breakdown();
    let threads = runtime.threads.stats();

    // After a contained plugin crash the process exits before plugin libraries are unloaded.
    if host::guard::tripped() {
        host::guard::exit(0);
    }

    // Drop the runtime (windows, surfaces, canvases, and plugin instances) on the UI thread.
    drop(runtime);
    plugins::sweep_retired();

    if diag_enabled {
        let rss_kib = process_rss_bytes().map_or(0, |b| b / 1024);
        eprintln!(
            "Haze diag: shutdown rss_kib={rss_kib} peak_tracked_kib={} trims={} threads_active={} threads_spawned={}",
            mem.peak_tracked_bytes / 1024,
            mem.trim_count,
            threads.active,
            threads.spawned
        );
    }

    if restart_requested {
        let exe = std::env::current_exe().expect("current executable");
        let args: Vec<_> = std::env::args_os().skip(1).collect();
        let _ = std::process::Command::new(exe).args(args).spawn();
    }
}

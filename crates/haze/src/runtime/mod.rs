// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Modular desktop runtime coordinating Haze's event loop, windows, input, graphics
//! presentation, background thread supervision, and diagnostics.
//!
//! Submodules:
//! - [`bootstrap`]: process/CLI dispatch, subsystem startup order, and orderly shutdown.
//! - [`config`]: constants, cache retention thresholds, and environment flags.
//! - [`wake`]: coalesced cross-thread UI wake gate and Unix signal handling.
//! - [`threads`]: lock-free supervision for auxiliary non-real-time threads.
//! - [`diagnostics`]: startup stage profiler, frame/wake telemetry, and OS RSS sampling.
//! - [`window`]: main window creation, icon caching, geometry/insets, viewport, and presentation.
//! - [`input`]: pointer, touch, keyboard, cursor lock, bounded clipboard, and file transfers.
//! - [`detached`]: detached native window lifecycle, cross-window drags, and rendering.
//! - [`screenshot`]: offscreen `--screenshot` and `OS_BENCH` CLI mode.

mod bootstrap;
mod config;
mod detached;
mod diagnostics;
mod input;
mod screenshot;
mod threads;
mod wake;
mod window;

pub(crate) use bootstrap::run;
pub(crate) use wake::wake_ui;
#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) use window::icon_rgba;

use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use ::app::app::App;
use ::app::*;
use ui::Canvas;
use winit::application::ApplicationHandler;
use winit::event::{
    DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, StartCause, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::keyboard::ModifiersState;
use winit::window::{ResizeDirection, Window, WindowId};

#[cfg(target_os = "macos")]
use crate::menu_bar;
use crate::gfx;

use config::{CACHE_IDLE_TRIM_DELAY, RuntimeConfig};
#[cfg(target_os = "macos")]
use config::MENU_BAR_SYNC_INTERVAL;
use diagnostics::{FrameLog, StartupTimings};
use input::ctrl;
use threads::ThreadSupervisor;
use window::{
    build_main_window_attributes, insets, is_maximized, past_drag_distance, place_k, screen_state,
    set_maximized, set_rect, ui_scale, window_system, Grab,
};

pub(crate) struct Runtime {
    pub(crate) app: App,
    pub(crate) window: Option<Rc<Window>>,
    pub(crate) surface: Option<shell::surface::WindowSurface>,
    #[cfg(any(target_os = "linux", test))]
    pub(crate) gpu: Option<gfx::linux_gpu::LinuxGpu>,
    pub(crate) canvas: Option<Canvas>,
    pub(crate) mods: ModifiersState,
    pub(crate) last_click: Instant,
    /// While a knob or scroll-bar drag holds the cursor: physical anchor and virtual logical position.
    pub(crate) lock: Option<((f64, f64), (f32, f32))>,
    /// True when the OS natively locks the pointer (Wayland); otherwise warped back to anchor.
    pub(crate) pointer_locked: bool,
    /// Window owning the locked cursor (`None` = main window).
    pub(crate) lock_on: Option<::app::app::Win>,
    pub(crate) cursor: shell::cursor::CursorManager,
    /// Main-window border in device pixels (left, top, right, bottom); zero when maximized or on Linux.
    pub(crate) inset: (u32, u32, u32, u32),
    pub(crate) edge: Option<ResizeDirection>,
    pub(crate) grab: Option<Grab>,
    pub(crate) unmax: Option<((i32, i32), i32)>,
    pub(crate) gfx: gfx::GraphicsBackend,
    pub(crate) shown: bool,
    /// True while the compositor/WM reports the main window as occluded (for example, on an
    /// inactive Wayland workspace). Presentation is suspended until visibility returns.
    pub(crate) occluded: bool,
    /// True when a frame or present was deferred while occluded/minimized or after a transient
    /// swapchain timeout, so visibility resume triggers an immediate redraw.
    pub(crate) deferred_redraw: bool,
    pub(crate) frames: Option<FrameLog>,
    pub(crate) startup: StartupTimings,
    pub(crate) config: RuntimeConfig,
    pub(crate) threads: ThreadSupervisor,
    pub(crate) watchdog: std::sync::Arc<stall::Watchdog>,
    pub(crate) ctrl_click: bool,
    pub(crate) main_win: Option<layout::MainWin>,
    pub(crate) detached: Vec<detached::DetWin>,
    /// Reusable scratch buffer for cross-window drag hit-testing (`detached::cross_move`).
    pub(crate) cross_drag_rects: Vec<(::app::app::Win, [i32; 4])>,
    #[cfg(target_os = "linux")]
    pub(crate) file_transfer: Option<shell::file_transfer::FileTransfer>,
    pub(crate) clipboard: Option<shell::clipboard::Clipboard>,
    pub(crate) pending_paste: HashMap<u64, (Option<::app::app::Win>, u64)>,
    pub(crate) input_sequence: u64,
    pub(crate) cache_trim_at: Option<Instant>,
    pub(crate) cache_trimmed_since_activity: bool,
    pub(crate) key_on: Option<::app::app::Win>,
    pub(crate) touch: Option<(u64, (f64, f64))>,
    #[cfg(target_os = "macos")]
    pub(crate) last_menu_bar_sync: Instant,
}

impl Runtime {
    fn caches_need_idle_trim(&self) -> bool {
        self.canvas.as_ref().is_some_and(Canvas::needs_idle_trim) || self.detached_needs_idle_trim()
    }

    pub(crate) fn note_cache_activity(&mut self) {
        self.cache_trim_at = None;
        self.cache_trimmed_since_activity = false;
    }

    fn trim_idle_caches(&mut self) {
        if let Some(canvas) = &mut self.canvas {
            canvas.trim_idle_caches();
        }
        self.trim_detached_idle_caches();
        self.gfx.trim_idle_buffers();
    }

    /// True when presentation should be suspended because the main window is occluded or minimized.
    /// Audio, app ticking, recovery, and idle cache trimming continue without blocking on hidden surfaces.
    pub(crate) fn main_render_suspended(&self) -> bool {
        self.occluded
            || self
                .window
                .as_ref()
                .is_some_and(|w| w.is_minimized() == Some(true))
    }

    /// Drains asynchronous shell events (Wayland file transfer and clipboard) produced by background
    /// workers. Called from both `user_event` and `step` (after `wake::clear_wake`) so an event
    /// coalesced behind `WAKE_PENDING` can never be stranded in `ControlFlow::Wait`.
    fn drain_async_shell_events(&mut self) -> bool {
        let mut user_activity = false;
        #[cfg(target_os = "linux")]
        {
            user_activity |= self.process_file_transfer();
        }
        user_activity |= self.process_clipboard();
        if user_activity {
            self.note_cache_activity();
        }
        user_activity
    }

    /// Ticks the app, asks for a frame when due, and sets the next event-loop wake deadline.
    fn step(&mut self, el: &ActiveEventLoop, held: bool) {
        if self.app.restart_requested {
            el.exit();
            return;
        }
        self.drain_async_shell_events();
        let now = Instant::now();
        self.poll_external_drop_pointer();
        let external_drag = self.app.has_external_file_hover();
        let suspended = self.main_render_suspended();
        let needs_work = if suspended {
            // While occluded/minimized, do not spin at 60 Hz waiting to flush visual damage;
            // keep waking only for active playback/animations or queued non-visual UI events.
            self.app.animating() || ::app::ui_events::has_pending_ui_events()
        } else {
            self.app.needs_schedule()
        };
        let mut wake = if needs_work || external_drag {
            Some(now + Duration::from_millis(if self.app.animating() { 4 } else { 16 }))
        } else {
            None
        };

        if self.cache_trim_at.is_some_and(|at| now >= at) {
            self.trim_idle_caches();
            self.cache_trim_at = None;
            self.cache_trimmed_since_activity = true;
        }
        if !self.cache_trimmed_since_activity
            && self.cache_trim_at.is_none()
            && self.caches_need_idle_trim()
        {
            self.cache_trim_at = Some(now + CACHE_IDLE_TRIM_DELAY);
        }
        if let Some(at) = self.cache_trim_at {
            wake = Some(wake.map_or(at, |scheduled| scheduled.min(at)));
        }

        if self.app.want_exit {
            el.exit();
        }
        #[cfg(unix)]
        if wake::stop_signal::asked() {
            el.exit();
        }

        #[cfg(target_os = "macos")]
        self.step_macos(now);

        if self.app.tick() {
            self.gfx.scheduler.mark_pending(false);
        }
        // Detached editors can remain visible while the main window is suspended.
        if suspended {
            self.app.prepare_playback_frame();
        }
        if let Some(next) = self.app.next_cpu_panel_update(now) {
            wake = Some(wake.map_or(next, |scheduled| scheduled.min(next)));
        }
        if let Some(next) = self.app.next_recovery_update() {
            wake = Some(wake.map_or(next, |scheduled| scheduled.min(next)));
        }
        if let Some(next) = self.app.next_notification_update() {
            wake = Some(wake.map_or(next, |scheduled| scheduled.min(next)));
        }
        self.sync_detached(el);

        #[cfg(all(plugin_windows, target_os = "linux"))]
        if crate::frames::exposed() {
            self.gfx.scheduler.mark_pending(false);
        }

        if let Some(log) = &mut self.frames {
            log.record_step(
                now,
                held,
                self.app.needs_schedule(),
                self.app.animating(),
                self.app.has_damage(),
                self.app.monitor_dirty(),
                self.gfx.scheduler.is_pending(),
                self.app.idle_wake_diagnostics(),
                self.gfx.resources.breakdown(),
                self.threads.stats(),
                self.pending_paste.len(),
            );
        }

        self.gfx
            .scheduler
            .animations
            .set_active(self.app.animating());
        if suspended {
            if self.gfx.scheduler.is_pending() || self.app.has_damage() {
                self.deferred_redraw = true;
            }
        } else {
            match self
                .gfx
                .scheduler
                .decide(now, smooth::frame_cap(), self.app.monitor_dirty())
            {
                gfx::FrameDecision::Idle => {}
                gfx::FrameDecision::RenderNow => {
                    self.gfx.scheduler.clear_pending();
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
                gfx::FrameDecision::WaitUntil(next) => {
                    wake = Some(wake.map_or(next, |w| w.min(next)));
                }
            }
        }
        match wake {
            Some(w) => {
                el.set_control_flow(ControlFlow::WaitUntil(w));
                self.watchdog.next(w, held);
            }
            None => {
                el.set_control_flow(ControlFlow::Wait);
                self.watchdog.idle();
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn step_macos(&mut self, now: Instant) {
        if shell::platform::macos::take_quit() {
            if self.app.modal_open() {
                shell::platform::macos::answer_quit(false);
            } else {
                self.app.ask_discard("closing", ::app::dialog::Next::Quit);
                self.gfx.scheduler.mark_pending(true);
            }
        }
        if let Some(quit) = self.app.quit_answer.take() {
            if quit {
                self.app.finish_recovery_clean();
            }
            shell::platform::macos::answer_quit(quit);
        }
        for path in shell::platform::macos::take_opened() {
            self.app.drop_file(path);
            self.gfx.scheduler.mark_pending(true);
        }
        let mut picked = false;
        for (menu, i) in menu_bar::take_picks() {
            self.app.invalidate();
            self.app.act(views::menus::pick(menu, i));
            self.gfx.scheduler.mark_pending(true);
            picked = true;
        }
        // Throttle menu bar model rebuilds so high-refresh playback ticks do not allocate a full
        // `Vec<BarMenu>` every frame; always rebuild immediately after a menu pick.
        if picked
            || now.saturating_duration_since(self.last_menu_bar_sync) >= MENU_BAR_SYNC_INTERVAL
        {
            menu_bar::update(views::menus::bar_model(&self.app.state));
            self.last_menu_bar_sync = now;
        }
    }
}

impl ApplicationHandler for Runtime {
    fn new_events(&mut self, _el: &ActiveEventLoop, cause: StartCause) {
        if let Some(log) = &mut self.frames {
            match cause {
                StartCause::ResumeTimeReached { .. } => log.counters.resume_time_reached += 1,
                StartCause::WaitCancelled {
                    requested_resume: Some(_),
                    ..
                } => {
                    log.counters.wait_cancelled_with_deadline += 1;
                }
                StartCause::WaitCancelled {
                    requested_resume: None,
                    ..
                } => {
                    log.counters.wait_cancelled_without_deadline += 1;
                }
                StartCause::Poll => log.counters.poll_causes += 1,
                StartCause::Init => log.counters.init_causes += 1,
            }
        }
    }

    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let (attrs, frame) = build_main_window_attributes(el, self.main_win);
        self.main_win = frame;
        let window = Rc::new(el.create_window(attrs).expect("create window"));
        self.startup.mark("window_create");

        // Register tool cursors after the main window exists so window mapping is not delayed.
        crate::cursor_assets::register_tools(&mut self.cursor, el);
        shell::input::prepare_cursor_reposition(&window);

        if self.clipboard.is_none() {
            self.clipboard = Some(shell::clipboard::Clipboard::start(wake_ui));
        }

        #[cfg(target_os = "macos")]
        if frame.is_some_and(|m| m.max) {
            set_maximized(&window, true);
        }

        #[cfg(any(target_os = "linux", test))]
        {
            let init = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                gfx::linux_gpu::LinuxGpu::new(window.clone())
            }))
            .unwrap_or_else(|_| Err("GPU initialization failed".into()));
            self.gpu = match init {
                Ok(gpu) => {
                    self.gfx
                        .resources
                        .record_gpu_texture_size(gpu.texture_bytes());
                    Some(gpu)
                }
                Err(error) => {
                    eprintln!("Haze graphics: using softbuffer ({error})");
                    None
                }
            };
        }
        #[cfg(any(target_os = "linux", test))]
        if self.gpu.is_none() {
            self.surface =
                Some(shell::surface::create_window_surface(window.clone()).expect("surface"));
        }
        #[cfg(not(any(target_os = "linux", test)))]
        {
            self.surface =
                Some(shell::surface::create_window_surface(window.clone()).expect("surface"));
        }
        self.startup.mark("gfx_init");

        if shell::embedding::can_embed_plugins(&window)
            && let Some(handle) = shell::embedding::native_handle(&window)
        {
            self.app.state.session.plugins.owner = match handle {
                shell::embedding::NativeHandle::Win32(handle)
                | shell::embedding::NativeHandle::AppKit(handle) => handle,
                shell::embedding::NativeHandle::X11(handle) => handle as isize,
                shell::embedding::NativeHandle::Xcb(handle) => handle as isize,
            };
        }
        shell::embedding::clip_plugin_children(&window);
        #[cfg(target_os = "macos")]
        menu_bar::install();

        self.app.state.session.plugins.scale = ui_scale(&window) as f32;
        self.inset = insets(&window);
        self.app.start_plugins();
        self.startup.mark("plugins_start");

        self.window = Some(window.clone());
        #[cfg(target_os = "linux")]
        {
            self.file_transfer =
                shell::file_transfer::FileTransfer::attach(window.clone(), wake_ui);
        }
        self.publish_viewport(&window, ::app::viewport::WindowChange::Initial, None);
        el.set_control_flow(ControlFlow::WaitUntil(
            Instant::now() + Duration::from_millis(16),
        ));
    }

    fn user_event(&mut self, el: &ActiveEventLoop, _e: ()) {
        if let Some(log) = &mut self.frames {
            log.counters.user_events += 1;
        }
        // Only reset idle cache trimming when actual user-facing transfer or clipboard events arrive,
        // not on background audio/plugin wakes.
        self.drain_async_shell_events();
        if self.watchdog.take() {
            self.step(el, true);
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        wake::clear_wake();
        self.step(el, false);
    }

    fn exiting(&mut self, _el: &ActiveEventLoop) {
        if self.app.want_exit {
            self.app.finish_recovery_clean();
        }
        self.app.updates.on_exit();
        if let Some(window) = self.window.clone() {
            self.follow_frame(&window);
        }
        if let Some(m) = self.main_win {
            layout::save_main(m);
        }
        layout::save(&self.app.state);
        #[cfg(unix)]
        if wake::stop_signal::asked() && self.app.unsaved() {
            let _ = self.app.write_backup(chrono::Local::now().naive_local());
        }
        #[cfg(all(plugin_windows, target_os = "linux"))]
        crate::frames::close_all();
        #[cfg(target_os = "macos")]
        {
            if host::guard::tripped() {
                return;
            }
            self.app.state.session.plugins.clear();
            plugins::sweep_retired();
        }
    }

    fn device_event(&mut self, _el: &ActiveEventLoop, _id: DeviceId, event: DeviceEvent) {
        self.note_cache_activity();
        if let Some(log) = &mut self.frames {
            log.counters.device_events += 1;
            if matches!(event, DeviceEvent::MouseMotion { .. }) {
                log.counters.device_motion_events += 1;
            }
        }
        if let (DeviceEvent::MouseMotion { delta }, None) = (event, self.touch) {
            self.held_motion(delta);
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if matches!(
            event,
            WindowEvent::KeyboardInput {
                event: winit::event::KeyEvent {
                    state: ElementState::Pressed,
                    ..
                },
                ..
            } | WindowEvent::MouseInput {
                state: ElementState::Pressed,
                ..
            } | WindowEvent::Focused(false)
                | WindowEvent::Touch(_)
        ) {
            ::session::play_trace::input_event();
            self.input_sequence = self.input_sequence.wrapping_add(1);
            self.pending_paste.clear();
        }
        if shell::events::classify(&event) != shell::events::EventKind::Redraw {
            self.note_cache_activity();
        }
        if let Some(log) = &mut self.frames {
            log.counters.window_events += 1;
            match &event {
                WindowEvent::RedrawRequested => log.counters.redraw_events += 1,
                WindowEvent::CursorMoved { .. } => log.counters.cursor_events += 1,
                WindowEvent::MouseInput { .. } => log.counters.mouse_events += 1,
                WindowEvent::KeyboardInput { .. } => log.counters.keyboard_events += 1,
                _ => log.counters.other_window_events += 1,
            }
        }
        if let WindowEvent::Touch(touch) = event {
            return self.touch_event(el, id, touch);
        }
        let det = self.detached_of(id);
        self.key_on = det.map(|i| self.detached[i].win);
        if let Some(i) = det
            && !matches!(
                event,
                WindowEvent::KeyboardInput { .. }
                    | WindowEvent::ModifiersChanged(_)
                    | WindowEvent::Ime(_)
            )
        {
            return self.detached_event(i, event);
        }
        let Some(window) = self.window.clone() else {
            return;
        };
        let scale = ui_scale(&window) as f32;
        self.app.state.display_scale = window.scale_factor() as f32;

        let press = match &event {
            WindowEvent::MouseInput { state, .. } => *state == ElementState::Pressed,
            WindowEvent::KeyboardInput { event, .. } => event.state == ElementState::Pressed,
            WindowEvent::MouseWheel { .. } | WindowEvent::DroppedFile(_) => true,
            _ => false,
        };
        if press && self.app.loading() {
            let escape = matches!(&event, WindowEvent::KeyboardInput { event, .. }
                if event.logical_key == winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape));
            let click = matches!(
                &event,
                WindowEvent::MouseInput {
                    button: MouseButton::Left,
                    ..
                }
            );
            if (escape || click) && self.app.loading_press(escape) {
                window.request_redraw();
            }
            return;
        }
        #[cfg(all(plugin_windows, target_os = "linux"))]
        if matches!(event, WindowEvent::MouseWheel { .. }) && crate::frames::pointer_in_docked() {
            return;
        }
        #[cfg(all(plugin_windows, any(target_os = "linux", windows)))]
        if matches!(
            event,
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                ..
            }
        ) {
            crate::frames::focus_main();
        }
        if let Some(log) = &mut self.frames {
            let input = matches!(
                event,
                WindowEvent::CursorMoved { .. }
                    | WindowEvent::MouseInput { .. }
                    | WindowEvent::MouseWheel { .. }
                    | WindowEvent::KeyboardInput { .. }
            );
            if input && log.input.is_none() {
                log.input = Some(Instant::now());
            }
        }
        #[cfg(target_os = "macos")]
        let event = match event {
            WindowEvent::MouseInput {
                device_id,
                state,
                button: MouseButton::Left,
            } if if state == ElementState::Pressed {
                self.mods.control_key()
            } else {
                self.ctrl_click
            } =>
            {
                self.ctrl_click = state == ElementState::Pressed;
                self.sync_mods();
                WindowEvent::MouseInput {
                    device_id,
                    state,
                    button: MouseButton::Right,
                }
            }
            e => e,
        };

        match event {
            WindowEvent::CloseRequested => {
                self.app.close_requested();
                if self.app.want_exit {
                    el.exit();
                }
                window.request_redraw();
            }
            WindowEvent::ModifiersChanged(m) => {
                self.mods = m.state();
                self.sync_mods();
            }
            WindowEvent::CursorEntered { .. } => {
                #[cfg(plugin_windows)]
                crate::frames::focus_canvas_from_plugin(true);
            }
            WindowEvent::CursorLeft { .. } => {
                self.app.pointer_left_surface(None);
                self.gfx.scheduler.mark_pending(true);
            }
            WindowEvent::CursorMoved { position, .. } => {
                #[cfg(plugin_windows)]
                crate::frames::focus_canvas_from_plugin(false);
                if self.lock.is_some() {
                    return;
                }
                if self.app.cross_drag() && self.cross_move(None, (position.x, position.y)) {
                    self.sync_cursor(&window);
                    return;
                }
                if let (Some((at, grab_y)), Some((cursor, (l, _, r, _)))) =
                    (self.unmax, screen_state(&window))
                {
                    if !past_drag_distance(at, cursor) {
                        return;
                    }
                    self.unmax = None;
                    let frac = f64::from(at.0 - l) / f64::from((r - l).max(1));
                    set_maximized(&window, false);
                    if let Some((_, (nl, nt, nr, nb))) = screen_state(&window) {
                        let w = nr - nl;
                        let left = at.0 - (frac * f64::from(w)) as i32;
                        let rect = (left, at.1 - grab_y, left + w, at.1 - grab_y + (nb - nt));
                        set_rect(&window, rect);
                        self.grab = Some(Grab {
                            cursor: at,
                            rect,
                            edge: None,
                        });
                    }
                }
                if let (Some(g), Some((cursor, _))) = (self.grab, screen_state(&window)) {
                    let k = window.scale_factor();
                    let min = ((1024.0 * k) as i32, (600.0 * k) as i32);
                    set_rect(&window, g.rect_at(cursor, min));
                    return;
                }
                self.edge = if self.app.drag.is_none() {
                    self.edge_at(&window, position.x, position.y)
                } else {
                    None
                };
                let (mx, my) = self.to_app(&window, position.x, position.y);
                let ime = self.app.ime_allowed();
                self.app.mouse_move(mx, my);
                if ime != self.app.ime_allowed() {
                    window.set_ime_allowed(self.app.ime_allowed());
                }
                self.sync_cursor(&window);
                if self.app.has_damage() {
                    if self.app.drag.is_some() {
                        self.gfx.scheduler.mark_pointer_motion();
                    } else {
                        self.gfx.scheduler.mark_pending(true);
                    }
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                if state == ElementState::Pressed {
                    if let Some(dir) = self.edge {
                        match screen_state(&window) {
                            Some((cursor, rect)) => {
                                self.grab = Some(Grab {
                                    cursor,
                                    rect,
                                    edge: Some(dir),
                                })
                            }
                            None => {
                                let _ = window.drag_resize_window(dir);
                            }
                        }
                        return;
                    }
                    let from = self.app.mouse;
                    let double = self.last_click.elapsed() < Duration::from_millis(350);
                    self.last_click = Instant::now();
                    self.app.mouse_down();
                    self.apply_pending_warp(&window, from);
                    if self.app.cursor_locked() {
                        let (mx, my) = self.app.mouse;
                        let anchor = (
                            f64::from(mx * scale) + f64::from(self.inset.0),
                            f64::from(my * scale) + f64::from(self.inset.1),
                        );
                        self.lock_cursor(&window, anchor, (mx, my));
                    }
                    if self.app.want_drag_window {
                        self.app.want_drag_window = false;
                        if double {
                            set_maximized(&window, !is_maximized(&window));
                        } else if is_maximized(&window) {
                            match screen_state(&window) {
                                Some((cursor, _)) => {
                                    let grab_y =
                                        (self.app.mouse.1 * scale) as i32 + self.inset.1 as i32;
                                    self.unmax = Some((cursor, grab_y));
                                }
                                None => {
                                    let _ = window.drag_window();
                                }
                            }
                        } else {
                            match screen_state(&window) {
                                Some((cursor, rect)) => {
                                    self.grab = Some(Grab {
                                        cursor,
                                        rect,
                                        edge: None,
                                    })
                                }
                                None => {
                                    let _ = window.drag_window();
                                }
                            }
                        }
                    }
                } else {
                    let from = self.app.mouse;
                    self.grab = None;
                    self.unmax = None;
                    self.unlock_cursor();
                    self.app.mouse_up_from(None);
                    if self.app.resize_cursor && self.app.drag.is_none() {
                        self.app.resize_cursor = false;
                    }
                    self.apply_pending_warp(&window, from);
                }
                self.sync_cursor(&window);
                window.set_ime_allowed(self.app.ime_allowed());
                self.gfx.scheduler.mark_pending(true);
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => {
                self.app.mouse_down_right();
                if self.app.cursor_locked() {
                    let (mx, my) = self.app.mouse;
                    let anchor = (
                        f64::from(mx * scale) + f64::from(self.inset.0),
                        f64::from(my * scale) + f64::from(self.inset.1),
                    );
                    self.lock_cursor(&window, anchor, (mx, my));
                }
                self.sync_cursor(&window);
                self.gfx.scheduler.mark_pending(true);
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Middle,
                ..
            } => {
                self.app.mouse_down_middle();
                self.sync_cursor(&window);
                self.gfx.scheduler.mark_pending(true);
            }
            WindowEvent::MouseInput {
                state: ElementState::Released,
                button: b @ (MouseButton::Right | MouseButton::Middle),
                ..
            } => {
                self.app.right_down &= b != MouseButton::Right;
                self.unlock_cursor();
                self.app.mouse_up_from(None);
                self.sync_cursor(&window);
                self.gfx.scheduler.mark_pending(true);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (dx, dy) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x, y),
                    MouseScrollDelta::PixelDelta(p) => (p.x as f32 / 40.0, p.y as f32 / 40.0),
                };
                let from = self.app.mouse;
                self.app
                    .wheel(dx, dy, self.mods.shift_key(), ctrl(self.mods));
                self.apply_pending_warp(&window, from);
                self.gfx.scheduler.mark_pending(true);
            }
            WindowEvent::KeyboardInput { event, .. } => self.handle_keyboard_input(&window, event),
            WindowEvent::Ime(winit::event::Ime::Commit(text)) => {
                if self.app.ime_commit(self.key_on, &text) {
                    self.gfx.scheduler.mark_pending(true);
                    window.request_redraw();
                }
            }
            WindowEvent::DroppedFile(path) => {
                let at = self.external_pointer_on_screen(&window);
                let position = at.and_then(|(cx, cy)| {
                    window.inner_position().ok().map(|p| {
                        self.to_app(
                            &window,
                            f64::from(cx.saturating_sub(p.x)),
                            f64::from(cy.saturating_sub(p.y)),
                        )
                    })
                });
                self.app.drop_files_at(std::iter::once(path), position);
                window.request_redraw();
            }
            WindowEvent::HoveredFile(path) => {
                self.app.hover_file(path);
                self.poll_external_drop_pointer();
                window.request_redraw();
            }
            WindowEvent::HoveredFileCancelled => {
                self.app.cancel_hovered_file();
                window.request_redraw();
            }
            WindowEvent::Occluded(occluded) => {
                self.occluded = occluded;
                if !occluded
                    && (self.deferred_redraw
                        || self.gfx.scheduler.is_pending()
                        || self.app.has_damage())
                {
                    self.deferred_redraw = false;
                    self.gfx.scheduler.mark_pending(true);
                    window.request_redraw();
                }
            }
            WindowEvent::Focused(focused) => {
                #[cfg(all(plugin_windows, target_os = "linux"))]
                crate::frames::main_focused(focused);
                self.app.main_focused(focused);
                self.app.auto_close.main_focused = focused;
                self.publish_viewport(&window, ::app::viewport::WindowChange::FocusChanged, None);
                window.set_ime_allowed(focused && self.app.ime_allowed());
                if focused {
                    self.occluded = false;
                    if self.deferred_redraw
                        || self.gfx.scheduler.is_pending()
                        || self.app.has_damage()
                    {
                        self.deferred_redraw = false;
                        self.gfx.scheduler.mark_pending(true);
                        window.request_redraw();
                    }
                } else {
                    self.unlock_cursor();
                    self.cursor.apply(&window, ::app::app::Cursor::Default);
                    self.grab = None;
                    self.unmax = None;
                    self.app.right_down = false;
                    self.app.focus_lost();
                    if self.app.drag.is_some() {
                        self.app.mouse_up_from(None);
                    }
                    self.gfx.scheduler.mark_pending(false);
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.app.state.editor_host.set_scale(
                    &mut self.app.state.session.plugins,
                    gui_scale(scale_factor) as f32,
                );
                self.inset = insets(&window);
                self.publish_viewport(
                    &window,
                    ::app::viewport::WindowChange::ScaleFactorChanged,
                    None,
                );
            }
            WindowEvent::Resized(size) => {
                self.follow_frame(&window);
                self.inset = insets(&window);
                self.publish_viewport(&window, ::app::viewport::WindowChange::Resized, None);
                if size.width > 0
                    && size.height > 0
                    && self.deferred_redraw
                    && !self.main_render_suspended()
                {
                    self.deferred_redraw = false;
                    self.gfx.scheduler.mark_pending(true);
                    window.request_redraw();
                }
            }
            WindowEvent::Moved(position) => {
                self.follow_frame(&window);
                if window_system(&window) != ::app::viewport::WindowSystem::Wayland
                    && !is_maximized(&window)
                    && window.fullscreen().is_none()
                {
                    let size = window.inner_size();
                    let k = place_k(window.scale_factor());
                    self.main_win = Some(layout::MainWin {
                        pos: (
                            (f64::from(position.x) / k).round() as i32,
                            (f64::from(position.y) / k).round() as i32,
                        ),
                        size: (
                            (f64::from(size.width) / k).round() as u32,
                            (f64::from(size.height) / k).round() as u32,
                        ),
                        max: false,
                    });
                }
                self.publish_viewport(
                    &window,
                    ::app::viewport::WindowChange::Moved,
                    Some(position),
                );
            }
            WindowEvent::RedrawRequested => self.render_main_window(el, &window, scale),
            _ => {}
        }
    }
}

impl Runtime {
    fn apply_pending_warp(&mut self, window: &Window, from: (f32, f32)) {
        let Some((x, y)) = self.app.warp.take() else {
            return;
        };
        let k = ui_scale(window);
        let at = (
            f64::from(x) * k + f64::from(self.inset.0),
            f64::from(y) * k + f64::from(self.inset.1),
        );
        let delta = (f64::from(x - from.0) * k, f64::from(y - from.1) * k);
        if shell::input::reposition_cursor(
            window,
            winit::dpi::PhysicalPosition::new(at.0, at.1),
            delta,
        ) {
            self.app.state.mixer.add_scroll_fallback = None;
            self.app.mouse_move(x, y);
        } else if let Some(dx) = self.app.state.mixer.add_scroll_fallback.take() {
            self.app.state.mixer_scroll = (self.app.state.mixer_scroll + dx).max(0.0);
            self.app.invalidate();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Settings are wired through the live scheduler: Less smooth's 40 Hz cap cannot lower an active animation below
    /// 60 Hz on a supported display, while Ultrasmooth still follows the monitor's refresh.
    #[test]
    fn animation_refresh_settings_use_the_scheduler_floor() {
        let rate = &prefs::ANIMATION_REFRESH_RATE;
        let previous = prefs::index(rate);
        let mut scheduler = gfx::FrameScheduler::new(Instant::now());
        scheduler.animations.set_active(true);
        for mhz in [60_000, 120_000, 144_000, 240_000] {
            scheduler.set_refresh_rate_millihertz(Some(mhz));
            let refresh = scheduler.refresh_interval();

            prefs::set_choice(rate, 0);
            assert_eq!(smooth::frame_cap(), Duration::from_millis(25));
            assert_eq!(
                scheduler.animations.pace(refresh, smooth::frame_cap()),
                gfx::scheduler::MIN_ACTIVE_FRAME_INTERVAL,
                "Less smooth on {mhz} Hz"
            );

            prefs::set_choice(rate, 1);
            assert_eq!(
                scheduler.animations.pace(refresh, smooth::frame_cap()),
                gfx::scheduler::MIN_ACTIVE_FRAME_INTERVAL,
                "Smooth on {mhz} Hz"
            );

            prefs::set_choice(rate, 2);
            assert_eq!(
                scheduler.animations.pace(refresh, smooth::frame_cap()),
                refresh,
                "Ultrasmooth on {mhz} Hz"
            );
        }
        prefs::set_choice(rate, previous);
    }

    /// Main GUI scaling (spec: ui/ui-scaling.md §1): System keeps the monitor's scale, a percentage replaces it.
    #[test]
    fn main_gui_scaling_replaces_the_monitor_scale() {
        let choices = prefs::MAIN_GUI_SCALING.choices;
        let mut got = Vec::new();
        for i in 0..choices.len() {
            prefs::set_choice(&prefs::MAIN_GUI_SCALING, i);
            got.push(gui_scale(1.5));
        }
        assert_eq!(got, [1.5, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 3.5, 4.0]);
        prefs::set_choice(&prefs::MAIN_GUI_SCALING, 0);
        assert_eq!(gui_scale(1.25), 1.25);
    }
}

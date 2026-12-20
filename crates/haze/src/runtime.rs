// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Runtime event-loop adapter coordinating Haze's app, windows and rendering.

#[path = "detached_win.rs"]
mod detached_win;

#[cfg(plugin_windows)]
use crate::frames;
use crate::{gfx, plugin_rebuild, splash};
#[cfg(target_os = "macos")]
use crate::menu_bar;
#[cfg(all(target_os = "macos", feature = "plugin-windows"))]
use crate::window_check;

use ::app::*;

use std::num::NonZeroU32;
use std::rc::Rc;
use std::time::{Duration, Instant};

use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{
    DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, StartCause, Touch, TouchPhase, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::ModifiersState;
use winit::window::{CursorGrabMode, ResizeDirection, Window, WindowId};

use ::app::app::App;
use ui::Canvas;

pub(crate) struct Runtime {
    app: App,
    window: Option<Rc<Window>>,
    surface: Option<shell::surface::WindowSurface>,
    #[cfg(any(target_os = "linux", test))]
    gpu: Option<gfx::linux_gpu::LinuxGpu>,
    canvas: Option<Canvas>,
    mods: ModifiersState,
    last_click: Instant,
    /// While a scroll-bar right-drag runs: the physical cursor position it is held at, and the
    /// virtual (logical) mouse position fed to the app.
    lock: Option<((f64, f64), (f32, f32))>,
    /// The held cursor is locked by the window system (Wayland's pointer lock): it stays put by itself and cannot be
    /// warped. Otherwise (Windows, X11) it is warped back to the anchor after each move.
    pointer_locked: bool,
    /// The held cursor's window: a detached window's (`detached_win`), or the main window's (`None`).
    lock_on: Option<::app::app::Win>,
    cursor: shell::cursor::CursorManager,
    /// Main-window border in device pixels (left, top, right, bottom); zero when maximized.
    inset: (u32, u32, u32, u32),
    /// The border edge under the mouse (drags resize the OS window).
    edge: Option<ResizeDirection>,
    /// A title-bar move or edge resize done by hand: cursor and window rect (screen px) at the press, and the edge
    /// (None = move). The system's own move / size loops block the event loop, which froze all drawing.
    grab: Option<Grab>,
    /// A press on the maximized window's title bar: the cursor (screen px) and its height in the window (physical px).
    /// The window is restored under the cursor and moved once the cursor travels past the drag distance; a click
    /// alone leaves it maximized.
    unmax: Option<((i32, i32), i32)>,
    /// Haze Graphics Backend: frame scheduling, monitor refresh sync, damage tracking, presentation & metrics.
    gfx: gfx::GraphicsBackend,
    /// The startup splash, until startup is done and it has faded away (`splash`).
    splash: Option<splash::Splash>,
    /// The main window has shown its first frame.
    shown: bool,
    /// `OS_FRAMES=<file>`: one line per frame (see `FrameLog`).
    frames: Option<FrameLog>,
    /// Wakes the app while a modal loop holds up winit's (see `stall`).
    watchdog: std::sync::Arc<stall::Watchdog>,
    /// macOS: the left button went down with Control held, which is a right click there; its release is one too.
    ctrl_click: bool,
    /// The main window's restored frame and whether it is maximized, kept for the next start as the app closes
    /// (`layout`): the last run's at first, then followed as the window moves and resizes (`follow_frame`).
    main_win: Option<layout::MainWin>,
    /// The detached windows' native windows (Options ▸ Detached, `detached_win`).
    detached: Vec<detached_win::DetWin>,
    /// Linux native desktop file transfers. On Wayland this binds the data device to the
    /// existing winit display and main surface; X11 keeps using winit's native events.
    #[cfg(target_os = "linux")]
    file_transfer: Option<shell::file_transfer::FileTransfer>,
    clipboard: Option<shell::clipboard::Clipboard>,
    pending_paste: std::collections::HashMap<u64, (Option<::app::app::Win>, u64)>,
    input_sequence: u64,
    cache_trim_at: Option<Instant>,
    cache_trimmed_since_activity: bool,
    /// The key event being handled came to this detached window: it goes to the app on that window's surface.
    key_on: Option<::app::app::Win>,
    /// The finger or pen that stands in for the mouse, and where it last was (physical pixels in its window). The window
    /// system reports a touch apart from the mouse and sends no mouse events for it (`touch_event`).
    touch: Option<(u64, (f64, f64))>,
}

/// Frame timing for tuning (`OS_FRAMES=<file>`): per frame the time, what was repainted (`full` or the number of
/// damage rects and their device pixels), paint and present milliseconds, and how long the oldest input it answers
/// waited; slow ticks too.
struct FrameLog {
    out: std::io::BufWriter<std::fs::File>,
    start: Instant,
    /// The first input event since the last frame.
    input: Option<Instant>,
    steps: u64,
    last_steps: u64,
    window_events: u64,
    device_events: u64,
    user_events: u64,
    redraw_events: u64,
    cursor_events: u64,
    mouse_events: u64,
    keyboard_events: u64,
    device_motion_events: u64,
    other_window_events: u64,
    resume_time_reached: u64,
    wait_cancelled_with_deadline: u64,
    wait_cancelled_without_deadline: u64,
    poll_causes: u64,
    init_causes: u64,
    last_window_events: u64,
    last_device_events: u64,
    last_user_events: u64,
    last_redraw_events: u64,
    last_cursor_events: u64,
    last_mouse_events: u64,
    last_keyboard_events: u64,
    last_device_motion_events: u64,
    last_other_window_events: u64,
    last_resume_time_reached: u64,
    last_wait_cancelled_with_deadline: u64,
    last_wait_cancelled_without_deadline: u64,
    last_poll_causes: u64,
    last_init_causes: u64,
    last_report: Instant,
}

impl FrameLog {
    fn open() -> Option<FrameLog> {
        let path = std::env::var_os("OS_FRAMES")?;
        let file = std::fs::File::create(path).ok()?;
        let start = Instant::now();
        let mut log = FrameLog {
            out: std::io::BufWriter::new(file),
            start,
            input: None,
            steps: 0,
            last_steps: 0,
            window_events: 0,
            device_events: 0,
            user_events: 0,
            redraw_events: 0,
            cursor_events: 0,
            mouse_events: 0,
            keyboard_events: 0,
            device_motion_events: 0,
            other_window_events: 0,
            resume_time_reached: 0,
            wait_cancelled_with_deadline: 0,
            wait_cancelled_without_deadline: 0,
            poll_causes: 0,
            init_causes: 0,
            last_window_events: 0,
            last_device_events: 0,
            last_user_events: 0,
            last_redraw_events: 0,
            last_cursor_events: 0,
            last_mouse_events: 0,
            last_keyboard_events: 0,
            last_device_motion_events: 0,
            last_other_window_events: 0,
            last_resume_time_reached: 0,
            last_wait_cancelled_with_deadline: 0,
            last_wait_cancelled_without_deadline: 0,
            last_poll_causes: 0,
            last_init_causes: 0,
            last_report: start,
        };
        // Wall-clock start (Unix seconds), to line the log up with a script driving the app.
        let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        log.line(format_args!("start {unix:.3}"));
        Some(log)
    }

    fn line(&mut self, text: std::fmt::Arguments) {
        use std::io::Write;
        let _ = writeln!(self.out, "{:9.1} {text}", self.start.elapsed().as_secs_f64() * 1000.0);
        // Flushed at once: the app may be killed rather than closed.
        let _ = self.out.flush();
    }
}

/// The app's Ctrl: the Control key, and on macOS the Command key (Command + S saves there).
fn ctrl(m: ModifiersState) -> bool {
    m.control_key() || (cfg!(target_os = "macos") && m.super_key())
}

#[derive(Clone, Copy)]
struct Grab {
    cursor: (i32, i32),
    rect: (i32, i32, i32, i32),
    edge: Option<ResizeDirection>,
}

/// Whether the window fills the screen's work area. Windows: asked of the system, since winit hears of a maximize the
/// system makes (the taskbar, Win+Up, coming back from the taskbar) only after the move that comes with it, which would
/// be taken for the restored frame (`Runtime::follow_frame`).
fn is_maximized(window: &Window) -> bool {
    shell::window::is_maximized(window)
}

fn screen_state(window: &Window) -> Option<shell::display::ScreenState> {
    shell::display::screen_state(window)
}

fn set_maximized(window: &Window, on: bool) {
    shell::window::set_maximized(window, on);
}

/// Move / resize the window to `rect` (left, top, right, bottom) in one call.
fn set_rect(window: &Window, r: (i32, i32, i32, i32)) {
    #[cfg(any(windows, target_os = "macos"))]
    let _ = shell::window::set_outer_rect(window, r);
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = (window, r);
}

fn past_drag_distance(from: (i32, i32), to: (i32, i32)) -> bool {
    shell::input::past_drag_distance(from, to)
}

impl Grab {
    /// The window rect for the cursor at `cursor`, never below `min` (physical px).
    fn rect_at(&self, cursor: (i32, i32), min: (i32, i32)) -> (i32, i32, i32, i32) {
        use ResizeDirection::*;
        let (dx, dy) = (cursor.0 - self.cursor.0, cursor.1 - self.cursor.1);
        let (mut l, mut t, mut r, mut b) = self.rect;
        let Some(e) = self.edge else { return (l + dx, t + dy, r + dx, b + dy) };
        if matches!(e, West | NorthWest | SouthWest) {
            l = (l + dx).min(r - min.0);
        }
        if matches!(e, East | NorthEast | SouthEast) {
            r = (r + dx).max(l + min.0);
        }
        if matches!(e, North | NorthWest | NorthEast) {
            t = (t + dy).min(b - min.1);
        }
        if matches!(e, South | SouthWest | SouthEast) {
            b = (b + dy).max(t + min.1);
        }
        (l, t, r, b)
    }
}

/// Border of the restored main window (spec ui/main-window.md §12), logical px: left, top, right, bottom.
const BORDER: (f32, f32, f32, f32) = (6.0, 2.0, 6.0, 6.0);
/// Depth of the resize zone along the top edge and the size of the corner squares (logical px).
const TOP_GRIP: f32 = 4.0;
const CORNER: f32 = 14.0;

/// The main window's UI scale: its monitor's, or the one chosen (`gui_scale`). Read at every event and paint, so a new
/// choice applies at once, as a change of the monitor's scale does.
fn ui_scale(window: &Window) -> f64 {
    gui_scale(window.scale_factor())
}

/// Which native window protocol winit created. Runtime detection matters on Linux, where the same binary can use
/// Wayland (including Hyprland) or X11 depending on the session.
fn window_system(window: &Window) -> ::app::viewport::WindowSystem {
    use ::app::viewport::WindowSystem::*;

    match shell::display::backend(window) {
        shell::display::Backend::Wayland => Wayland,
        shell::display::Backend::X11 => X11,
        shell::display::Backend::Windows => Windows,
        shell::display::Backend::MacOS => MacOS,
        shell::display::Backend::Unknown => Unknown,
    }
}

/// The main window's outer top-left and inner size in the window system's own units (`place_k`); `None` where a window
/// has no position (Wayland).
fn frame_of(window: &Window) -> Option<((i32, i32), (u32, u32))> {
    shell::display::frame(window, shell::display::placement_scale(window.scale_factor()))
}

pub(crate) fn place_k(scale: f64) -> f64 {
    shell::display::placement_scale(scale)
}

/// The screens ([left, top, right, bottom]) in the window system's own units (`place_k`).
fn screens(el: &ActiveEventLoop) -> Vec<[i32; 4]> {
    shell::display::screens(el, shell::display::placement_scale)
}

fn insets(window: &Window) -> (u32, u32, u32, u32) {
    // Linux asks the compositor/window manager for native decorations. Do not reserve or paint a second
    // client-side frame inside the native client area; tiling compositors such as Hyprland stay borderless.
    if cfg!(target_os = "linux") || is_maximized(window) || window.fullscreen().is_some() {
        return (0, 0, 0, 0);
    }
    let k = ui_scale(window) as f32;
    let d = |v: f32| (v * k).round() as u32;
    (d(BORDER.0), d(BORDER.1), d(BORDER.2), d(BORDER.3))
}

/// Draw the border into the frame buffer around the canvas (§12): 1 px outline, a 1 px highlight
/// along the top, the frame, and a 1 px inner line at the left, right and bottom of the canvas.
fn draw_border(buf: &mut [u32], w: usize, h: usize, (l, t, r, b): (u32, u32, u32, u32)) {
    if l == 0 || t == 0 || w < 2 * (l + r) as usize || h < 2 * (t + b) as usize {
        return;
    }
    let (l, t, r, b) = (l as usize, t as usize, r as usize, b as usize);
    let mut rect = |x0: usize, y0: usize, x1: usize, y1: usize, c: u32| {
        for y in y0.min(h)..y1.min(h) {
            buf[y * w + x0.min(w)..y * w + x1.min(w)].fill(c);
        }
    };
    let (frame, outline, light, inner) = (0x2e3234, 0x202426, 0x393d3f, 0x2a2d2f);
    rect(0, 0, w, t, frame);
    rect(0, h - b, w, h, frame);
    rect(0, 0, l, h, frame);
    rect(w - r, 0, w, h, frame);
    if t > 1 {
        rect(1, 1, w - 1, 2, light);
    }
    rect(l - 1, t, l, h - b + 1, inner);
    rect(w - r, t, w - r + 1, h - b + 1, inner);
    rect(l - 1, h - b, w - r + 1, h - b + 1, inner);
    rect(0, 0, w, 1, outline);
    rect(0, h - 1, w, h, outline);
    rect(0, 0, 1, h, outline);
    rect(w - 1, 0, w, h, outline);
}

impl Runtime {
    fn caches_need_idle_trim(&self) -> bool {
        self.canvas.as_ref().is_some_and(Canvas::needs_idle_trim) || self.detached_needs_idle_trim()
    }

    fn note_cache_activity(&mut self) {
        self.cache_trim_at = None;
        self.cache_trimmed_since_activity = false;
    }

    fn trim_idle_caches(&mut self) {
        if let Some(canvas) = &mut self.canvas {
            canvas.trim_idle_caches();
        }
        self.trim_detached_idle_caches();
    }

    /// Motion of the held cursor (`lock`), in physical pixels: the virtual position follows it, and the hidden cursor is
    /// held at the anchor. Held in a detached window, the motion goes to that window's surface.
    fn held_motion(&mut self, delta: (f64, f64)) {
        let (Some((anchor, virt)), Some(window)) = (self.lock, self.lock_window()) else { return };
        let scale = ui_scale(&window);
        let v = (virt.0 + (delta.0 / scale) as f32, virt.1 + (delta.1 / scale) as f32);
        self.lock = Some((anchor, v));
        self.app.on(self.lock_on, |a| a.mouse_move(v.0, v.1));
        if !self.pointer_locked {
            let _ = shell::input::set_cursor_position(&window, winit::dpi::PhysicalPosition::new(anchor.0, anchor.1));
        }
        if self.lock_on.is_some_and(|w| self.app.detached_dirty(w)) {
            window.request_redraw();
        }
        self.gfx.scheduler.mark_pending(true);
    }

    /// A touch screen's finger or pen plays the left mouse button: the first one down moves the pointer there and
    /// presses, its moves move the pointer, and lifting it (or the system cancelling it) releases. Other fingers down at
    /// the same time do nothing. While a knob or scroll-bar drag holds the cursor (`lock`), the finger's moves drive it
    /// as the mouse's raw motion would.
    fn touch_event(&mut self, el: &ActiveEventLoop, id: WindowId, touch: Touch) {
        let Touch { device_id, phase, location, id: finger, .. } = touch;
        let at = (location.x, location.y);
        let moved = WindowEvent::CursorMoved { device_id, position: location };
        let button = |state| WindowEvent::MouseInput { device_id, state, button: MouseButton::Left };
        match phase {
            TouchPhase::Started => {
                if self.touch.is_some() {
                    return;
                }
                self.touch = Some((finger, at));
                self.window_event(el, id, moved);
                self.window_event(el, id, button(ElementState::Pressed));
            }
            TouchPhase::Moved => {
                let Some((held, last)) = self.touch else { return };
                if held != finger {
                    return;
                }
                self.touch = Some((finger, at));
                if self.lock.is_some() {
                    self.held_motion((at.0 - last.0, at.1 - last.1));
                } else {
                    self.window_event(el, id, moved);
                }
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                if self.touch.is_none_or(|(held, _)| held != finger) {
                    return;
                }
                self.touch = None;
                if self.lock.is_none() {
                    self.window_event(el, id, moved);
                }
                self.window_event(el, id, button(ElementState::Released));
            }
        }
    }

    /// Holds the cursor for a drag that moves a value rather than the cursor (knobs, scroll-bar right-drags): hidden,
    /// with raw motion driving the virtual position `virt` (`device_event`).
    fn lock_cursor(&mut self, window: &Window, anchor: (f64, f64), virt: (f32, f32)) {
        self.lock = Some((anchor, virt));
        self.lock_on = None;
        self.pointer_locked = shell::input::set_cursor_grab(window, CursorGrabMode::Locked).is_ok();
        self.cursor.set_captured(window, true);
    }

    /// The window holding the cursor (`lock_on`).
    fn lock_window(&self) -> Option<Rc<Window>> {
        match self.lock_on {
            Some(w) => self.detached.iter().find(|d| d.win == w).map(|d| d.window.clone()),
            None => self.window.clone(),
        }
    }

    /// Ends a held drag: the cursor shows again where the drag started, as if it never moved.
    fn unlock_cursor(&mut self) {
        let Some(window) = self.lock_window() else {
            self.lock = None;
            self.lock_on = None;
            self.pointer_locked = false;
            return;
        };
        let Some((anchor, _)) = self.lock.take() else { return };
        // Under a pointer lock this is where the cursor reappears once unlocked.
        let _ = shell::input::set_cursor_position(&window, winit::dpi::PhysicalPosition::new(anchor.0, anchor.1));
        if std::mem::take(&mut self.pointer_locked) {
            let _ = shell::input::set_cursor_grab(&window, CursorGrabMode::None);
        }
        self.cursor.set_captured(&window, false);
        self.lock_on = None;
    }

    /// Show the cursor the app wants (resize arrows over edges and note ends).
    fn sync_cursor(&mut self, window: &Window) {
        let c = match self.edge {
            Some(ResizeDirection::East | ResizeDirection::West) => ::app::app::Cursor::EwResize,
            Some(ResizeDirection::North | ResizeDirection::South) => ::app::app::Cursor::NsResize,
            Some(ResizeDirection::NorthWest | ResizeDirection::SouthEast) => ::app::app::Cursor::NwseResize,
            Some(_) => ::app::app::Cursor::NeswResize,
            None => self.app.cursor(),
        };
        self.cursor.apply(window, c);
    }

    /// Refresh all surfaces when a shortcut changes the editing tool.
    fn sync_tool_cursors(&mut self, main: &Window) {
        self.sync_cursor(main);
        for detached in &self.detached {
            let cursor = self.app.on_surface(detached.win, |app| app.cursor());
            self.cursor.apply(&detached.window, cursor);
        }
    }

    /// The resize edge at physical position (x, y) of the restored window, if any.
    fn edge_at(&self, window: &Window, x: f64, y: f64) -> Option<ResizeDirection> {
        if self.inset == (0, 0, 0, 0) {
            return None;
        }
        let size = window.inner_size();
        let (w, h) = (f64::from(size.width), f64::from(size.height));
        let k = ui_scale(window);
        let (l, r, b) = (f64::from(self.inset.0), f64::from(self.inset.2), f64::from(self.inset.3));
        let t = f64::from(TOP_GRIP) * k;
        let c = f64::from(CORNER) * k;
        let (left, right, top, bottom) = (x < l, x >= w - r, y < t, y >= h - b);
        let (near_l, near_r, near_t, near_b) = (x < c, x >= w - c, y < c, y >= h - c);
        use ResizeDirection::*;
        Some(if (top && near_l) || (left && near_t) {
            NorthWest
        } else if (top && near_r) || (right && near_t) {
            NorthEast
        } else if (bottom && near_l) || (left && near_b) {
            SouthWest
        } else if (bottom && near_r) || (right && near_b) {
            SouthEast
        } else if left {
            West
        } else if right {
            East
        } else if top {
            North
        } else if bottom {
            South
        } else {
            return None;
        })
    }

    /// The app's modifier flags from the keyboard's.
    fn sync_mods(&mut self) {
        self.app.ctrl = ctrl(self.mods) && (!self.ctrl_click || self.mods.super_key());
        self.app.shift = self.mods.shift_key();
        self.app.alt = self.mods.alt_key();
        self.app.rshift &= self.app.shift;
    }

    /// Logical app coordinates of a physical window position (the canvas sits inside the border).
    fn to_app(&self, window: &Window, x: f64, y: f64) -> (f32, f32) {
        let k = ui_scale(window);
        (((x - f64::from(self.inset.0)) / k) as f32, ((y - f64::from(self.inset.1)) / k) as f32)
    }

    /// Current native pointer position in desktop pixels. Windows and macOS expose this directly; X11 can query the
    /// root pointer. Wayland deliberately does not expose global coordinates, so it relies on cursor events delivered
    /// by the compositor while a drag is over the surface.
    fn external_pointer_on_screen(&self, window: &Window) -> Option<(i32, i32)> {
        shell::input::global_cursor_position(window)
    }

    /// Winit's file-hover event does not carry a pointer coordinate, and Windows may not send CursorMoved while the
    /// shell is performing its native file-drag loop. Sample the native pointer only during that short-lived drag so
    /// the Playlist ghost remains attached to the actual release position without idle polling.
    fn poll_external_drop_pointer(&mut self) {
        if !self.app.has_external_file_hover() {
            return;
        }
        let Some(window) = self.window.clone() else { return };
        let Some((cx, cy)) = self.external_pointer_on_screen(&window) else { return };
        let Ok(origin) = window.inner_position() else { return };
        let (x, y) =
            self.to_app(&window, f64::from(cx.saturating_sub(origin.x)), f64::from(cy.saturating_sub(origin.y)));
        self.app.external_drop_move(x, y);
        if self.app.has_damage() {
            self.gfx.scheduler.mark_pending(true);
        }
    }

    /// Follows the main window for `layout`: its frame while it is neither maximized, minimized nor full screen, and
    /// whether it is maximized (as it was while minimized).
    fn follow_frame(&mut self, window: &Window) {
        if window.is_minimized() == Some(true) || window.fullscreen().is_some() {
            return;
        }
        let max = is_maximized(window);
        match frame_of(window) {
            Some((pos, size)) if !max => self.main_win = Some(layout::MainWin { pos, size, max }),
            _ => {
                if let Some(m) = &mut self.main_win {
                    m.max = max;
                }
            }
        }
    }

    /// Translate the native window state into the same metrics on Wayland, X11 and Win32. Wayland deliberately leaves
    /// the global position unknown; the layout is window-local and uses configure sizes / scale instead.
    fn publish_viewport(
        &mut self,
        window: &Window,
        change: ::app::viewport::WindowChange,
        moved_to: Option<winit::dpi::PhysicalPosition<i32>>,
    ) {
        use ::app::viewport::WindowMetrics;

        let native_size = window.inner_size();
        if native_size.width == 0 || native_size.height == 0 {
            return;
        }
        let inset = insets(window);
        let canvas_size = (
            native_size.width.saturating_sub(inset.0 + inset.2).max(1),
            native_size.height.saturating_sub(inset.1 + inset.3).max(1),
        );
        let scale = ui_scale(window) as f32;
        let place = place_k(window.scale_factor());
        // Wayland intentionally does not expose global toplevel coordinates. Position is not needed for window-local
        // layout; size and scale are the portable inputs. X11 and Win32 can publish the desktop position.
        let position = (window_system(window) != ::app::viewport::WindowSystem::Wayland)
            .then(|| moved_to.or_else(|| window.outer_position().ok()))
            .flatten()
            .map(|p| ((f64::from(p.x) / place).round() as i32, (f64::from(p.y) / place).round() as i32));
        let monitor_size = window.current_monitor().map(|m| {
            let size = m.size();
            let k = place_k(m.scale_factor());
            ((f64::from(size.width) / k).round() as u32, (f64::from(size.height) / k).round() as u32)
        });
        let metrics = WindowMetrics {
            system: window_system(window),
            window_size_px: (native_size.width, native_size.height),
            canvas_size_px: canvas_size,
            logical_size: (canvas_size.0 as f32 / scale.max(0.01), canvas_size.1 as f32 / scale.max(0.01)),
            position,
            monitor_size,
            system_scale: window.scale_factor() as f32,
            ui_scale: scale,
            maximized: is_maximized(window) || window.fullscreen().is_some(),
            focused: window.has_focus(),
        };
        if self.app.update_viewport(change, metrics) {
            self.gfx.scheduler.mark_pending(true);
            window.request_redraw();
        }
    }

    /// Ticks the app, asks for a frame when one is due and sets the next wake-up: from `about_to_wait`, or from a
    /// watchdog wake while a modal loop holds up winit's (`held`, see `stall`).
    fn step(&mut self, el: &ActiveEventLoop, held: bool) {
        if self.app.restart_requested {
            el.exit();
            return;
        }
        // Animate while playing; otherwise repaint a few times a second (peaks, clock).
        let now = Instant::now();
        self.poll_external_drop_pointer();
        let external_drag = self.app.has_external_file_hover();
        let mut wake = if self.app.needs_schedule() || external_drag {
            Some(now + Duration::from_millis(if self.app.animating() { 4 } else { 16 }))
        } else {
            None
        };
        if self.cache_trim_at.is_some_and(|at| now >= at) {
            self.trim_idle_caches();
            self.cache_trim_at = None;
            self.cache_trimmed_since_activity = true;
        }
        if !self.cache_trimmed_since_activity && self.cache_trim_at.is_none() && self.caches_need_idle_trim() {
            self.cache_trim_at = Some(now + Duration::from_secs(120));
        }
        if let Some(at) = self.cache_trim_at {
            wake = Some(wake.map_or(at, |scheduled| scheduled.min(at)));
        }
        // Unsaved changes were answered (or there were none): the window closes.
        if self.app.want_exit {
            el.exit();
        }
        // Ctrl+C in the terminal, or a kill: closes without asking (`exiting` keeps unsaved changes as a backup).
        #[cfg(unix)]
        if stop_signal::asked() {
            el.exit();
        }
        // macOS: Quit from the menu bar or the Dock asks about unsaved changes as closing the window does; AppKit waits
        // for the answer. A Quit while a dialog is open is turned down (the dialog is answered first).
        #[cfg(target_os = "macos")]
        {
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
            // A project double-clicked in the Finder opens as a dropped one would.
            for path in shell::platform::macos::take_opened() {
                self.app.drop_file(path);
                self.gfx.scheduler.mark_pending(true);
            }
            // The menu bar: what was chosen in it, then its entries as they read now.
            for (menu, i) in menu_bar::take_picks() {
                // As a click on the window's own menu does (`App::mouse_down`): the whole canvas is painted again.
                self.app.invalidate();
                self.app.act(views::menus::pick(menu, i));
                self.gfx.scheduler.mark_pending(true);
            }
            menu_bar::update(views::menus::bar_model(&self.app.state));
        }
        if self.app.tick() {
            self.gfx.scheduler.mark_pending(false);
        }
        if let Some(next) = self.app.next_cpu_panel_update(now) {
            wake = Some(wake.map_or(next, |scheduled| scheduled.min(next)));
        }
        if let Some(next) = self.app.next_recovery_update() {
            wake = Some(wake.map_or(next, |scheduled| scheduled.min(next)));
        }
        self.sync_detached(el);
        // The startup splash: the opened project's loading moves its gauge on; once the main window has shown and
        // nothing is loading, it finishes. It is dropped when it has faded away.
        if let Some(s) = &self.splash {
            match self.app.project_loading() {
                Some((p, what)) => s.step(splash::LOADING + (splash::LOADED - splash::LOADING) * p, &what),
                None if self.shown => s.finish(),
                None => {}
            }
            if s.gone() {
                self.splash = None;
            }
        }
        // Linux: a docked plugin window uncovered part of the main window, which needs presenting again.
        #[cfg(all(plugin_windows, target_os = "linux"))]
        {
            if crate::frames::exposed() {
                self.gfx.scheduler.mark_pending(false);
            }
        }
        if let Some(log) = &mut self.frames {
            log.steps += 1;
            let elapsed = now.saturating_duration_since(log.last_report);
            if elapsed >= Duration::from_secs(1) {
                let (
                    transport_playing,
                    master_signal,
                    meter_or_monitor,
                    loading,
                    external_pending,
                    ui_pending_or_damage,
                ) = self.app.idle_wake_diagnostics();
                let window_events = log.window_events.saturating_sub(log.last_window_events);
                let device_events = log.device_events.saturating_sub(log.last_device_events);
                let user_events = log.user_events.saturating_sub(log.last_user_events);
                let steps = log.steps.saturating_sub(log.last_steps);
                let associated = window_events.saturating_add(device_events).saturating_add(user_events);
                let unattributed = steps.saturating_sub(associated);
                let redraw = log.redraw_events.saturating_sub(log.last_redraw_events);
                let cursor = log.cursor_events.saturating_sub(log.last_cursor_events);
                let mouse = log.mouse_events.saturating_sub(log.last_mouse_events);
                let keyboard = log.keyboard_events.saturating_sub(log.last_keyboard_events);
                let device_motion = log.device_motion_events.saturating_sub(log.last_device_motion_events);
                let other_window = log.other_window_events.saturating_sub(log.last_other_window_events);
                let resume_time_reached = log.resume_time_reached.saturating_sub(log.last_resume_time_reached);
                let wait_cancelled_with_deadline =
                    log.wait_cancelled_with_deadline.saturating_sub(log.last_wait_cancelled_with_deadline);
                let wait_cancelled_without_deadline =
                    log.wait_cancelled_without_deadline.saturating_sub(log.last_wait_cancelled_without_deadline);
                let poll_causes = log.poll_causes.saturating_sub(log.last_poll_causes);
                let init_causes = log.init_causes.saturating_sub(log.last_init_causes);
                log.line(format_args!(
                    "steps {} over {:.3} s schedule={} animating={} damage={} monitor={} pending_scheduler={} transport={} signal={} meters={} loading={} external={} ui_pending={} sources(window={} device={} user={} unattributed={} types(redraw={} cursor={} mouse={} keyboard={} device_motion={} other_window={}) causes(resume={} wait_deadline={} wait_no_deadline={} poll={} init={}))",
                    steps,
                    elapsed.as_secs_f64(),
                    self.app.needs_schedule(),
                    self.app.animating(),
                    self.app.has_damage(),
                    self.app.monitor_dirty(),
                    self.gfx.scheduler.is_pending(),
                    transport_playing,
                    master_signal,
                    meter_or_monitor,
                    loading,
                    external_pending,
                    ui_pending_or_damage,
                    window_events,
                    device_events,
                    user_events,
                    unattributed,
                    redraw,
                    cursor,
                    mouse,
                    keyboard,
                    device_motion,
                    other_window,
                    resume_time_reached,
                    wait_cancelled_with_deadline,
                    wait_cancelled_without_deadline,
                    poll_causes,
                    init_causes
                ));
                log.last_steps = log.steps;
                log.last_window_events = log.window_events;
                log.last_device_events = log.device_events;
                log.last_user_events = log.user_events;
                log.last_redraw_events = log.redraw_events;
                log.last_cursor_events = log.cursor_events;
                log.last_mouse_events = log.mouse_events;
                log.last_keyboard_events = log.keyboard_events;
                log.last_device_motion_events = log.device_motion_events;
                log.last_other_window_events = log.other_window_events;
                log.last_resume_time_reached = log.resume_time_reached;
                log.last_wait_cancelled_with_deadline = log.wait_cancelled_with_deadline;
                log.last_wait_cancelled_without_deadline = log.wait_cancelled_without_deadline;
                log.last_poll_causes = log.poll_causes;
                log.last_init_causes = log.init_causes;
                log.last_report = now;
            }
            let took = now.elapsed().as_secs_f64() * 1000.0;
            if took > 2.0 {
                log.line(format_args!("tick {took:.2}"));
            }
            if held {
                log.line(format_args!("held"));
            }
        }
        // winit stops dispatching after each frame and comes back here: asking for the next frame at once would keep
        // our WM_PAINT pending forever while playing, and the plugin windows would never paint.
        self.gfx.scheduler.animations.set_active(self.app.animating());
        match self.gfx.scheduler.decide(now, smooth::frame_cap(), self.app.monitor_dirty()) {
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
    /// Apply normalized desktop file-transfer events on the UI thread. The protocol bridge
    /// reads URI data asynchronously; decoding/import continues through App's shared workers.
    #[cfg(target_os = "linux")]
    fn process_file_transfer(&mut self) {
        use shell::file_transfer::FileTransferEvent as E;
        let Some(events) = self.file_transfer.as_mut().map(|transfer| transfer.poll()) else { return };
        let Some(window) = self.window.clone() else { return };
        let mut changed = false;
        for event in events {
            match event {
                E::Hovered { x, y, paths } => {
                    if let Some(path) = paths.into_iter().next() {
                        self.app.hover_file(path);
                        let (x, y) = self.to_app(
                            &window,
                            f64::from(x) * window.scale_factor(),
                            f64::from(y) * window.scale_factor(),
                        );
                        self.app.external_drop_move(x, y);
                    }
                    changed = true;
                }
                E::Moved { x, y } => {
                    let (x, y) = self.to_app(
                        &window,
                        f64::from(x) * window.scale_factor(),
                        f64::from(y) * window.scale_factor(),
                    );
                    self.app.external_drop_move(x, y);
                    changed = true;
                }
                E::Left => {
                    self.app.cancel_hovered_file();
                    changed = true;
                }
                E::Dropped { x, y, paths } => {
                    let (x, y) = self.to_app(
                        &window,
                        f64::from(x) * window.scale_factor(),
                        f64::from(y) * window.scale_factor(),
                    );
                    self.app.drop_files_at(paths, Some((x, y)));
                    changed = true;
                }
                E::Failed(reason) => {
                    self.app.cancel_hovered_file();
                    self.app.state.message = Some(format!("Could not receive dropped files: {reason}"));
                    self.app.invalidate();
                    changed = true;
                }
            }
        }
        if changed {
            self.gfx.scheduler.mark_pending(true);
            window.request_redraw();
        }
        let detached = self
            .detached
            .iter_mut()
            .filter_map(|d| d.transfer.as_mut().map(|transfer| (d.win, d.window.clone(), transfer.poll())))
            .collect::<Vec<_>>();
        for (win, window, events) in detached {
            let k = ui_scale(&window);
            let mut changed = false;
            for event in events {
                match event {
                    E::Hovered { x, y, paths } => {
                        if let Some(path) = paths.into_iter().next() {
                            let x = (f64::from(x) * window.scale_factor() / k) as f32;
                            let y = (f64::from(y) * window.scale_factor() / k) as f32;
                            self.app.on_surface(win, |a| {
                                a.mouse_move(x, y);
                                a.hover_file(path);
                                a.external_drop_move(x, y);
                            });
                        }
                        changed = true;
                    }
                    E::Moved { x, y } => {
                        let x = (f64::from(x) * window.scale_factor() / k) as f32;
                        let y = (f64::from(y) * window.scale_factor() / k) as f32;
                        self.app.on_surface(win, |a| a.external_drop_move(x, y));
                        changed = true;
                    }
                    E::Left => {
                        self.app.on_surface(win, App::cancel_hovered_file);
                        changed = true;
                    }
                    E::Dropped { x, y, paths } => {
                        let x = (f64::from(x) * window.scale_factor() / k) as f32;
                        let y = (f64::from(y) * window.scale_factor() / k) as f32;
                        self.app.on_surface(win, |a| a.drop_files_at(paths, Some((x, y))));
                        changed = true;
                    }
                    E::Failed(reason) => {
                        self.app.on_surface(win, |a| {
                            a.cancel_hovered_file();
                            a.state.message = Some(format!("Could not receive dropped files: {reason}"));
                            a.invalidate();
                        });
                        changed = true;
                    }
                }
            }
            if changed {
                self.gfx.scheduler.mark_pending(true);
                window.request_redraw();
            }
        }
    }

    fn dispatch_clipboard_requests(&mut self, on: Option<::app::app::Win>) {
        use ::app::text_clipboard::DesktopRequest as R;
        let Some(clipboard) = &self.clipboard else { return };
        for request in ::app::text_clipboard::take_requests() {
            match request {
                R::ReadText(id) => {
                    self.pending_paste.insert(id, (on, self.input_sequence));
                    let _ = clipboard.read_text(id);
                }
                R::WriteText(value) => {
                    let _ = clipboard.write_text(value);
                }
                R::WriteFiles(paths) => {
                    let _ = clipboard.write_files(paths);
                }
            }
        }
    }

    fn process_clipboard(&mut self) {
        use shell::clipboard::ClipboardEvent as E;
        let Some(events) = self.clipboard.as_ref().map(shell::clipboard::Clipboard::poll) else { return };
        let mut changed = false;
        for event in events {
            match event {
                E::Text { request, value } => {
                    let Some((on, input_sequence)) = self.pending_paste.get(&request).copied() else { continue };
                    if input_sequence != self.input_sequence {
                        self.pending_paste.remove(&request);
                        continue;
                    }
                    if value.as_deref().is_none_or(str::is_empty) {
                        if let Some(clipboard) = &self.clipboard {
                            let _ = clipboard.read_files(request);
                        }
                        continue;
                    }
                    self.pending_paste.remove(&request);
                    ::app::text_clipboard::complete_read(request, value);
                    ::app::text_clipboard::begin_replay(request);
                    self.app.key_on(on, &::app::keys::Key::Character("v".into()), true, false);
                    ::app::text_clipboard::end_replay();
                    self.dispatch_clipboard_requests(on);
                    changed = true;
                }
                E::Files { request, paths } => {
                    let Some((on, input_sequence)) = self.pending_paste.remove(&request) else { continue };
                    if input_sequence != self.input_sequence {
                        continue;
                    }
                    let text = (!paths.is_empty())
                        .then(|| paths.iter().map(|path| path.to_string_lossy()).collect::<Vec<_>>().join("\n"));
                    ::app::text_clipboard::complete_read(request, text);
                    ::app::text_clipboard::begin_replay(request);
                    self.app.key_on(on, &::app::keys::Key::Character("v".into()), true, false);
                    ::app::text_clipboard::end_replay();
                    self.dispatch_clipboard_requests(on);
                    changed = true;
                }
                E::Failed { request, message } => {
                    self.pending_paste.remove(&request);
                    self.app.state.message = Some(format!("Could not access the system clipboard: {message}"));
                    self.app.invalidate();
                    changed = true;
                }
            }
        }
        if changed && let Some(window) = &self.window {
            window.request_redraw();
        }
    }
}

impl ApplicationHandler for Runtime {
    fn new_events(&mut self, _el: &ActiveEventLoop, cause: StartCause) {
        if let Some(log) = &mut self.frames {
            match cause {
                StartCause::ResumeTimeReached { .. } => log.resume_time_reached += 1,
                StartCause::WaitCancelled { requested_resume: Some(_), .. } => log.wait_cancelled_with_deadline += 1,
                StartCause::WaitCancelled { requested_resume: None, .. } => log.wait_cancelled_without_deadline += 1,
                StartCause::Poll => log.poll_causes += 1,
                StartCause::Init => log.init_causes += 1,
            }
        }
    }

    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        crate::cursor_assets::register_tools(&mut self.cursor, el);
        splash::step(&self.splash, splash::WINDOW, "Opening the main window");
        let attrs = shell::window::main_window_attributes(version::NAME, cfg!(target_os = "linux"))
            .with_inner_size(LogicalSize::new(1920.0, 1080.0))
            // 1920x1080 remains the reference layout; compact viewports adapt the toolbar, browser and child windows.
            .with_min_inner_size(LogicalSize::new(800.0, 500.0))
            .with_maximized(true);
        // macOS: the restored size (the window's size once un-maximized) fits the screen; a Mac's screen is often
        // smaller than 1920 x 1080 points, and AppKit would leave the window hanging off it.
        #[cfg(target_os = "macos")]
        let attrs = match el.primary_monitor() {
            Some(m) => {
                let screen = m.size().to_logical::<f64>(m.scale_factor());
                attrs.with_inner_size(LogicalSize::new(
                    (screen.width * 0.9).clamp(1024.0, 1920.0),
                    (screen.height * 0.85).clamp(600.0, 1080.0),
                ))
            }
            None => attrs,
        };
        // Where the last run left it (`layout`), its top on the screens there are now. macOS places it at its restored
        // frame and maximizes it once made (`set_maximized` keeps that frame to restore to).
        let frame = self.main_win.map(|m| layout::on_screens(m, &screens(el)));
        self.main_win = frame;
        let attrs = match frame {
            #[cfg(target_os = "macos")]
            Some(m) => attrs
                .with_position(winit::dpi::LogicalPosition::new(m.pos.0, m.pos.1))
                .with_inner_size(LogicalSize::new(m.size.0, m.size.1))
                .with_maximized(false),
            #[cfg(not(target_os = "macos"))]
            Some(m) => attrs
                .with_position(winit::dpi::PhysicalPosition::new(m.pos.0, m.pos.1))
                .with_inner_size(winit::dpi::PhysicalSize::new(m.size.0, m.size.1))
                .with_maximized(m.max),
            None => attrs,
        };
        #[cfg(target_os = "linux")]
        let platform_icon = linux_icon();
        #[cfg(not(target_os = "linux"))]
        let platform_icon = None;
        let attrs = shell::window::configure_platform_attributes(attrs, APP_ID, platform_icon);
        let window = Rc::new(el.create_window(attrs).expect("create window"));
        if self.clipboard.is_none() {
            self.clipboard = PROXY.get().cloned().map(|proxy| {
                shell::clipboard::Clipboard::start(move || {
                    let _ = proxy.send_event(());
                })
            });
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
                Ok(gpu) => Some(gpu),
                Err(error) => {
                    eprintln!("Haze graphics: using softbuffer ({error})");
                    None
                }
            };
        }
        #[cfg(any(target_os = "linux", test))]
        if self.gpu.is_none() {
            self.surface = Some(shell::surface::create_window_surface(window.clone()).expect("surface"));
        }
        #[cfg(not(any(target_os = "linux", test)))]
        {
            self.surface = Some(shell::surface::create_window_surface(window.clone()).expect("surface"));
        }
        // The adapter stores a platform-owned parent handle without depending on native APIs.
        if shell::embedding::can_embed_plugins(&window)
            && let Some(handle) = shell::embedding::native_handle(&window)
        {
            self.app.state.session.plugins.owner = match handle {
                shell::embedding::NativeHandle::Win32(handle) | shell::embedding::NativeHandle::AppKit(handle) => {
                    handle
                }
                shell::embedding::NativeHandle::X11(handle) => handle as isize,
                shell::embedding::NativeHandle::Xcb(handle) => handle as isize,
            };
        }
        shell::embedding::clip_plugin_children(&window);
        #[cfg(target_os = "macos")]
        menu_bar::install();
        self.app.state.session.plugins.scale = ui_scale(&window) as f32;
        // Built-in and cached plugins at once, then a background scan (spec: ui/plugin-manager.md §4).
        splash::step(&self.splash, splash::PLUGINS, "Loading plugins");
        self.app.start_plugins();
        splash::step(&self.splash, splash::LOADING, "Loading project");
        self.window = Some(window.clone());
        #[cfg(target_os = "linux")]
        {
            self.file_transfer = PROXY.get().cloned().and_then(|proxy| {
                shell::file_transfer::FileTransfer::attach(window.clone(), move || {
                    let _ = proxy.send_event(());
                })
            });
        }
        self.publish_viewport(&window, ::app::viewport::WindowChange::Initial, None);
        el.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(16)));
    }

    fn user_event(&mut self, el: &ActiveEventLoop, _e: ()) {
        self.note_cache_activity();
        // A wake (see `wake_ui`): `about_to_wait` follows and ticks.
        if let Some(log) = &mut self.frames {
            log.user_events += 1;
        }
        #[cfg(target_os = "linux")]
        self.process_file_transfer();
        self.process_clipboard();
        // Unless a modal loop (a plugin's menu, a file dialog) holds up winit's: then tick from here (see `stall`).
        if self.watchdog.take() {
            self.step(el, true);
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        // Clear only after the user event has reached the event-loop idle boundary. A producer that races
        // this boundary may publish a second wake; it must remain represented rather than being collapsed
        // by resetting the coalescing bit while the event is still in flight.
        clear_ui_wake(&WAKE_PENDING);
        self.step(el, false);
    }

    /// The app closes: where the windows are is kept for the next start (`layout`). macOS: a quit the user agreed to
    /// (`macos::answer_quit`) ends the process from AppKit, after this: the plugin windows close and the instances go as
    /// they do when `run_app` returns.
    fn exiting(&mut self, _el: &ActiveEventLoop) {
        if self.app.want_exit {
            self.app.finish_recovery_clean();
        }
        // An update to install: the updater waits for this process to end (`update`).
        self.app.updates.on_exit();
        if let Some(window) = self.window.clone() {
            self.follow_frame(&window);
        }
        if let Some(m) = self.main_win {
            layout::save_main(m);
        }
        layout::save(&self.app.state);
        // Stopped by a signal with changes unsaved: nobody was asked, so they go to a backup.
        #[cfg(unix)]
        if stop_signal::asked() && self.app.unsaved() {
            let _ = self.app.write_backup(chrono::Local::now().naive_local());
        }
        #[cfg(target_os = "macos")]
        {
            if host::guard::tripped() {
                return;
            }
            self.app.state.session.plugins.clear();
            plugins::sweep_retired();
        }
    }

    /// Raw mouse motion drives a locked scroll-bar drag; the hidden cursor is held at the anchor. Held in a detached
    /// window, the motion goes to that window's surface.
    fn device_event(&mut self, _el: &ActiveEventLoop, _id: DeviceId, event: DeviceEvent) {
        self.note_cache_activity();
        if let Some(log) = &mut self.frames {
            log.device_events += 1;
            if matches!(event, DeviceEvent::MouseMotion { .. }) {
                log.device_motion_events += 1;
            }
        }
        // While a finger holds the drag its own moves drive it (`touch_event`); a system that also reports them as raw
        // motion would move it twice.
        if let (DeviceEvent::MouseMotion { delta }, None) = (event, self.touch) {
            self.held_motion(delta);
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if matches!(
            event,
            WindowEvent::KeyboardInput { event: winit::event::KeyEvent { state: ElementState::Pressed, .. }, .. }
                | WindowEvent::MouseInput { state: ElementState::Pressed, .. }
                | WindowEvent::Focused(false)
                | WindowEvent::Touch(_)
        ) {
            self.input_sequence = self.input_sequence.wrapping_add(1);
            self.pending_paste.clear();
        }
        if shell::events::classify(&event) != shell::events::EventKind::Redraw {
            self.note_cache_activity();
        }
        if let Some(log) = &mut self.frames {
            log.window_events += 1;
            match &event {
                WindowEvent::RedrawRequested => log.redraw_events += 1,
                WindowEvent::CursorMoved { .. } => log.cursor_events += 1,
                WindowEvent::MouseInput { .. } => log.mouse_events += 1,
                WindowEvent::KeyboardInput { .. } => log.keyboard_events += 1,
                _ => log.other_window_events += 1,
            }
        }
        if let WindowEvent::Touch(touch) = event {
            return self.touch_event(el, id, touch);
        }
        // A detached window's native window: its own handling, but for its keys, which go where the main window's do.
        let det = self.detached_of(id);
        self.key_on = det.map(|i| self.detached[i].win);
        if let Some(i) = det
            && !matches!(event, WindowEvent::KeyboardInput { .. } | WindowEvent::ModifiersChanged(_))
        {
            return self.detached_event(i, event);
        }
        let Some(window) = self.window.clone() else { return };
        let scale = ui_scale(&window) as f32;
        // The monitor's own scale, for General ▸ Display's PPI ruler (`app::ppi`).
        self.app.state.display_scale = window.scale_factor() as f32;
        // A project is loading (spec: ui/project-loading.md §2): presses, wheel turns and drops wait until it is done;
        // releases still go through so nothing stays held.
        let press = match &event {
            WindowEvent::MouseInput { state, .. } => *state == ElementState::Pressed,
            WindowEvent::KeyboardInput { event, .. } => event.state == ElementState::Pressed,
            WindowEvent::MouseWheel { .. } | WindowEvent::DroppedFile(_) => true,
            _ => false,
        };
        if press && self.app.loading() {
            // A running export's Abort button and Escape still work (spec: audio/export.md §1d).
            let escape = matches!(&event, WindowEvent::KeyboardInput { event, .. }
                if event.logical_key == winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape));
            let click = matches!(&event, WindowEvent::MouseInput { button: MouseButton::Left, .. });
            if (escape || click) && self.app.loading_press(escape) {
                window.request_redraw();
            }
            return;
        }
        // Linux: a wheel turn over a docked plugin window is the plugin window's alone; nothing behind it scrolls
        // (`plugin_window::pointer_in_docked`).
        #[cfg(all(plugin_windows, target_os = "linux"))]
        if matches!(event, WindowEvent::MouseWheel { .. }) && crate::frames::pointer_in_docked() {
            return;
        }
        // Linux and Windows: a click in the main window takes the keyboard back from a plugin editor that holds it (X11
        // leaves it there, and so does Windows for a docked editor, a child window of this one), so the shortcuts and
        // the typing keyboard work again (spec: ui/piano-keys.md §4 rule 2).
        #[cfg(all(plugin_windows, any(target_os = "linux", windows)))]
        if matches!(event, WindowEvent::MouseInput { state: ElementState::Pressed, .. }) {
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
        // macOS: Control + click is a right click (the app's Ctrl is Command there, see `ctrl`).
        #[cfg(target_os = "macos")]
        let event = match event {
            WindowEvent::MouseInput { device_id, state, button: MouseButton::Left }
                if if state == ElementState::Pressed { self.mods.control_key() } else { self.ctrl_click } =>
            {
                self.ctrl_click = state == ElementState::Pressed;
                self.sync_mods();
                WindowEvent::MouseInput { device_id, state, button: MouseButton::Right }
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
            WindowEvent::CursorMoved { position, .. } => {
                // Locked: turn the offset from the anchor into virtual movement, then warp back.
                // Locked: movement comes from raw motion (`device_event`); positions are ignored,
                // since hiding the cursor makes Windows report a jump to the window centre.
                if self.lock.is_some() {
                    return;
                }
                // A browser item dragged over a detached window goes to that window (`cross_move`).
                if self.app.cross_drag() && self.cross_move(None, (position.x, position.y)) {
                    self.sync_cursor(&window);
                    return;
                }
                if let (Some((at, grab_y)), Some((cursor, (l, _, r, _)))) = (self.unmax, screen_state(&window)) {
                    if !past_drag_distance(at, cursor) {
                        return;
                    }
                    // Dragging a maximized window restores it under the cursor, then moves it.
                    self.unmax = None;
                    let frac = f64::from(at.0 - l) / f64::from((r - l).max(1));
                    set_maximized(&window, false);
                    if let Some((_, (nl, nt, nr, nb))) = screen_state(&window) {
                        let w = nr - nl;
                        let left = at.0 - (frac * f64::from(w)) as i32;
                        let rect = (left, at.1 - grab_y, left + w, at.1 - grab_y + (nb - nt));
                        set_rect(&window, rect);
                        self.grab = Some(Grab { cursor: at, rect, edge: None });
                    }
                }
                if let (Some(g), Some((cursor, _))) = (self.grab, screen_state(&window)) {
                    let k = window.scale_factor();
                    let min = ((1024.0 * k) as i32, (600.0 * k) as i32);
                    set_rect(&window, g.rect_at(cursor, min));
                    return;
                }
                self.edge = if self.app.drag.is_none() { self.edge_at(&window, position.x, position.y) } else { None };
                let (mx, my) = self.to_app(&window, position.x, position.y);
                self.app.mouse_move(mx, my);
                self.sync_cursor(&window);
                if self.app.has_damage() {
                    if self.app.drag.is_some() {
                        self.gfx.scheduler.mark_pointer_motion();
                    } else {
                        self.gfx.scheduler.mark_pending(true);
                    }
                }
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                if state == ElementState::Pressed {
                    if let Some(dir) = self.edge {
                        match screen_state(&window) {
                            Some((cursor, rect)) => self.grab = Some(Grab { cursor, rect, edge: Some(dir) }),
                            None => {
                                let _ = window.drag_resize_window(dir);
                            }
                        }
                        return;
                    }
                    let double = self.last_click.elapsed() < Duration::from_millis(350);
                    self.last_click = Instant::now();
                    self.app.mouse_down();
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
                            // Dragging a maximized window restores it under the cursor, then moves it, once the cursor
                            // has travelled (`unmax`). Without screen coordinates (Linux) the window system's own move
                            // does both.
                            match screen_state(&window) {
                                Some((cursor, _)) => {
                                    let grab_y = (self.app.mouse.1 * scale) as i32 + self.inset.1 as i32;
                                    self.unmax = Some((cursor, grab_y));
                                }
                                None => {
                                    let _ = window.drag_window();
                                }
                            }
                        } else {
                            match screen_state(&window) {
                                Some((cursor, rect)) => self.grab = Some(Grab { cursor, rect, edge: None }),
                                None => {
                                    let _ = window.drag_window();
                                }
                            }
                        }
                    }
                } else {
                    self.grab = None;
                    self.unmax = None;
                    self.unlock_cursor();
                    self.app.mouse_up_from(None);
                    if self.app.resize_cursor && self.app.drag.is_none() {
                        self.app.resize_cursor = false;
                    }
                }
                self.sync_cursor(&window);
                self.gfx.scheduler.mark_pending(true);
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Right, .. } => {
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
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Middle, .. } => {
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
                self.app.wheel(dx, dy, self.mods.shift_key(), ctrl(self.mods));
                // A wheel step in a menu puts the cursor on the row it lit.
                if let Some((x, y)) = self.app.warp.take() {
                    let k = ui_scale(&window);
                    let at = (f64::from(x) * k + f64::from(self.inset.0), f64::from(y) * k + f64::from(self.inset.1));
                    let _ = shell::input::set_cursor_position(&window, winit::dpi::PhysicalPosition::new(at.0, at.1));
                }
                self.gfx.scheduler.mark_pending(true);
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let pressed = event.state == ElementState::Pressed;
                // Right Shift on its own: the playlist's quick slice (spec: ui/playlist.md §3).
                if event.physical_key == winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::ShiftRight) {
                    self.app.rshift = pressed;
                }
                // The typing keyboard plays notes by physical key (spec: ui/typing-keyboard.md).
                if let winit::keyboard::PhysicalKey::Code(code) = event.physical_key
                    && self.app.typing_key(crate::winit_keys::code(code), pressed, ctrl(self.mods), self.mods.alt_key())
                {
                    if self.app.has_damage() {
                        window.request_redraw();
                    }
                    return;
                }
                // Repeats go on too: a dialog, an Info box or a browser folder cell takes them (typing, moving through a
                // list), and `App::key` keeps those of the piano roll's moving and copying keys (spec: ui/piano-keys.md
                // §4 rule 1).
                if pressed {
                    // macOS: Option and Command change the character a key types (Option+S is "ß"); shortcuts go by the
                    // key itself.
                    #[cfg(target_os = "macos")]
                    let event = {
                        use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
                        let mut event = event;
                        if self.mods.alt_key() || self.mods.super_key() {
                            event.logical_key = match event.key_without_modifiers() {
                                winit::keyboard::Key::Character(c) if self.mods.shift_key() => {
                                    winit::keyboard::Key::Character(c.to_uppercase().into())
                                }
                                k => k,
                            };
                        }
                        event
                    };
                    // Windows: Ctrl+Alt is AltGr there, so a key that types nothing with it (Ctrl+Alt+Z, the redo) comes
                    // with no character; shortcuts go by the key itself. A character AltGr does type is kept. Text sent
                    // as characters rather than keys (an on-screen keyboard, a remote desktop, the emoji panel) comes as
                    // an unidentified key carrying its text: it types that text.
                    #[cfg(windows)]
                    let event = {
                        use winit::keyboard::Key;
                        use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
                        let mut event = event;
                        if matches!(event.logical_key, Key::Unidentified(_)) {
                            event.logical_key = match (event.key_without_modifiers(), &event.text) {
                                (Key::Character(c), _) if self.mods.shift_key() => {
                                    Key::Character(c.to_uppercase().into())
                                }
                                (Key::Character(c), _) => Key::Character(c),
                                (_, Some(t)) if !t.chars().any(char::is_control) => Key::Character(t.clone()),
                                (k, _) => k,
                            };
                        }
                        event
                    };
                    self.app.repeat = event.repeat;
                    self.app.code = match event.physical_key {
                        winit::keyboard::PhysicalKey::Code(code) => Some(crate::winit_keys::code(code)),
                        _ => None,
                    };
                    // The key acts in the window that has the keyboard (the one it came to), and a popup or box it
                    // opens shows there.
                    let (key, c, alt) =
                        (&crate::winit_keys::key(&event.logical_key), ctrl(self.mods), self.mods.alt_key());
                    let tools = (self.app.state.piano.tool, self.app.state.playlist.tool);
                    self.app.key_on(self.key_on, key, c, alt);
                    self.dispatch_clipboard_requests(self.key_on);
                    if tools != (self.app.state.piano.tool, self.app.state.playlist.tool) {
                        self.sync_tool_cursors(&window);
                    }
                    self.app.repeat = false;
                    self.app.code = None;
                    window.request_redraw();
                }
            }
            // Audio files dropped on the playlist become audio clips (spec: ui/playlist.md §9); a dropped project opens.
            WindowEvent::DroppedFile(path) => {
                // The OS drop event carries the file but not its release coordinate. Resolve the native pointer before
                // clearing the hover state so the committed clip lands exactly where the placement ghost was shown.
                let at = self.external_pointer_on_screen(&window);
                let position = at.and_then(|(cx, cy)| {
                    window.inner_position().ok().map(|p| {
                        self.to_app(&window, f64::from(cx.saturating_sub(p.x)), f64::from(cy.saturating_sub(p.y)))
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
            WindowEvent::Focused(focused) => {
                // Linux: plugin windows stay above the main window while Haze is the active application.
                #[cfg(all(plugin_windows, target_os = "linux"))]
                crate::frames::main_focused(focused);
                // The project's working time counts while the main window is in front (`project_info::WorkClock`).
                self.app.main_focused(focused);
                // Audio ▸ Auto close, where the system can't tell which program is in front (`auto_close`).
                self.app.auto_close.main_focused = focused;
                self.publish_viewport(&window, ::app::viewport::WindowChange::FocusChanged, None);
                if !focused {
                    self.unlock_cursor();
                    self.cursor.apply(&window, ::app::app::Cursor::Default);
                    self.grab = None;
                    self.unmax = None;
                    self.app.right_down = false;
                    self.app.focus_lost();
                    if self.app.drag.is_some() {
                        self.app.mouse_up_from(None);
                    }
                    window.request_redraw();
                }
            }
            // Windows display scale changed, or the window moved to a monitor with another DPI: the canvas follows at
            // the next paint; docked plugin windows are redrawn at the new scale (spec: ui/ui-scaling.md §3).
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.app
                    .state
                    .editor_host
                    .set_scale(&mut self.app.state.session.plugins, gui_scale(scale_factor) as f32);
                self.inset = insets(&window);
                self.publish_viewport(&window, ::app::viewport::WindowChange::ScaleFactorChanged, None);
            }
            WindowEvent::Resized(_) => {
                self.follow_frame(&window);
                self.inset = insets(&window);
                self.publish_viewport(&window, ::app::viewport::WindowChange::Resized, None);
            }
            WindowEvent::Moved(position) => {
                self.follow_frame(&window);
                // Prefer the position carried by the native event over a possibly stale backend query.
                if window_system(&window) != ::app::viewport::WindowSystem::Wayland
                    && !is_maximized(&window)
                    && window.fullscreen().is_none()
                {
                    let size = window.inner_size();
                    let k = place_k(window.scale_factor());
                    self.main_win = Some(layout::MainWin {
                        pos: ((f64::from(position.x) / k).round() as i32, (f64::from(position.y) / k).round() as i32),
                        size: ((f64::from(size.width) / k).round() as u32, (f64::from(size.height) / k).round() as u32),
                        max: false,
                    });
                }
                self.publish_viewport(&window, ::app::viewport::WindowChange::Moved, Some(position));
            }
            WindowEvent::RedrawRequested => {
                let size = window.inner_size();
                let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return };
                let inset = insets(&window);
                if inset != self.inset {
                    self.inset = inset;
                    self.app.invalidate();
                }
                // The canvas fills the window inside the border.
                let cw = size.width.saturating_sub(inset.0 + inset.2).max(1);
                let ch = size.height.saturating_sub(inset.1 + inset.3).max(1);
                let off = (inset.0 as usize, inset.1 as usize);
                let stride = size.width as usize;
                if self.canvas.is_none() {
                    match Canvas::new(cw, ch, scale) {
                        Ok(c) => self.canvas = Some(c),
                        Err(e) => {
                            eprintln!("haze: {e}");
                            el.exit();
                            return;
                        }
                    }
                }
                let canvas = self.canvas.as_mut().expect("canvas");
                if canvas.pixmap.width() != cw || canvas.pixmap.height() != ch || canvas.scale != scale {
                    canvas.resize(cw, ch, scale);
                    self.app.invalidate();
                    // Main GUI scaling changed: docked plugin windows follow (spec: ui/ui-scaling.md §3).
                    self.app.state.editor_host.set_scale(&mut self.app.state.session.plugins, scale);
                }
                // The window may have reached a monitor with another refresh rate.
                self.gfx.sync_monitor(&window);
                // Paint only what changed, then present only that region.
                let damage = self.app.take_damage();
                let t_paint = Instant::now();
                self.gfx.scheduler.begin_frame(t_paint, damage.is_some());
                if let Some(d) = &damage {
                    self.app.canvas_off = (self.inset.0 as i32, self.inset.1 as i32);
                    self.app.paint_region(canvas, d.as_deref());
                    #[cfg(plugin_windows)]
                    self.app.sync_lift(canvas);
                }
                // A scrolled playlist moved its pixels instead of repainting them: the buffer moves them too.
                let moved = self.app.take_moved();
                let t_present = Instant::now();
                #[cfg(any(target_os = "linux", test))]
                let gpu_failed = if let Some(gpu) = self.gpu.as_mut() {
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        gpu.present(canvas, w, h, off, inset, &damage, &moved, draw_border)
                    }))
                    .unwrap_or_else(|_| Err("GPU device or presentation failed".into()));
                    match result {
                        Ok(()) => false,
                        Err(error) => {
                            eprintln!("Haze graphics: GPU presentation failed ({error}); switching to softbuffer");
                            self.gpu = None;
                            self.surface = shell::surface::create_window_surface(window.clone()).ok();
                            true
                        }
                    }
                } else {
                    false
                };
                #[cfg(not(any(target_os = "linux", test)))]
                let gpu_failed = false;
                if let Some(surface) = self.surface.as_mut() {
                    #[cfg(plugin_windows)]
                    let exposed = crate::frames::take_exposed();
                    #[cfg(not(plugin_windows))]
                    let exposed = false;
                    self.gfx.presenter.present_softbuffer(
                        surface,
                        canvas,
                        w,
                        h,
                        cw,
                        ch,
                        stride,
                        off,
                        inset,
                        if gpu_failed { &Some(None) } else { &damage },
                        &moved,
                        exposed,
                        &mut self.gfx.resources,
                        &mut self.gfx.damage,
                        draw_border,
                    );
                }
                let painted = Instant::now();
                self.gfx.finish_frame(
                    t_present.saturating_duration_since(t_paint),
                    painted.saturating_duration_since(t_present),
                    painted,
                );
                // The main window shows its first frame: the splash finishes once the project has loaded (`step`).
                self.shown = true;
                if let Some(log) = &mut self.frames {
                    let snap = self.gfx.snapshot();
                    let what = match &damage {
                        None => "none".to_string(),
                        Some(None) => format!("full {}", u64::from(cw) * u64::from(ch)),
                        Some(Some(_)) => {
                            let blit = if moved.is_empty() { String::new() } else { format!(" blit{}", moved.len()) };
                            format!("rects{} {}{blit}", snap.damage_rects, snap.damage_pixels)
                        }
                    };
                    let ms = |a: Instant, b: Instant| b.duration_since(a).as_secs_f64() * 1000.0;
                    let wait = log.input.take().map_or(-1.0, |i| ms(i, painted));
                    log.line(format_args!(
                        "frame {what} total {:.2} paint {:.2} present {:.2} gpu {:?} input {wait:.1} hz {:.1} fps {:.1} miss {} count {} surface {}",
                        snap.frame_ms, snap.paint_ms, snap.present_ms, snap.gpu_ms, snap.refresh_hz, snap.fps,
                        snap.missed_frames, snap.rendered_frames, snap.surface_bytes
                    ));
                }
                if self.app.want_minimize {
                    self.app.want_minimize = false;
                    window.set_minimized(true);
                }
                if self.app.want_maximize {
                    self.app.want_maximize = false;
                    set_maximized(&window, !is_maximized(&window));
                }
                if self.app.want_close {
                    self.app.want_close = false;
                    if !self.app.modal_open() {
                        self.app.ask_discard("closing", ::app::dialog::Next::Close);
                    }
                    if self.app.want_exit {
                        el.exit();
                    } else {
                        window.request_redraw();
                    }
                }
            }
            _ => {}
        }
    }
}

/// The application id on Linux: Wayland's app id and X11's WM_CLASS, matching `assets/haze.desktop` (a nightly's
/// AppImage: `haze-nightly.desktop`, `scripts/release/appimage.py`).
const APP_ID: &str = if version::NIGHTLY { "haze-nightly" } else { "haze" };

/// The app icon as RGBA bytes, width and height: `assets/haze.png` (a nightly's: `haze-nightly.png`), 256 px
/// (X11 windows show it; Wayland takes the desktop entry's).
#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) fn icon_rgba() -> Option<(Vec<u8>, u32, u32)> {
    const STABLE_ICON: &[u8] = include_bytes!("../../ui/app/assets/haze.png");
    const NIGHTLY_ICON: &[u8] = include_bytes!("../../ui/app/assets/haze-nightly.png");
    let file = [STABLE_ICON, NIGHTLY_ICON][usize::from(version::NIGHTLY)];
    let png = tiny_skia::Pixmap::decode_png(file).ok()?;
    let rgba = png.pixels().iter().flat_map(|p| {
        let c = p.demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    });
    Some((rgba.collect(), png.width(), png.height()))
}

/// The main window's icon.
#[cfg(all(unix, not(target_os = "macos")))]
fn linux_icon() -> Option<winit::window::Icon> {
    let (rgba, w, h) = icon_rgba()?;
    winit::window::Icon::from_rgba(rgba, w, h).ok()
}

/// `haze --screenshot out.png [--view playlist|mixer|piano|none] [--pattern N] [--channel I] [--no-rack] [--browser-tab N] [--browser-width PX] [--browser-menu] [--browser-search TEXT] [--browser-folder DIR[|SUB]] [project.flp]`:
/// paint one 1920×1080 frame offscreen (used to compare with reference measurements, and for the README's screenshots
/// with `--float`, `--rack-pos`, `--rack-all`, `--rack-scroll` and `--insert`).
fn screenshot(args: &[String]) {
    let mut out = None;
    let mut view = "playlist".to_string();
    let mut rack = true;
    let mut browser = true;
    let mut rack_w: Option<f32> = None;
    let mut rack_roll = false;
    let mut browser_tab: Option<usize> = None;
    let mut browser_w: Option<f32> = None;
    let mut browser_menu = false;
    let mut browser_search: Option<String> = None;
    let mut browser_folder: Option<String> = None;
    let mut menu: Option<usize> = None;
    let mut plugin_menu: Option<plugin_menu::Target> = None;
    let mut import_midi: Option<(String, bool)> = None;
    let mut settings: Option<usize> = None;
    let mut info_edit: Option<usize> = None;
    let mut clicks: Vec<(f32, f32, bool, [bool; 3])> = Vec::new();
    let mut wheels: Vec<(f32, f32, f32)> = Vec::new();
    let mut lane: Option<usize> = None;
    let mut lane_menu = false;
    let mut pans: Option<Vec<f32>> = None;
    let mut path = None;
    let mut mouse: Option<(f32, f32)> = None;
    let mut pattern = None;
    let mut channel = None;
    let mut win_rect: Option<ui::Rect> = None;
    let mut theme: Option<std::path::PathBuf> = None;
    let mut design: Option<theme::Design> = None;
    let mut scale = 1.0f32;
    let mut size: Option<(u32, u32)> = None;
    let mut bar_w: Option<f32> = None;
    let mut wait = false;
    let mut perf = false;
    let mut cpu_view: Option<String> = None;
    let mut floats: Vec<(::app::app::Win, ui::Rect)> = Vec::new();
    let mut rack_pos: Option<(f32, f32)> = None;
    let mut insert: Option<u16> = None;
    let mut rack_h: Option<f32> = None;
    let mut rack_scroll: Option<f32> = None;
    let mut rack_all = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--screenshot" => out = it.next().cloned(),
            "--theme" => theme = it.next().map(std::path::PathBuf::from),
            // "classic" / "lemon" (spec: ui/lemon-design.md); default: the saved design.
            "--design" => design = it.next().and_then(|v| theme::Design::parse(v)),
            // Device pixels per logical one (the frame stays 1920x1080 logical): 1.5 = Windows at 150 %.
            "--scale" => {
                scale = it.next().and_then(|v| v.parse().ok()).filter(|s: &f32| *s >= 0.5 && *s <= 4.0).unwrap_or(1.0)
            }
            "--view" => view = it.next().cloned().unwrap_or_default(),
            "--no-rack" => rack = false,
            "--no-browser" => browser = false,
            "--rack-roll" => rack_roll = true,
            "--browser-menu" => browser_menu = true,
            "--browser-search" => browser_search = it.next().cloned(),
            "--browser-folder" => browser_folder = it.next().cloned(),
            "--browser-tab" => browser_tab = it.next().and_then(|v| v.parse().ok()),
            // The browser's width incl. its splitter, as dragged (spec: ui/browser.md §9).
            "--browser-width" => browser_w = it.next().and_then(|v| v.parse().ok()),
            // "all" / "gen" / "fx": the plugin palette of that list near the window's top centre (spec: ui/plugin-menu.md §5, §6).
            "--plugin-menu" => {
                plugin_menu = Some(match it.next().map(String::as_str) {
                    Some("gen") => plugin_menu::Target::Gen(None),
                    Some("fx") => plugin_menu::Target::Fx(None),
                    _ => plugin_menu::Target::All,
                })
            }
            // A MIDI file through FILE ▸ Import ▸ MIDI file (`--import-midi-piano`: the piano roll's import): the Import
            // MIDI data form, shown every time (spec: ui/midi-files.md §2).
            a @ ("--import-midi" | "--import-midi-piano") => {
                import_midi = it.next().map(|p| (p.clone(), a == "--import-midi-piano"))
            }
            // Hover at x,y before the frame is captured.
            "--mouse" => {
                let v: Vec<f32> =
                    it.next().map(|v| v.split(',').filter_map(|n| n.parse().ok()).collect()).unwrap_or_default();
                if let [x, y] = v[..] {
                    mouse = Some((x, y));
                }
            }
            // Click at x,y (left button; `--rclick`: the right one) before the frame is captured; may be given more than
            // once, done in order. "x,y,shift" (or ctrl, alt; joined with +) holds those keys for that click.
            a @ ("--click" | "--rclick") => {
                let right = a == "--rclick";
                let arg = it.next().cloned().unwrap_or_default();
                let v: Vec<f32> = arg.split(',').filter_map(|n| n.parse().ok()).collect();
                let held = |k: &str| arg.split(',').nth(2).is_some_and(|m| m.split('+').any(|p| p == k));
                if let [x, y] = v[..] {
                    clicks.push((x, y, right, [held("ctrl"), held("shift"), held("alt")]));
                }
            }
            // The wheel turned `dy` notches at x,y after the first paint, before the clicks (scrolls a page, e.g.
            // `--settings 6 --wheel 960,500,-40` shows the Theme page's buttons); may be given more than once.
            "--wheel" => {
                let v: Vec<f32> =
                    it.next().map(|v| v.split(',').filter_map(|n| n.parse().ok()).collect()).unwrap_or_default();
                if let [x, y, dy] = v[..] {
                    wheels.push((x, y, dy));
                }
            }
            "--lane" => lane = it.next().and_then(|v| v.parse().ok()),
            "--pans" => pans = it.next().map(|v| v.split(',').filter_map(|p| p.parse().ok()).collect()),
            "--settings" => settings = it.next().and_then(|v| v.parse().ok()),
            // With --settings 8: that Info box (0 title .. 4 web link) being edited.
            "--info-edit" => info_edit = it.next().and_then(|v| v.parse().ok()),
            "--lane-menu" => lane_menu = true,
            "--menu" => menu = it.next().and_then(|v| v.parse().ok()),
            "--rack-width" => rack_w = it.next().and_then(|v| v.parse().ok()),
            "--pattern" => pattern = it.next().and_then(|v| v.parse().ok()),
            "--channel" => channel = it.next().and_then(|v| v.parse().ok()),
            // Physical canvas size "WxH" (default 1920x1080 times the scale), e.g. FL's window on a 150 % display:
            // `--size 2560x1540 --scale 1.5`.
            "--size" => {
                if let Some((w, h)) = it.next().and_then(|v| v.split_once('x')) {
                    size = w.parse().ok().zip(h.parse().ok());
                }
            }
            // Playlist zoom: logical pixels per bar.
            "--bar-w" => bar_w = it.next().and_then(|v| v.parse().ok()),
            // Let the project finish loading (samples decoded, samplers started) before the frame is captured.
            "--wait" => wait = true,
            // The Plugin performance monitor open; the CPU panel's view ("fps" or "misc").
            "--perf" => perf = true,
            "--cpu" => cpu_view = it.next().cloned(),
            // Float the shown window at x,y,w,h instead of maximizing it.
            "--win" => {
                let v: Vec<f32> =
                    it.next().map(|v| v.split(',').filter_map(|n| n.parse().ok()).collect()).unwrap_or_default();
                if let [x, y, w, h] = v[..] {
                    win_rect = Some(ui::Rect::new(x, y, w, h));
                }
            }
            // "--float piano:x,y,w,h": another window floated over the main view (playlist, mixer or piano).
            "--float" => {
                if let Some((name, r)) = it.next().and_then(|v| v.split_once(':')) {
                    let win = match name {
                        "playlist" => Some(::app::app::Win::Playlist),
                        "mixer" => Some(::app::app::Win::Mixer),
                        "piano" => Some(::app::app::Win::PianoRoll),
                        _ => None,
                    };
                    let v: Vec<f32> = r.split(',').filter_map(|n| n.parse().ok()).collect();
                    if let (Some(win), [x, y, w, h]) = (win, &v[..]) {
                        floats.push((win, ui::Rect::new(*x, *y, *w, *h)));
                    }
                }
            }
            // "--rack-pos x,y[,w,h]": the channel rack moved there, and sized.
            "--rack-pos" => {
                let v: Vec<f32> =
                    it.next().map(|v| v.split(',').filter_map(|n| n.parse().ok()).collect()).unwrap_or_default();
                if let [x, y, ..] = v[..] {
                    rack_pos = Some((x, y));
                }
                if let [_, _, w, h] = v[..] {
                    rack_w = Some(w);
                    rack_h = Some(h);
                }
            }
            // The channel rack shows every channel (not the group the project saved).
            "--rack-all" => rack_all = true,
            // Channel rack scrolled down by this many rows.
            "--rack-scroll" => rack_scroll = it.next().and_then(|v| v.parse().ok()),
            // The selected mixer insert (its effect slots fill the side panel).
            "--insert" => insert = it.next().and_then(|v| v.parse().ok()),
            other => path = Some(std::path::PathBuf::from(other)),
        }
    }
    let mut app = App::new(path);
    if let Some(i) = insert {
        app.state.selected_mixer = i;
        // Scrolled so the selected insert sits in the right half of the strips.
        app.state.mixer_scroll = (f32::from(i.saturating_sub(18)) * views::mixer::STRIP_W).max(0.0);
    }
    if let Some(d) = design {
        app.theme = ::app::app::design_theme(d, true);
        theme::set_current(&app.theme.colors);
    }
    match theme {
        Some(t) if t.as_os_str() == "default" => {
            app.theme = theme::Theme::default();
            theme::set_current(&app.theme.colors);
        }
        Some(t) => app.load_theme_file_ex(&t, false),
        None => {}
    }
    if let Some(p) = pattern {
        app.state.set_pattern(p);
    }
    if let Some(c) = channel {
        app.state.selected_channel = c;
    }
    app.state.show_browser = browser;
    if let Some(t) = browser_tab {
        app.state.browser_tab = t.min(3);
    }
    if let Some(w) = browser_w {
        app.state.browser_w = w;
    }
    // A dropped folder (spec: ui/browser.md §6), opened; not remembered. `--browser-folder DIR[|sub/path]` opens a subfolder and selects it.
    if let Some(f) = browser_folder {
        let (dir, sub) = f.split_once('|').unwrap_or((&f, ""));
        let dir = std::path::PathBuf::from(dir);
        let mut key = views::browser::disk_key(&dir);
        app.state.browser_open.insert(key.clone());
        for part in sub.split('/').filter(|p| !p.is_empty()) {
            key = format!("{key}/{part}");
            app.state.browser_open.insert(key.clone());
        }
        app.state.browser_sel = Some(key);
        app.state.browser_folders.push(dir);
    }
    if let Some(q) = browser_search {
        app.state.browser_search = q;
        app.state.browser_search_focus = true;
    }
    if browser_menu {
        app.act(::app::app::Action::BrowserMenu);
    }
    app.state.z = match view.as_str() {
        "mixer" => vec![::app::app::Win::Mixer],
        "piano" => vec![::app::app::Win::PianoRoll],
        "none" => vec![],
        _ => vec![::app::app::Win::Playlist],
    };
    for (w, _) in &floats {
        if !app.state.z.contains(w) {
            app.state.z.push(*w);
        }
    }
    if let Some(p) = rack_pos {
        app.state.rack_pos = p;
    }
    if rack {
        app.state.z.push(::app::app::Win::ChannelRack);
    }
    app.state.rack_roll_view = rack_roll;
    app.state.menu_open = menu;
    // The built-in and cached plugins (no scan).
    app.load_plugins();
    if let Some(t) = settings {
        app.open_settings(t);
    }
    if let Some(i) = info_edit {
        use views::settings::InfoField as F;
        app.info_act([F::Title, F::Author, F::Genre, F::Comments, F::Url][i.min(4)]);
    }
    app.state.lane_menu = lane_menu;
    // "--pans 0.2,0.8": mixer pan knob values for inserts 1.. (normalised), to check the value arcs.
    for (i, v) in pans.iter().flatten().enumerate() {
        app.state.set_knob(knobs::KnobId::MixPan(i as u16 + 1), *v);
    }
    if let Some(i) = lane {
        app.state.piano.lane = piano::Lane::ALL[i.min(piano::Lane::ALL.len() - 1)];
    }
    if let Some(target) = plugin_menu {
        let (w, h) = app.state.screen;
        app.open_plugin_palette(target, ((w / 2.0 - ::app::plugin_palette::W / 2.0).round(), (h / 4.0).round()), None);
    }
    if let Some((p, piano)) = import_midi {
        // Alt: the MIDI import window's "Show every time" row as it comes.
        app.alt = true;
        app.midi_file_chosen(p.into(), piano);
        app.alt = false;
    }
    if let Some(w) = rack_w {
        app.state.rack_size.0 = w;
    }
    if let Some(h) = rack_h {
        app.state.rack_size.1 = h;
    }
    if rack_all {
        rack::set_filter(&mut app.state.session, rack::Filter::All);
    }
    if let Some(r) = rack_scroll {
        app.state.rack_scroll = r * views::rack::ROW_H;
    }
    // The reference views fill the workspace unless `--win` floats the window.
    if let Some(w) = app.state.z.first().copied().filter(|w| w.slot().is_some()) {
        let ws = &mut app.state.wins[w.slot().unwrap_or(0)];
        match win_rect {
            Some(r) => {
                ws.rect = r;
                ws.maxed = false;
            }
            None => ws.maxed = true,
        }
    }
    let mut keys_h = 744.0;
    for (w, r) in &floats {
        if let Some(slot) = w.slot() {
            let ws = &mut app.state.wins[slot];
            ws.rect = *r;
            ws.maxed = false;
            ws.mini = false;
        }
        if *w == ::app::app::Win::PianoRoll {
            // The note grid: the window less its title, toolbar, ruler and the control lane.
            keys_h = (r.h - 280.0).max(100.0);
        }
    }
    if app.state.shown(::app::app::Win::PianoRoll) {
        piano::center_keys(&mut app.state, keys_h);
    }
    if let Some(w) = bar_w {
        app.state.playlist_bar_w = w;
    }
    let started = Instant::now();
    while wait && app.loading() && started.elapsed().as_secs() < 120 {
        app.tick();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    if perf {
        app.act(::app::app::Action::ToggleWin(::app::app::Win::Perf));
    }
    if let Some(v) = cpu_view {
        // Set without keeping them (`cpu_panel.txt` stays as the user left it).
        app.state.cpu.fps_view = v == "fps";
        app.state.cpu.misc = v == "misc";
        app.state.cpu.update(Instant::now(), None, 0, 0, 0);
    }
    // No "Opened <path>" in the title: the frame shows the project, not where it lives on disk.
    app.state.message = None;
    let (w, h) = size.unwrap_or(((1920.0 * scale).round() as u32, (1080.0 * scale).round() as u32));
    // A still frame: what clicks open (menus fade in) shows as it settles, not at its first animation frame.
    ::app::anim::set_level(::app::anim::Level::Off);
    let mut canvas = Canvas::new(w, h, scale).expect("canvas");
    app.paint(&mut canvas, None);
    for (x, y, dy) in wheels {
        app.mouse_move(x, y);
        app.wheel(0.0, dy, false, false);
        app.paint(&mut canvas, None);
    }
    for (x, y, right, [ctrl, shift, alt]) in clicks {
        (app.ctrl, app.shift, app.alt) = (ctrl, shift, alt);
        app.mouse_move(x, y);
        if right {
            app.mouse_down_right();
        } else {
            app.mouse_down();
        }
        app.mouse_up();
        app.paint(&mut canvas, None);
    }
    if let Some((x, y)) = mouse {
        app.mouse_move(x, y);
        app.paint(&mut canvas, None);
    }
    if std::env::var_os("OS_BENCH").is_some() {
        let t0 = Instant::now();
        for _ in 0..20 {
            app.paint(&mut canvas, None);
        }
        eprintln!("paint: {:.2} ms/frame", t0.elapsed().as_secs_f64() * 50.0);
        // Copying the whole frame into the window's buffer (a full present).
        let (cw, ch) = (canvas.pixmap.width() as usize, canvas.pixmap.height() as usize);
        let mut buf = vec![0u32; cw * ch];
        let tc = Instant::now();
        for _ in 0..20 {
            canvas.copy_region_to_xrgb(&mut buf, (0, 0, cw, ch));
        }
        eprintln!("  full present copy: {:.2} ms/frame", tc.elapsed().as_secs_f64() * 50.0);
        for (name, r) in [
            ("rack-sized damage", ui::Rect::new(317.0, 195.0, 510.0, 260.0)),
            ("fader-column damage", ui::Rect::new(317.0, 500.0, 50.0, 500.0)),
            ("hover-button damage", ui::Rect::new(975.0, 45.0, 36.0, 36.0)),
        ] {
            let t1 = Instant::now();
            for _ in 0..20 {
                app.paint(&mut canvas, Some(r));
            }
            eprintln!("  {name}: {:.2} ms/frame", t1.elapsed().as_secs_f64() * 50.0);
        }
        // Playback: what each tick repaints (spec: audio/transport.md; no device, the shown state is set directly).
        // About 4 ticks per frame = 60 frames a second at 140 BPM, 96 PPQ.
        for song in [false, true] {
            let shown = |tick: f64, sounding: Vec<(u16, u16)>| ::app::app::Shown {
                playing: true,
                paused: false,
                tick,
                song,
                sounding,
                tempo: None,
            };
            app.show_playback(shown(0.0, Vec::new()));
            let d = app.take_damage();
            app.paint_region(&mut canvas, d.flatten().as_deref());
            let n = 120;
            let t2 = Instant::now();
            for i in 1..=n {
                let sounding = if (i / 6) % 2 == 0 { vec![(0, 60)] } else { Vec::new() };
                app.show_playback(shown(f64::from(i) * 4.0, sounding));
                if let Some(d) = app.take_damage() {
                    app.paint_region(&mut canvas, d.as_deref());
                }
            }
            eprintln!(
                "  playing ({}): {:.2} ms/frame",
                if song { "song" } else { "pattern" },
                t2.elapsed().as_secs_f64() * 1000.0 / f64::from(n)
            );
        }
        app.show_playback(::app::app::Shown::default());
        app.paint(&mut canvas, None);
        // Scrolling the playlist by wheel steps (60 px sideways, a track down, then back): its window repainted, or its
        // drawn pixels moved (`App::playlist_scrolled`). Paint, then the window's buffer: moved like the canvas, damage copied.
        if app.state.shown(::app::app::Win::Playlist) {
            let row = app.state.playlist.row_h;
            for (name, step) in [("sideways", (60.0, 0.0)), ("down", (0.0, row))] {
                for moved in [false, true] {
                    let (mut paint, mut copy) = (0.0, 0.0);
                    for i in 0..20 {
                        let before = app.state.playlist_scroll;
                        let k = if i < 10 { 1.0 } else { -1.0 };
                        app.state.playlist_scroll.0 += k * step.0;
                        app.state.playlist_scroll.1 += k * step.1;
                        if moved {
                            app.playlist_scrolled(before);
                        } else {
                            app.damage_win(::app::app::Win::Playlist);
                        }
                        let t3 = Instant::now();
                        let Some(d) = app.take_damage() else { continue };
                        app.paint_region(&mut canvas, d.as_deref());
                        let t4 = Instant::now();
                        for m in app.take_moved() {
                            let size = (cw as u32, ch as u32);
                            let keep: Vec<_> = m.keep.iter().map(|k| ui::keep_area(*k, canvas.scale, size)).collect();
                            ui::shift_pixels(
                                &mut buf[..],
                                cw,
                                ui::shift_area(m.area, canvas.scale, size),
                                m.dx,
                                m.dy,
                                &keep,
                            );
                        }
                        for r in d.into_iter().flatten() {
                            canvas.copy_region_to_xrgb(&mut buf, canvas.device_rect(r));
                        }
                        paint += t4.duration_since(t3).as_secs_f64();
                        copy += t4.elapsed().as_secs_f64();
                    }
                    let how = if moved { "moved" } else { "repainted" };
                    eprintln!(
                        "  playlist scroll {name} ({how}): paint {:.2} + copy {:.2} ms/frame",
                        paint * 50.0,
                        copy * 50.0
                    );
                }
            }
            app.state.playlist_scroll = (0.0, 0.0);
            app.paint(&mut canvas, None);
        }
    }
    canvas.pixmap.save_png(out.expect("--screenshot needs a path")).expect("write png");
    drop(app);
    plugins::sweep_retired();
}

/// Wakes the event loop from any thread (hosted plugins asking for the UI thread: a parameter flush after an editor
/// edit, a callback). One pending wake at a time; `about_to_wait` runs after the user event and ticks the app.
static PROXY: std::sync::OnceLock<EventLoopProxy<()>> = std::sync::OnceLock::new();
static WAKE_PENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn request_ui_wake(pending: &std::sync::atomic::AtomicBool, send: impl FnOnce() -> bool) {
    if !pending.swap(true, std::sync::atomic::Ordering::AcqRel) && !send() {
        pending.store(false, std::sync::atomic::Ordering::Release);
    }
}

fn clear_ui_wake(pending: &std::sync::atomic::AtomicBool) {
    pending.store(false, std::sync::atomic::Ordering::Release);
}

/// SIGINT (Ctrl+C in the terminal) and SIGTERM: the program closes as it does with its window, within a tick. A second
/// one ends it at once, should the first not get through.
#[cfg(unix)]
mod stop_signal {
    use std::sync::atomic::{AtomicBool, Ordering};

    static ASKED: AtomicBool = AtomicBool::new(false);

    extern "C" fn on_signal(_: libc::c_int) {
        if ASKED.swap(true, Ordering::AcqRel) {
            // SAFETY: ends the process; safe in a signal handler.
            unsafe { libc::_exit(130) };
        }
    }

    pub fn install() {
        // SAFETY: installs a handler that only touches an atomic and may call `_exit`.
        unsafe {
            let mut sa: libc::sigaction = std::mem::zeroed();
            sa.sa_sigaction = on_signal as extern "C" fn(libc::c_int) as usize;
            libc::sigemptyset(&mut sa.sa_mask);
            libc::sigaction(libc::SIGINT, &sa, std::ptr::null_mut());
            libc::sigaction(libc::SIGTERM, &sa, std::ptr::null_mut());
        }
    }

    pub fn asked() -> bool {
        ASKED.load(Ordering::Acquire)
    }
}

pub(crate) fn wake_ui() {
    request_ui_wake(&WAKE_PENDING, || PROXY.get().is_some_and(|proxy| proxy.send_event(()).is_ok()));
}

fn wake_ui_nonblocking() {
    wake_ui();
}

/// The program: what `haze` runs.
pub(crate) fn run() {
    #[cfg(target_os = "linux")]
    shell::platform::linux::prepare_audio_streams();
    #[cfg(windows)]
    shell::platform::windows::attach_console();
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // A plugin scanner process (spec: ui/plugin-manager.md §4): loads one file, prints its plugins, ends.
    if args.first().map(String::as_str) == Some(plugin_scan::ARG) {
        plugin_scan::child_main(&args[1..]);
    }
    // A child the app starts to try a native plugin before its first load (spec: plugins/fruity-abi.md).
    #[cfg(feature = "fl-native")]
    if args.first().map(String::as_str) == Some(native::check::CHECK_ARG) {
        host::guard::exit(native::check::run(&args[1..]));
    }
    // macOS: the startup splash, in a process of its own (`splash`).
    #[cfg(target_os = "macos")]
    if args.first().map(String::as_str) == Some(splash::ARG) {
        splash::child_main();
    }
    // Plugin editors in real plugin windows, checked from the main thread (`plugins::window_check`).
    #[cfg(all(target_os = "macos", feature = "plugin-windows"))]
    if args.first().map(String::as_str) == Some("--plugin-window-check") {
        std::process::exit(window_check::run(&args[1..]));
    }
    ::app::app::move_old_settings();
    // From here on a panic is kept in the user folder's Logs (`panic_log`).
    panic_log::install();
    // The mixing threads every engine renders on, from here on (spec: audio/multicore.md).
    mix_threads::start(&::app::settings_file::store());
    // A render without a window (FILE > Export audio from the command line, `render`).
    if args.first().map(String::as_str) == Some("--render") {
        std::process::exit(render::cli(&args[1..]));
    }
    if args.iter().any(|a| a == "--screenshot") {
        screenshot(&args);
        return;
    }
    // The control plane's socket (spec: roadmap/control-plane.md): beside the window, or without one.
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
            args.first().map(std::path::PathBuf::from),
            control.midi,
        );
    }
    // Run from source: Haze's own plugins are rebuilt and installed before the plugin scan looks for them.
    plugin_rebuild::run();
    let path = args.first().map(std::path::PathBuf::from);
    let mut builder = EventLoop::<()>::with_user_event();
    shell::platform::configure_event_loop(&mut builder);
    let event_loop = builder.build().unwrap_or_else(|error| {
        #[cfg(target_os = "linux")]
        shell::platform::linux::retry_display_after_failure();
        panic!("event loop: {error}");
    });
    // The startup splash, from here until startup is done (spec: ui/settings-choices.md "Miscellaneous: naming,
    // detached plugins and startup"); each step below moves its gauge on. After the event loop: on Windows building it
    // makes the process per-monitor DPI aware, which the splash's size follows.
    let splash = splash::open();
    // Before the launch: the files the app is launched to open come ahead of `resumed`.
    #[cfg(target_os = "macos")]
    shell::platform::macos::hook_app(wake_ui);
    let _ = PROXY.set(event_loop.create_proxy());
    clap::set_waker(wake_ui);
    ::app::set_waker(wake_ui);
    ::app::ui_events::set_ui_waker(wake_ui_nonblocking);
    ::app::transport::set_master_waker(wake_ui_nonblocking);
    // CLAP plugins asking which thread they are on (`thread-check`): this one is the main thread.
    clap::set_main_thread();
    // Lemon plugins' editors run on threads of their own off Windows and wake the app when they send something.
    #[cfg(not(windows))]
    hostlink::set_host_waker(wake_ui);
    // Linux: the cards the sound server gave up on while a run before this one had them through ALSA (one that
    // crashed, or ended with a plugin) are given back (`device::heal_sound_server`).
    #[cfg(target_os = "linux")]
    std::thread::spawn(device::heal_sound_server);
    let start = path.is_none();
    splash::step(&splash, splash::SETTINGS, if start { "Reading settings" } else { "Opening project" });
    let mut app = App::new(path);
    // The plugin editors open in this window system's frames.
    #[cfg(plugin_windows)]
    {
        app.state.editor_host.frames = Box::new(frames::NativeFrames);
    }
    // Without a project file: the Startup project (spec: ui/settings-choices.md "Miscellaneous: seven more checks,
    // Default template and Startup project").
    if start {
        splash::step(&splash, splash::PROJECT, "Opening project");
        app.startup_project();
        // Ask for data folder "On startup": the New project form over it (spec: ui/data-folder.md §7).
        app.startup_form();
    }
    if !app.loading() {
        app.sync_live();
    }
    if let Some(at) = &control.control {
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
    // The windows where the last run left them.
    layout::restore(&mut app.state);
    // How the last update went, and the check for a newer build (release builds; `update`).
    app.update_startup();
    // MIDI devices (spec: ui/midi-settings.md §2): the enabled inputs play the selected channel; master sync goes out.
    splash::step(&splash, splash::MIDI, "Opening MIDI devices");
    app.state.session.midi = midi_in::MidiIn::open(&::app::settings_file::store(), wake_ui);
    app.state.session.midi_out = midi_out::MidiOut::start(app.state.session.transport.watch());
    let message = app.state.message.clone();
    app.midi_refresh(false);
    if message.is_some() {
        app.state.message = message;
    }
    // Plugin menus and dialogs run modal loops on this thread on Windows (elsewhere Lemon plugins' editors have threads
    // of their own).
    let watchdog = stall::Watchdog::new(stall::LATE);
    #[cfg(windows)]
    watchdog.start(wake_ui);
    let mut shell = Runtime {
        app,
        window: None,
        surface: None,
        #[cfg(any(target_os = "linux", test))]
        gpu: None,
        canvas: None,
        mods: ModifiersState::default(),
        last_click: Instant::now() - Duration::from_secs(10),
        lock: None,
        pointer_locked: false,
        lock_on: None,
        cursor: shell::cursor::CursorManager::default(),
        inset: (0, 0, 0, 0),
        edge: None,
        grab: None,
        unmax: None,
        gfx: gfx::GraphicsBackend::new(Instant::now()),

        splash,
        shown: false,
        frames: FrameLog::open(),
        watchdog,
        ctrl_click: false,
        main_win: layout::main_win(),
        detached: Vec::new(),
        #[cfg(target_os = "linux")]
        file_transfer: None,
        clipboard: None,
        pending_paste: std::collections::HashMap::new(),
        input_sequence: 0,
        cache_trim_at: None,
        cache_trimmed_since_activity: false,
        key_on: None,
        touch: None,
    };
    #[cfg(unix)]
    stop_signal::install();
    event_loop.run_app(&mut shell).expect("run");
    let restart_requested = shell.app.restart_requested;
    // After a contained plugin crash the process ends here, before plugin files are unloaded (a stopped plugin's code
    // must not run again).
    if host::guard::tripped() {
        host::guard::exit(0);
    }
    // The app's plugin instances are destroyed here, on this (UI) thread, as far as the engine has let go of them.
    drop(shell);
    plugins::sweep_retired();
    if restart_requested {
        let exe = std::env::current_exe().expect("current executable");
        let args: Vec<_> = std::env::args_os().skip(1).collect();
        let _ = std::process::Command::new(exe).args(args).spawn();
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
            assert_eq!(scheduler.animations.pace(refresh, smooth::frame_cap()), refresh, "Ultrasmooth on {mhz} Hz");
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

    #[test]
    fn wake_gate_coalesces_until_the_event_loop_boundary_and_retries_failed_sends() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

        let pending = AtomicBool::new(false);
        let sends = AtomicUsize::new(0);
        request_ui_wake(&pending, || {
            sends.fetch_add(1, Ordering::Relaxed);
            true
        });
        request_ui_wake(&pending, || panic!("a pending wake must coalesce"));
        assert_eq!(sends.load(Ordering::Relaxed), 1);

        clear_ui_wake(&pending);
        request_ui_wake(&pending, || {
            sends.fetch_add(1, Ordering::Relaxed);
            true
        });
        assert_eq!(sends.load(Ordering::Relaxed), 2);

        clear_ui_wake(&pending);
        request_ui_wake(&pending, || false);
        assert!(!pending.load(Ordering::Acquire), "failed enqueue must not strand the gate");
        request_ui_wake(&pending, || {
            sends.fetch_add(1, Ordering::Relaxed);
            true
        });
        assert_eq!(sends.load(Ordering::Relaxed), 3);
    }

    #[test]
    fn publication_racing_the_idle_boundary_is_processed_or_schedules_a_followup() {
        use std::sync::{
            atomic::{AtomicBool, AtomicUsize, Ordering},
            Arc, Barrier,
        };

        const ROUNDS: usize = 1_000;

        let pending = Arc::new(AtomicBool::new(true));
        let work = Arc::new(AtomicUsize::new(0));
        let round_sends = Arc::new(AtomicUsize::new(0));
        let processed = Arc::new(AtomicUsize::new(0));
        let start = Arc::new(Barrier::new(3));
        let finished = Arc::new(Barrier::new(3));

        let producer = {
            let (pending, work, round_sends, start, finished) =
                (pending.clone(), work.clone(), round_sends.clone(), start.clone(), finished.clone());
            std::thread::spawn(move || {
                for _ in 0..ROUNDS {
                    start.wait();
                    work.fetch_add(1, Ordering::Release);
                    request_ui_wake(&pending, || {
                        round_sends.fetch_add(1, Ordering::Relaxed);
                        true
                    });
                    finished.wait();
                }
            })
        };
        let consumer = {
            let (pending, work, processed, start, finished) =
                (pending.clone(), work.clone(), processed.clone(), start.clone(), finished.clone());
            std::thread::spawn(move || {
                for _ in 0..ROUNDS {
                    start.wait();
                    clear_ui_wake(&pending);
                    let queued = work.swap(0, Ordering::AcqRel);
                    processed.fetch_add(queued, Ordering::Relaxed);
                    finished.wait();
                }
            })
        };

        let mut every_publication_accounted = true;
        for _ in 0..ROUNDS {
            if work.load(Ordering::Acquire) != 0 {
                assert!(pending.load(Ordering::Acquire), "queued work must retain a wake");
                clear_ui_wake(&pending);
                let queued = work.swap(0, Ordering::AcqRel);
                processed.fetch_add(queued, Ordering::Relaxed);
            }
            pending.store(true, Ordering::Release);
            round_sends.store(0, Ordering::Relaxed);
            start.wait();
            finished.wait();
            every_publication_accounted &= work.load(Ordering::Acquire) == 0 || round_sends.load(Ordering::Relaxed) > 0;
        }

        producer.join().unwrap();
        consumer.join().unwrap();
        if work.load(Ordering::Acquire) != 0 {
            assert!(pending.load(Ordering::Acquire), "queued work must retain its follow-up wake");
            clear_ui_wake(&pending);
            let queued = work.swap(0, Ordering::AcqRel);
            processed.fetch_add(queued, Ordering::Relaxed);
        }
        assert_eq!(processed.load(Ordering::Relaxed), ROUNDS);
        assert!(every_publication_accounted, "a boundary race lost both work and its wake");
    }
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Main window creation, geometry/insets, client-side border rendering, icon decoding,
//! viewport synchronization, and main-window frame presentation.

use std::num::NonZeroU32;
use std::time::Instant;

use ::app::{gui_scale, layout, version};
use ui::Canvas;
use winit::dpi::LogicalSize;
use winit::event_loop::ActiveEventLoop;
use winit::window::{ResizeDirection, Window, WindowAttributes};

use super::config::{APP_ID, BORDER, CORNER, TOP_GRIP};
use super::Runtime;

#[derive(Clone, Copy)]
pub(crate) struct Grab {
    pub cursor: (i32, i32),
    pub rect: (i32, i32, i32, i32),
    pub edge: Option<ResizeDirection>,
}

impl Grab {
    /// The window rect for the cursor at `cursor`, never below `min` (physical px).
    pub(crate) fn rect_at(&self, cursor: (i32, i32), min: (i32, i32)) -> (i32, i32, i32, i32) {
        use ResizeDirection::*;
        let (dx, dy) = (cursor.0 - self.cursor.0, cursor.1 - self.cursor.1);
        let (mut l, mut t, mut r, mut b) = self.rect;
        let Some(e) = self.edge else {
            return (l + dx, t + dy, r + dx, b + dy);
        };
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

/// Whether the window fills the screen's work area. Windows asks the OS directly since winit
/// observes system maximizes only after the accompanying move event.
pub(crate) fn is_maximized(window: &Window) -> bool {
    shell::window::is_maximized(window)
}

pub(crate) fn screen_state(window: &Window) -> Option<shell::display::ScreenState> {
    shell::display::screen_state(window)
}

pub(crate) fn set_maximized(window: &Window, on: bool) {
    shell::window::set_maximized(window, on);
}

/// Move / resize the window to `rect` (left, top, right, bottom) in one call.
pub(crate) fn set_rect(window: &Window, r: (i32, i32, i32, i32)) {
    #[cfg(any(windows, target_os = "macos"))]
    let _ = shell::window::set_outer_rect(window, r);
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = (window, r);
}

pub(crate) fn past_drag_distance(from: (i32, i32), to: (i32, i32)) -> bool {
    shell::input::past_drag_distance(from, to)
}

/// The main window's UI scale: its monitor's, or the user's chosen `gui_scale`.
pub(crate) fn ui_scale(window: &Window) -> f64 {
    gui_scale(window.scale_factor())
}

/// Which native window protocol winit created. Runtime detection matters on Linux, where the same
/// binary can run under Wayland (including Hyprland) or X11 depending on the session.
pub(crate) fn window_system(window: &Window) -> ::app::viewport::WindowSystem {
    use ::app::viewport::WindowSystem::*;

    match shell::display::backend(window) {
        shell::display::Backend::Wayland => Wayland,
        shell::display::Backend::X11 => X11,
        shell::display::Backend::Windows => Windows,
        shell::display::Backend::MacOS => MacOS,
        shell::display::Backend::Unknown => Unknown,
    }
}

/// The main window's outer top-left and inner size in the window system's own units (`place_k`);
/// `None` where a window has no global position (Wayland).
pub(crate) fn frame_of(window: &Window) -> Option<((i32, i32), (u32, u32))> {
    shell::display::frame(
        window,
        shell::display::placement_scale(window.scale_factor()),
    )
}

pub(crate) fn place_k(scale: f64) -> f64 {
    shell::display::placement_scale(scale)
}

/// The screens (`[left, top, right, bottom]`) in the window system's own units (`place_k`).
pub(crate) fn screens(el: &ActiveEventLoop) -> Vec<[i32; 4]> {
    shell::display::screens(el, shell::display::placement_scale)
}

pub(crate) fn insets(window: &Window) -> (u32, u32, u32, u32) {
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
pub(crate) fn draw_border(buf: &mut [u32], w: usize, h: usize, (l, t, r, b): (u32, u32, u32, u32)) {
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

/// The app icon as RGBA bytes, width and height: `assets/haze.png` (or `haze-nightly.png`), 256 px.
/// Decoded once on first use and cached so opening X11 plugin frame windows does not re-decode the PNG.
#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) fn icon_rgba() -> Option<(Vec<u8>, u32, u32)> {
    static CACHE: std::sync::OnceLock<Option<(Vec<u8>, u32, u32)>> = std::sync::OnceLock::new();
    CACHE
        .get_or_init(|| {
            const STABLE_ICON: &[u8] = include_bytes!("../../../ui/app/assets/haze.png");
            const NIGHTLY_ICON: &[u8] = include_bytes!("../../../ui/app/assets/haze-nightly.png");
            let file = [STABLE_ICON, NIGHTLY_ICON][usize::from(version::NIGHTLY)];
            let png = tiny_skia::Pixmap::decode_png(file).ok()?;
            let mut rgba = Vec::with_capacity(png.pixels().len() * 4);
            for p in png.pixels() {
                let c = p.demultiply();
                rgba.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
            }
            Some((rgba, png.width(), png.height()))
        })
        .clone()
}

/// The main window's icon on Linux.
#[cfg(all(unix, not(target_os = "macos")))]
fn linux_icon() -> Option<winit::window::Icon> {
    let (rgba, w, h) = icon_rgba()?;
    winit::window::Icon::from_rgba(rgba, w, h).ok()
}

/// Builds the platform-configured attributes for the main application window, restoring
/// the saved frame onto currently attached monitors when available.
pub(crate) fn build_main_window_attributes(
    el: &ActiveEventLoop,
    saved: Option<layout::MainWin>,
) -> (WindowAttributes, Option<layout::MainWin>) {
    let attrs = shell::window::main_window_attributes(version::NAME, cfg!(target_os = "linux"))
        .with_inner_size(LogicalSize::new(1920.0, 1080.0))
        // 1920x1080 remains the reference layout; compact viewports adapt the toolbar, browser and child windows.
        .with_min_inner_size(LogicalSize::new(800.0, 500.0))
        .with_maximized(true);
    // macOS: the restored size (once un-maximized) fits the screen so AppKit does not hang the window off-screen.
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
    let frame = saved.map(|m| layout::on_screens(m, &screens(el)));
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
    (attrs, frame)
}

impl Runtime {
    /// The resize edge at physical position `(x, y)` of the restored window, if any.
    pub(crate) fn edge_at(&self, window: &Window, x: f64, y: f64) -> Option<ResizeDirection> {
        if self.inset == (0, 0, 0, 0) {
            return None;
        }
        let size = window.inner_size();
        let (w, h) = (f64::from(size.width), f64::from(size.height));
        let k = ui_scale(window);
        let (l, r, b) = (
            f64::from(self.inset.0),
            f64::from(self.inset.2),
            f64::from(self.inset.3),
        );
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

    /// Follows the main window for `layout`: its frame while neither maximized, minimized nor full screen,
    /// and whether it is maximized.
    pub(crate) fn follow_frame(&mut self, window: &Window) {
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

    /// Translate the native window state into portable viewport metrics across Wayland, X11, Win32, and macOS.
    pub(crate) fn publish_viewport(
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
        let position = (window_system(window) != ::app::viewport::WindowSystem::Wayland)
            .then(|| moved_to.or_else(|| window.outer_position().ok()))
            .flatten()
            .map(|p| {
                (
                    (f64::from(p.x) / place).round() as i32,
                    (f64::from(p.y) / place).round() as i32,
                )
            });
        let monitor_size = window.current_monitor().map(|m| {
            let size = m.size();
            let k = place_k(m.scale_factor());
            (
                (f64::from(size.width) / k).round() as u32,
                (f64::from(size.height) / k).round() as u32,
            )
        });
        let metrics = WindowMetrics {
            system: window_system(window),
            window_size_px: (native_size.width, native_size.height),
            canvas_size_px: canvas_size,
            logical_size: (
                canvas_size.0 as f32 / scale.max(0.01),
                canvas_size.1 as f32 / scale.max(0.01),
            ),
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

    /// Paints damaged regions of the main window and presents them through either the Linux GPU
    /// backend or the cross-platform `softbuffer` presenter.
    pub(crate) fn render_main_window(
        &mut self,
        el: &ActiveEventLoop,
        window: &std::rc::Rc<Window>,
        scale: f32,
    ) {
        if self.main_render_suspended() {
            self.deferred_redraw = true;
            return;
        }
        self.deferred_redraw = false;
        let size = window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return;
        };
        let inset = insets(window);
        if inset != self.inset {
            self.inset = inset;
            self.app.invalidate();
        }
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
            self.app
                .state
                .editor_host
                .set_scale(&mut self.app.state.session.plugins, scale);
        }
        self.gfx.resources.record_canvas_size(cw, ch);

        self.gfx.sync_monitor(window);
        // Redraw dispatch can be delayed after the event-loop tick. Sample the
        // transport here so the playhead represents this frame's paint time.
        self.app.prepare_playback_frame();
        let damage = self.app.take_damage();
        let t_paint = Instant::now();
        self.gfx.scheduler.begin_frame(t_paint, damage.is_some());
        if let Some(d) = &damage {
            self.app.canvas_off = (self.inset.0 as i32, self.inset.1 as i32);
            self.app.paint_region(canvas, d.as_deref());
            #[cfg(plugin_windows)]
            self.app.sync_lift(canvas);
        }
        let moved = self.app.take_moved();
        let t_present = Instant::now();

        #[cfg(any(target_os = "linux", test))]
        let gpu_failed = if let Some(gpu) = self.gpu.as_mut() {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                gpu.present(canvas, w, h, off, inset, &damage, &moved, draw_border)
            }))
            .unwrap_or_else(|_| Err("GPU device or presentation failed".into()));
            match result {
                Ok(crate::gfx::linux_gpu::PresentOutcome::Presented) => {
                    self.gfx
                        .resources
                        .record_gpu_texture_size(gpu.texture_bytes());
                    if matches!(damage, Some(None)) {
                        self.gfx.damage.mark_full();
                    } else if damage.is_none() {
                        self.gfx.damage.clear();
                    }
                    false
                }
                Ok(crate::gfx::linux_gpu::PresentOutcome::Skipped) => {
                    // Swapchain acquisition timed out (e.g. hidden Wayland workspace). Keep the
                    // GPU backend alive and present once the window becomes visible again.
                    self.gfx
                        .resources
                        .record_gpu_texture_size(gpu.texture_bytes());
                    self.deferred_redraw = true;
                    false
                }
                Err(error) => {
                    eprintln!(
                        "Haze graphics: GPU presentation failed ({error}); switching to softbuffer"
                    );
                    self.gpu = None;
                    self.gfx.resources.record_gpu_texture_size(0);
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
        self.shown = true;

        if self.startup.mark_first_frame() {
            let mem = self.gfx.resources.breakdown();
            let threads = self.threads.stats();
            if self.config.diagnostics_stderr {
                eprintln!(
                    "Haze diag: {} rss_kib={} tracked_kib={} gpu_kib={} threads_active={}",
                    self.startup.format_summary(),
                    super::diagnostics::process_rss_bytes().map_or(0, |b| b / 1024),
                    mem.total_cpu_bytes() / 1024,
                    mem.gpu_texture_bytes / 1024,
                    threads.active
                );
            }
            if let Some(log) = &mut self.frames {
                log.record_startup(&self.startup, mem, threads);
            }
        }

        if let Some(log) = &mut self.frames {
            let snap = self.gfx.snapshot();
            log.record_frame(
                snap,
                (cw, ch),
                damage.is_none(),
                matches!(damage, Some(None)),
                moved.len(),
                painted,
            );
        }

        if self.app.want_minimize {
            self.app.want_minimize = false;
            window.set_minimized(true);
        }
        if self.app.want_maximize {
            self.app.want_maximize = false;
            set_maximized(window, !is_maximized(window));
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
}

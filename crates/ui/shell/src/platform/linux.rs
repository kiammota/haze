// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Copilot
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Linux backend selection and X11-only operations.

use std::cell::RefCell;
use x11rb::{connection::Connection as _, protocol::xproto::ConnectionExt as _};

use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event_loop::EventLoopBuilder;
use winit::platform::{wayland::EventLoopBuilderExtWayland, x11::EventLoopBuilderExtX11};
use winit::window::{Icon, Window, WindowAttributes};

thread_local! {
    static X11: RefCell<Option<(x11rb::rust_connection::RustConnection, u32)>> = const { RefCell::new(None) };
}

mod display_probe;
mod wayland_warp;

pub fn prepare_cursor_reposition(window: &Window) {
    wayland_warp::prepare(window);
}

pub fn wayland_warp_pointer(window: &Window, x_logical: f64, y_logical: f64) -> bool {
    wayland_warp::warp_pointer(window, x_logical, y_logical)
}

pub fn use_x11() -> bool {
    display_probe::selection().protocol == display_probe::Protocol::X11
}

/// Run before starting threads so a discovered socket can be passed safely to winit.
pub fn initialize_display() {
    display_probe::initialize();
}

pub fn configure_event_loop(builder: &mut EventLoopBuilder<()>) {
    if use_x11() {
        builder.with_x11();
    } else if display_probe::selection().protocol == display_probe::Protocol::Wayland {
        builder.with_wayland();
    }
}

/// winit permits one event loop per process. Retry X11 in a fresh process if Wayland initialization fails.
pub fn retry_display_after_failure() {
    use std::os::unix::process::CommandExt;
    let selected = display_probe::selection();
    if selected.protocol == display_probe::Protocol::Wayland
        && selected.x11_available
        && std::env::var_os("HAZE_INTERNAL_X11_RETRY").is_none()
        && let Ok(exe) = std::env::current_exe()
    {
        let error = std::process::Command::new(exe)
            .args(std::env::args_os().skip(1))
            .env("HAZE_INTERNAL_X11_RETRY", "1")
            .exec();
        eprintln!("Haze: X11 fallback failed: {error}");
    }
}

pub fn configure_main_window_attributes(
    attributes: WindowAttributes,
    app_id: &str,
    icon: Option<Icon>,
) -> WindowAttributes {
    use winit::platform::wayland::WindowAttributesExtWayland;
    use winit::platform::x11::WindowAttributesExtX11;
    let attributes = WindowAttributesExtWayland::with_name(attributes, app_id, app_id);
    let attributes = WindowAttributesExtX11::with_name(attributes, app_id, app_id);
    attributes.with_window_icon(icon)
}

pub fn prepare_audio_streams() {
    let names = [
        (
            "PIPEWIRE_ALSA",
            "{ application.name = \"Haze\" node.description = \"Haze\" application.icon-name = \"haze\" }",
        ),
        (
            "PULSE_PROP",
            "application.name='Haze' application.icon_name=haze",
        ),
    ];
    for (variable, value) in names {
        if std::env::var_os(variable).is_none() {
            // SAFETY: called before any Haze threads are started.
            unsafe { std::env::set_var(variable, value) };
        }
    }
}

pub fn set_outer_rect(window: &Window, rect: (i32, i32, i32, i32)) -> bool {
    use crate::display::Backend;
    if crate::platform::backend(window) != Backend::X11 {
        return false;
    }
    window.set_outer_position(PhysicalPosition::new(rect.0, rect.1));
    let _ = window.request_inner_size(PhysicalSize::new(
        (rect.2 - rect.0).max(1) as u32,
        (rect.3 - rect.1).max(1) as u32,
    ));
    true
}

pub fn screen_state(window: &Window) -> Option<crate::display::ScreenState> {
    let _ = window;
    None
}

pub fn global_pointer() -> Option<(i32, i32)> {
    X11.with(|slot| {
        let empty = slot.borrow().is_none();
        if empty {
            let (connection, screen_index) =
                x11rb::rust_connection::RustConnection::connect(None).ok()?;
            let screen = connection.setup().roots.get(screen_index)?.root;
            *slot.borrow_mut() = Some((connection, screen));
        }

        let slot = slot.borrow();
        let (connection, root) = slot.as_ref()?;
        let pointer = connection.query_pointer(*root).ok()?.reply().ok()?;
        Some((pointer.root_x.into(), pointer.root_y.into()))
    })
}

/// Moves the global compositor cursor by `(dx, dy)` logical pixels via Hyprland's IPC socket when running under
/// Hyprland (`HYPRLAND_INSTANCE_SIGNATURE`). Returns `true` if the compositor acknowledged the move.
pub fn hyprland_move_cursor_by(dx: f64, dy: f64) -> bool {
    use std::io::{Read, Write};
    use std::net::Shutdown;
    use std::os::unix::net::UnixStream;
    use std::path::PathBuf;

    let Some(sig) = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").filter(|s| !s.is_empty())
    else {
        return false;
    };
    let mut sock = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    sock.push("hypr");
    sock.push(&sig);
    sock.push(".socket.sock");
    if !sock.exists() {
        let mut fallback = PathBuf::from("/tmp/hypr");
        fallback.push(&sig);
        fallback.push(".socket.sock");
        if fallback.exists() {
            sock = fallback;
        } else {
            return false;
        }
    }

    let query = |cmd: &str| -> Option<String> {
        let mut stream = UnixStream::connect(&sock).ok()?;
        stream.write_all(cmd.as_bytes()).ok()?;
        let _ = stream.shutdown(Shutdown::Write);
        let mut reply = String::new();
        stream.read_to_string(&mut reply).ok()?;
        Some(reply)
    };

    let Some(pos) = query("cursorpos") else {
        return false;
    };
    let mut parts = pos.trim().split(',');
    let (Some(x), Some(y)) = (
        parts.next().and_then(|s| s.trim().parse::<f64>().ok()),
        parts.next().and_then(|s| s.trim().parse::<f64>().ok()),
    ) else {
        return false;
    };
    let nx = (x + dx).round() as i32;
    let ny = (y + dy).round() as i32;
    query(&format!("dispatch movecursor {nx} {ny}")).is_some_and(|r| r.trim() == "ok")
}

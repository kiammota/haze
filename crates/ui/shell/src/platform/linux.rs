// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Copilot
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Linux backend selection and X11-only operations.

use std::cell::RefCell;

use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event_loop::EventLoopBuilder;
use winit::platform::x11::EventLoopBuilderExtX11;
use winit::window::{Icon, Window, WindowAttributes};

thread_local! {
    static X11: RefCell<Option<(x11rb::rust_connection::RustConnection, usize)>> = const { RefCell::new(None) };
}

pub fn use_x11() -> bool {
    let force_wayland = std::env::var_os("HAZE_WAYLAND").is_some_and(|value| value == "1");
    let display_available = std::env::var_os("DISPLAY").is_some_and(|display| !display.is_empty());
    let x11_connection_available =
        !force_wayland && display_available && x11rb::rust_connection::RustConnection::connect(None).is_ok();
    crate::platform::should_use_x11(force_wayland, display_available, x11_connection_available)
}

pub fn configure_event_loop(builder: &mut EventLoopBuilder<()>) {
    if use_x11() {
        builder.with_x11();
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
        ("PULSE_PROP", "application.name='Haze' application.icon_name=haze"),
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
    window.request_inner_size(PhysicalSize::new((rect.2 - rect.0).max(1) as u32, (rect.3 - rect.1).max(1) as u32));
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
            let connection = x11rb::rust_connection::RustConnection::connect(None).ok()?;
            let screen = connection.setup().roots.first()?.root;
            *slot.borrow_mut() = Some((connection, screen));
        }

        let slot = slot.borrow();
        let (connection, root) = slot.as_ref()?;
        let pointer = connection.query_pointer(*root).ok()?.reply().ok()?;
        Some((pointer.root_x.into(), pointer.root_y.into()))
    })
}

// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Native Wayland pointer warping via `wp_pointer_warp_v1`.

use std::cell::RefCell;

use wayland_backend::client::ObjectId;
use wayland_backend::sys::client::Backend;
use wayland_client::protocol::{
    wl_pointer::{self, WlPointer},
    wl_registry::{self, WlRegistry},
    wl_seat::{self, WlSeat},
    wl_surface::WlSurface,
};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum};
use wayland_protocols::wp::pointer_warp::v1::client::wp_pointer_warp_v1::WpPointerWarpV1;
use winit::raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use winit::window::Window;

thread_local! {
    static WARP: RefCell<Option<WaylandWarp>> = const { RefCell::new(None) };
}

struct WarpState {
    seat: Option<WlSeat>,
    pointer: Option<WlPointer>,
    warp: Option<WpPointerWarpV1>,
    enter_serial: Option<u32>,
}

struct WaylandWarp {
    display_ptr: usize,
    conn: Connection,
    queue: EventQueue<WarpState>,
    state: WarpState,
}

impl Dispatch<WlRegistry, ()> for WarpState {
    fn event(
        state: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            if interface == WlSeat::interface().name && state.seat.is_none() {
                state.seat = Some(registry.bind::<WlSeat, _, _>(name, version.min(7), qh, ()));
            } else if interface == WpPointerWarpV1::interface().name && state.warp.is_none() {
                state.warp = Some(registry.bind::<WpPointerWarpV1, _, _>(name, 1, qh, ()));
            }
        }
    }
}

impl Dispatch<WlSeat, ()> for WarpState {
    fn event(
        state: &mut Self,
        seat: &WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(caps),
        } = event
            && caps.contains(wl_seat::Capability::Pointer)
            && state.pointer.is_none()
        {
            state.pointer = Some(seat.get_pointer(qh, ()));
        }
    }
}

impl Dispatch<WlPointer, ()> for WarpState {
    fn event(
        state: &mut Self,
        _: &WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Enter { serial, .. } | wl_pointer::Event::Button { serial, .. } => {
                state.enter_serial = Some(serial);
            }
            _ => {}
        }
    }
}

impl Dispatch<WpPointerWarpV1, ()> for WarpState {
    fn event(
        _: &mut Self,
        _: &WpPointerWarpV1,
        _: <WpPointerWarpV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl WaylandWarp {
    fn connect(display_ptr: *mut std::ffi::c_void) -> Option<Self> {
        // SAFETY: `display_ptr` comes from winit's live `RawDisplayHandle::Wayland`.
        let backend = unsafe { Backend::from_foreign_display(display_ptr.cast()) };
        let conn = Connection::from_backend(backend);
        let mut queue = conn.new_event_queue();
        let qh = queue.handle();
        let mut state = WarpState {
            seat: None,
            pointer: None,
            warp: None,
            enter_serial: None,
        };
        let _registry = conn.display().get_registry(&qh, ());
        queue.roundtrip(&mut state).ok()?;
        if state.warp.is_none() || state.seat.is_none() {
            return None;
        }
        queue.roundtrip(&mut state).ok()?;
        state.pointer.as_ref()?;
        Some(Self {
            display_ptr: display_ptr as usize,
            conn,
            queue,
            state,
        })
    }
}

fn wayland_display_ptr(window: &Window) -> Option<*mut std::ffi::c_void> {
    let RawDisplayHandle::Wayland(handle) = window.display_handle().ok()?.as_raw() else {
        return None;
    };
    Some(handle.display.as_ptr())
}

fn wayland_surface_ptr(window: &Window) -> Option<*mut std::ffi::c_void> {
    let RawWindowHandle::Wayland(handle) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    Some(handle.surface.as_ptr())
}

/// Ensures the Wayland pointer listener and `wp_pointer_warp_v1` global are bound before pointer enter events.
pub fn prepare(window: &Window) {
    let Some(display_ptr) = wayland_display_ptr(window) else {
        return;
    };
    WARP.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot
            .as_ref()
            .is_some_and(|w| w.display_ptr == display_ptr as usize)
        {
            return;
        }
        *slot = WaylandWarp::connect(display_ptr);
    });
}

/// Warps the Wayland pointer to `(x_logical, y_logical)` in `window`'s surface-local logical coordinates using
/// `wp_pointer_warp_v1`. Returns `true` if the request was sent and flushed.
pub fn warp_pointer(window: &Window, x_logical: f64, y_logical: f64) -> bool {
    let (Some(display_ptr), Some(surface_ptr)) =
        (wayland_display_ptr(window), wayland_surface_ptr(window))
    else {
        return false;
    };
    prepare(window);
    WARP.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(warp) = slot
            .as_mut()
            .filter(|w| w.display_ptr == display_ptr as usize)
        else {
            return false;
        };
        let _ = warp.queue.dispatch_pending(&mut warp.state);
        let (Some(mgr), Some(pointer), Some(serial)) = (
            &warp.state.warp,
            &warp.state.pointer,
            warp.state.enter_serial,
        ) else {
            return false;
        };
        // SAFETY: `surface_ptr` is winit's live `wl_surface` on the same `wl_display`.
        let Ok(id) = (unsafe { ObjectId::from_ptr(WlSurface::interface(), surface_ptr.cast()) })
        else {
            return false;
        };
        let Ok(surface) = WlSurface::from_id(&warp.conn, id) else {
            return false;
        };
        mgr.warp_pointer(&surface, pointer, x_logical, y_logical, serial);
        warp.conn.flush().is_ok()
    })
}

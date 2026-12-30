// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Exercises the real window backend without requiring a display for ordinary `cargo test` runs.
//! Set HAZE_QA_BACKEND to x11, wayland, windows, or macos to opt in.

use std::rc::Rc;
use std::time::{Duration, Instant};

use shell::cursor::{Cursor, CursorManager};
use shell::display::{Backend, PlatformCapabilities};
use shell::events::{classify, EventKind};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
#[cfg(target_os = "linux")]
use winit::event_loop::EventLoopProxy;
use winit::window::{CursorGrabMode, Window, WindowId};

struct Smoke {
    expected: Backend,
    window: Option<Rc<Window>>,
    surface: Option<shell::surface::WindowSurface>,
    cursors: CursorManager,
    #[cfg(target_os = "linux")]
    proxy: Option<EventLoopProxy<()>>,
    #[cfg(target_os = "linux")]
    transfer: Option<shell::file_transfer::FileTransfer>,
    presented: bool,
    cursor_checked: bool,
    initial_size: Option<PhysicalSize<u32>>,
    roundtrip: bool,
    completed: bool,
    finish_after: Option<Instant>,
    deadline: Instant,
}

impl ApplicationHandler for Smoke {
    fn new_events(&mut self, event_loop: &ActiveEventLoop, _: StartCause) {
        let now = Instant::now();
        if now >= self.deadline || self.finish_after.is_some_and(|end| now >= end) {
            event_loop.exit();
        } else {
            event_loop.set_control_flow(ControlFlow::WaitUntil(
                self.finish_after
                    .map_or(self.deadline, |end| end.min(self.deadline)),
            ));
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Haze platform smoke")
            .with_inner_size(winit::dpi::LogicalSize::new(160.0, 96.0));
        let window = Rc::new(
            event_loop
                .create_window(attrs)
                .expect("create native window"),
        );
        let caps = PlatformCapabilities::for_window(&window);
        assert_eq!(
            caps.backend, self.expected,
            "unexpected native window backend"
        );
        assert_eq!(
            caps.global_window_position,
            self.expected != Backend::Wayland
        );
        assert_eq!(caps.plugin_embedding, self.expected != Backend::Wayland);
        assert_eq!(
            caps.global_cursor_position,
            self.expected != Backend::Wayland
        );
        assert_eq!(caps.cursor_reposition, self.expected != Backend::Wayland);
        assert_eq!(caps.cursor_capture, self.expected != Backend::Wayland);
        if self.expected == Backend::Wayland {
            assert!(shell::input::global_cursor_position(&window).is_none());
        } else {
            assert!(
                shell::input::global_cursor_position(&window).is_some(),
                "read native pointer position"
            );
        }

        #[cfg(target_os = "linux")]
        if self.expected == Backend::Wayland {
            let proxy = self.proxy.as_ref().expect("event loop proxy").clone();
            self.transfer = Some(
                shell::file_transfer::FileTransfer::attach(window.clone(), move || {
                    let _ = proxy.send_event(());
                })
                .expect("attach file transfer to the live winit Wayland surface"),
            );
        }

        let surface = shell::surface::create_window_surface(window.clone())
            .expect("create presentation surface");
        self.cursors
            .register(event_loop, 1, vec![255; 4 * 8 * 8], 8, 8, (1, 1))
            .expect("register custom cursor");
        for cursor in [
            Cursor::Default,
            Cursor::Pointer,
            Cursor::Text,
            Cursor::Crosshair,
            Cursor::Move,
            Cursor::Grab,
            Cursor::Grabbing,
            Cursor::ResizeHorizontal,
            Cursor::ResizeVertical,
            Cursor::ResizeDiagonalNE,
            Cursor::ResizeDiagonalNW,
            Cursor::NotAllowed,
            Cursor::Wait,
            Cursor::Custom(1),
            Cursor::Hidden,
            Cursor::Default,
        ] {
            self.cursors.apply(&window, cursor);
            self.cursors.apply(&window, cursor);
        }
        window.request_redraw();
        self.surface = Some(surface);
        self.window = Some(window);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(window) = self.window.as_ref().filter(|window| window.id() == id) else {
            return;
        };
        if let WindowEvent::Resized(size) = event
            && self.expected != Backend::Wayland
            && self.initial_size.is_some_and(|initial| initial != size)
        {
            assert_eq!(classify(&WindowEvent::Resized(size)), EventKind::Resize);
            self.roundtrip = true;
            window.request_redraw();
            return;
        }
        if matches!(event, WindowEvent::RedrawRequested) {
            assert_eq!(classify(&event), EventKind::Redraw);
            let size = window.inner_size();
            assert!(size.width > 0 && size.height > 0, "empty native window");
            let surface = self.surface.as_mut().expect("presentation surface");
            shell::surface::resize(surface, size.width, size.height).expect("resize surface");
            let mut buffer = surface.buffer_mut().expect("acquire buffer");
            buffer.fill(0x003f_5470);
            window.pre_present_notify();
            buffer.present().expect("present native buffer");
            if self.presented {
                // On Wayland the second redraw is gated by the compositor's frame
                // callback requested by pre_present_notify above.
                if self.expected == Backend::Wayland {
                    self.roundtrip = true;
                }
                if self.roundtrip {
                    self.completed = true;
                    self.cursors.forget(id);
                    #[cfg(target_os = "linux")]
                    if self.transfer.is_some() {
                        let end = *self
                            .finish_after
                            .get_or_insert_with(|| Instant::now() + Duration::from_millis(250));
                        event_loop.set_control_flow(ControlFlow::WaitUntil(end));
                        return;
                    }
                    event_loop.exit();
                }
                return;
            }
            // Exercise visibility, custom resources and capture after the window
            // has been mapped. Wayland intentionally uses the uncaptured fallback.
            let grab = match self.expected {
                Backend::X11 | Backend::Windows => Some(CursorGrabMode::Confined),
                Backend::MacOS => Some(CursorGrabMode::Locked),
                Backend::Wayland => None,
                Backend::Unknown => unreachable!(),
            };
            if let Some(mode) = grab {
                shell::input::set_cursor_grab(window, mode).expect("capture native pointer");
            }
            self.cursors.apply(window, Cursor::Pointer);
            self.cursors.set_captured(window, true);
            self.cursors.apply(window, Cursor::Custom(1));
            self.cursors.set_captured(window, true);
            self.cursors.set_captured(window, false);
            self.cursors.apply(window, Cursor::Hidden);
            self.cursors.apply(window, Cursor::Default);
            if grab.is_some() {
                shell::input::set_cursor_grab(window, CursorGrabMode::None)
                    .expect("release native pointer");
            }
            self.cursor_checked = true;
            self.presented = true;
            self.initial_size = Some(size);
            if self.expected == Backend::Wayland {
                window.request_redraw();
            } else {
                // Wait for the native resize event, then present at its new size.
                let requested = PhysicalSize::new(size.width + 24, size.height + 16);
                let _ = window.request_inner_size(requested);
            }
        } else if matches!(event, WindowEvent::CloseRequested | WindowEvent::Destroyed) {
            event_loop.exit();
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, _: ()) {
        #[cfg(target_os = "linux")]
        if let Some(transfer) = &mut self.transfer {
            for event in transfer.poll() {
                if let shell::file_transfer::FileTransferEvent::Failed(reason) = event {
                    panic!("Wayland data-device initialization failed: {reason}");
                }
            }
        }
        if Instant::now() >= self.deadline {
            event_loop.exit();
        }
    }
}

fn main() {
    let Some(backend) = std::env::var_os("HAZE_QA_BACKEND") else {
        println!("HAZE_TEST_SKIP kind=fixture reason=HAZE_QA_BACKEND_unset");
        return;
    };
    let backend = backend
        .into_string()
        .expect("HAZE_QA_BACKEND must be valid Unicode");
    let expected = match backend.as_str() {
        "x11" => Backend::X11,
        "wayland" => Backend::Wayland,
        "windows" => Backend::Windows,
        "macos" => Backend::MacOS,
        _ => panic!("unknown HAZE_QA_BACKEND: {backend}"),
    };
    #[cfg(target_os = "linux")]
    {
        shell::platform::linux::initialize_display();
        if std::env::var("HAZE_QA_FAIL_WAYLAND").as_deref() == Ok("1") {
            assert_eq!(expected, Backend::X11, "the retry must select X11");
            if std::env::var("HAZE_INTERNAL_X11_RETRY").as_deref() == Ok("1") {
                assert!(
                    shell::platform::linux::use_x11(),
                    "retry did not select X11"
                );
            } else {
                assert!(
                    !shell::platform::linux::use_x11(),
                    "initial selection must be Wayland"
                );
                println!("HAZE_X11_FALLBACK_RETRY from=wayland");
                shell::platform::linux::retry_display_after_failure();
                panic!("Wayland failure did not restart on X11");
            }
        }
    }
    let mut builder = EventLoop::<()>::with_user_event();
    shell::platform::configure_event_loop(&mut builder);
    let event_loop = builder.build().expect("create native event loop");
    let mut smoke = Smoke {
        expected,
        window: None,
        surface: None,
        cursors: CursorManager::default(),
        #[cfg(target_os = "linux")]
        proxy: Some(event_loop.create_proxy()),
        #[cfg(target_os = "linux")]
        transfer: None,
        presented: false,
        cursor_checked: false,
        initial_size: None,
        roundtrip: false,
        completed: false,
        finish_after: None,
        deadline: Instant::now() + Duration::from_secs(15),
    };
    event_loop
        .run_app(&mut smoke)
        .expect("run native event loop");
    assert!(
        smoke.presented,
        "timed out before presenting a native buffer"
    );
    assert!(
        smoke.cursor_checked,
        "native cursor checks did not complete"
    );
    assert!(
        smoke.roundtrip,
        "timed out waiting for a native window event"
    );
    assert!(
        smoke.completed,
        "native presentation after the event did not complete"
    );
    println!("HAZE_PLATFORM_SMOKE_PASS backend={backend}");
}

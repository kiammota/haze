// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later

//! Exercises the real window backend without requiring a display for ordinary `cargo test` runs.
//! Set HAZE_QA_BACKEND to x11, wayland, windows, or macos to opt in.

use std::rc::Rc;
use std::time::{Duration, Instant};

use shell::cursor::{Cursor, CursorManager};
use shell::display::{Backend, PlatformCapabilities};
use winit::application::ApplicationHandler;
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
    deadline: Instant,
}

impl ApplicationHandler for Smoke {
    fn new_events(&mut self, event_loop: &ActiveEventLoop, _: StartCause) {
        if Instant::now() >= self.deadline {
            event_loop.exit();
        } else {
            event_loop.set_control_flow(ControlFlow::WaitUntil(self.deadline));
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Haze platform smoke")
            .with_inner_size(winit::dpi::LogicalSize::new(160.0, 96.0));
        let window = Rc::new(event_loop.create_window(attrs).expect("create native window"));
        let caps = PlatformCapabilities::for_window(&window);
        assert_eq!(caps.backend, self.expected, "unexpected native window backend");
        assert_eq!(caps.global_window_position, self.expected != Backend::Wayland);
        assert_eq!(caps.plugin_embedding, self.expected != Backend::Wayland);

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

        let surface = shell::surface::create_window_surface(window.clone()).expect("create presentation surface");
        self.cursors.register(event_loop, 1, vec![255; 4 * 8 * 8], 8, 8, (1, 1)).expect("register custom cursor");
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
        let Some(window) = self.window.as_ref().filter(|window| window.id() == id) else { return };
        if matches!(event, WindowEvent::RedrawRequested) {
            let size = window.inner_size();
            let surface = self.surface.as_mut().expect("presentation surface");
            shell::surface::resize(surface, size.width, size.height).expect("resize surface");
            let mut buffer = surface.buffer_mut().expect("acquire buffer");
            buffer.fill(0x003f_5470);
            window.pre_present_notify();
            buffer.present().expect("present native buffer");
            // Exercise the native visibility and restore calls after the window is mapped.
            // X11 does not support Locked in winit, but does support Confined.
            if self.expected == Backend::X11 {
                shell::input::set_cursor_grab(window, CursorGrabMode::Confined).expect("confine X11 pointer");
            }
            self.cursors.apply(window, Cursor::Pointer);
            self.cursors.set_captured(window, true);
            self.cursors.apply(window, Cursor::Text);
            self.cursors.set_captured(window, true);
            self.cursors.set_captured(window, false);
            self.cursors.apply(window, Cursor::Hidden);
            self.cursors.set_captured(window, true);
            self.cursors.apply(window, Cursor::Default);
            self.cursors.set_captured(window, false);
            if self.expected == Backend::X11 {
                shell::input::set_cursor_grab(window, CursorGrabMode::None).expect("release X11 pointer");
            }
            self.presented = true;
            self.cursors.forget(id);
            #[cfg(target_os = "linux")]
            if self.transfer.is_some() {
                self.deadline = Instant::now() + Duration::from_millis(250);
                event_loop.set_control_flow(ControlFlow::WaitUntil(self.deadline));
                return;
            }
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
    let Ok(backend) = std::env::var("HAZE_QA_BACKEND") else {
        println!("platform smoke skipped: HAZE_QA_BACKEND is unset");
        return;
    };
    let expected = match backend.as_str() {
        "x11" => Backend::X11,
        "wayland" => Backend::Wayland,
        "windows" => Backend::Windows,
        "macos" => Backend::MacOS,
        _ => panic!("unknown HAZE_QA_BACKEND: {backend}"),
    };
    #[cfg(target_os = "linux")]
    shell::platform::linux::initialize_display();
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
        deadline: Instant::now() + Duration::from_secs(15),
    };
    event_loop.run_app(&mut smoke).expect("run native event loop");
    assert!(smoke.presented, "timed out before presenting a native buffer");
    println!("platform smoke passed: {backend}");
}

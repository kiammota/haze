// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Exercise the actual X11 editor against a host-owned parent window.
//! Run on an isolated display, as the Linux backend validation does.

#[cfg(target_os = "linux")]
mod linux {
    use std::error::Error;
    use std::io::Write;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use hazeum::editor::HazeumEditor;
    use hazeum::params::WaveParams;
    use hazeum::HazeumState;
    use nih_plug::prelude::{
        Editor, GuiContext, ParamPtr, Params, ParentWindowHandle, PluginApi, PluginState,
    };
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xproto::{
        ButtonPressEvent, ConnectionExt as _, CreateWindowAux, EventMask, ImageFormat, ImageOrder,
        KeyButMask, MapState, WindowClass, BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT,
    };
    use x11rb::rust_connection::RustConnection;
    use x11rb::wrapper::ConnectionExt as _;

    type Result<T> = std::result::Result<T, Box<dyn Error>>;
    const SCALE: f32 = 0.8;
    const WIDTH: u16 = (hazeum::editor::SIZE.0 as f32 * SCALE) as u16;
    const HEIGHT: u16 = (hazeum::editor::SIZE.1 as f32 * SCALE) as u16;

    #[derive(Debug)]
    enum Call {
        Begin(ParamPtr),
        Set(ParamPtr, f32),
        End(ParamPtr),
    }

    #[derive(Default)]
    struct Host {
        calls: Mutex<Vec<Call>>,
    }

    impl GuiContext for Host {
        fn plugin_api(&self) -> PluginApi {
            PluginApi::Vst3
        }
        fn request_resize(&self) -> bool {
            false
        }
        unsafe fn raw_begin_set_parameter(&self, param: ParamPtr) {
            self.calls
                .lock()
                .expect("host calls")
                .push(Call::Begin(param));
        }
        unsafe fn raw_set_parameter_normalized(&self, param: ParamPtr, value: f32) {
            self.calls
                .lock()
                .expect("host calls")
                .push(Call::Set(param, value));
        }
        unsafe fn raw_end_set_parameter(&self, param: ParamPtr) {
            self.calls
                .lock()
                .expect("host calls")
                .push(Call::End(param));
        }
        fn get_state(&self) -> PluginState {
            PluginState {
                version: String::new(),
                params: Default::default(),
                fields: Default::default(),
            }
        }
        fn set_state(&self, _: PluginState) {
            panic!("unexpected state restore");
        }
    }

    struct Parent<'a> {
        connection: &'a RustConnection,
        window: u32,
    }

    impl Drop for Parent<'_> {
        fn drop(&mut self) {
            let _ = self.connection.destroy_window(self.window);
            let _ = self.connection.flush();
        }
    }

    fn wait_for<T>(label: &str, mut check: impl FnMut() -> Result<Option<T>>) -> Result<T> {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            if let Some(value) = check()? {
                return Ok(value);
            }
            if Instant::now() >= deadline {
                return Err(format!("Timed out waiting for {label}").into());
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    fn image(c: &RustConnection, window: u32) -> Result<Vec<u8>> {
        Ok(
            c.get_image(ImageFormat::Z_PIXMAP, window, 0, 0, WIDTH, HEIGHT, u32::MAX)?
                .reply()?
                .data,
        )
    }

    /// Optionally save the painted editor for visual review on the isolated display.
    fn capture(frame: &[u8], little_endian: bool) -> Result<()> {
        let Some(path) = std::env::var_os("HAZEUM_EDITOR_CAPTURE_PATH") else {
            return Ok(());
        };
        let pixels = usize::from(WIDTH) * usize::from(HEIGHT);
        if frame.len() < pixels * 4 {
            return Err("Incomplete X11 capture".into());
        }
        let mut file = std::io::BufWriter::new(std::fs::File::create(path)?);
        write!(file, "P6\n{WIDTH} {HEIGHT}\n255\n")?;
        for bytes in frame[..pixels * 4].as_chunks::<4>().0 {
            let pixel = if little_endian {
                u32::from_le_bytes(*bytes)
            } else {
                u32::from_be_bytes(*bytes)
            };
            file.write_all(&[(pixel >> 16) as u8, (pixel >> 8) as u8, pixel as u8])?;
        }
        file.flush()?;
        Ok(())
    }

    fn has_painted_body(data: &[u8], little_endian: bool) -> bool {
        if data.len() < usize::from(WIDTH) * usize::from(HEIGHT) * 4 {
            return false;
        }
        let mut colors = std::collections::BTreeSet::new();
        for y in (100..usize::from(HEIGHT)).step_by(4) {
            for x in (10..usize::from(WIDTH) - 10).step_by(4) {
                let offset = (y * usize::from(WIDTH) + x) * 4;
                let pixel: [u8; 4] = data[offset..offset + 4].try_into().expect("pixel");
                let value = if little_endian {
                    u32::from_le_bytes(pixel)
                } else {
                    u32::from_be_bytes(pixel)
                };
                colors.insert(value & 0x00ff_ffff);
                if colors.len() >= 20 {
                    return true;
                }
            }
        }
        false
    }

    pub fn run() -> Result<()> {
        let (c, screen) = RustConnection::connect(None)?;
        let setup = c.setup();
        let screen = &setup.roots[screen];
        if screen.width_in_pixels < WIDTH || screen.height_in_pixels < HEIGHT {
            return Err("The isolated X11 display is too small for the scaled editor".into());
        }
        if !setup
            .pixmap_formats
            .iter()
            .any(|f| f.depth == screen.root_depth && f.bits_per_pixel == 32)
        {
            return Err("The X11 display must provide 32-bit pixels".into());
        }
        let little_endian = setup.image_byte_order == ImageOrder::LSB_FIRST;
        let root = screen.root;
        let parent = c.generate_id()?;
        c.create_window(
            x11rb::COPY_DEPTH_FROM_PARENT,
            parent,
            root,
            0,
            0,
            WIDTH,
            HEIGHT,
            0,
            WindowClass::INPUT_OUTPUT,
            x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new(),
        )?
        .check()?;
        let _parent = Parent {
            connection: &c,
            window: parent,
        };
        c.map_window(parent)?.check()?;
        c.sync()?;

        let params = Arc::new(WaveParams::default());
        let toggle = params
            .param_map()
            .into_iter()
            .find(|(id, _, _)| id == "oa_on")
            .map(|(_, ptr, _)| ptr)
            .ok_or("Missing oscillator enable parameter")?;
        let context = Arc::new(Host::default());
        let editor = HazeumEditor::new(HazeumState::new(params.clone()));
        if !editor.set_scale_factor(SCALE) {
            return Err("Editor rejected the test scale".into());
        }
        let handle = editor.spawn(ParentWindowHandle::X11Window(parent), context.clone());

        let child = wait_for("the native editor window", || {
            let children = c.query_tree(parent)?.reply()?.children;
            if children.len() > 1 {
                return Err("More than one editor child was created".into());
            }
            let Some(&child) = children.first() else {
                return Ok(None);
            };
            let attrs = c.get_window_attributes(child)?.reply()?;
            Ok((attrs.map_state == MapState::VIEWABLE).then_some(child))
        })?;
        let before = wait_for("a painted editor body", || {
            let frame = image(&c, child)?;
            Ok(has_painted_body(&frame, little_endian).then_some(frame))
        })?;
        capture(&before, little_endian)?;

        // Overview oscillator A's enable toggle, scaled from logical coordinates.
        let x = (248.5 * SCALE) as i16;
        let y = (108.0 * SCALE) as i16;
        let press = ButtonPressEvent {
            response_type: BUTTON_PRESS_EVENT,
            detail: 1,
            time: 1000,
            root,
            event: child,
            child: x11rb::NONE,
            root_x: x,
            root_y: y,
            event_x: x,
            event_y: y,
            state: KeyButMask::default(),
            same_screen: true,
            ..Default::default()
        };
        c.send_event(false, child, EventMask::BUTTON_PRESS, press)?
            .check()?;
        c.send_event(
            false,
            child,
            EventMask::BUTTON_RELEASE,
            ButtonPressEvent {
                response_type: BUTTON_RELEASE_EVENT,
                time: 1001,
                state: KeyButMask::BUTTON1,
                ..press
            },
        )?
        .check()?;
        c.flush()?;

        wait_for("the host automation gesture", || {
            let calls = context.calls.lock().expect("host calls");
            if calls.len() < 3 {
                return Ok(None);
            }
            if !matches!(&calls[..], [Call::Begin(a), Call::Set(b, v), Call::End(d)]
                if *a == toggle && *b == toggle && *d == toggle && *v == 0.0)
            {
                return Err(format!("Unexpected host gesture: {calls:?}").into());
            }
            Ok(Some(()))
        })?;
        if params.settings().osc_a.enabled {
            return Err("The toggle did not reach the instrument".into());
        }
        wait_for("the repainted toggle", || {
            let after = image(&c, child)?;
            Ok((after != before).then_some(()))
        })?;

        drop(handle);
        c.sync()?;
        wait_for("editor child cleanup", || {
            Ok(c.query_tree(parent)?
                .reply()?
                .children
                .is_empty()
                .then_some(()))
        })?;
        println!("HAZE_HAZEUM_EDITOR_SMOKE_PASS backend=x11");
        Ok(())
    }
}

#[cfg(target_os = "linux")]
fn main() {
    if let Err(error) = linux::run() {
        eprintln!("HAZE_HAZEUM_EDITOR_SMOKE_FAIL backend=x11 reason={error}");
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("Hazeum native editor smoke requires Linux");
    std::process::exit(2);
}

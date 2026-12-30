// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Input translation, cursor lock/capture, touch emulation, bounded async clipboard,
//! and desktop file-transfer coordination.

use std::rc::Rc;

#[cfg(target_os = "linux")]
use ::app::app::App;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, Touch, TouchPhase, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::keyboard::ModifiersState;
use winit::window::{CursorGrabMode, ResizeDirection, Window, WindowId};

use super::config::MAX_PENDING_PASTE;
use super::window::ui_scale;
use super::Runtime;

/// The app's Ctrl: the Control key, and on macOS the Command key (Command + S saves there).
pub(crate) fn ctrl(m: ModifiersState) -> bool {
    m.control_key() || (cfg!(target_os = "macos") && m.super_key())
}

impl Runtime {
    /// Motion of the held cursor (`lock`), in physical pixels: the virtual position follows it,
    /// and the hidden cursor is held at the anchor.
    pub(crate) fn held_motion(&mut self, delta: (f64, f64)) {
        let (Some((anchor, virt)), Some(window)) = (self.lock, self.lock_window()) else {
            return;
        };
        let scale = ui_scale(&window);
        let v = (
            virt.0 + (delta.0 / scale) as f32,
            virt.1 + (delta.1 / scale) as f32,
        );
        self.lock = Some((anchor, v));
        self.app.on(self.lock_on, |a| a.mouse_move(v.0, v.1));
        if !self.pointer_locked {
            let _ = shell::input::set_cursor_position(
                &window,
                winit::dpi::PhysicalPosition::new(anchor.0, anchor.1),
            );
        }
        if self.lock_on.is_some_and(|w| self.app.detached_dirty(w)) {
            window.request_redraw();
        }
        self.gfx.scheduler.mark_pending(true);
    }

    /// A touch screen's finger or pen plays the left mouse button: the first finger down moves the
    /// pointer there and presses, its moves move the pointer (or drive a locked drag), and lifting
    /// or cancelling releases.
    pub(crate) fn touch_event(&mut self, el: &ActiveEventLoop, id: WindowId, touch: Touch) {
        let Touch {
            device_id,
            phase,
            location,
            id: finger,
            ..
        } = touch;
        let at = (location.x, location.y);
        let moved = WindowEvent::CursorMoved {
            device_id,
            position: location,
        };
        let button = |state| WindowEvent::MouseInput {
            device_id,
            state,
            button: MouseButton::Left,
        };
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
                let Some((held, last)) = self.touch else {
                    return;
                };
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

    /// Holds the cursor for a drag that moves a value rather than the cursor (knobs, scroll-bar
    /// right-drags): hidden, with raw motion driving the virtual position `virt`.
    pub(crate) fn lock_cursor(&mut self, window: &Window, anchor: (f64, f64), virt: (f32, f32)) {
        self.lock = Some((anchor, virt));
        self.lock_on = None;
        self.pointer_locked = shell::input::set_cursor_grab(window, CursorGrabMode::Locked).is_ok();
        self.cursor.set_captured(window, true);
    }

    /// The window holding the cursor (`lock_on`).
    pub(crate) fn lock_window(&self) -> Option<Rc<Window>> {
        match self.lock_on {
            Some(w) => self
                .detached
                .iter()
                .find(|d| d.win == w)
                .map(|d| d.window.clone()),
            None => self.window.clone(),
        }
    }

    /// Ends a held drag: the cursor reappears where the drag started.
    pub(crate) fn unlock_cursor(&mut self) {
        let Some(window) = self.lock_window() else {
            self.lock = None;
            self.lock_on = None;
            self.pointer_locked = false;
            return;
        };
        let Some((anchor, _)) = self.lock.take() else {
            return;
        };
        let _ = shell::input::set_cursor_position(
            &window,
            winit::dpi::PhysicalPosition::new(anchor.0, anchor.1),
        );
        if std::mem::take(&mut self.pointer_locked) {
            let _ = shell::input::set_cursor_grab(&window, CursorGrabMode::None);
        }
        self.cursor.set_captured(&window, false);
        self.lock_on = None;
    }

    /// Show the cursor the app wants (resize arrows over edges and note ends).
    pub(crate) fn sync_cursor(&mut self, window: &Window) {
        let c = match self.edge {
            Some(ResizeDirection::East | ResizeDirection::West) => ::app::app::Cursor::EwResize,
            Some(ResizeDirection::North | ResizeDirection::South) => ::app::app::Cursor::NsResize,
            Some(ResizeDirection::NorthWest | ResizeDirection::SouthEast) => {
                ::app::app::Cursor::NwseResize
            }
            Some(_) => ::app::app::Cursor::NeswResize,
            None => self.app.cursor(),
        };
        self.cursor.apply(window, c);
    }

    /// Refresh all surfaces when a shortcut changes the editing tool.
    pub(crate) fn sync_tool_cursors(&mut self, main: &Window) {
        self.sync_cursor(main);
        for detached in &self.detached {
            let cursor = self.app.on_surface(detached.win, |app| app.cursor());
            self.cursor.apply(&detached.window, cursor);
        }
    }

    /// Synchronize the app's modifier flags from winit's modifier state.
    pub(crate) fn sync_mods(&mut self) {
        self.app.ctrl = ctrl(self.mods) && (!self.ctrl_click || self.mods.super_key());
        self.app.shift = self.mods.shift_key();
        self.app.alt = self.mods.alt_key();
        self.app.rshift &= self.app.shift;
    }

    /// Logical app coordinates of a physical window position (canvas sits inside the border).
    pub(crate) fn to_app(&self, window: &Window, x: f64, y: f64) -> (f32, f32) {
        let k = ui_scale(window);
        (
            ((x - f64::from(self.inset.0)) / k) as f32,
            ((y - f64::from(self.inset.1)) / k) as f32,
        )
    }

    /// Current native pointer position in desktop pixels (unavailable on Wayland).
    pub(crate) fn external_pointer_on_screen(&self, window: &Window) -> Option<(i32, i32)> {
        shell::input::global_cursor_position(window)
    }

    /// Sample the native pointer only during an active external file drag so the Playlist ghost
    /// tracks the release position without any idle polling.
    pub(crate) fn poll_external_drop_pointer(&mut self) {
        if !self.app.has_external_file_hover() {
            return;
        }
        let Some(window) = self.window.clone() else {
            return;
        };
        let Some((cx, cy)) = self.external_pointer_on_screen(&window) else {
            return;
        };
        let Ok(origin) = window.inner_position() else {
            return;
        };
        let (x, y) = self.to_app(
            &window,
            f64::from(cx.saturating_sub(origin.x)),
            f64::from(cy.saturating_sub(origin.y)),
        );
        self.app.external_drop_move(x, y);
        if self.app.has_damage() {
            self.gfx.scheduler.mark_pending(true);
        }
    }

    /// Apply normalized desktop file-transfer events on the UI thread (Linux Wayland).
    /// Returns `true` if any transfer event was processed.
    #[cfg(target_os = "linux")]
    pub(crate) fn process_file_transfer(&mut self) -> bool {
        use shell::file_transfer::FileTransferEvent as E;
        let mut any_activity = false;
        if let (Some(events), Some(window)) = (
            self.file_transfer.as_mut().map(|transfer| transfer.poll()),
            self.window.clone(),
        ) && !events.is_empty()
        {
            any_activity = true;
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
                        self.app.state.message =
                            Some(format!("Could not receive dropped files: {reason}"));
                        self.app.invalidate();
                        changed = true;
                    }
                }
            }
            if changed {
                self.gfx.scheduler.mark_pending(true);
                window.request_redraw();
            }
        }

        if self.detached.is_empty() {
            return any_activity;
        }
        // Only allocate when at least one detached window actually produced transfer events.
        let mut pending_detached: Option<Vec<_>> = None;
        for d in &mut self.detached {
            if let Some(transfer) = d.transfer.as_mut() {
                let events = transfer.poll();
                if !events.is_empty() {
                    pending_detached.get_or_insert_with(Vec::new).push((
                        d.win,
                        d.window.clone(),
                        events,
                    ));
                }
            }
        }
        let Some(detached) = pending_detached else {
            return any_activity;
        };
        any_activity = true;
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
                        self.app
                            .on_surface(win, |a| a.drop_files_at(paths, Some((x, y))));
                        changed = true;
                    }
                    E::Failed(reason) => {
                        self.app.on_surface(win, |a| {
                            a.cancel_hovered_file();
                            a.state.message =
                                Some(format!("Could not receive dropped files: {reason}"));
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
        any_activity
    }

    pub(crate) fn dispatch_clipboard_requests(&mut self, on: Option<::app::app::Win>) {
        use ::app::text_clipboard::DesktopRequest as R;
        let Some(clipboard) = &self.clipboard else {
            return;
        };
        for request in ::app::text_clipboard::take_requests() {
            match request {
                R::ReadText(id) => {
                    if self.pending_paste.len() >= MAX_PENDING_PASTE
                        && let Some(&oldest) = self.pending_paste.keys().min()
                    {
                        self.pending_paste.remove(&oldest);
                    }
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

    /// Processes completed async clipboard operations. Returns `true` if any clipboard event arrived.
    pub(crate) fn process_clipboard(&mut self) -> bool {
        use shell::clipboard::ClipboardEvent as E;
        let Some(events) = self
            .clipboard
            .as_ref()
            .map(shell::clipboard::Clipboard::poll)
        else {
            return false;
        };
        if events.is_empty() {
            return false;
        }
        let mut changed = false;
        for event in events {
            match event {
                E::Text { request, value } => {
                    let Some((on, input_sequence)) = self.pending_paste.get(&request).copied()
                    else {
                        continue;
                    };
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
                    self.app
                        .key_on(on, &::app::keys::Key::Character("v".into()), true, false);
                    ::app::text_clipboard::end_replay();
                    self.dispatch_clipboard_requests(on);
                    changed = true;
                }
                E::Files { request, paths } => {
                    let Some((on, input_sequence)) = self.pending_paste.remove(&request) else {
                        continue;
                    };
                    if input_sequence != self.input_sequence {
                        continue;
                    }
                    let text = (!paths.is_empty()).then(|| {
                        paths
                            .iter()
                            .map(|path| path.to_string_lossy())
                            .collect::<Vec<_>>()
                            .join("\n")
                    });
                    ::app::text_clipboard::complete_read(request, text);
                    ::app::text_clipboard::begin_replay(request);
                    self.app
                        .key_on(on, &::app::keys::Key::Character("v".into()), true, false);
                    ::app::text_clipboard::end_replay();
                    self.dispatch_clipboard_requests(on);
                    changed = true;
                }
                E::Failed { request, message } => {
                    self.pending_paste.remove(&request);
                    self.app.state.message =
                        Some(format!("Could not access the system clipboard: {message}"));
                    self.app.invalidate();
                    changed = true;
                }
            }
        }
        if changed && let Some(window) = &self.window {
            window.request_redraw();
        }
        true
    }

    /// Handles platform-normalized keyboard input for both main and detached windows.
    pub(crate) fn handle_keyboard_input(&mut self, window: &Window, event: winit::event::KeyEvent) {
        let pressed = event.state == ElementState::Pressed;
        // Right Shift on its own: the playlist's quick slice (spec: ui/playlist.md §3).
        if event.physical_key
            == winit::keyboard::PhysicalKey::Code(winit::keyboard::KeyCode::ShiftRight)
        {
            self.app.rshift = pressed;
        }
        // The typing keyboard plays notes by physical key (spec: ui/typing-keyboard.md).
        if let winit::keyboard::PhysicalKey::Code(code) = event.physical_key
            && !(pressed
                && self.app.shortcut_before_typing(
                    &crate::winit_keys::key(&event.logical_key),
                    ctrl(self.mods),
                    self.mods.alt_key(),
                    crate::winit_keys::code(code),
                ))
            && self.app.typing_key(
                crate::winit_keys::code(code),
                pressed,
                ctrl(self.mods),
                self.mods.alt_key(),
            )
        {
            if self.app.has_damage() {
                window.request_redraw();
            }
            return;
        }
        if !pressed {
            return;
        }
        // macOS: Option and Command change the character a key types; shortcuts go by the key itself.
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
        // Windows: AltGr (Ctrl+Alt) and on-screen keyboard / emoji text normalization.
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
        let (key, c, alt) = (
            &crate::winit_keys::key(&event.logical_key),
            ctrl(self.mods),
            self.mods.alt_key(),
        );
        let tools = (self.app.state.piano.tool, self.app.state.playlist.tool);
        self.app.key_on(self.key_on, key, c, alt);
        window.set_ime_allowed(self.app.ime_allowed());
        self.dispatch_clipboard_requests(self.key_on);
        if tools != (self.app.state.piano.tool, self.app.state.playlist.tool) {
            self.sync_tool_cursors(window);
        }
        self.app.repeat = false;
        self.app.code = None;
        window.request_redraw();
    }
}

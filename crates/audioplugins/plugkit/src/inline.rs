// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Shared state exported by a linked plugin while the host constructs its instance.

use std::any::Any;
use std::cell::RefCell;
use std::sync::{Arc, OnceLock};

pub type InlineState = Arc<dyn Any + Send + Sync>;

/// Declared sizing limits for an editor embedded in Haze's internal window manager.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResizeCapabilities {
    /// Smallest content size in editor pixels.
    pub min: (u32, u32),
    /// Largest content size, when the editor has a finite maximum.
    pub max: Option<(u32, u32)>,
    /// Required width / height ratio, when the editor requires one.
    pub aspect_ratio: Option<f32>,
}

impl ResizeCapabilities {
    /// A basic resizable editor without maximum dimensions or a fixed ratio.
    pub const fn variable(min: (u32, u32)) -> Self {
        Self {
            min,
            max: None,
            aspect_ratio: None,
        }
    }
}

pub mod simple;
pub mod raw;
pub mod state;

static WAKER: OnceLock<fn()> = OnceLock::new();

/// Install the host's event-loop wake function once at startup.
pub fn set_waker(wake: fn()) {
    let _ = WAKER.set(wake);
}

/// Wake the host after a background editor task publishes a new revision.
/// This is for UI and worker threads, never the audio callback.
pub fn wake() {
    if let Some(wake) = WAKER.get() {
        wake();
    }
}

/// A linked plugin's constructor for an editor composed by the host.
#[derive(Clone)]
pub struct EditorFactory(pub Arc<dyn Fn() -> Box<dyn Editor> + Send + Sync>);

/// A UI-thread editor. Coordinates are in the editor's unscaled canvas pixels.
pub trait Editor {
    fn size(&self) -> (u32, u32);
    /// `None` declares a fixed-size editor. The default preserves existing plugins' contract.
    fn resize_capabilities(&self) -> Option<ResizeCapabilities> {
        None
    }
    /// Change the editor's content size. Resizable editors return their accepted size;
    /// fixed editors keep the default and are never offered a resize by the window manager.
    fn set_size(&mut self, _size: (u32, u32)) -> (u32, u32) {
        self.size()
    }
    fn paint(&mut self, canvas: &mut ui::Canvas, palette: &theme::Palette);
    fn input(&mut self, event: Input) -> Vec<Output>;
    /// Whether the editor currently owns the pointer.
    fn capturing(&self) -> bool;
    /// Changes whenever externally supplied state affects the rendered editor.
    fn revision(&self) -> u64;
    /// Update a displayed parameter after automation or an external edit.
    fn sync_parameter(&mut self, _id: u32, _value: f64) {}
    /// Whether the host should synchronize its parameter values while the editor is visible.
    fn wants_parameter_sync(&self) -> bool {
        false
    }
    /// Whether the host should advance a finite visual animation on its frame clock.
    fn animating(&self) -> bool {
        false
    }
    /// Whether this editor handles keyboard shortcuts while its window has focus.
    fn wants_keyboard(&self) -> bool {
        false
    }
    /// Whether the focused editor is editing text and needs characters in their original case.
    fn text_input_active(&self) -> bool {
        false
    }
    /// Whether a dropped file can be opened by this editor.
    fn accepts_file_drop(&self) -> bool {
        false
    }
    /// Initial value for a non-parameter text field.
    fn text(&self, _id: &str) -> Option<String> {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorKey {
    Char(char),
    Space,
    Delete,
    Insert,
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    F2,
    Escape,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    Down {
        x: f32,
        y: f32,
        button: Button,
        mods: Mods,
        double: bool,
    },
    Move {
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
        mods: Mods,
    },
    Up(Button),
    Wheel {
        x: f32,
        y: f32,
        delta: f32,
        mods: Mods,
    },
    MenuPick(u32),
    Text {
        id: u32,
        value: String,
    },
    TextNamed {
        id: String,
        value: String,
    },
    /// The user chose a file requested by the editor.
    File {
        id: u32,
        path: std::path::PathBuf,
    },
    Key {
        key: EditorKey,
        mods: Mods,
    },
    Clipboard {
        id: u32,
        bytes: Option<Vec<u8>>,
    },
    DroppedFile(std::path::PathBuf),
    /// Delivered when the editor reports a new revision from background work.
    Tick,
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gesture {
    Begin,
    End,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuItem {
    pub label: String,
    pub id: u32,
    pub enabled: bool,
    pub checked: bool,
    pub children: Vec<MenuItem>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Output {
    Repaint,
    Lock,
    Gesture {
        id: String,
        phase: Gesture,
    },
    Param {
        id: String,
        value: f32,
    },
    Note {
        key: u8,
        velocity: u8,
        on: bool,
    },
    /// Replace the current pattern's notes with a plugin's score.
    Notes(Vec<hostlink::NoteOut>),
    Menu {
        x: f32,
        y: f32,
        items: Vec<MenuItem>,
    },
    TypeIn {
        id: String,
        x: f32,
        y: f32,
    },
    /// Ask the host to show an open-file dialog. Cancellation produces no input.
    OpenFile {
        id: u32,
        extensions: Vec<String>,
    },
    /// Ask the host to choose a destination for an editor export.
    SaveFile {
        id: u32,
        extensions: Vec<String>,
        name: String,
    },
    CopyAudio(Vec<u8>),
    PasteAudio {
        id: u32,
    },
    SendAudio {
        path: std::path::PathBuf,
        to: hostlink::AudioTo,
    },
    DragFile(std::path::PathBuf),
    Automate(usize),
    Edited,
}

thread_local! {
    static CAPTURES: RefCell<Vec<Option<InlineState>>> = const { RefCell::new(Vec::new()) };
}

/// Runs a linked plugin constructor and returns the state it explicitly registered.
/// Nested constructors have their own capture slot.
pub fn capture<R>(create: impl FnOnce() -> R) -> (R, Option<InlineState>) {
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            CAPTURES.with(|slots| {
                slots.borrow_mut().pop();
            });
        }
    }
    CAPTURES.with(|slots| slots.borrow_mut().push(None));
    let guard = Guard;
    let result = create();
    let state = CAPTURES.with(|slots| slots.borrow_mut().last_mut().and_then(Option::take));
    drop(guard);
    (result, state)
}

/// Registers shared editor state only when the host is constructing a linked instance.
pub fn register<T: Any + Send + Sync>(state: impl FnOnce() -> T) {
    CAPTURES.with(|slots| {
        if let Some(slot) = slots.borrow_mut().last_mut() {
            *slot = Some(Arc::new(state()));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_updates_wake_the_host() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static WAKES: AtomicUsize = AtomicUsize::new(0);
        set_waker(|| {
            WAKES.fetch_add(1, Ordering::SeqCst);
        });
        wake();
        assert_eq!(WAKES.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn nested_captures_keep_their_own_state() {
        let (_, outer) = capture(|| {
            register(|| 42u32);
            let (_, inner) = capture(|| register(|| "inner"));
            assert_eq!(inner.unwrap().downcast_ref::<&str>(), Some(&"inner"));
        });
        assert_eq!(outer.unwrap().downcast_ref::<u32>(), Some(&42));
    }

    #[test]
    fn captures_are_released_after_a_panicking_constructor() {
        let _ = std::panic::catch_unwind(|| capture(|| panic!("construction failed")));
        let (_, state) = capture(|| ());
        assert!(state.is_none());
        register(|| -> u32 { panic!("no active capture must not construct state") });
    }
}

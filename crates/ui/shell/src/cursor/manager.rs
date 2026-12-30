// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Native cursor application and reusable custom cursor resources.

use std::collections::{HashMap, HashSet};

use winit::event_loop::ActiveEventLoop;
use winit::window::{BadImage, CursorIcon, CustomCursor, Window, WindowId};

use super::{Cursor, EditCursor};

#[derive(Default)]
pub struct CursorManager {
    applied: HashMap<WindowId, Cursor>,
    captured: HashSet<WindowId>,
    custom: HashMap<u64, CustomCursor>,
    tools: HashMap<EditCursor, CustomCursor>,
}

impl CursorManager {
    /// Register an editing cursor once for all windows.
    pub fn register_tool(
        &mut self,
        event_loop: &ActiveEventLoop,
        tool: EditCursor,
        rgba: Vec<u8>,
        size: (u16, u16),
        hotspot: (u16, u16),
    ) -> Result<(), BadImage> {
        let source = CustomCursor::from_rgba(rgba, size.0, size.1, hotspot.0, hotspot.1)?;
        self.tools
            .insert(tool, event_loop.create_custom_cursor(source));
        self.applied
            .retain(|_, cursor| *cursor != Cursor::Tool(tool));
        Ok(())
    }

    pub fn has_tool(&self, tool: EditCursor) -> bool {
        self.tools.contains_key(&tool)
    }

    /// Create a native resource once. Replacing an ID refreshes it on the next request.
    pub fn register(
        &mut self,
        event_loop: &ActiveEventLoop,
        id: u64,
        rgba: Vec<u8>,
        width: u16,
        height: u16,
        hotspot: (u16, u16),
    ) -> Result<(), BadImage> {
        let source = CustomCursor::from_rgba(rgba, width, height, hotspot.0, hotspot.1)?;
        self.custom
            .insert(id, event_loop.create_custom_cursor(source));
        self.applied
            .retain(|_, cursor| *cursor != Cursor::Custom(id));
        Ok(())
    }

    /// Apply only when the requested shape changes on this surface.
    pub fn apply(&mut self, window: &Window, cursor: Cursor) {
        if self.captured.contains(&window.id()) {
            // Remember the requested shape while a value drag hides the pointer.
            self.applied.insert(window.id(), cursor);
            return;
        }
        let previous = self.applied.get(&window.id()).copied();
        if previous == Some(cursor) {
            return;
        }
        self.applied.insert(window.id(), cursor);
        if cursor == Cursor::Hidden {
            window.set_cursor_visible(false);
            return;
        }
        if previous == Some(Cursor::Hidden) {
            window.set_cursor_visible(true);
        }
        if let Cursor::Custom(id) = cursor
            && let Some(custom) = self.custom.get(&id)
        {
            window.set_cursor(custom.clone());
            return;
        }
        if let Cursor::Tool(tool) = cursor
            && let Some(custom) = self.tools.get(&tool)
        {
            window.set_cursor(custom.clone());
            return;
        }
        window.set_cursor(icon(cursor));
    }

    /// Hide the pointer during a captured drag and restore the latest requested shape on release.
    pub fn set_captured(&mut self, window: &Window, captured: bool) {
        let id = window.id();
        if captured {
            if self.captured.insert(id) {
                window.set_cursor_visible(false);
            }
        } else if self.captured.remove(&id) {
            let cursor = self.applied.remove(&id).unwrap_or_default();
            if cursor != Cursor::Hidden {
                window.set_cursor_visible(true);
            }
            self.apply(window, cursor);
        }
    }

    /// Release the cached state for a destroyed window.
    pub fn forget(&mut self, window: WindowId) {
        self.applied.remove(&window);
        self.captured.remove(&window);
    }
}

fn icon(cursor: Cursor) -> CursorIcon {
    match cursor {
        Cursor::Default | Cursor::Hidden | Cursor::Custom(_) => CursorIcon::Default,
        Cursor::Pointer => CursorIcon::Pointer,
        Cursor::Text => CursorIcon::Text,
        Cursor::Crosshair => CursorIcon::Crosshair,
        Cursor::Cell => CursorIcon::Cell,
        Cursor::ZoomIn => CursorIcon::ZoomIn,
        Cursor::NoDrop => CursorIcon::NoDrop,
        Cursor::Move => CursorIcon::Move,
        Cursor::Grab => CursorIcon::Grab,
        Cursor::Grabbing => CursorIcon::Grabbing,
        Cursor::ResizeHorizontal => CursorIcon::EwResize,
        Cursor::ResizeVertical => CursorIcon::NsResize,
        Cursor::ResizeDiagonalNE => CursorIcon::NeswResize,
        Cursor::ResizeDiagonalNW => CursorIcon::NwseResize,
        Cursor::NotAllowed => CursorIcon::NotAllowed,
        Cursor::Wait => CursorIcon::Wait,
        Cursor::Tool(tool) => match tool {
            EditCursor::Draw | EditCursor::Slice | EditCursor::Select => CursorIcon::Crosshair,
            EditCursor::Paint => CursorIcon::Cell,
            EditCursor::Delete | EditCursor::Mute => CursorIcon::NoDrop,
            EditCursor::Slip => CursorIcon::Grab,
            EditCursor::Zoom => CursorIcon::ZoomIn,
            EditCursor::Playback => CursorIcon::Crosshair,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_shapes_match_semantics() {
        assert_eq!(icon(Cursor::ResizeDiagonalNE), CursorIcon::NeswResize);
        assert_eq!(icon(Cursor::ResizeDiagonalNW), CursorIcon::NwseResize);
        assert_eq!(icon(Cursor::Grabbing), CursorIcon::Grabbing);
        assert_eq!(icon(Cursor::NotAllowed), CursorIcon::NotAllowed);
        assert_eq!(icon(Cursor::Custom(12)), CursorIcon::Default);
        assert_eq!(icon(Cursor::Default), CursorIcon::Default);
        assert_eq!(icon(Cursor::Pointer), CursorIcon::Pointer);
        assert_eq!(
            icon(Cursor::Tool(EditCursor::Playback)),
            CursorIcon::Crosshair
        );
    }
}

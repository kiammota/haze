//! Native cursor application and reusable custom cursor resources.

use std::collections::HashMap;

use winit::event_loop::ActiveEventLoop;
use winit::window::{BadImage, CursorIcon, CustomCursor, Window, WindowId};

use super::Cursor;

#[derive(Default)]
pub struct CursorManager {
    applied: HashMap<WindowId, Cursor>,
    custom: HashMap<u64, CustomCursor>,
}

impl CursorManager {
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
        self.custom.insert(id, event_loop.create_custom_cursor(source));
        self.applied.retain(|_, cursor| *cursor != Cursor::Custom(id));
        Ok(())
    }

    /// Apply only when the requested shape changes on this surface.
    pub fn apply(&mut self, window: &Window, cursor: Cursor) {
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
        if let Cursor::Custom(id) = cursor {
            if let Some(custom) = self.custom.get(&id) {
                window.set_cursor(custom.clone());
                return;
            }
        }
        window.set_cursor(icon(cursor));
    }

    /// Release the cached state for a destroyed window.
    pub fn forget(&mut self, window: WindowId) {
        self.applied.remove(&window);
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
    }
}

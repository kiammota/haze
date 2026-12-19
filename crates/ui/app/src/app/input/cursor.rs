//! Translate the current hit and interaction into a semantic cursor.

use crate::app::*;

fn edge_cursor(edges: u8) -> Cursor {
    let horizontal = edges & (EDGE_L | EDGE_R) != 0;
    let vertical = edges & (EDGE_T | EDGE_B) != 0;
    match (horizontal, vertical) {
        (true, true) if edges == EDGE_L | EDGE_T || edges == EDGE_R | EDGE_B => Cursor::ResizeDiagonalNW,
        (true, true) => Cursor::ResizeDiagonalNE,
        (true, false) => Cursor::ResizeHorizontal,
        (false, true) => Cursor::ResizeVertical,
        (false, false) => Cursor::Default,
    }
}

fn drag_cursor(drag: &Drag) -> Option<Cursor> {
    use crate::playlist::PlDrag;
    Some(match drag {
        Drag::Window { .. } | Drag::NoteMove { .. } | Drag::Pl(PlDrag::Move { .. } | PlDrag::Slip { .. }) => {
            Cursor::Grabbing
        }
        Drag::WinResize { edges, .. } => edge_cursor(*edges),
        Drag::RackResize { edges, .. } => match *edges {
            views::rack::EDGE_RIGHT => Cursor::ResizeHorizontal,
            views::rack::EDGE_BOTTOM => Cursor::ResizeVertical,
            _ => Cursor::ResizeDiagonalNW,
        },
        Drag::NoteResize { .. } | Drag::Pl(PlDrag::ResizeL { .. } | PlDrag::ResizeR { .. } | PlDrag::Fade { .. }) => {
            Cursor::ResizeHorizontal
        }
        Drag::Fader { .. }
        | Drag::Knob { .. }
        | Drag::Tempo { .. }
        | Drag::Pl(PlDrag::Gain { .. } | PlDrag::FadeTension { .. } | PlDrag::Crossfade { .. }) => {
            Cursor::ResizeVertical
        }
        Drag::PianoSplit { .. } => Cursor::ResizeVertical,
        Drag::BrowserSplit { .. } => Cursor::ResizeHorizontal,
        Drag::Browser { .. } => Cursor::Grabbing,
        Drag::BarEdge { .. } => Cursor::ResizeHorizontal,
        Drag::PianoRowZoom { .. } => Cursor::ResizeVertical,
        Drag::Scroll { axes, .. } if axes.len() == 1 => {
            if axes[0].1 {
                Cursor::ResizeVertical
            } else {
                Cursor::ResizeHorizontal
            }
        }
        Drag::Scroll { .. } => Cursor::Grabbing,
        Drag::NotePaint { .. }
        | Drag::NoteErase
        | Drag::NoteMute { .. }
        | Drag::Marquee { .. }
        | Drag::Slice
        | Drag::ZoomBox { .. }
        | Drag::Pl(PlDrag::Paint { .. } | PlDrag::Marquee { .. } | PlDrag::Slice { .. } | PlDrag::ZoomBox { .. }) => {
            Cursor::Crosshair
        }
        Drag::BrowserSearchSelect { .. } => Cursor::Text,
        _ => return None,
    })
}

impl App {
    /// Resolve the cursor from the active drag before consulting the current hit.
    pub fn cursor(&self) -> Cursor {
        if let Some(c) = self.drag.as_ref().and_then(drag_cursor) {
            return c;
        }
        if self.drag.is_none() {
            if let Some(Action::WinResize(_, edges)) = self.hover {
                return edge_cursor(edges);
            }
            match self.hover {
                Some(Action::PianoSplitter) => return Cursor::ResizeVertical,
                Some(Action::BrowserSplitter) => return Cursor::ResizeHorizontal,
                Some(Action::RackResize(edges)) => {
                    return match edges {
                        views::rack::EDGE_RIGHT => Cursor::ResizeHorizontal,
                        views::rack::EDGE_BOTTOM => Cursor::ResizeVertical,
                        _ => Cursor::ResizeDiagonalNW,
                    };
                }
                _ => {}
            }
            if self.resize_cursor {
                return Cursor::ResizeHorizontal;
            }
        }
        match &self.hover {
            Some(
                Action::BrowserSearch
                | Action::TypeIn(crate::typein::TiAct::Field)
                | Action::Dlg(crate::dialog::DHit::PathField | crate::dialog::DHit::NameField)
                | Action::Dlg(crate::dialog::DHit::Form(crate::project_forms::FHit::Field(_))),
            ) => Cursor::Text,
            Some(Action::Knob(_) | Action::Fader(_) | Action::Tempo) => Cursor::ResizeVertical,
            Some(Action::WinDrag(_)) => Cursor::Move,
            Some(Action::PianoNote(_)) if matches!(self.state.piano.tool, Tool::Draw | Tool::Select) => Cursor::Move,
            Some(Action::PianoGrid | Action::PianoNote(_)) => Cursor::Crosshair,
            Some(Action::PlaylistArea) => {
                use crate::playlist::PlTool;
                if let Some(handle) = self.state.playlist.hover_handle {
                    return match handle {
                        crate::playlist::Handle::FadeIn | crate::playlist::Handle::FadeOut => Cursor::ResizeHorizontal,
                        _ => Cursor::ResizeVertical,
                    };
                }
                if self.state.playlist.cursor_clip.is_some()
                    && matches!(self.state.playlist.tool, PlTool::Draw | PlTool::Select)
                {
                    return Cursor::Move;
                }
                match self.state.playlist.tool {
                    PlTool::Slip => Cursor::Grab,
                    _ => Cursor::Crosshair,
                }
            }
            Some(Action::Swallow | Action::MixerArea | Action::RackArea | Action::BrowserList | Action::PlPickList)
            | None => Cursor::Default,
            Some(Action::Placeholder(_)) => Cursor::NotAllowed,
            Some(_) => Cursor::Pointer,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_edges_have_correct_diagonal() {
        assert_eq!(edge_cursor(EDGE_L | EDGE_T), Cursor::ResizeDiagonalNW);
        assert_eq!(edge_cursor(EDGE_R | EDGE_T), Cursor::ResizeDiagonalNE);
        assert_eq!(edge_cursor(EDGE_R), Cursor::ResizeHorizontal);
        assert_eq!(edge_cursor(EDGE_B), Cursor::ResizeVertical);
    }

    #[test]
    fn drag_keeps_cursor_without_a_hover() {
        let drag = Drag::WinResize { win: Win::Playlist, edges: EDGE_L | EDGE_T, m0: (0.0, 0.0), r0: Rect::default() };
        assert_eq!(drag_cursor(&drag), Some(Cursor::ResizeDiagonalNW));
    }
}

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

fn playlist_tool_cursor(tool: crate::playlist::PlTool, over_clip: bool) -> Cursor {
    use crate::playlist::PlTool;
    match tool {
        PlTool::Draw | PlTool::Paint if over_clip => Cursor::Move,
        PlTool::Draw | PlTool::Slice | PlTool::Select => Cursor::Crosshair,
        PlTool::Paint => Cursor::Cell,
        PlTool::Delete => Cursor::NoDrop,
        PlTool::Mute => Cursor::NotAllowed,
        PlTool::Slip => Cursor::Grab,
        PlTool::Zoom => Cursor::ZoomIn,
        PlTool::Playback => Cursor::Pointer,
    }
}

fn piano_tool_cursor(tool: Tool, over_note: bool) -> Cursor {
    match tool {
        Tool::Draw | Tool::Paint | Tool::Select if over_note => Cursor::Move,
        Tool::Draw | Tool::Slice | Tool::Select => Cursor::Crosshair,
        Tool::Paint => Cursor::Cell,
        Tool::Delete => Cursor::NoDrop,
        Tool::Mute => Cursor::NotAllowed,
        Tool::Zoom => Cursor::ZoomIn,
        Tool::Playback => Cursor::Pointer,
    }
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
            Some(Action::PianoNote(_)) => piano_tool_cursor(self.state.piano.tool, true),
            Some(Action::PianoGrid) => piano_tool_cursor(self.state.piano.tool, false),
            Some(Action::PlaylistArea) => {
                if let Some(handle) = self.state.playlist.hover_handle {
                    return match handle {
                        crate::playlist::Handle::FadeIn | crate::playlist::Handle::FadeOut => Cursor::ResizeHorizontal,
                        _ => Cursor::ResizeVertical,
                    };
                }
                playlist_tool_cursor(self.state.playlist.tool, self.state.playlist.cursor_clip.is_some())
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

    fn hit(rect: Rect, action: Action) -> Hit {
        Hit { rect, action, hint: Cow::Borrowed(""), win: None, menu: 0, reveal: None }
    }

    #[test]
    fn playlist_edges_resize_and_tools_follow_the_hit() {
        use crate::playlist::PlTool;
        use model::{Clip, ClipSource};
        let mut app = App::new(None);
        app.state.session.project = crate::locked::Locked::new(crate::projects::test_project());
        let clip = Clip::new(384, 1536, 0, ClipSource::Pattern(1));
        crate::playlist::arr_mut(&mut app.state.session).clips = vec![clip];
        let grid = Rect::new(100.0, 100.0, 800.0, 400.0);
        app.pl_grid = Some(grid);
        app.hits = vec![hit(grid, Action::PlaylistArea)];
        let r = crate::playlist::PGeom::new(&app.state, grid).clip_rect(&clip);
        app.state.playlist.tool = PlTool::Draw;
        for x in [r.x + 1.0, r.right() - 1.0] {
            app.mouse_move(x, r.cy());
            assert_eq!(app.cursor(), Cursor::ResizeHorizontal);
        }
        app.mouse_move(r.cx(), r.cy());
        assert_eq!(app.cursor(), Cursor::Move);
        for (tool, expected) in [
            (PlTool::Select, Cursor::Crosshair),
            (PlTool::Slice, Cursor::Crosshair),
            (PlTool::Delete, Cursor::NoDrop),
            (PlTool::Mute, Cursor::NotAllowed),
            (PlTool::Slip, Cursor::Grab),
            (PlTool::Zoom, Cursor::ZoomIn),
            (PlTool::Playback, Cursor::Pointer),
        ] {
            app.state.playlist.tool = tool;
            assert_eq!(app.cursor(), expected, "{tool:?}");
        }
    }

    #[test]
    fn piano_note_end_resizes_only_for_editing_tools() {
        let mut app = App::new(None);
        let note = Rect::new(200.0, 100.0, 100.0, 20.0);
        app.hits = vec![hit(note, Action::PianoNote(0))];
        app.state.piano.tool = Tool::Draw;
        app.mouse_move(note.right() - 1.0, note.cy());
        assert_eq!(app.cursor(), Cursor::ResizeHorizontal);
        app.mouse_move(note.cx(), note.cy());
        assert_eq!(app.cursor(), Cursor::Move);
        app.state.piano.tool = Tool::Zoom;
        app.mouse_move(note.right() - 1.0, note.cy());
        assert_eq!(app.cursor(), Cursor::ZoomIn);
    }
}

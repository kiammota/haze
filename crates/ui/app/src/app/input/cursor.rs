// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Translate the current hit and interaction into a semantic cursor.

use crate::app::*;
use shell::cursor::EditCursor;

fn edge_cursor(edges: u8) -> Cursor {
    let horizontal = edges & (EDGE_L | EDGE_R) != 0;
    let vertical = edges & (EDGE_T | EDGE_B) != 0;
    match (horizontal, vertical) {
        (true, true) if edges == EDGE_L | EDGE_T || edges == EDGE_R | EDGE_B => {
            Cursor::ResizeDiagonalNW
        }
        (true, true) => Cursor::ResizeDiagonalNE,
        (true, false) => Cursor::ResizeHorizontal,
        (false, true) => Cursor::ResizeVertical,
        (false, false) => Cursor::Default,
    }
}

fn drag_cursor(drag: &Drag) -> Option<Cursor> {
    use crate::playlist::PlDrag;
    Some(match drag {
        Drag::Panel { .. }
        | Drag::Window { .. }
        | Drag::Dialog { .. }
        | Drag::Settings { .. }
        | Drag::Bar(_)
        | Drag::SlotCopy { .. }
        | Drag::NoteMove { .. }
        | Drag::RackChannel { started: true, .. }
        | Drag::EqGraph { .. }
        | Drag::Pl(PlDrag::Move { .. } | PlDrag::Slip { .. } | PlDrag::Point { .. }) => {
            Cursor::Grabbing
        }
        Drag::WinResize { edges, .. } | Drag::SettingsResize { edges, .. } => edge_cursor(*edges),
        Drag::NoteResize { .. }
        | Drag::BarEdge { .. }
        | Drag::SongPos { .. }
        | Drag::Ppi { .. }
        | Drag::PrefSlider { .. }
        | Drag::WaveStop { .. }
        | Drag::MotionSlider { .. }
        | Drag::RackDots { .. }
        | Drag::Pl(
            PlDrag::ResizeL { .. } | PlDrag::ResizeR { .. } | PlDrag::Fade { .. } | PlDrag::SongPos,
        ) => Cursor::ResizeHorizontal,
        Drag::Fader { .. }
        | Drag::Knob { .. }
        | Drag::Tempo { .. }
        | Drag::BarZoom { .. }
        | Drag::DialogBar { .. }
        | Drag::RackMixer { .. }
        | Drag::SamplerPitch { .. }
        | Drag::RackLen { .. }
        | Drag::RackLoopLen { .. }
        | Drag::Velocity { .. }
        | Drag::PickHue(_)
        | Drag::ColorHue(_)
        | Drag::MidiBox { .. }
        | Drag::LinkBox { .. }
        | Drag::PatternBox { .. }
        | Drag::ThemeKnob { .. }
        | Drag::MonParam(_)
        | Drag::CableParam(_)
        | Drag::Pl(
            PlDrag::Gain { .. }
            | PlDrag::FadeTension { .. }
            | PlDrag::Crossfade { .. }
            | PlDrag::Tension { .. },
        ) => Cursor::ResizeVertical,
        Drag::PianoSplit { .. } => Cursor::ResizeVertical,
        Drag::BrowserSplit { .. } => Cursor::ResizeHorizontal,
        Drag::BrowserFloatResize { edges, .. } => edge_cursor(*edges),
        Drag::DockDivider { axis, .. } => match axis {
            crate::dock::Axis::Horizontal => Cursor::ResizeHorizontal,
            crate::dock::Axis::Vertical => Cursor::ResizeVertical,
        },
        Drag::Transfer { .. } => Cursor::Grabbing,
        Drag::PianoRowZoom { .. } | Drag::PlaylistRowZoom { .. } | Drag::PlTrackResize { .. } => {
            Cursor::ResizeVertical
        }
        Drag::Scroll { axes, .. } if axes.len() == 1 => {
            if axes[0].1 {
                Cursor::ResizeVertical
            } else {
                Cursor::ResizeHorizontal
            }
        }
        Drag::Scroll { .. } => Cursor::Grabbing,
        Drag::NotePaint { .. } | Drag::Pl(PlDrag::Paint { .. }) => Cursor::Tool(EditCursor::Paint),
        Drag::NoteErase | Drag::Pl(PlDrag::Erase { .. }) => Cursor::Tool(EditCursor::Delete),
        Drag::NoteMute { .. } | Drag::Pl(PlDrag::Mute { .. }) => Cursor::Tool(EditCursor::Mute),
        Drag::Marquee { .. }
        | Drag::TimeSel { .. }
        | Drag::RackSel { .. }
        | Drag::Pl(PlDrag::Marquee { .. } | PlDrag::TimeSel { .. }) => {
            Cursor::Tool(EditCursor::Select)
        }
        Drag::Slice { .. } | Drag::Pl(PlDrag::Slice { .. }) => Cursor::Tool(EditCursor::Slice),
        Drag::ZoomBox { .. } | Drag::Pl(PlDrag::ZoomBox { .. }) => Cursor::Tool(EditCursor::Zoom),
        Drag::Scrub { .. } | Drag::Pl(PlDrag::Playback) => Cursor::Tool(EditCursor::Playback),
        Drag::PickSv(_) | Drag::ColorSv(_) | Drag::RackGraph => Cursor::Crosshair,
        Drag::SearchSelect { .. } => Cursor::Text,
        _ => return None,
    })
}

fn playlist_tool_cursor(tool: crate::playlist::PlTool, over_clip: bool) -> Cursor {
    use crate::playlist::PlTool;
    match tool {
        PlTool::Draw | PlTool::Paint if over_clip => Cursor::Move,
        PlTool::Draw => Cursor::Tool(EditCursor::Draw),
        PlTool::Paint => Cursor::Tool(EditCursor::Paint),
        PlTool::Delete => Cursor::Tool(EditCursor::Delete),
        PlTool::Mute => Cursor::Tool(EditCursor::Mute),
        PlTool::Slip => Cursor::Tool(EditCursor::Slip),
        PlTool::Slice => Cursor::Tool(EditCursor::Slice),
        PlTool::Select => Cursor::Tool(EditCursor::Select),
        PlTool::Zoom => Cursor::Tool(EditCursor::Zoom),
        PlTool::Playback => Cursor::Tool(EditCursor::Playback),
    }
}

fn piano_tool_cursor(tool: Tool, over_note: bool) -> Cursor {
    match tool {
        Tool::Draw | Tool::Paint | Tool::Select if over_note => Cursor::Move,
        Tool::Draw => Cursor::Tool(EditCursor::Draw),
        Tool::Paint => Cursor::Tool(EditCursor::Paint),
        Tool::Delete => Cursor::Tool(EditCursor::Delete),
        Tool::Mute => Cursor::Tool(EditCursor::Mute),
        Tool::Slice => Cursor::Tool(EditCursor::Slice),
        Tool::Select => Cursor::Tool(EditCursor::Select),
        Tool::Zoom => Cursor::Tool(EditCursor::Zoom),
        Tool::Playback => Cursor::Tool(EditCursor::Playback),
    }
}

impl App {
    /// Resolve the cursor from the active drag before consulting the current hit.
    pub fn cursor(&self) -> Cursor {
        if let Some(drag) = &self.drag {
            // An active drag must never inherit a stale cursor from its original hit.
            return drag_cursor(drag).unwrap_or_default();
        }
        if let Some(
            Action::WinResize(_, edges) | Action::Settings(views::settings::SAct::Resize(edges)),
        ) = self.hover
        {
            return edge_cursor(edges);
        }
        match self.hover {
            Some(
                Action::PianoSplitter
                | Action::PianoZoomFit
                | Action::PlaylistZoomFit
                | Action::PlTrackResize(_),
            ) => {
                return Cursor::ResizeVertical;
            }
            Some(Action::BrowserSplitter) => return Cursor::ResizeHorizontal,
            Some(Action::BrowserFloatResize(edges)) => return edge_cursor(edges),
            Some(Action::DockDivider(ref path)) => {
                if let Some(divider) = self
                    .state
                    .dock
                    .geometry(&self.state)
                    .dividers
                    .iter()
                    .find(|divider| &divider.path == path)
                {
                    return match divider.axis {
                        crate::dock::Axis::Horizontal => Cursor::ResizeHorizontal,
                        crate::dock::Axis::Vertical => Cursor::ResizeVertical,
                    };
                }
            }
            _ => {}
        }
        if self.resize_cursor {
            return Cursor::ResizeHorizontal;
        }
        match &self.hover {
            Some(
                Action::BrowserSearch
                | Action::MixerSearch
                | Action::Settings(views::settings::SAct::Find)
                | Action::Settings(views::settings::SAct::Plug(views::settings::Plug::Find))
                | Action::TypeIn(crate::typein::TiAct::Field)
                | Action::Dlg(crate::dialog::DHit::PathField | crate::dialog::DHit::NameField)
                | Action::Dlg(crate::dialog::DHit::Form(crate::project_forms::FHit::Field(_))),
            ) => Cursor::Text,
            Some(
                Action::Knob(_)
                | Action::Fader(_)
                | Action::Tempo
                | Action::SamplerRoute(_)
                | Action::SamplerPitch(_),
            ) => Cursor::ResizeVertical,
            Some(Action::SongPos) => Cursor::ResizeHorizontal,
            Some(
                Action::PianoVelocity
                | Action::RackGraphArea
                | Action::Mix(crate::mixer::MHit::EqGraph),
            ) => Cursor::Crosshair,
            Some(Action::WinDrag(_)) => Cursor::Move,
            Some(Action::PianoNote(_)) => piano_tool_cursor(self.state.piano.tool, true),
            Some(Action::PianoGrid) => piano_tool_cursor(self.state.piano.tool, false),
            Some(Action::PlaylistArea) => {
                if let Some(handle) = self.state.playlist.hover_handle {
                    return match handle {
                        crate::playlist::Handle::FadeIn | crate::playlist::Handle::FadeOut => {
                            Cursor::ResizeHorizontal
                        }
                        _ => Cursor::ResizeVertical,
                    };
                }
                playlist_tool_cursor(
                    self.state.playlist.tool,
                    self.state.playlist.cursor_clip.is_some(),
                )
            }
            Some(
                Action::Swallow | Action::MixerArea | Action::BrowserList | Action::PlPickList,
            )
            | None => Cursor::Default,
            Some(Action::Placeholder(_)) => Cursor::NotAllowed,
            // Buttons, menus, tabs and ordinary controls keep the arrow. A hand
            // must be requested explicitly for an interaction that benefits from it.
            Some(_) => Cursor::Default,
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
        let drag = Drag::WinResize {
            win: Win::Playlist,
            edges: EDGE_L | EDGE_T,
            m0: (0.0, 0.0),
            r0: Rect::default(),
        };
        assert_eq!(drag_cursor(&drag), Some(Cursor::ResizeDiagonalNW));
    }

    fn hit(rect: Rect, action: Action) -> Hit {
        Hit {
            rect,
            action,
            hint: Cow::Borrowed(""),
            win: None,
            menu: 0,
            reveal: None,
        }
    }

    #[test]
    fn ordinary_controls_keep_the_arrow_and_drag_keeps_its_cursor() {
        let mut app = App::new(None);
        let controls = [
            Action::Play,
            Action::Stop,
            Action::Menu(0),
            Action::MenuItem(0, 0),
            Action::BrowserTab(0),
            Action::ToggleWin(Win::Playlist),
        ];
        app.hits = controls
            .into_iter()
            .enumerate()
            .map(|(i, action)| hit(Rect::new(i as f32 * 30.0, 10.0, 25.0, 20.0), action))
            .chain([hit(
                Rect::new(190.0, 10.0, 40.0, 20.0),
                Action::BrowserSearch,
            )])
            .collect();
        for i in 0..6 {
            app.mouse_move(i as f32 * 30.0 + 10.0, 20.0);
            assert_eq!(app.cursor(), Cursor::Default);
        }
        app.mouse_move(200.0, 20.0);
        assert_eq!(app.cursor(), Cursor::Text);
        app.drag = Some(Drag::SearchSelect {
            field: crate::line_edit::SearchField::Browser,
            anchor: 0,
        });
        app.hover = None;
        assert_eq!(
            app.cursor(),
            Cursor::Text,
            "selection keeps its cursor outside the field"
        );
        app.drag = None;
        app.mouse_move(250.0, 50.0);
        assert_eq!(
            app.cursor(),
            Cursor::Default,
            "leaving the field restores the arrow"
        );

        app.drag = Some(Drag::Tempo {
            y0: 20.0,
            t0: 120.0,
            step: 1.0,
        });
        assert_eq!(app.cursor(), Cursor::ResizeVertical);
        app.drag = None;
        assert_eq!(app.cursor(), Cursor::Default);

        for (action, expected) in [
            (Action::Fader(0), Cursor::ResizeVertical),
            (Action::SongPos, Cursor::ResizeHorizontal),
            (Action::PianoVelocity, Cursor::Crosshair),
        ] {
            app.hits = vec![hit(Rect::new(10.0, 10.0, 30.0, 20.0), action)];
            app.mouse_move(20.0, 20.0);
            assert_eq!(app.cursor(), expected);
        }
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
            (PlTool::Select, Cursor::Tool(EditCursor::Select)),
            (PlTool::Slice, Cursor::Tool(EditCursor::Slice)),
            (PlTool::Delete, Cursor::Tool(EditCursor::Delete)),
            (PlTool::Mute, Cursor::Tool(EditCursor::Mute)),
            (PlTool::Slip, Cursor::Tool(EditCursor::Slip)),
            (PlTool::Zoom, Cursor::Tool(EditCursor::Zoom)),
            (PlTool::Playback, Cursor::Tool(EditCursor::Playback)),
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
        assert_eq!(app.cursor(), Cursor::Tool(EditCursor::Zoom));
    }
}

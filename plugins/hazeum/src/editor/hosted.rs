// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Adapter from the host's editor protocol to the same view used in native plugin windows.

use plugkit::inline::{Button, Editor, Gesture, Input, Output};

use super::{View, CONTROLS, MATRIX_CONTROLS, SIZE};

const IMPORT_FILE: u32 = 1;

/// The CLAP/VST parameter identifier used by nih-plug.
fn param_hash(id: &str) -> u32 {
    id.bytes().fold(0u32, |hash, byte| hash.wrapping_mul(31).wrapping_add(u32::from(byte))) & 0x7fff_ffff
}

fn edit(id: &str, value: f32) -> Vec<Output> {
    vec![
        Output::Gesture { id: id.into(), phase: Gesture::Begin },
        Output::Param { id: id.into(), value },
        Output::Gesture { id: id.into(), phase: Gesture::End },
        Output::Repaint,
    ]
}

impl Editor for View {
    fn size(&self) -> (u32, u32) {
        SIZE
    }

    fn paint(&mut self, canvas: &mut ui::Canvas, palette: &theme::Palette) {
        View::paint(self, canvas, palette);
    }

    fn input(&mut self, event: Input) -> Vec<Output> {
        match event {
            Input::Down { x, y, button: Button::Right, .. } => {
                if let Some((i, _)) =
                    self.active_controls().iter().enumerate().find(|(i, _)| self.control_rect(*i).contains(x, y))
                {
                    return vec![Output::TypeIn { id: self.active_controls()[i].0.into(), x, y }];
                }
                Vec::new()
            }
            Input::Down { x, y, button: Button::Left, mods, double } => {
                self.down(x, y, false, double, mods.shift);
                if self.take_open_request() {
                    return vec![Output::OpenFile {
                        id: IMPORT_FILE,
                        extensions: ["wav", "aif", "aiff", "flac", "ogg", "mp3"].map(str::to_string).into(),
                    }];
                }
                if let Some(drag) = self.drag {
                    vec![Output::Gesture { id: drag.id.into(), phase: Gesture::Begin }, Output::Repaint]
                } else if let Some((id, value)) = self.last_edit {
                    edit(id, value)
                } else {
                    vec![Output::Repaint]
                }
            }
            Input::Move { x, y, mods, .. } if self.drag.is_some() || self.stroke.is_some() => {
                self.move_to(x, y, mods.shift);
                match self.last_edit {
                    Some((id, value)) => vec![Output::Param { id: id.into(), value }, Output::Repaint],
                    None => vec![Output::Repaint],
                }
            }
            Input::Cancel => {
                self.stroke = None;
                let id = self.drag.map(|drag| drag.id);
                self.up();
                id.map_or_else(Vec::new, |id| {
                    vec![Output::Gesture { id: id.into(), phase: Gesture::End }, Output::Repaint]
                })
            }
            Input::Up(_) => {
                let id = self.drag.map(|drag| drag.id);
                self.up();
                let mut out = id.map_or_else(Vec::new, |id| {
                    vec![Output::Gesture { id: id.into(), phase: Gesture::End }, Output::Repaint]
                });
                if self.take_table_change() {
                    out.extend([Output::Edited, Output::Repaint]);
                }
                out
            }
            Input::Wheel { x, y, delta, mods } => {
                self.wheel(x, y, delta, mods.shift);
                self.last_edit.map_or_else(Vec::new, |(id, value)| edit(id, value))
            }
            Input::File { id: IMPORT_FILE, path } => {
                self.open_path(path);
                vec![Output::Repaint]
            }
            Input::Tick => {
                self.poll_import();
                let mut out = Vec::new();
                if self.take_table_change() {
                    out.extend([Output::Edited, Output::Repaint]);
                }
                out
            }
            Input::Text { id, value } => {
                let Some(&(id, _)) = CONTROLS.iter().chain(&MATRIX_CONTROLS).find(|(name, _)| param_hash(name) == id)
                else {
                    return Vec::new();
                };
                let Some(value) = self.vals.parse(id, &value) else { return Vec::new() };
                self.set(id, value, true);
                edit(id, value)
            }
            _ => Vec::new(),
        }
    }

    fn capturing(&self) -> bool {
        self.drag.is_some() || self.stroke.is_some()
    }

    fn revision(&self) -> u64 {
        self.vals.signature()
            ^ self.state.params.table.revision().rotate_left(17)
            ^ (u64::from(self.import.as_ref().is_some_and(|j| j.done.load(std::sync::atomic::Ordering::Acquire))) << 63)
            ^ u64::from(self.three_d)
            ^ (u64::from(self.matrix_page) << 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HazeumState;
    use std::sync::Arc;
    use plugkit::inline::Mods;

    #[test]
    fn hosted_gesture_updates_audio_and_ends_on_cancel() {
        let state = HazeumState { params: Arc::default() };
        let mut view = View::new(state.clone(), None);
        let r = View::control(11);
        let down = Editor::input(
            &mut view,
            Input::Down { x: r.cx(), y: r.cy(), button: Button::Left, mods: Mods::default(), double: false },
        );
        assert!(matches!(&down[0], Output::Gesture { id, phase: Gesture::Begin } if id == "level"));
        assert!(view.capturing());
        let moved = Editor::input(
            &mut view,
            Input::Move { x: r.cx(), y: r.cy() - 22.0, dx: 0.0, dy: -22.0, mods: Mods::default() },
        );
        assert!(matches!(&moved[0], Output::Param { id, .. } if id == "level"));
        assert!((state.params.settings().level - 0.3).abs() < 1e-5);
        let end = Editor::input(&mut view, Input::Cancel);
        assert!(matches!(&end[0], Output::Gesture { id, phase: Gesture::End } if id == "level"));
        assert!(!view.capturing());
    }
}

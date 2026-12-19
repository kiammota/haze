// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Adapter from the host's editor protocol to the same view used in native plugin windows.

use plugkit::inline::{Button, Editor, Gesture, Input, Output};

use super::{View, CONTROLS, EFFECT_CONTROLS, MATRIX_CONTROLS, SIZE};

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
                if Self::quality_button().contains(x, y) {
                    return vec![Output::TypeIn { id: "oversampling".into(), x, y }];
                }
                if let Some((i, _)) =
                    self.active_controls().iter().enumerate().find(|(i, _)| self.control_rect(*i).contains(x, y))
                {
                    return vec![Output::TypeIn { id: self.active_controls()[i].0.into(), x, y }];
                }
                Vec::new()
            }
            Input::Down { x, y, button: Button::Left, mods, double } => {
                self.down(x, y, false, double, mods.shift);
                if let Some(edits) = self.take_preset_edits() {
                    let mut out = Vec::new();
                    for (id, value) in edits {
                        out.push(Output::Gesture { id: id.clone(), phase: Gesture::Begin });
                        out.push(Output::Param { id: id.clone(), value });
                        out.push(Output::Gesture { id, phase: Gesture::End });
                    }
                    self.take_table_change();
                    out.extend([Output::Edited, Output::Repaint]);
                    return out;
                }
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
            Input::Move { x, y, mods, .. }
                if self.drag.is_some() || self.stroke.is_some() || self.route_drag.is_some() =>
            {
                self.move_to(x, y, mods.shift);
                match self.last_edit {
                    Some((id, value)) => vec![Output::Param { id: id.into(), value }, Output::Repaint],
                    None => vec![Output::Repaint],
                }
            }
            Input::Cancel => {
                self.stroke = None;
                self.cancel_route();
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
                if let Some(edits) = self.take_route_edits() {
                    for (id, value) in edits {
                        out.extend(edit(id, value));
                    }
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
                let Some(id) = std::iter::once("oversampling")
                    .chain(CONTROLS.iter().chain(&MATRIX_CONTROLS).chain(&EFFECT_CONTROLS).map(|(name, _)| *name))
                    .find(|name| param_hash(name) == id)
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
        self.drag.is_some() || self.stroke.is_some() || self.route_drag.is_some()
    }

    fn animating(&self) -> bool {
        let audible = self.state.scope.audible();
        self.scope_page
            && (audible != self.last_scope_audible || (audible && self.scope_revision() != self.last_scope_revision))
    }

    fn revision(&self) -> u64 {
        self.vals.signature()
            ^ self.state.params.table.revision().rotate_left(17)
            ^ (u64::from(self.import.as_ref().is_some_and(|j| j.done.load(std::sync::atomic::Ordering::Acquire))) << 63)
            ^ u64::from(self.three_d)
            ^ (u64::from(self.matrix_page) << 1)
            ^ (u64::from(self.effects_page) << 2)
            ^ self.scope_revision()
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
        let state = HazeumState::new(Arc::default());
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

    #[test]
    fn effects_page_edits_the_audio_settings() {
        let state = HazeumState::new(Arc::default());
        let mut view = View::new(state.clone(), None);
        let page = View::effects_button();
        Editor::input(
            &mut view,
            Input::Down { x: page.cx(), y: page.cy(), button: Button::Left, mods: Mods::default(), double: false },
        );
        assert!(view.effects_page);
        let delay_mix = View::effects_control(3);
        let out = Editor::input(
            &mut view,
            Input::Wheel { x: delay_mix.cx(), y: delay_mix.cy(), delta: 1.0, mods: Mods::default() },
        );
        assert!(out.iter().any(|o| matches!(o, Output::Param { id, .. } if id == "fx_delay-mix")));
        assert!(state.params.effects().delay_mix > 0.0);
        let matrix = View::matrix_button();
        Editor::input(
            &mut view,
            Input::Down { x: matrix.cx(), y: matrix.cy(), button: Button::Left, mods: Mods::default(), double: false },
        );
        assert!(view.matrix_page && !view.effects_page);
    }

    #[test]
    fn factory_presets_restore_the_table_and_send_host_gestures() {
        use crate::synth::{Note, Synth};
        let state = HazeumState::new(Arc::default());
        let mut view = View::new(state.clone(), None);
        assert_eq!(view.preset_index(), Some(0));
        state.params.table.edit_frame(0, &[0.0; 1024]).unwrap();
        assert_eq!(view.preset_index(), None);
        let bar = View::preset_bar();
        let next = || Input::Down {
            x: bar.right() - 10.0,
            y: bar.cy(),
            button: Button::Left,
            mods: Mods::default(),
            double: false,
        };
        let init = Editor::input(&mut view, next());
        assert!(init.iter().any(|o| matches!(o, Output::Edited)));
        assert_eq!(view.preset_index(), Some(0));
        assert!(state.params.table.snapshot().frame(0).unwrap().iter().any(|v| v.abs() > 0.5));
        let bass = Editor::input(&mut view, next());
        assert_eq!(view.preset_index(), Some(1));
        assert!(bass.iter().any(|o| matches!(o, Output::Gesture { id, phase: Gesture::Begin } if id == "cutoff")));
        assert!(bass.iter().any(|o| matches!(o, Output::Gesture { id, phase: Gesture::End } if id == "cutoff")));
        assert!((state.params.settings().cutoff - 620.0).abs() < 0.1);
        let mut synth = Synth::default();
        let settings = state.params.settings();
        synth.note_on(Note { channel: 0, key: 48, id: None }, 1.0, settings, |_| {});
        let (mut l, mut r) = ([0.0; 4096], [0.0; 4096]);
        synth.render(&state.params.table.snapshot(), settings, 48000.0, &mut l, &mut r, |_| {});
        assert!(l.iter().any(|x| x.abs() > 0.01));
        view.vals.edit("cutoff", 0.1);
        assert_eq!(view.preset_index(), None);
    }

    #[test]
    fn dragging_a_source_creates_a_hosted_route_and_cancel_does_not() {
        use crate::matrix::{Source, Target};
        let state = HazeumState::new(Arc::default());
        let mut view = View::new(state.clone(), None);
        let source = View::source_button(0);
        let target = View::control(11);
        let down = || Input::Down {
            x: source.cx(),
            y: source.cy(),
            button: Button::Left,
            mods: Mods::default(),
            double: false,
        };
        let moved = || Input::Move { x: target.cx(), y: target.cy(), dx: 0.0, dy: 0.0, mods: Mods::default() };
        Editor::input(&mut view, down());
        assert!(view.capturing());
        Editor::input(&mut view, moved());
        Editor::input(&mut view, Input::Cancel);
        assert_eq!(state.params.settings().matrix.routes[0].source, Source::Off);
        Editor::input(&mut view, down());
        Editor::input(&mut view, moved());
        let out = Editor::input(&mut view, Input::Up(Button::Left));
        assert_eq!(out.iter().filter(|o| matches!(o, Output::Param { .. })).count(), 3);
        let route = state.params.settings().matrix.routes[0];
        assert_eq!((route.source, route.target, route.amount), (Source::Lfo1, Target::Level, 0.5));
        Editor::input(&mut view, down());
        Editor::input(&mut view, moved());
        let out = Editor::input(&mut view, Input::Up(Button::Left));
        assert!(!out.iter().any(|o| matches!(o, Output::Param { .. })));
        assert_eq!(state.params.settings().matrix.routes[1].source, Source::Off);
    }
}

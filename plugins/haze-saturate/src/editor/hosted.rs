// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use plugkit::inline::{Button, Editor, Gesture, Input, Output};

use super::{CONTROLS, POINTS, SIZE, View};

fn hash(id: &str) -> u32 {
    id.bytes()
        .fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)))
        & 0x7fff_ffff
}

fn edit(id: &str, value: f32) -> Vec<Output> {
    vec![
        Output::Gesture {
            id: id.into(),
            phase: Gesture::Begin,
        },
        Output::Param {
            id: id.into(),
            value,
        },
        Output::Gesture {
            id: id.into(),
            phase: Gesture::End,
        },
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
            Input::Down {
                x,
                y,
                button: Button::Right,
                ..
            } => {
                if let Some((i, _)) = CONTROLS
                    .iter()
                    .enumerate()
                    .find(|(i, _)| Self::control(*i).contains(x, y))
                {
                    vec![Output::TypeIn {
                        id: CONTROLS[i].0.into(),
                        x,
                        y,
                    }]
                } else {
                    Vec::new()
                }
            }
            Input::Down {
                x,
                y,
                button: Button::Left,
                mods,
                double,
            } => {
                self.down(x, y, false, double, mods.shift);
                if let Some(id) = self.drag_id() {
                    vec![
                        Output::Gesture {
                            id: id.into(),
                            phase: Gesture::Begin,
                        },
                        Output::Repaint,
                    ]
                } else if let Some((id, value)) = self.last_edit {
                    edit(id, value)
                } else {
                    vec![Output::Repaint]
                }
            }
            Input::Move { x, y, mods, .. } if self.drag.is_some() => {
                self.move_to(x, y, mods.shift);
                self.last_edit.map_or_else(Vec::new, |(id, value)| {
                    vec![
                        Output::Param {
                            id: id.into(),
                            value,
                        },
                        Output::Repaint,
                    ]
                })
            }
            Input::Up(_) | Input::Cancel => {
                let id = self.drag_id();
                self.up();
                id.map_or_else(Vec::new, |id| {
                    vec![
                        Output::Gesture {
                            id: id.into(),
                            phase: Gesture::End,
                        },
                        Output::Repaint,
                    ]
                })
            }
            Input::Wheel { x, y, delta, mods } => {
                self.wheel(x, y, delta, mods.shift);
                self.last_edit
                    .map_or_else(Vec::new, |(id, value)| edit(id, value))
            }
            Input::Text { id, value } => {
                let Some(name) = CONTROLS
                    .iter()
                    .map(|c| c.0)
                    .chain(POINTS)
                    .find(|name| hash(name) == id)
                else {
                    return Vec::new();
                };
                let Some(value) = self.vals.parse(name, &value) else {
                    return Vec::new();
                };
                self.set(name, value, true);
                edit(name, value)
            }
            _ => Vec::new(),
        }
    }
    fn capturing(&self) -> bool {
        self.drag.is_some()
    }
    fn revision(&self) -> u64 {
        self.vals.signature()
            ^ (self
                .state
                .scope
                .position
                .load(std::sync::atomic::Ordering::Acquire)
                / 512)
                .rotate_left(17)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SaturationState;
    use std::sync::Arc;
    use plugkit::inline::Mods;

    #[test]
    fn curve_drag_updates_the_audio_parameters_and_host_gesture() {
        let state = SaturationState {
            params: Arc::default(),
            scope: Arc::default(),
        };
        let mut view = View::new(state.clone(), None);
        assert!(state.scope.active());
        for _ in 0..5 {
            let r = View::control(0);
            Editor::input(
                &mut view,
                Input::Down {
                    x: r.cx(),
                    y: r.cy(),
                    button: Button::Left,
                    mods: Mods::default(),
                    double: false,
                },
            );
        }
        assert_eq!(state.params.settings().mode, crate::dsp::Mode::Curve);
        let (x, y) = View::point(6, 0.5);
        let down = Editor::input(
            &mut view,
            Input::Down {
                x,
                y,
                button: Button::Left,
                mods: Mods::default(),
                double: false,
            },
        );
        assert!(
            matches!(&down[0], Output::Gesture { id, phase: Gesture::Begin } if id == "point-6")
        );
        Editor::input(
            &mut view,
            Input::Move {
                x,
                y: View::graph().cy(),
                dx: 0.0,
                dy: 0.0,
                mods: Mods::default(),
            },
        );
        assert!(state.params.settings().curve[6].abs() < 1e-6);
        let end = Editor::input(&mut view, Input::Up(Button::Left));
        assert!(matches!(&end[0], Output::Gesture { id, phase: Gesture::End } if id == "point-6"));
        let mut canvas = ui::Canvas::new(SIZE.0, SIZE.1, 1.0).unwrap();
        view.paint(&mut canvas, &theme::current());
        drop(view);
        assert!(!state.scope.active());
    }
}

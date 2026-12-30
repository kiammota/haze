// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use plugkit::inline::{Button, Editor, Gesture, Input, MenuItem, Output};

use super::{SIZE, View};

fn edit(id: String, value: f32) -> [Output; 3] {
    [
        Output::Gesture {
            id: id.clone(),
            phase: Gesture::Begin,
        },
        Output::Param {
            id: id.clone(),
            value,
        },
        Output::Gesture {
            id,
            phase: Gesture::End,
        },
    ]
}

fn hash(id: &str) -> u32 {
    id.bytes()
        .fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)))
        & 0x7fff_ffff
}

impl View {
    fn menu(&self, field: usize, x: f32, y: f32) -> Option<Output> {
        let labels = self.menu_labels(field)?;
        let current = self.vals.plain(&self.id(field)) as usize;
        let items = labels
            .iter()
            .enumerate()
            .map(|(i, name)| MenuItem {
                label: (*name).into(),
                id: 1000 + field as u32 * 100 + i as u32,
                enabled: true,
                checked: i == current,
                children: Vec::new(),
            })
            .collect();
        Some(Output::Menu { x, y, items })
    }

    fn edits(&self) -> Vec<Output> {
        self.last_edits
            .iter()
            .flat_map(|(id, value)| edit(id.clone(), *value))
            .collect()
    }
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
                if let Some(i) =
                    (0..self.control_count()).find(|&i| Self::control(i).contains(x, y))
                {
                    if let Some(menu) = self.menu(i, x, y) {
                        return vec![menu];
                    }
                    if matches!(
                        self.native_action(x, y),
                        Some(super::NativeAction::TypeIn(_))
                    ) {
                        return vec![Output::TypeIn {
                            id: self.id(i),
                            x,
                            y,
                        }];
                    }
                }
                if let Some(i) = self.hit(x, y) {
                    self.select(i, false);
                    return vec![Output::Repaint];
                }
                Vec::new()
            }
            Input::Down {
                x,
                y,
                button: Button::Left,
                mods,
                double,
            } => {
                self.down(x, y, false, double, mods.shift);
                let mut out = self.edits();
                out.extend(self.drag_ids.iter().map(|id| Output::Gesture {
                    id: id.clone(),
                    phase: Gesture::Begin,
                }));
                out.push(Output::Repaint);
                out
            }
            Input::Move { x, y, mods, .. } => {
                self.move_to(x, y, mods.shift);
                let mut out: Vec<_> = self
                    .last_edits
                    .iter()
                    .map(|(id, value)| Output::Param {
                        id: id.clone(),
                        value: *value,
                    })
                    .collect();
                out.push(Output::Repaint);
                out
            }
            Input::Up(_) | Input::Cancel => {
                let mut out: Vec<_> = self
                    .drag_ids
                    .iter()
                    .map(|id| Output::Gesture {
                        id: id.clone(),
                        phase: Gesture::End,
                    })
                    .collect();
                self.up();
                out.push(Output::Repaint);
                out
            }
            Input::Wheel { x, y, delta, mods } => {
                self.wheel(x, y, delta, mods.shift);
                let mut out = self.edits();
                out.push(Output::Repaint);
                out
            }
            Input::MenuPick(id) => {
                self.picked(id);
                let mut out = self.edits();
                out.push(Output::Repaint);
                out
            }
            Input::Text { id, value } => {
                let name = self.vals.ptrs.keys().find(|name| hash(name) == id).cloned();
                let Some(name) = name else {
                    return Vec::new();
                };
                let Some(norm) = self.vals.parse(&name, &value) else {
                    return Vec::new();
                };
                edit(name, norm)
                    .into_iter()
                    .chain([Output::Repaint])
                    .collect()
            }
            Input::Tick => vec![Output::Repaint],
            _ => Vec::new(),
        }
    }
    fn capturing(&self) -> bool {
        self.drag.is_some()
    }
    fn revision(&self) -> u64 {
        self.stamp(&theme::current())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HazeQ2, Q2State};

    #[test]
    fn graph_edits_reach_the_audio_and_host_gestures() {
        let mut plugin = HazeQ2::default();
        let state = Q2State {
            params: plugin.params.clone(),
            scope: plugin.scope.clone(),
        };
        let mut view = View::new(state.clone(), None);
        let g = View::graph();
        let down = view.input(Input::Down {
            x: g.cx(),
            y: g.cy() - 20.0,
            button: Button::Left,
            mods: Default::default(),
            double: false,
        });
        assert!(state.params.band(0).enabled);
        assert!(down.iter().any(|o| matches!(
            o,
            Output::Gesture {
                phase: Gesture::Begin,
                ..
            }
        )));
        view.input(Input::Move {
            x: g.cx() + 40.0,
            y: g.cy() - 40.0,
            dx: 40.0,
            dy: -20.0,
            mods: Default::default(),
        });
        assert!(state.params.band(0).gain_db > 7.0);
        let up = view.input(Input::Up(Button::Left));
        assert!(up.iter().any(|o| matches!(
            o,
            Output::Gesture {
                phase: Gesture::End,
                ..
            }
        )));
        assert!(!view.capturing());
        plugin.apply();
        plugin.eq.snap();
        let band = state.params.band(0);
        let (mut dry, mut wet) = (0.0_f64, 0.0_f64);
        for i in 0..48_000 {
            let x =
                (std::f64::consts::TAU * band.frequency * i as f64 / 48_000.0).sin() as f32 * 0.1;
            let y = plugin.frame([x, x], None, false)[0];
            if i >= 24_000 {
                dry += f64::from(x).powi(2);
                wet += f64::from(y).powi(2);
            }
        }
        let db = 10.0 * (wet / dry).log10();
        assert!((db - band.gain_db).abs() < 0.1, "{db} vs {}", band.gain_db);
        let mut canvas = ui::Canvas::new(SIZE.0, SIZE.1, 1.0).unwrap();
        view.paint(&mut canvas, &theme::current());
    }

    #[test]
    fn menu_updates_selected_band_shape() {
        let plugin = HazeQ2::default();
        let state = Q2State {
            params: plugin.params.clone(),
            scope: plugin.scope.clone(),
        };
        let mut view = View::new(state.clone(), None);
        view.select(2, false);
        let r = View::control(3);
        let out = view.input(Input::Down {
            x: r.cx(),
            y: r.cy(),
            button: Button::Right,
            mods: Default::default(),
            double: false,
        });
        assert!(matches!(&out[0], Output::Menu { .. }));
        view.input(Input::MenuPick(1301));
        assert_eq!(state.params.band(2).shape, dsp::parametric::Shape::LowShelf);
    }

    #[test]
    fn dynamic_controls_edit_selected_bands_and_render_activity() {
        let plugin = HazeQ2::default();
        let state = Q2State {
            params: plugin.params.clone(),
            scope: plugin.scope.clone(),
        };
        let mut view = View::new(state.clone(), None);
        view.select(0, false);
        view.select(1, true);
        view.input(Input::Down {
            x: 650.0,
            y: 30.0,
            button: Button::Left,
            mods: Default::default(),
            double: false,
        });
        let enabled = View::control(0);
        view.input(Input::Down {
            x: enabled.cx(),
            y: enabled.cy(),
            button: Button::Left,
            mods: Default::default(),
            double: false,
        });
        assert!(state.params.dynamics(0).enabled && state.params.dynamics(1).enabled);
        let threshold = View::control(1);
        let Some(super::super::NativeAction::TypeIn(id)) =
            view.native_action(threshold.cx(), threshold.cy())
        else {
            panic!()
        };
        view.typed(&id, "-32");
        assert!((state.params.dynamics(1).threshold_db + 32.0).abs() < 0.1);
        let sidechain = View::control(6);
        view.input(Input::Down {
            x: sidechain.cx(),
            y: sidechain.cy(),
            button: Button::Left,
            mods: Default::default(),
            double: false,
        });
        assert!(state.params.dynamic_sidechain());
        state.scope.set_activity(0, -7.0);
        let mut canvas = ui::Canvas::new(SIZE.0, SIZE.1, 1.0).unwrap();
        view.paint(&mut canvas, &theme::current());
    }

    #[test]
    fn linear_phase_button_is_automatable() {
        let plugin = HazeQ2::default();
        let state = Q2State {
            params: plugin.params.clone(),
            scope: plugin.scope.clone(),
        };
        let mut view = View::new(state.clone(), None);
        let out = view.input(Input::Down {
            x: 335.0,
            y: 30.0,
            button: Button::Left,
            mods: Default::default(),
            double: false,
        });
        assert!(state.params.linear_phase());
        assert!(
            out.iter()
                .any(|o| matches!(o, Output::Param { id, .. } if id == "linear-phase"))
        );
        let mut canvas = ui::Canvas::new(SIZE.0, SIZE.1, 1.0).unwrap();
        view.paint(&mut canvas, &theme::current());
    }

    #[test]
    fn native_menu_and_type_in_use_the_same_parameter_path() {
        let plugin = HazeQ2::default();
        let state = Q2State {
            params: plugin.params.clone(),
            scope: plugin.scope.clone(),
        };
        let mut view = View::new(state.clone(), None);
        view.select(1, false);
        let r = View::control(3);
        assert!(matches!(
            view.native_action(r.cx(), r.cy()),
            Some(super::super::NativeAction::Menu(3))
        ));
        let choice = view.menu_def(3).find("High shelf").unwrap();
        view.picked(choice);
        assert_eq!(
            state.params.band(1).shape,
            dsp::parametric::Shape::HighShelf
        );
        let r = View::control(0);
        let Some(super::super::NativeAction::TypeIn(id)) = view.native_action(r.cx(), r.cy())
        else {
            panic!()
        };
        view.typed(&id, "1500");
        assert!((state.params.band(1).frequency - 1500.0).abs() < 0.1);
        let palette = theme::current();
        let stamp = view.stamp(&palette);
        state
            .scope
            .rate
            .store(96_000.0_f32.to_bits(), std::sync::atomic::Ordering::Relaxed);
        assert_ne!(stamp, view.stamp(&palette));
    }

    #[test]
    fn selected_bands_move_together() {
        let plugin = HazeQ2::default();
        let state = Q2State {
            params: plugin.params.clone(),
            scope: plugin.scope.clone(),
        };
        let mut view = View::new(state.clone(), None);
        let g = View::graph();
        for x in [g.x + g.w * 0.25, g.x + g.w * 0.75] {
            view.input(Input::Down {
                x,
                y: g.cy(),
                button: Button::Left,
                mods: Default::default(),
                double: false,
            });
            view.input(Input::Up(Button::Left));
        }
        let (x, y) = view.node(0);
        view.input(Input::Down {
            x,
            y,
            button: Button::Left,
            mods: plugkit::inline::Mods {
                shift: true,
                ..Default::default()
            },
            double: false,
        });
        assert_eq!(view.selected.count_ones(), 2);
        view.input(Input::Move {
            x: x + 20.0,
            y: y - 20.0,
            dx: 20.0,
            dy: -20.0,
            mods: Default::default(),
        });
        let a = state.params.band(0);
        let b = state.params.band(1);
        assert!((a.gain_db - b.gain_db).abs() < 0.01 && a.gain_db > 3.0);
        view.input(Input::Cancel);
        assert!(!view.capturing());
    }

    #[test]
    fn spectral_controls_update_processing_parameters() {
        let plugin = HazeQ2::default();
        let state = Q2State {
            params: plugin.params.clone(),
            scope: plugin.scope.clone(),
        };
        let mut view = View::new(state.clone(), None);
        view.input(Input::Down {
            x: 550.0,
            y: 30.0,
            button: Button::Left,
            mods: Default::default(),
            double: false,
        });
        assert!(view.spectral_panel);
        let r = View::control(0);
        view.input(Input::Down {
            x: r.cx(),
            y: r.cy(),
            button: Button::Left,
            mods: Default::default(),
            double: false,
        });
        assert!(state.params.spectral_settings().0.enabled);
        let r = View::control(1);
        let menu = view.input(Input::Down {
            x: r.cx(),
            y: r.cy(),
            button: Button::Right,
            mods: Default::default(),
            double: false,
        });
        assert!(matches!(&menu[0], Output::Menu { .. }));
        view.input(Input::MenuPick(1101));
        assert_eq!(
            state.params.spectral_settings().0.mode,
            dsp::spectral::Mode::Upward
        );
    }
}

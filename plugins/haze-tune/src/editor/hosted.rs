// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The HazeTune editor composed by the host.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use plugkit::inline::{self as api, Button, Gesture, Input, Output};

use super::{Drag, Scope, SIZE, TuneParams, View};

struct Hosted {
    view: View,
    gestures: BTreeSet<String>,
}

impl api::Editor for Hosted {
    fn size(&self) -> (u32, u32) {
        SIZE
    }

    fn paint(&mut self, canvas: &mut ui::Canvas, palette: &theme::Palette) {
        self.view.paint(canvas, palette);
    }

    fn capturing(&self) -> bool {
        self.view.drag.is_some()
    }

    fn animating(&self) -> bool {
        self.view.animating
    }

    fn revision(&self) -> u64 {
        u64::from(self.view.scope.revision.load(Ordering::Relaxed))
            ^ self
                .view
                .scope
                .levels
                .load(Ordering::Relaxed)
                .rotate_left(17)
            ^ self.view.vals.signature().rotate_left(33)
    }

    fn input(&mut self, event: Input) -> Vec<Output> {
        let before: Vec<_> = self
            .view
            .fields
            .iter()
            .map(|id| (id.clone(), self.view.vals.norm(id)))
            .collect();
        let mut out = Vec::new();
        match event {
            Input::Down {
                x,
                y,
                button,
                mods,
                double,
            } => {
                if button == Button::Right
                    && let Some(index) = self.view.command(x, y)
                {
                    return vec![Output::Automate(index)];
                }
                self.view
                    .down(x, y, button == Button::Right, double, mods.shift);
            }
            Input::Move { x, y, mods, .. } => self.view.move_to(x, y, mods.shift),
            Input::Up(_) | Input::Cancel => self.view.up(),
            Input::Wheel { x, y, delta, mods } => self.view.wheel(x, y, delta, mods.shift),
            _ => return out,
        }
        let active = match self.view.drag {
            Some(Drag::Knob(id, _)) => Some(id),
            _ => None,
        };
        for (id, old) in before {
            let value = self.view.vals.norm(&id);
            if (value - old).abs() <= 1e-6 {
                continue;
            }
            if active == Some(id.as_str()) && self.gestures.insert(id.clone()) {
                out.push(Output::Gesture {
                    id: id.clone(),
                    phase: Gesture::Begin,
                });
            }
            out.push(Output::Param { id, value });
        }
        if active.is_none() {
            out.extend(
                std::mem::take(&mut self.gestures)
                    .into_iter()
                    .map(|id| Output::Gesture {
                        id,
                        phase: Gesture::End,
                    }),
            );
        }
        if self.view.take_graph_change() {
            out.push(Output::Edited);
        }
        out.push(Output::Repaint);
        out
    }
}

pub(crate) fn factory(params: Arc<TuneParams>, scope: Arc<Scope>) -> api::EditorFactory {
    api::EditorFactory(Arc::new(move || {
        Box::new(Hosted {
            view: View::new(params.clone(), scope.clone(), None),
            gestures: BTreeSet::new(),
        })
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosted_controls_send_gestures_and_graph_edits() {
        let (plugin, captured) = plugkit::inline::capture(crate::HazeTune::default);
        let factory = captured.unwrap().downcast::<api::EditorFactory>().unwrap();
        let mut editor = (factory.0)();
        let mut canvas = ui::Canvas::new(SIZE.0, SIZE.1, 1.0).unwrap();
        editor.paint(&mut canvas, &theme::current());
        let knob = View::knob(0);
        editor.input(Input::Down {
            x: knob.cx(),
            y: knob.cy(),
            button: Button::Left,
            mods: api::Mods::default(),
            double: false,
        });
        let out = editor.input(Input::Move {
            x: knob.cx(),
            y: knob.cy() - 30.0,
            dx: 0.0,
            dy: -30.0,
            mods: api::Mods::default(),
        });
        assert!(out.iter().any(|o| matches!(
            o,
            Output::Gesture {
                phase: Gesture::Begin,
                ..
            }
        )));
        assert!(out.iter().any(|o| matches!(o, Output::Param { .. })));
        let out = editor.input(Input::Cancel);
        assert!(out.iter().any(|o| matches!(
            o,
            Output::Gesture {
                phase: Gesture::End,
                ..
            }
        )));
        editor.input(Input::Down {
            x: 718.0,
            y: 26.0,
            button: Button::Left,
            mods: api::Mods::default(),
            double: false,
        });
        editor.input(Input::Down {
            x: super::super::GRAPH.x + 100.0,
            y: super::super::GRAPH.y + 70.0,
            button: Button::Left,
            mods: api::Mods::default(),
            double: false,
        });
        let out = editor.input(Input::Up(Button::Left));
        assert!(out.iter().any(|o| matches!(o, Output::Edited)));
        assert!(plugin.params.graph.pitch(20).is_some());
    }
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! A host-owned parameter editor for plugins without an embeddable editor.

use std::collections::HashMap;
use std::sync::Arc;

use host::ParamInfo;
use session::plugins::inline_editor::{Button, Editor, EditorFactory, Gesture, Input, Output};
use ui::{Canvas, Font, Rect};

const WIDTH: u32 = 560;
const HEIGHT: u32 = 420;
const TOP: f32 = 66.0;
const ROW: f32 = 29.0;
const VISIBLE: usize = 11;
const BAR_X: f32 = 238.0;
const BAR_W: f32 = 231.0;

struct Parameter {
    info: ParamInfo,
    value: f64,
}

struct Generic {
    parameters: Vec<Parameter>,
    reason: [String; 2],
    indices: HashMap<u32, usize>,
    first: usize,
    drag: Option<usize>,
    revision: u64,
}

/// The host can always expose the parameters a plugin reports, even when its GUI is unavailable.
pub(crate) fn factory(params: Vec<ParamInfo>, reason: String) -> EditorFactory {
    EditorFactory(Arc::new(move || {
        Box::new(Generic::new(params.clone(), &reason))
    }))
}

impl Generic {
    fn new(params: Vec<ParamInfo>, reason: &str) -> Self {
        let parameters: Vec<_> = params
            .into_iter()
            .filter(|p| !p.hidden)
            .map(|info| Parameter {
                value: info.default.clamp(0.0, 1.0),
                info,
            })
            .collect();
        let indices = parameters
            .iter()
            .enumerate()
            .map(|(i, p)| (p.info.id, i))
            .collect();
        let reason = Self::reason_lines(reason);
        Self {
            parameters,
            reason,
            indices,
            first: 0,
            drag: None,
            revision: 0,
        }
    }

    fn reason_lines(reason: &str) -> [String; 2] {
        let mut lines = [String::new(), String::new()];
        let mut line = 0;
        for word in reason.split_whitespace() {
            if line == 0 && lines[0].chars().count() + word.chars().count() + 1 > 72 {
                line = 1;
            }
            if !lines[line].is_empty() {
                lines[line].push(' ');
            }
            lines[line].push_str(word);
        }
        lines
    }

    fn row(&self, y: f32) -> Option<usize> {
        if y < TOP || y >= TOP + ROW * VISIBLE as f32 {
            return None;
        }
        let i = self.first + ((y - TOP) / ROW) as usize;
        (i < self.parameters.len()).then_some(i)
    }

    fn id(&self, i: usize) -> String {
        format!("#{}", self.parameters[i].info.id)
    }

    fn change(&mut self, i: usize, value: f64) -> Option<Output> {
        let p = &mut self.parameters[i];
        if p.info.read_only || !value.is_finite() {
            return None;
        }
        let mut value = value.clamp(0.0, 1.0);
        if p.info.steps > 0 {
            let steps = f64::from(p.info.steps);
            value = (value * steps).round() / steps;
        }
        if (p.value - value).abs() < 1e-9 {
            return None;
        }
        p.value = value;
        self.revision = self.revision.wrapping_add(1);
        Some(Output::Param {
            id: self.id(i),
            value: value as f32,
        })
    }

    fn change_at_x(&mut self, i: usize, x: f32) -> Option<Output> {
        self.change(i, f64::from((x - BAR_X) / BAR_W))
    }

    fn gesture(&self, i: usize, phase: Gesture) -> Output {
        Output::Gesture {
            id: self.id(i),
            phase,
        }
    }

    fn value_text(p: &Parameter) -> String {
        let plain = p.info.min + p.value * (p.info.max - p.info.min);
        if p.info.min == 0.0 && p.info.max == 1.0 && p.info.unit.is_empty() {
            format!("{:.1}%", p.value * 100.0)
        } else {
            format!("{plain:.3} {}", p.info.unit).trim_end().to_string()
        }
    }
}

impl Editor for Generic {
    fn size(&self) -> (u32, u32) {
        (WIDTH, HEIGHT)
    }

    fn paint(&mut self, canvas: &mut Canvas, palette: &theme::Palette) {
        canvas.text_mid(Font::new(16), 14.0, 19.0, palette.text, "Plugin parameters");
        for (i, line) in self.reason.iter().enumerate() {
            canvas.text_clip(
                Font::new(11),
                14.0,
                34.0 + i as f32 * 14.0,
                530.0,
                palette.text_dim,
                line,
            );
        }
        for (line, p) in self
            .parameters
            .iter()
            .skip(self.first)
            .take(VISIBLE)
            .enumerate()
        {
            let y = TOP + line as f32 * ROW;
            canvas.fill_rrect(
                Rect::new(8.0, y + 1.0, 540.0, ROW - 2.0),
                3.0,
                palette.s(0x24282b),
            );
            canvas.text_clip(
                Font::new(13),
                15.0,
                y + 5.0,
                BAR_X - 23.0,
                palette.text,
                &p.info.name,
            );
            let bar = Rect::new(BAR_X, y + 8.0, BAR_W, 13.0);
            canvas.fill_rrect(bar, 3.0, palette.s(0x17191b));
            let color = if p.info.read_only {
                palette.text_dim
            } else {
                palette.a(0x40baac)
            };
            canvas.fill_rrect(
                Rect::new(BAR_X, y + 8.0, BAR_W * p.value as f32, 13.0),
                3.0,
                color,
            );
            canvas.text_clip(
                Font::new(12),
                476.0,
                y + 5.0,
                69.0,
                palette.text,
                &Self::value_text(p),
            );
        }
        let total = self.parameters.len();
        let label = if total == 0 {
            "No public parameters".to_string()
        } else {
            format!(
                "{}–{} of {}   ·   Scroll to browse   ·   Double-click to edit",
                self.first + 1,
                (self.first + VISIBLE).min(total),
                total
            )
        };
        canvas.text(Font::new(12), 14.0, 395.0, palette.text_dim, &label);
    }

    fn input(&mut self, event: Input) -> Vec<Output> {
        let mut out = Vec::new();
        match event {
            Input::Down {
                x,
                y,
                button,
                double,
                ..
            } => {
                let Some(i) = self.row(y) else { return out };
                if self.parameters[i].info.read_only {
                    return out;
                }
                if double || button == Button::Right {
                    out.push(Output::TypeIn {
                        id: self.id(i),
                        x,
                        y,
                    });
                } else if button == Button::Left && (BAR_X..=BAR_X + BAR_W).contains(&x) {
                    self.drag = Some(i);
                    out.push(self.gesture(i, Gesture::Begin));
                    out.extend(self.change_at_x(i, x));
                }
            }
            Input::Move { x, .. } => {
                if let Some(i) = self.drag {
                    out.extend(self.change_at_x(i, x));
                }
            }
            Input::Up(_) | Input::Cancel => {
                if let Some(i) = self.drag.take() {
                    out.push(self.gesture(i, Gesture::End));
                }
            }
            Input::Wheel { delta, .. } if delta != 0.0 => {
                let next = if delta > 0.0 {
                    self.first.saturating_sub(1)
                } else {
                    (self.first + 1).min(self.parameters.len().saturating_sub(VISIBLE))
                };
                if next != self.first {
                    self.first = next;
                    self.revision = self.revision.wrapping_add(1);
                    out.push(Output::Repaint);
                }
            }
            _ => {}
        }
        out
    }

    fn capturing(&self) -> bool {
        self.drag.is_some()
    }

    fn revision(&self) -> u64 {
        self.revision
    }

    fn sync_parameter(&mut self, id: u32, value: f64) {
        if let Some(&i) = self.indices.get(&id)
            && value.is_finite()
            && self.drag != Some(i)
        {
            let value = value.clamp(0.0, 1.0);
            if self.parameters[i].value != value {
                self.parameters[i].value = value;
                self.revision = self.revision.wrapping_add(1);
            }
        }
    }

    fn wants_parameter_sync(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use session::plugins::inline_editor::Mods;

    fn parameter(id: u32) -> ParamInfo {
        ParamInfo {
            id,
            name: format!("Parameter {id}"),
            unit: String::new(),
            group: String::new(),
            min: 0.0,
            max: 1.0,
            default: 0.5,
            steps: 4,
            automatable: true,
            read_only: false,
            hidden: false,
            bypass: false,
            enumerated: false,
        }
    }

    #[test]
    fn drag_brackets_the_actual_parameter_and_respects_steps() {
        let mut editor = Generic::new(vec![parameter(91)], "No native editor");
        let down = editor.input(Input::Down {
            x: BAR_X + BAR_W * 0.9,
            y: TOP + 4.0,
            button: Button::Left,
            mods: Mods::default(),
            double: false,
        });
        assert_eq!(
            down[0],
            Output::Gesture {
                id: "#91".into(),
                phase: Gesture::Begin
            }
        );
        assert_eq!(
            down[1],
            Output::Param {
                id: "#91".into(),
                value: 1.0
            }
        );
        assert!(editor.capturing());
        assert_eq!(
            editor.input(Input::Cancel),
            vec![Output::Gesture {
                id: "#91".into(),
                phase: Gesture::End
            }]
        );
        assert!(!editor.capturing());
    }

    #[test]
    fn scrolling_and_external_values_do_not_edit_read_only_parameters() {
        let mut params: Vec<_> = (0..20).map(parameter).collect();
        params[1].read_only = true;
        params[2].hidden = true;
        let mut editor = Generic::new(params, "No native editor");
        assert_eq!(editor.parameters.len(), 19);
        editor.sync_parameter(1, 0.25);
        let click = editor.input(Input::Down {
            x: BAR_X + BAR_W,
            y: TOP + ROW + 2.0,
            button: Button::Left,
            mods: Mods::default(),
            double: false,
        });
        assert!(click.is_empty());
        assert_eq!(editor.parameters[1].value, 0.25);
        editor.input(Input::Wheel {
            x: 0.0,
            y: 0.0,
            delta: -1.0,
            mods: Mods::default(),
        });
        assert_eq!(editor.first, 1);
    }

    #[test]
    fn fallback_explains_the_isolated_editor_limitation() {
        let reason = "Native CLAP editor unavailable in isolation. Set HAZE_CLAP_IN_PROCESS=1 before launch.";
        let lines = Generic::reason_lines(reason);
        assert_eq!(lines.join(" "), reason);
        assert!(!lines[1].is_empty());
    }
}

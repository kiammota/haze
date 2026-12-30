// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Hosted editors whose controls are stored in plugin state instead of host parameters.

/// Adapt a state-based editor's native logic to the workspace editor interface.
#[macro_export]
#[allow(
    clippy::crate_in_macro_def,
    reason = "The macro intentionally resolves editor and view in the consuming plugin crate"
)]
macro_rules! linked_raw_editor {
    ($params:ty, $shared:ty, $field:ty, $size:expr, $paint:expr, $revision:expr, $animating:expr, $tick:expr, $extra_action:expr, $extra_input:expr) => {
        use std::collections::BTreeMap;
        use std::sync::Arc;
        use crate::editor as e;
        use $crate::inline as api;

        struct Adapter {
            logic: e::Logic,
            menu: Option<(e::MenuReq, Vec<e::Cmd>, f32, f32)>,
            fields: BTreeMap<String, $field>,
        }

        impl Adapter {
            fn action(&mut self, act: e::Act) -> api::Output {
                match act {
                    e::Act::Repaint => api::Output::Repaint,
                    e::Act::Lock => api::Output::Lock,
                    e::Act::TypeIn(field, x, y) => {
                        let id = format!("{field:?}");
                        self.fields.insert(id.clone(), field);
                        api::Output::TypeIn { id, x, y }
                    }
                    e::Act::Menu(req, x, y) => {
                        let def = self.logic.menu(&req);
                        let mut commands = Vec::new();
                        let items = $crate::inline::simple::menu_items(&def, &mut commands);
                        self.menu = Some((req, commands, x, y));
                        api::Output::Menu { x, y, items }
                    }
                    other => ($extra_action)(other).expect("unsupported hosted editor action"),
                }
            }
        }

        impl Drop for Adapter {
            fn drop(&mut self) {
                if self.logic.dragging() {
                    self.logic.up(e::Btn::Left);
                }
                self.logic
                    .shared
                    .editor_open
                    .store(false, std::sync::atomic::Ordering::Relaxed);
            }
        }

        impl api::Editor for Adapter {
            fn size(&self) -> (u32, u32) {
                $size
            }
            fn paint(&mut self, canvas: &mut ui::Canvas, palette: &theme::Palette) {
                ($paint)(&mut self.logic, canvas, palette);
            }
            fn capturing(&self) -> bool {
                self.logic.dragging()
            }
            fn revision(&self) -> u64 {
                ($revision)(&self.logic)
            }
            fn animating(&self) -> bool {
                ($animating)(&self.logic)
            }
            fn text(&self, id: &str) -> Option<String> {
                self.fields.get(id).map(|f| self.logic.value_text(*f))
            }
            fn input(&mut self, event: api::Input) -> Vec<api::Output> {
                let button = |b| match b {
                    api::Button::Left => e::Btn::Left,
                    api::Button::Right => e::Btn::Right,
                    api::Button::Middle => e::Btn::Middle,
                };
                let mods = |m: api::Mods| e::Mods {
                    ctrl: m.ctrl,
                    shift: m.shift,
                    alt: m.alt,
                };
                let acts = match event {
                    api::Input::Down {
                        x,
                        y,
                        button: b,
                        mods: m,
                        double,
                    } => self.logic.down(x, y, button(b), mods(m), double),
                    api::Input::Move {
                        x,
                        y,
                        dx,
                        dy,
                        mods: m,
                    } => {
                        let mut a = self.logic.moved(x, y, mods(m));
                        if self.logic.dragging() {
                            a.extend(self.logic.delta(dx, dy, mods(m)));
                        }
                        a
                    }
                    api::Input::Up(b) => self.logic.up(button(b)),
                    api::Input::Wheel {
                        x,
                        y,
                        delta,
                        mods: m,
                    } => self.logic.wheel(x, y, delta, mods(m)),
                    api::Input::Cancel => {
                        let mut a = if self.logic.dragging() {
                            self.logic.up(e::Btn::Left)
                        } else {
                            Vec::new()
                        };
                        a.extend(self.logic.leave());
                        a
                    }
                    api::Input::MenuPick(id) => {
                        let Some((req, cmds, x, y)) = self.menu.take() else {
                            return Vec::new();
                        };
                        let Some(cmd) = cmds.get(id as usize).cloned() else {
                            return Vec::new();
                        };
                        self.logic.pick(&req, cmd, x, y)
                    }
                    api::Input::TextNamed { id, value } => {
                        if let Some(field) = self.fields.get(&id) {
                            self.logic.typed(*field, &value);
                        }
                        Vec::new()
                    }
                    api::Input::Tick => {
                        ($tick)(&mut self.logic);
                        Vec::new()
                    }
                    other => ($extra_input)(&mut self.logic, other),
                };
                let mut out = Vec::new();
                if self.logic.take_edit() {
                    out.push(api::Output::Edited);
                }
                out.extend(acts.into_iter().map(|a| self.action(a)));
                out
            }
        }

        pub fn factory(params: Arc<$params>, shared: Arc<$shared>) -> api::EditorFactory {
            api::EditorFactory(Arc::new(move || {
                let mut logic = e::Logic::new(params.clone(), shared.clone());
                logic.hosted = true;
                logic
                    .shared
                    .editor_open
                    .store(true, std::sync::atomic::Ordering::Relaxed);
                Box::new(Adapter {
                    logic,
                    menu: None,
                    fields: BTreeMap::new(),
                })
            }))
        }
    };
}

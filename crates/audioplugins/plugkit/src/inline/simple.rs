// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Reuses the platform-independent logic and menus of Haze's linked plugin editors.

use std::collections::BTreeSet;

use super::{Editor, Gesture, Input, MenuItem, Output};
use crate::{MenuDef, vals::Vals};

pub enum Action<R> {
    Repaint,
    Lock,
    Menu(R, f32, f32),
    TypeIn(String, f32, f32),
    Automate(usize),
    OpenFile(u32, Vec<String>),
    Note(u8, u8, bool),
    Notes(Vec<hostlink::NoteOut>),
}

pub trait Logic {
    type Menu: Clone;
    type Command: Clone;

    fn size(&self) -> (u32, u32);
    fn vals(&self) -> &Vals;
    fn vals_mut(&mut self) -> &mut Vals;
    fn revision(&self) -> u64;
    fn paint(&mut self, canvas: &mut ui::Canvas, palette: &theme::Palette);
    fn dragging(&self) -> bool;
    fn input(&mut self, input: Input) -> Vec<Action<Self::Menu>>;
    fn menu(&self, request: &Self::Menu) -> MenuDef<Self::Command>;
    fn pick(
        &mut self,
        request: &Self::Menu,
        command: Self::Command,
        x: f32,
        y: f32,
    ) -> Vec<Action<Self::Menu>>;
    fn take_edit(&mut self) -> bool {
        false
    }
    fn text(&self, _id: &str) -> Option<String> {
        None
    }
}

type MenuState<L> = (<L as Logic>::Menu, Vec<<L as Logic>::Command>, f32, f32);

pub struct Simple<L: Logic> {
    logic: L,
    menu: Option<MenuState<L>>,
    gestures: BTreeSet<String>,
}

impl<L: Logic> Simple<L> {
    pub fn new(logic: L) -> Self {
        Self {
            logic,
            menu: None,
            gestures: BTreeSet::new(),
        }
    }

    fn values(&self) -> Vec<(String, f32)> {
        self.logic
            .vals()
            .ptrs
            .keys()
            .map(|id| (id.clone(), self.logic.vals().norm(id)))
            .collect()
    }

    fn actions(&mut self, acts: Vec<Action<L::Menu>>) -> Vec<Output> {
        acts.into_iter()
            .map(|act| match act {
                Action::Repaint => Output::Repaint,
                Action::Lock => Output::Lock,
                Action::TypeIn(id, x, y) => Output::TypeIn { id, x, y },
                Action::Automate(i) => Output::Automate(i),
                Action::OpenFile(id, extensions) => Output::OpenFile { id, extensions },
                Action::Note(key, velocity, on) => Output::Note { key, velocity, on },
                Action::Notes(notes) => Output::Notes(notes),
                Action::Menu(request, x, y) => {
                    let def = self.logic.menu(&request);
                    let mut commands = Vec::new();
                    let items = menu_items(&def, &mut commands);
                    self.menu = Some((request, commands, x, y));
                    Output::Menu { x, y, items }
                }
            })
            .collect()
    }

    fn change(&mut self, input: Input) -> Vec<Output> {
        let before = self.values();
        let acts = if let Input::MenuPick(id) = input {
            let Some((req, cmds, x, y)) = self.menu.take() else {
                return Vec::new();
            };
            let Some(cmd) = cmds.get(id as usize).cloned() else {
                return Vec::new();
            };
            self.logic.pick(&req, cmd, x, y)
        } else {
            self.logic.input(input)
        };
        let mut out = Vec::new();
        let dragging = self.logic.dragging();
        for (id, old) in before {
            let value = self.logic.vals().norm(&id);
            if (value - old).abs() <= 1e-6 {
                continue;
            }
            if dragging && self.gestures.insert(id.clone()) {
                out.push(Output::Gesture {
                    id: id.clone(),
                    phase: Gesture::Begin,
                });
            }
            out.push(Output::Param { id, value });
        }
        self.logic.vals_mut().clear_overlay();
        if !dragging {
            out.extend(
                std::mem::take(&mut self.gestures)
                    .into_iter()
                    .map(|id| Output::Gesture {
                        id,
                        phase: Gesture::End,
                    }),
            );
        }
        if self.logic.take_edit() {
            out.push(Output::Edited);
        }
        out.extend(self.actions(acts));
        out
    }
}

impl<L: Logic> Editor for Simple<L> {
    fn size(&self) -> (u32, u32) {
        self.logic.size()
    }
    fn paint(&mut self, canvas: &mut ui::Canvas, palette: &theme::Palette) {
        self.logic.paint(canvas, palette);
    }
    fn input(&mut self, input: Input) -> Vec<Output> {
        self.change(input)
    }
    fn capturing(&self) -> bool {
        self.logic.dragging()
    }
    fn revision(&self) -> u64 {
        self.logic.revision()
    }
    fn text(&self, id: &str) -> Option<String> {
        self.logic.text(id)
    }
}

#[doc(hidden)]
pub fn menu_items<C: Clone>(def: &MenuDef<C>, commands: &mut Vec<C>) -> Vec<MenuItem> {
    use ui::kit::menu::{Mark, MenuItem as Native};
    def.items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| match item {
            Native::Head(label) => Some(MenuItem {
                label: label.clone(),
                id: 0,
                enabled: false,
                checked: false,
                children: Vec::new(),
            }),
            Native::Sep | Native::Column => None,
            Native::Item {
                label,
                mark,
                enabled,
                ..
            } => {
                let id = commands.len() as u32;
                commands.push(def.cmds[i].clone());
                let children = def
                    .sub(i)
                    .map_or_else(Vec::new, |sub| menu_items(sub, commands));
                Some(MenuItem {
                    label: label.clone(),
                    id,
                    enabled: *enabled,
                    checked: matches!(mark, Mark::Check(true) | Mark::Radio(true)),
                    children,
                })
            }
        })
        .collect()
}

/// Implements the common adapter for editors with the `editor::Logic` interface.
/// The supplied callbacks retain each plugin's existing painting and revision logic.
#[macro_export]
#[allow(
    clippy::crate_in_macro_def,
    reason = "The macro intentionally resolves editor and view in the consuming plugin crate"
)]
macro_rules! linked_editor {
    ($params:ty, $shared:ty, $size:expr, $paint:expr, $revision:expr, $edited:expr) => {
        $crate::linked_editor!(@build $params, $shared,
            |_: &crate::editor::Logic| $size, $paint, $revision, $edited,
            |p, s| crate::editor::Logic::new(p, s, None));
    };
    (@build $params:ty, $shared:ty, $size:expr, $paint:expr, $revision:expr, $edited:expr, $create:expr) => {
        $crate::linked_editor!(@custom $params, $shared, $size, $paint, $revision, $edited, $create,
            |_: crate::editor::Act| None::<$crate::inline::simple::Action<crate::editor::MenuReq>>,
            |_: &mut crate::editor::Logic, _: $crate::inline::Input| Vec::new());
    };
    (@custom $params:ty, $shared:ty, $size:expr, $paint:expr, $revision:expr, $edited:expr, $create:expr,
        $extra_action:expr, $extra_input:expr) => {
        use crate::editor as e;
        use std::sync::Arc;
        use $crate::inline::{
            self as api,
            simple::{Action, Logic as LogicAdapter},
        };

        struct Adapter(e::Logic);
        impl Drop for Adapter {
            fn drop(&mut self) {
                if self.0.dragging() {
                    self.0.up(e::Btn::Left);
                }
                self.0.shared.editor_open.store(false, std::sync::atomic::Ordering::Relaxed);
            }
        }
        impl LogicAdapter for Adapter {
            type Menu = e::MenuReq;
            type Command = e::Cmd;
            fn size(&self) -> (u32, u32) {
                ($size)(&self.0)
            }
            fn vals(&self) -> &$crate::vals::Vals {
                &self.0.vals
            }
            fn vals_mut(&mut self) -> &mut $crate::vals::Vals {
                &mut self.0.vals
            }
            fn revision(&self) -> u64 {
                self.0.vals.signature().rotate_left(17) ^ ($revision)(&self.0)
            }
            fn paint(&mut self, c: &mut ui::Canvas, p: &theme::Palette) {
                ($paint)(&mut self.0, c, p);
            }
            fn dragging(&self) -> bool {
                self.0.dragging()
            }
            fn input(&mut self, input: api::Input) -> Vec<Action<Self::Menu>> {
                let button = |b| match b {
                    api::Button::Left => e::Btn::Left,
                    api::Button::Right => e::Btn::Right,
                    api::Button::Middle => e::Btn::Middle,
                };
                let mods = |m: api::Mods| e::Mods { ctrl: m.ctrl, shift: m.shift, alt: m.alt };
                let acts = match input {
                    api::Input::Down { x, y, button: b, mods: m, double } => {
                        self.0.down(x, y, button(b), mods(m), double)
                    }
                    api::Input::Move { x, y, dx, dy, mods: m } => {
                        let mut a = self.0.moved(x, y, mods(m));
                        if self.0.dragging() {
                            a.extend(self.0.delta(dx, dy, mods(m)));
                        }
                        a
                    }
                    api::Input::Up(b) => self.0.up(button(b)),
                    api::Input::Wheel { x, y, delta, mods: m } => self.0.wheel(x, y, delta, mods(m)),
                    api::Input::Cancel => {
                        let mut a = if self.0.dragging() { self.0.up(e::Btn::Left) } else { Vec::new() };
                        a.extend(self.0.leave());
                        a
                    }
                    api::Input::TextNamed { id, value } => {
                        self.0.typed(&id, &value);
                        Vec::new()
                    }
                    other => ($extra_input)(&mut self.0, other),
                };
                acts.into_iter().map(action).collect()
            }
            fn menu(&self, request: &Self::Menu) -> $crate::MenuDef<Self::Command> {
                self.0.menu(request)
            }
            fn pick(&mut self, request: &Self::Menu, cmd: Self::Command, x: f32, y: f32) -> Vec<Action<Self::Menu>> {
                self.0.pick(request, cmd, x, y).into_iter().map(action).collect()
            }
            fn take_edit(&mut self) -> bool {
                ($edited)(&mut self.0)
            }
            fn text(&self, id: &str) -> Option<String> {
                Some(self.0.value_text(id))
            }
        }
        fn action(a: e::Act) -> Action<e::MenuReq> {
            #[allow(unreachable_patterns)]
            match a {
                e::Act::Repaint => Action::Repaint,
                e::Act::Lock => Action::Lock,
                e::Act::Menu(m, x, y) => Action::Menu(m, x, y),
                e::Act::TypeIn(id, x, y) => Action::TypeIn(id, x, y),
                e::Act::Automate(i) => Action::Automate(i),
                other => ($extra_action)(other).expect("unsupported hosted editor action"),
            }
        }
        pub fn factory(params: Arc<$params>, shared: Arc<$shared>) -> api::EditorFactory {
            api::EditorFactory(Arc::new(move || {
                let mut logic = ($create)(params.clone(), shared.clone());
                logic.hosted = true;
                logic.shared.editor_open.store(true, std::sync::atomic::Ordering::Relaxed);
                Box::new(api::simple::Simple::new(Adapter(logic)))
            }))
        }
    };
}

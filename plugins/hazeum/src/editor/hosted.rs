// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Adapter for Haze's inline editor protocol. All editing is performed by the shared view.

use plugkit::inline::{Button, Editor, Gesture, Input, MenuItem, Output};

use super::{FileRequest, UiEvent, View, AUDIO_EXTENSIONS, SIZE};

fn param_hash(id: &str) -> u32 {
    id.bytes().fold(0u32, |hash, byte| {
        hash.wrapping_mul(31).wrapping_add(u32::from(byte))
    }) & 0x7fff_ffff
}

impl View {
    fn hosted_outputs(&mut self) -> Vec<Output> {
        let mut outputs = Vec::new();
        for event in self.take_events() {
            match event {
                UiEvent::Begin(id) => outputs.push(Output::Gesture {
                    id,
                    phase: Gesture::Begin,
                }),
                UiEvent::Value(id, value) => outputs.push(Output::Param { id, value }),
                UiEvent::End(id) => outputs.push(Output::Gesture {
                    id,
                    phase: Gesture::End,
                }),
                UiEvent::Edited => outputs.push(Output::Edited),
                UiEvent::TypeIn(id, x, y) => outputs.push(Output::TypeIn { id, x, y }),
                UiEvent::Menu(menu) => {
                    let selected = self.vals.plain(menu.id).round() as usize;
                    let items = menu
                        .labels
                        .iter()
                        .enumerate()
                        .map(|(i, label)| MenuItem {
                            label: (*label).into(),
                            id: i as u32,
                            enabled: true,
                            checked: i == selected,
                            children: Vec::new(),
                        })
                        .collect();
                    outputs.push(Output::Menu {
                        x: menu.anchor.x,
                        y: menu.anchor.bottom(),
                        items,
                    });
                }
            }
        }
        if let Some(request) = self.take_file_request() {
            let id = request.id();
            match request {
                FileRequest::Audio { .. } | FileRequest::Source { .. } => {
                    outputs.push(Output::OpenFile {
                        id,
                        extensions: AUDIO_EXTENSIONS
                            .iter()
                            .map(|ext| (*ext).to_owned())
                            .collect(),
                    })
                }
                FileRequest::PresetOpen => outputs.push(Output::OpenFile {
                    id,
                    extensions: vec!["hzum".into()],
                }),
                FileRequest::PresetSave | FileRequest::PresetExport(_) => {
                    outputs.push(Output::SaveFile {
                        id,
                        extensions: vec!["hzum".into()],
                        name: "Hazeum Preset.hzum".into(),
                    })
                }
            }
        }
        outputs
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
        let tick = matches!(&event, Input::Tick);
        let mut search_changed = false;
        match event {
            Input::Down {
                x,
                y,
                button,
                mods,
                double,
            } => {
                if button == Button::Left || button == Button::Right {
                    self.down(x, y, button == Button::Right, double, mods.shift);
                }
            }
            Input::Move { x, y, mods, .. } if self.captured() => self.move_to(x, y, mods.shift),
            Input::Up(Button::Left) => self.up(),
            Input::Cancel => self.cancel_interaction(),
            Input::Wheel { x, y, delta, mods } => self.wheel(x, y, delta, mods.shift),
            Input::MenuPick(index) => self.menu_pick(index as usize),
            Input::Text { id, value } => {
                let name = self
                    .vals
                    .ptrs
                    .keys()
                    .find(|name| param_hash(name) == id)
                    .cloned();
                if let Some(name) = name {
                    self.accept_text(&name, &value);
                }
            }
            Input::TextNamed { id, value } => self.accept_text(&id, &value),
            Input::File { id, path } => self.file_chosen(id, path),
            Input::DroppedFile(path) => self.drop_file(path),
            Input::Key {
                key: plugkit::inline::EditorKey::Escape,
                ..
            } if self.captured() || self.menu.is_some() => {
                self.cancel_interaction();
            }
            Input::Key { key, mods } => self.browser_key(key, mods),
            Input::Tick => {
                self.poll_import();
                search_changed = self.poll_browser_search() || self.poll_active_notes();
            }
            _ => (),
        }
        let mut out = self.hosted_outputs();
        if !out.is_empty() || !tick || search_changed {
            out.push(Output::Repaint);
        }
        out
    }

    fn capturing(&self) -> bool {
        self.captured()
    }
    fn wants_keyboard(&self) -> bool {
        true
    }
    fn text_input_active(&self) -> bool {
        self.page == super::Page::Browser && self.browser.search_focused()
    }
    fn accepts_file_drop(&self) -> bool {
        true
    }
    fn text(&self, id: &str) -> Option<String> {
        View::text(self, id)
    }

    fn animating(&self) -> bool {
        let audible = self.state.scope.audible();
        let active = self.state.params.active_notes.snapshot();
        self.browser.search_pending()
            || active != self.last_active_notes
            || (self.page == super::Page::Scope
                && (audible != self.last_scope_audible
                    || (audible && self.scope_revision() != self.last_scope_revision)))
            || !self.events.is_empty()
    }

    fn revision(&self) -> u64 {
        let active = self.state.params.active_notes.snapshot();
        self.vals.signature()
            ^ self.state.params.table.revision().rotate_left(17)
            ^ self.shape_signature().rotate_left(29)
            ^ self.ui_revision.rotate_left(7)
            ^ self.wave.revision().rotate_left(13)
            ^ u64::from(
                self.import
                    .as_ref()
                    .is_some_and(|j| j.done.load(std::sync::atomic::Ordering::Acquire)),
            )
            .rotate_left(59)
            ^ (self.events.len() as u64).rotate_left(41)
            ^ (active as u64).rotate_left(31)
            ^ ((active >> 64) as u64).rotate_left(47)
            ^ self.scope_revision()
    }
}

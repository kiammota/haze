// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Host-composed HazeWave editor.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use plugkit::inline::{self as api, EditorKey as K, Input, Output};

use crate::doc::Paste;
use crate::editor::{Act, Btn, Key, Logic, MenuReq, Mods, Prompt};
use crate::wav::Depth;
use crate::HazeWaveParams;

struct Hosted {
    logic: Logic,
    menu: Option<(MenuReq, Vec<crate::editor::Cmd>, f32, f32)>,
    prompts: BTreeMap<String, Prompt>,
}

impl Hosted {
    fn actions(&mut self, acts: Vec<Act>) -> Vec<Output> {
        let mut out = Vec::new();
        for act in acts {
            match act {
                Act::Repaint | Act::Resize(..) => out.push(Output::Repaint),
                Act::Menu(req, x, y) => {
                    let mut commands = Vec::new();
                    let items = api::simple::menu_items(&self.logic.menu(&req), &mut commands);
                    self.menu = Some((req, commands, x, y));
                    out.push(Output::Menu { x, y, items });
                }
                Act::TypeIn(prompt, x, y) => {
                    let id = format!("{prompt:?}");
                    self.prompts.insert(id.clone(), prompt);
                    out.push(Output::TypeIn { id, x, y });
                }
                Act::Open => out.push(Output::OpenFile {
                    id: 0,
                    extensions: ["wav", "flac", "ogg", "wv", "aif", "aiff", "mp3", "m4a"]
                        .map(str::to_owned)
                        .to_vec(),
                }),
                Act::Save(depth) => out.push(Output::SaveFile {
                    id: if depth == Depth::Own { 1 } else { 2 },
                    extensions: vec!["wav".into()],
                    name: self.logic.save_name(),
                }),
                Act::Clipboard(bytes) => out.push(Output::CopyAudio(bytes)),
                Act::Paste(mode) => out.push(Output::PasteAudio { id: paste_id(mode) }),
                Act::DragOut(path) => {
                    self.logic.up(Btn::Left);
                    out.push(Output::DragFile(path));
                }
                Act::Send(path, to) => {
                    self.logic.sent(true, to);
                    out.push(Output::SendAudio { path, to });
                }
                Act::Score(notes) => {
                    self.logic.scored(true, notes.len());
                    out.push(Output::Notes(notes));
                }
            }
        }
        if self.logic.take_edit() {
            out.push(Output::Edited);
        }
        out
    }
}

fn paste_id(mode: Paste) -> u32 {
    match mode {
        Paste::Insert => 0,
        Paste::Replace => 1,
        Paste::Mix => 2,
        Paste::MixEnv => 3,
    }
}

fn key(k: K) -> Key {
    match k {
        K::Char(c) => Key::Char(c),
        K::Space => Key::Space,
        K::Delete => Key::Delete,
        K::Insert => Key::Insert,
        K::Left => Key::Left,
        K::Right => Key::Right,
        K::Up => Key::Up,
        K::Down => Key::Down,
        K::PageUp => Key::PageUp,
        K::PageDown => Key::PageDown,
        K::Home => Key::Home,
        K::End => Key::End,
        K::F2 => Key::F2,
        K::Escape => Key::Escape,
    }
}

impl Drop for Hosted {
    fn drop(&mut self) {
        if self.logic.dragging() {
            self.logic.up(Btn::Left);
        }
        self.logic
            .shared
            .editor_open
            .store(false, Ordering::Release);
    }
}

impl api::Editor for Hosted {
    fn size(&self) -> (u32, u32) {
        self.logic.size()
    }

    fn paint(&mut self, canvas: &mut ui::Canvas, _: &theme::Palette) {
        self.logic.paint(canvas);
    }

    fn capturing(&self) -> bool {
        self.logic.dragging()
    }

    fn wants_keyboard(&self) -> bool {
        true
    }

    fn accepts_file_drop(&self) -> bool {
        true
    }

    fn animating(&self) -> bool {
        self.logic.shared.playing.load(Ordering::Relaxed)
            || self.logic.shared.capturing.load(Ordering::Relaxed)
    }

    fn revision(&self) -> u64 {
        let s = &self.logic.shared;
        let version = s.doc.lock().unwrap_or_else(|e| e.into_inner()).version;
        version
            ^ s.pos.load(Ordering::Relaxed).rotate_left(7)
            ^ s.take_ver.load(Ordering::Acquire).rotate_left(19)
            ^ u64::from(s.level.load(Ordering::Relaxed)).rotate_left(31)
            ^ s.loaded.load(Ordering::Acquire).rotate_left(41)
    }

    fn text(&self, id: &str) -> Option<String> {
        self.prompts.get(id).map(|p| self.logic.prompt_text(p))
    }

    fn input(&mut self, event: Input) -> Vec<Output> {
        let button = |b| match b {
            api::Button::Left => Btn::Left,
            api::Button::Right => Btn::Right,
            api::Button::Middle => Btn::Middle,
        };
        let mods = |m: api::Mods| Mods {
            ctrl: m.ctrl,
            shift: m.shift,
            alt: m.alt,
        };
        let acts = match event {
            Input::Down {
                x,
                y,
                button: b,
                mods: m,
                double,
            } => self.logic.down(x, y, button(b), mods(m), double),
            Input::Move { x, y, mods: m, .. } => self.logic.moved(x, y, mods(m)),
            Input::Up(b) => self.logic.up(button(b)),
            Input::Wheel {
                x,
                y,
                delta,
                mods: m,
            } => self.logic.wheel(x, y, delta, mods(m)),
            Input::Cancel => {
                let mut acts = if self.logic.dragging() {
                    self.logic.up(Btn::Left)
                } else {
                    Vec::new()
                };
                acts.extend(self.logic.leave());
                acts
            }
            Input::MenuPick(id) => {
                let Some((req, commands, x, y)) = self.menu.take() else {
                    return Vec::new();
                };
                let Some(cmd) = commands.get(id as usize).cloned() else {
                    return Vec::new();
                };
                self.logic.pick(&req, cmd, x, y)
            }
            Input::TextNamed { id, value } => {
                if let Some(p) = self.prompts.get(&id) {
                    self.logic.typed(p, &value);
                }
                vec![Act::Repaint]
            }
            Input::File { id, path } => {
                let path = path.to_string_lossy();
                match id {
                    0 => self.logic.open(&path),
                    1 => self.logic.save(&path, Depth::Own),
                    2 => self.logic.save(&path, Depth::Int24),
                    _ => {}
                }
                vec![Act::Repaint]
            }
            Input::DroppedFile(path) => {
                self.logic.open(&path.to_string_lossy());
                vec![Act::Repaint]
            }
            Input::Clipboard { id, bytes } => {
                let mode = match id {
                    0 => Paste::Insert,
                    1 => Paste::Replace,
                    2 => Paste::Mix,
                    3 => Paste::MixEnv,
                    _ => return Vec::new(),
                };
                self.logic.paste(bytes, mode);
                vec![Act::Repaint]
            }
            Input::Key { key: k, mods: m } => self.logic.key(key(k), mods(m)),
            Input::Tick => {
                self.logic.poll();
                Vec::new()
            }
            _ => Vec::new(),
        };
        self.actions(acts)
    }
}

pub(crate) fn factory(params: Arc<HazeWaveParams>) -> api::EditorFactory {
    api::EditorFactory(Arc::new(move || {
        let mut logic = Logic::new(params.clone());
        logic.hosted = true;
        logic.shared.editor_open.store(true, Ordering::Release);
        logic.take_edit();
        Box::new(Hosted {
            logic,
            menu: None,
            prompts: BTreeMap::new(),
        })
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use api::{EditorFactory, Mods as KeyMods};

    #[test]
    fn hosted_shortcuts_route_audio_clipboard_and_files() {
        let (plugin, captured) = api::capture(crate::HazeWave::default);
        let shared = plugin.shared().clone();
        shared.with_doc(|d| {
            d.load(
                crate::sample::Sample::from_channels(
                    44100,
                    vec![vec![0.25; 256]],
                    crate::sample::Format::Float32,
                ),
                "test.wav",
            );
        });
        let factory = captured.unwrap().downcast::<EditorFactory>().unwrap();
        let mut editor = (factory.0)();
        assert!(editor.wants_keyboard());
        assert!(editor.accepts_file_drop());
        assert!(shared.editor_open.load(Ordering::Acquire));
        let (w, h) = editor.size();
        let mut canvas = ui::Canvas::new(w, h, 1.0).unwrap();
        editor.paint(&mut canvas, &plugkit::palette());
        let mut pixels = vec![0; w as usize * h as usize];
        canvas.copy_to_xrgb(&mut pixels);
        assert!(pixels.iter().any(|p| *p != pixels[0]));
        let (x, y) = (w as f32 - 4.0, h as f32 - 4.0);
        editor.input(Input::Down {
            x,
            y,
            button: api::Button::Left,
            mods: KeyMods::default(),
            double: false,
        });
        assert!(editor.capturing());
        editor.input(Input::Move {
            x: x + 20.0,
            y: y + 20.0,
            dx: 20.0,
            dy: 20.0,
            mods: KeyMods::default(),
        });
        assert_eq!(editor.size(), (w + 20, h + 20));
        editor.input(Input::Up(api::Button::Left));
        let shortcut = |key| Input::Key {
            key,
            mods: KeyMods {
                ctrl: true,
                ..KeyMods::default()
            },
        };
        let out = editor.input(shortcut(K::Char('C')));
        let wav = out
            .into_iter()
            .find_map(|o| match o {
                Output::CopyAudio(b) => Some(b),
                _ => None,
            })
            .unwrap();
        assert_eq!(&wav[..4], b"RIFF");
        assert!(
            editor
                .input(shortcut(K::Char('V')))
                .iter()
                .any(|o| matches!(o, Output::PasteAudio { id: 0 }))
        );
        editor.input(Input::Clipboard {
            id: 0,
            bytes: Some(wav),
        });
        assert_eq!(shared.with_doc(|d| d.frames()), 512);
        let out = editor.input(shortcut(K::Char('S')));
        assert!(
            out.iter()
                .any(|o| matches!(o, Output::SaveFile { id: 1, .. }))
        );
        editor.input(Input::Key {
            key: K::Space,
            mods: KeyMods::default(),
        });
        assert!(editor.animating());
        editor.input(Input::Key {
            key: K::Space,
            mods: KeyMods::default(),
        });
        assert!(!editor.animating());
        drop(editor);
        assert!(!shared.editor_open.load(Ordering::Acquire));
    }
}

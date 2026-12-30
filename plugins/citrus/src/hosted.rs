// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::sync::atomic::Ordering;

use crate::editor::{Act, FileReq, Logic};
use plugkit::inline::Output;

plugkit::linked_state_editor!(
    crate::CitrusParams,
    |logic: &Logic| {
        let [a, b] = logic
            .params
            .playing
            .each_ref()
            .map(|v| v.load(Ordering::Relaxed));
        logic.params.state_version.load(Ordering::Acquire) ^ a.rotate_left(11) ^ b.rotate_left(31)
    },
    |act| match act {
        Act::File(FileReq::Analyze(operator)) => Output::OpenFile {
            id: (operator * 2) as u32,
            extensions: ["wav", "flac", "ogg", "wv", "aif", "aiff", "mp3", "m4a"]
                .map(str::to_owned)
                .to_vec(),
        },
        Act::File(FileReq::Export(operator)) => Output::SaveFile {
            id: (operator * 2 + 1) as u32,
            extensions: vec!["wav".into()],
            name: "cycle.wav".into()
        },
        _ => unreachable!("handled by the state editor adapter"),
    },
    |logic: &mut Logic, id: u32, path: &std::path::Path| {
        let operator = (id / 2) as usize;
        if operator < crate::state::OPERATORS {
            let request = if id.is_multiple_of(2) {
                FileReq::Analyze(operator)
            } else {
                FileReq::Export(operator)
            };
            logic.file_chosen(request, &path.to_string_lossy());
        }
    }
);

#[cfg(test)]
mod tests {
    use plugkit::inline::{self as api, Button, EditorFactory, Input, Mods, Output};

    #[test]
    fn info_page_uses_the_editor_viewport_on_a_larger_canvas() {
        let (_, captured) = api::capture(crate::CitrusPlugin::default);
        let factory = captured.unwrap().downcast::<EditorFactory>().unwrap();
        let mut editor = (factory.0)();
        let (w, h) = editor.size();
        let mut local = ui::Canvas::new(w, h, 1.0).unwrap();
        let mut shared = ui::Canvas::new(w + 100, h + 80, 1.0).unwrap();
        let palette = plugkit::palette();
        editor.paint(&mut local, &palette);
        let mut main_page = vec![0; w as usize * h as usize];
        local.copy_to_xrgb(&mut main_page);
        editor.input(Input::Down {
            x: crate::view::HEADER_X[1],
            y: 15.0,
            button: Button::Left,
            mods: Mods::default(),
            double: false,
        });
        editor.input(Input::Up(Button::Left));
        editor.paint(&mut local, &palette);
        shared.with_viewport(w, h, |c| editor.paint(c, &palette));
        let mut expected = vec![0; w as usize * h as usize];
        let mut actual = expected.clone();
        local.copy_to_xrgb(&mut expected);
        assert!(expected != main_page, "the info page must open");
        shared.copy_region_to_xrgb_at(
            &mut actual,
            w as usize,
            (0, 0, w as usize, h as usize),
            (0, 0),
        );
        assert!(
            actual == expected,
            "the info page must match its standalone rendering"
        );
    }

    #[test]
    fn hosted_keyboard_resize_and_cycle_export() {
        let (_, captured) = api::capture(crate::CitrusPlugin::default);
        let factory = captured.unwrap().downcast::<EditorFactory>().unwrap();
        let mut editor = (factory.0)();
        let mut canvas = ui::Canvas::new(crate::view::W, crate::view::H, 1.0).unwrap();
        editor.paint(&mut canvas, &plugkit::palette());
        let down = |x, y| Input::Down {
            x,
            y,
            button: Button::Left,
            mods: Mods::default(),
            double: false,
        };
        let key = crate::view::key_rect(60);
        let out = editor.input(down(key.cx(), key.cy()));
        assert!(out.iter().any(|o| matches!(
            o,
            Output::Note {
                key: 60,
                on: true,
                ..
            }
        )));
        let out = editor.input(Input::Cancel);
        assert!(out.iter().any(|o| matches!(
            o,
            Output::Note {
                key: 60,
                on: false,
                ..
            }
        )));
        assert!(!editor.capturing());
        editor.input(down(crate::view::HEADER_X[3], 15.0));
        assert_eq!(editor.size().1, crate::view::H_NO_KEYS);
        let path =
            std::env::temp_dir().join(format!("haze-citrus-cycle-{}.wav", std::process::id()));
        editor.input(Input::File {
            id: 1,
            path: path.clone(),
        });
        assert_eq!(&std::fs::read(&path).unwrap()[..4], b"RIFF");
        let _ = std::fs::remove_file(path);
    }
}

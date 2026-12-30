// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::sync::atomic::Ordering;

use crate::editor::Logic;

plugkit::linked_state_editor!(
    crate::SmithParams,
    |logic: &Logic| {
        let [a, b] = logic
            .params
            .playing
            .each_ref()
            .map(|v| v.load(Ordering::Relaxed));
        logic.params.state_version.load(Ordering::Acquire) ^ a.rotate_left(11) ^ b.rotate_left(31)
    },
    |_: crate::editor::Act| unreachable!("handled by the state editor adapter"),
    |_: &mut Logic, _: u32, _: &std::path::Path| {}
);

#[cfg(test)]
mod tests {
    use plugkit::inline::{self as api, Button, EditorFactory, Input, Mods, Output};

    #[test]
    fn info_page_uses_the_editor_viewport_on_a_larger_canvas() {
        let (_, captured) = api::capture(crate::SmithPlugin::default);
        let factory = captured.unwrap().downcast::<EditorFactory>().unwrap();
        let mut editor = (factory.0)();
        let (w, h) = editor.size();
        let mut local = ui::Canvas::new(w, h, 1.0).unwrap();
        let mut shared = ui::Canvas::new(w + 100, h + 80, 1.0).unwrap();
        let palette = plugkit::palette();
        editor.paint(&mut local, &palette);
        let mut main_page = vec![0; w as usize * h as usize];
        local.copy_to_xrgb(&mut main_page);
        let logo = crate::view::LOGO;
        editor.input(Input::Down {
            x: logo.cx(),
            y: logo.cy(),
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
    fn hosted_keyboard_releases_and_resizes() {
        let (_, captured) = api::capture(crate::SmithPlugin::default);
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
        editor.input(down(543.5, crate::view::ROUND_Y[2]));
        assert_eq!(editor.size().1, crate::view::H_NO_KEYS);
    }
}

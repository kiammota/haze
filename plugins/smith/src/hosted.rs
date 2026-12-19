// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later

use std::sync::atomic::Ordering;

use crate::editor::Logic;

plugkit::linked_state_editor!(
    crate::SmithParams,
    |logic: &Logic| {
        let [a, b] = logic.params.playing.each_ref().map(|v| v.load(Ordering::Relaxed));
        logic.params.state_version.load(Ordering::Acquire) ^ a.rotate_left(11) ^ b.rotate_left(31)
    },
    |_: crate::editor::Act| unreachable!("handled by the state editor adapter"),
    |_: &mut Logic, _: u32, _: &std::path::Path| {}
);

#[cfg(test)]
mod tests {
    use plugkit::inline::{self as api, Button, EditorFactory, Input, Mods, Output};

    #[test]
    fn hosted_keyboard_releases_and_resizes() {
        let (_, captured) = api::capture(crate::SmithPlugin::default);
        let factory = captured.unwrap().downcast::<EditorFactory>().unwrap();
        let mut editor = (factory.0)();
        let mut canvas = ui::Canvas::new(crate::view::W, crate::view::H, 1.0).unwrap();
        editor.paint(&mut canvas, &plugkit::palette());
        let down = |x, y| Input::Down { x, y, button: Button::Left, mods: Mods::default(), double: false };
        let key = crate::view::key_rect(60);
        let out = editor.input(down(key.cx(), key.cy()));
        assert!(out.iter().any(|o| matches!(o, Output::Note { key: 60, on: true, .. })));
        let out = editor.input(Input::Cancel);
        assert!(out.iter().any(|o| matches!(o, Output::Note { key: 60, on: false, .. })));
        assert!(!editor.capturing());
        editor.input(down(543.5, crate::view::ROUND_Y[2]));
        assert_eq!(editor.size().1, crate::view::H_NO_KEYS);
    }
}

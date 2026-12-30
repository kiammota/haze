// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

plugkit::linked_editor!(
    crate::params::LimiterParams,
    crate::Shared,
    (crate::view::W, crate::view::H),
    |l: &mut crate::editor::Logic, c: &mut ui::Canvas, p: &theme::Palette| l.paint(c, p),
    |l: &crate::editor::Logic| {
        l.params
            .raw_version
            .load(std::sync::atomic::Ordering::Acquire)
            ^ l.shared
                .history
                .try_lock()
                .map_or(0, |h| h.written)
                .rotate_left(11)
    },
    |l: &mut crate::editor::Logic| l.take_edit()
);

#[cfg(test)]
mod tests {
    use plugkit::inline::{Button, EditorFactory, Input, Mods};
    use std::sync::atomic::Ordering;

    #[test]
    fn closing_hosted_editor_releases_the_attack_hold() {
        let (plugin, captured) = plugkit::inline::capture(crate::HazeComp::default);
        let factory = captured.unwrap().downcast::<EditorFactory>().unwrap();
        let mut layout =
            crate::editor::Logic::new(plugin.params.clone(), plugin.shared.clone(), None);
        let mut canvas = ui::Canvas::new(crate::view::W, crate::view::H, 1.0).unwrap();
        layout.paint(&mut canvas, &plugkit::palette());
        let hit = layout
            .hits
            .iter()
            .find(|h| matches!(&h.t, crate::view::Target::Knob(id) if id == "att"))
            .unwrap();
        let (x, y) = (hit.r.cx(), hit.r.cy());
        let mut editor = (factory.0)();
        editor.paint(&mut canvas, &plugkit::palette());
        editor.input(Input::Down {
            x,
            y,
            button: Button::Left,
            mods: Mods::default(),
            double: false,
        });
        assert!(plugin.shared.attack_held.load(Ordering::Acquire));
        drop(editor);
        assert!(!plugin.shared.attack_held.load(Ordering::Acquire));
        assert!(!plugin.shared.editor_open.load(Ordering::Relaxed));
    }
}

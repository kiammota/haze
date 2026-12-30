// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

plugkit::linked_editor!(
    crate::params::ReverbParams,
    crate::Shared,
    (crate::view::W, crate::view::H),
    |l: &mut crate::editor::Logic, c: &mut ui::Canvas, p: &theme::Palette| l.paint(c, p),
    |l: &crate::editor::Logic| l
        .params
        .raw_version
        .load(std::sync::atomic::Ordering::Acquire),
    |_: &mut crate::editor::Logic| false
);

#[cfg(test)]
mod tests {
    use plugkit::inline::{Button, EditorFactory, Gesture, Input, Mods, Output};

    #[test]
    fn hosted_controls_edit_the_same_live_params_and_finish_gestures() {
        let (plugin, captured) = plugkit::inline::capture(crate::HazeVerb::default);
        let factory = captured.unwrap().downcast::<EditorFactory>().unwrap();
        let mut layout =
            crate::editor::Logic::new(plugin.params.clone(), plugin.shared.clone(), None);
        let mut canvas = ui::Canvas::new(crate::view::W, crate::view::H, 1.0).unwrap();
        layout.paint(&mut canvas, &plugkit::palette());
        let hit = layout
            .hits
            .iter()
            .find(|h| matches!(h.t, crate::view::Target::Knob(_)))
            .unwrap();
        let crate::view::Target::Knob(id) = &hit.t else {
            unreachable!()
        };
        let id = id.clone();
        let before = layout.vals.norm(&id);
        let (x, y) = (hit.r.cx(), hit.r.cy());
        let mut editor = (factory.0)();
        assert!(
            plugin
                .shared
                .editor_open
                .load(std::sync::atomic::Ordering::Relaxed)
        );
        editor.paint(&mut canvas, &plugkit::palette());
        editor.input(Input::Down {
            x,
            y,
            button: Button::Left,
            mods: Mods::default(),
            double: false,
        });
        assert!(editor.capturing());
        let changed = editor.input(Input::Move {
            x,
            y: y - 20.0,
            dx: 0.0,
            dy: -20.0,
            mods: Mods::default(),
        });
        assert!(changed.iter().any(|o| matches!(
            o,
            Output::Gesture {
                phase: Gesture::Begin,
                ..
            }
        )));
        assert!(changed.iter().any(|o| matches!(o, Output::Param { .. })));
        assert!((layout.vals.norm(&id) - before).abs() > 1e-6);
        let end = editor.input(Input::Cancel);
        assert!(end.iter().any(|o| matches!(
            o,
            Output::Gesture {
                phase: Gesture::End,
                ..
            }
        )));
        assert!(!editor.capturing());
        assert!(
            editor
                .input(Input::Cancel)
                .iter()
                .all(|o| !matches!(o, Output::Param { .. }))
        );
        let revision = editor.revision();
        let value = if layout.vals.norm(&id) < 0.5 {
            0.9
        } else {
            0.1
        };
        plugin.params.live.set(layout.vals.ptrs[&id], value);
        assert_ne!(
            editor.revision(),
            revision,
            "host automation must replace the edited value"
        );
        drop(editor);
        assert!(
            !plugin
                .shared
                .editor_open
                .load(std::sync::atomic::Ordering::Relaxed)
        );
    }
}

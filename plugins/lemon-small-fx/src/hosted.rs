// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

plugkit::linked_editor!(
    @build crate::params::FxParams,
    crate::Shared,
    |l: &crate::editor::Logic| l.spec.size,
    |l: &mut crate::editor::Logic, c: &mut ui::Canvas, p: &theme::Palette| l.paint(c, p),
    |l: &crate::editor::Logic| l.params.raw_version.load(std::sync::atomic::Ordering::Acquire),
    |l: &mut crate::editor::Logic| l.take_edit(),
    |p: std::sync::Arc<crate::params::FxParams>, s| crate::editor::Logic::new(p.spec, p, s, None)
);

#[cfg(test)]
mod tests {
    use plugkit::inline::{Button, EditorFactory, Input, Mods, Output};

    #[test]
    fn hosted_effect_uses_its_own_layout_and_live_parameters() {
        let (plugin, captured) = plugkit::inline::capture(crate::soft_clipper::HazeClip::default);
        let factory = captured.unwrap().downcast::<EditorFactory>().unwrap();
        let mut layout = crate::editor::Logic::new(
            plugin.params.spec,
            plugin.params.clone(),
            plugin.shared.clone(),
            None,
        );
        let (w, h) = plugin.params.spec.size;
        let mut canvas = ui::Canvas::new(w, h, 1.0).unwrap();
        layout.paint(&mut canvas, &plugkit::palette());
        let hit = layout
            .hits
            .iter()
            .find(|h| matches!(h.t, crate::view::Target::Knob(_)))
            .unwrap();
        let (x, y) = (hit.r.cx(), hit.r.cy());
        let mut editor = (factory.0)();
        assert_eq!(editor.size(), (w, h));
        editor.paint(&mut canvas, &plugkit::palette());
        editor.input(Input::Down {
            x,
            y,
            button: Button::Left,
            mods: Mods::default(),
            double: false,
        });
        let out = editor.input(Input::Move {
            x,
            y: y - 20.0,
            dx: 0.0,
            dy: -20.0,
            mods: Mods::default(),
        });
        assert!(out.iter().any(|o| matches!(o, Output::Param { .. })));
        editor.input(Input::Cancel);
    }

    #[test]
    fn hosted_text_edits_are_reported_and_saved() {
        let params = std::sync::Arc::new(crate::params::FxParams::new(
            crate::formula_controller::SPEC,
        ));
        let factory = super::factory(
            params.clone(),
            std::sync::Arc::new(crate::Shared::default()),
        );
        let mut editor = (factory.0)();
        assert_eq!(editor.text("formula"), Some(String::new()));
        let out = editor.input(Input::TextNamed {
            id: "formula".into(),
            value: "a*b+c".into(),
        });
        assert!(out.iter().any(|o| matches!(o, Output::Edited)));
        assert_eq!(editor.text("formula").as_deref(), Some("a*b+c"));
        let saved =
            engine::effects::formula_ctrl::Settings::from_state(&params.raw_copy()).unwrap();
        assert_eq!(saved.formula, "a*b+c");
    }
}

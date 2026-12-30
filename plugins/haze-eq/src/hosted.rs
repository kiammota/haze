// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

plugkit::linked_editor!(
    crate::params::EqParams,
    crate::Shared,
    (crate::view::W, crate::view::H),
    |l: &mut crate::editor::Logic, c: &mut ui::Canvas, p: &theme::Palette| l.paint_hosted(c, p),
    |l: &crate::editor::Logic| l.hosted_revision(),
    |l: &mut crate::editor::Logic| l.take_edit()
);

#[cfg(test)]
mod tests {
    use plugkit::inline::{Button, EditorFactory, Input, Mods, Output};

    #[test]
    fn hosted_options_save_state_and_refresh_the_spectrum() {
        let (plugin, captured) = plugkit::inline::capture(crate::HazEQ::default);
        let factory = captured.unwrap().downcast::<EditorFactory>().unwrap();
        let mut layout =
            crate::editor::Logic::new(plugin.params.clone(), plugin.shared.clone(), None);
        let mut canvas = ui::Canvas::new(crate::view::W, crate::view::H, 1.0).unwrap();
        layout.paint_hosted(&mut canvas, &plugkit::palette());
        let hit = layout
            .hits
            .iter()
            .find(|h| h.t == crate::view::Target::Options)
            .unwrap();
        let (x, y) = (hit.r.cx(), hit.r.cy());
        let mut editor = (factory.0)();
        editor.paint(&mut canvas, &plugkit::palette());
        let out = editor.input(Input::Down {
            x,
            y,
            button: Button::Left,
            mods: Mods::default(),
            double: false,
        });
        let id = out
            .iter()
            .find_map(|o| match o {
                Output::Menu { items, .. } => items
                    .iter()
                    .find(|i| i.label == "Phase rotation")
                    .map(|i| i.id),
                _ => None,
            })
            .unwrap();
        let before = plugin.params.extra_copy();
        let changed = editor.input(Input::MenuPick(id));
        assert!(changed.iter().any(|o| matches!(o, Output::Edited)));
        assert_ne!(
            crate::params::flag(&before, crate::params::F_PHASE_ROTATION),
            crate::params::flag(&plugin.params.extra_copy(), crate::params::F_PHASE_ROTATION)
        );
        plugin.params.edit_extra(|b| {
            crate::params::set_byte(b, crate::params::MONITOR_BYTE, 2);
            crate::params::set_flag(b, crate::params::F_HISTOGRAM, true);
        });
        editor.paint(&mut canvas, &plugkit::palette());
        let revision = editor.revision();
        plugin.shared.scope.lock().unwrap().written += 2048;
        assert_ne!(
            editor.revision(),
            revision,
            "new audio refreshes the spectrum"
        );
    }
}

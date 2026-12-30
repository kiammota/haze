// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use plugkit::inline::{Input, Output};

plugkit::linked_raw_editor!(
    crate::params::FontParams,
    crate::Shared,
    crate::state::Control,
    (crate::view::W, crate::view::H),
    |l: &mut crate::editor::Logic, c: &mut ui::Canvas, p: &theme::Palette| l.paint(c, p),
    |l: &crate::editor::Logic| l
        .params
        .raw_version
        .load(std::sync::atomic::Ordering::Acquire)
        ^ l.shared
            .patch_version
            .load(std::sync::atomic::Ordering::Acquire)
            .rotate_left(9),
    |_: &crate::editor::Logic| false,
    |_: &mut crate::editor::Logic| {},
    |a| match a {
        crate::editor::Act::OpenDialog => Some(Output::OpenFile {
            id: 0,
            extensions: vec!["sf2".into()]
        }),
        _ => None,
    },
    |l: &mut crate::editor::Logic, input| {
        if let Input::File { id: 0, path } = input {
            l.load(&path.to_string_lossy());
        }
        Vec::new()
    }
);

#[cfg(test)]
mod tests {
    use plugkit::inline::{Button, EditorFactory, Input, Mods, Output};

    #[test]
    fn hosted_font_editor_opens_file_dialog() {
        let (plugin, captured) = plugkit::inline::capture(crate::LemonSoundfont::default);
        let factory = captured.unwrap().downcast::<EditorFactory>().unwrap();
        let mut layout = crate::editor::Logic::new(plugin.params.clone(), plugin.shared.clone());
        let mut canvas = ui::Canvas::new(crate::view::W, crate::view::H, 1.0).unwrap();
        layout.paint(&mut canvas, &plugkit::palette());
        let hit = layout
            .hits
            .iter()
            .find(|h| h.t == crate::view::Target::Open)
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
        assert!(
            out.iter()
                .any(|o| matches!(o, Output::OpenFile { id: 0, .. }))
        );
    }

    #[test]
    fn hosted_font_control_edits_the_saved_state() {
        let (plugin, captured) = plugkit::inline::capture(crate::LemonSoundfont::default);
        let factory = captured.unwrap().downcast::<EditorFactory>().unwrap();
        let mut layout = crate::editor::Logic::new(plugin.params.clone(), plugin.shared.clone());
        let mut canvas = ui::Canvas::new(crate::view::W, crate::view::H, 1.0).unwrap();
        layout.paint(&mut canvas, &plugkit::palette());
        let control = crate::state::Control::ReverbLevel;
        let hit = layout
            .hits
            .iter()
            .find(|h| h.t == crate::view::Target::Value(control))
            .unwrap();
        let mut editor = (factory.0)();
        editor.paint(&mut canvas, &plugkit::palette());
        let out = editor.input(Input::Down {
            x: hit.r.cx(),
            y: hit.r.cy(),
            button: Button::Right,
            mods: Mods::default(),
            double: false,
        });
        let items = out
            .iter()
            .find_map(|o| match o {
                Output::Menu { items, .. } => Some(items),
                _ => None,
            })
            .unwrap();
        let id = items
            .iter()
            .find(|i| i.label == "Enter value...")
            .unwrap()
            .id;
        let out = editor.input(Input::MenuPick(id));
        let field = out
            .iter()
            .find_map(|o| match o {
                Output::TypeIn { id, .. } => Some(id.clone()),
                _ => None,
            })
            .unwrap();
        let out = editor.input(Input::TextNamed {
            id: field,
            value: "42".into(),
        });
        assert!(out.iter().any(|o| matches!(o, Output::Edited)));
        assert_eq!(plugin.params.state().control(control), Some(42));
    }
}

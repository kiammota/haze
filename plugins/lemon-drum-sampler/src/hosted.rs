// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use plugkit::inline::{Input, Output};

plugkit::linked_raw_editor!(
    crate::params::DrumParams,
    crate::Shared,
    crate::view::Field,
    (crate::view::W, crate::view::H),
    |l: &mut crate::editor::Logic, c: &mut ui::Canvas, p: &theme::Palette| l.paint(c, p),
    |l: &crate::editor::Logic| l
        .params
        .raw_version
        .load(std::sync::atomic::Ordering::Acquire)
        ^ l.shared
            .kit_version
            .load(std::sync::atomic::Ordering::Acquire)
            .rotate_left(9)
        ^ l.light_revision().rotate_left(27),
    |l: &crate::editor::Logic| l.inline_animating(),
    |l: &mut crate::editor::Logic| l.inline_tick(),
    |a| match a {
        crate::editor::Act::OpenDialog => Some(Output::OpenFile {
            id: 0,
            extensions: ["wav", "flac", "ogg", "wv", "aif", "aiff", "mp3", "m4a"]
                .map(str::to_owned)
                .to_vec(),
        }),
        _ => None,
    },
    |l: &mut crate::editor::Logic, input| {
        if let Input::File { id: 0, path } = input {
            l.load(None, &path.to_string_lossy());
        }
        Vec::new()
    }
);

#[cfg(test)]
mod tests {
    use plugkit::inline::{Button, EditorFactory, Input, Mods, Output};

    #[test]
    fn hosted_pad_editor_opens_sample_dialog() {
        let (plugin, captured) = plugkit::inline::capture(crate::LemonDrumSampler::default);
        let factory = captured.unwrap().downcast::<EditorFactory>().unwrap();
        let mut layout = crate::editor::Logic::new(plugin.params.clone(), plugin.shared.clone());
        let mut canvas = ui::Canvas::new(crate::view::W, crate::view::H, 1.0).unwrap();
        layout.paint(&mut canvas, &plugkit::palette());
        let hit = layout
            .hits
            .iter()
            .find(|h| h.t == crate::view::Target::Load)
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
    fn hosted_pad_requests_frames_until_its_flash_ends() {
        let (_, captured) = plugkit::inline::capture(crate::LemonDrumSampler::default);
        let factory = captured.unwrap().downcast::<EditorFactory>().unwrap();
        let mut editor = (factory.0)();
        let mut canvas = ui::Canvas::new(crate::view::W, crate::view::H, 1.0).unwrap();
        editor.paint(&mut canvas, &plugkit::palette());
        let pad = crate::view::pad_rect(0);
        editor.input(Input::Down {
            x: pad.cx(),
            y: pad.cy(),
            button: Button::Left,
            mods: Mods::default(),
            double: false,
        });
        assert!(editor.animating());
        editor.input(Input::Tick);
        assert!(editor.animating());
    }

    #[test]
    fn hosted_pad_value_edits_the_saved_state() {
        let (plugin, captured) = plugkit::inline::capture(crate::LemonDrumSampler::default);
        let factory = captured.unwrap().downcast::<EditorFactory>().unwrap();
        let mut layout = crate::editor::Logic::new(plugin.params.clone(), plugin.shared.clone());
        let mut canvas = ui::Canvas::new(crate::view::W, crate::view::H, 1.0).unwrap();
        layout.paint(&mut canvas, &plugkit::palette());
        let hit = layout
            .hits
            .iter()
            .find(|h| h.t == crate::view::Target::Value(crate::view::Field::PadVolume))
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
        assert!(editor.text(&field).is_some());
        let out = editor.input(Input::TextNamed {
            id: field,
            value: "50%".into(),
        });
        assert!(out.iter().any(|o| matches!(o, Output::Edited)));
        let pad = plugin.params.state().pad(0).unwrap();
        assert_eq!(
            crate::view::value(&pad, 0, crate::view::Field::PadVolume),
            Some(64)
        );
    }
}

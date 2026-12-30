// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use plugkit::inline::Input;

plugkit::linked_editor!(
    @custom crate::params::Osc3Params,
    crate::Shared,
    |_: &crate::editor::Logic| (crate::view::W, crate::view::H),
    |l: &mut crate::editor::Logic, c: &mut ui::Canvas, p: &theme::Palette| {
        l.sync_sample();
        l.hits = crate::view::paint(c, p, &l.vals, &l.view, "", false);
    },
    |l: &crate::editor::Logic| {
        l.params.raw_version.load(std::sync::atomic::Ordering::Acquire)
            ^ l.shared.custom_version.load(std::sync::atomic::Ordering::Acquire).rotate_left(9)
    },
    |l: &mut crate::editor::Logic| l.take_edit(),
    |p, s| crate::editor::Logic::new(p, s, None),
    |a| match a {
        crate::editor::Act::OpenDialog => Some(Action::OpenFile(
            0,
            ["wav", "flac", "ogg", "wv", "aif", "aiff", "mp3", "m4a"].map(str::to_owned).to_vec(),
        )),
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
    fn hosted_custom_shape_requests_a_file() {
        let (plugin, captured) = plugkit::inline::capture(crate::LemonTrio::default);
        let factory = captured.unwrap().downcast::<EditorFactory>().unwrap();
        let mut layout =
            crate::editor::Logic::new(plugin.params.clone(), plugin.shared.clone(), None);
        let mut canvas = ui::Canvas::new(crate::view::W, crate::view::H, 1.0).unwrap();
        layout.hits = crate::view::paint(
            &mut canvas,
            &plugkit::palette(),
            &layout.vals,
            &layout.view,
            "",
            false,
        );
        let hit = layout
            .hits
            .iter()
            .find(|h| h.t == crate::view::Target::Tab(2))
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
        editor.input(Input::Up(Button::Left));
        editor.paint(&mut canvas, &plugkit::palette());
        let card = crate::view::sample_card();
        let out = editor.input(Input::Down {
            x: card.cx(),
            y: card.cy(),
            button: Button::Left,
            mods: Mods::default(),
            double: false,
        });
        assert!(
            out.iter()
                .any(|o| matches!(o, Output::OpenFile { id: 0, .. }))
        );
    }
}

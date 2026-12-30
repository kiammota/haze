// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use plugkit::inline::Input;

plugkit::linked_editor!(
    @custom crate::params::SlicerParams,
    crate::Shared,
    |_: &crate::editor::Logic| (crate::view::W, crate::view::H),
    |l: &mut crate::editor::Logic, c: &mut ui::Canvas, p: &theme::Palette| l.paint(c, p),
    |l: &crate::editor::Logic| l.params.raw_version.load(std::sync::atomic::Ordering::Acquire)
        ^ l.shared.kit_version.load(std::sync::atomic::Ordering::Acquire).rotate_left(9),
    |l: &mut crate::editor::Logic| l.take_edit(),
    |p, s| {
        let mut l = crate::editor::Logic::new(p, s, None);
        l.inline = true;
        l
    },
    |a| match a {
        crate::editor::Act::OpenDialog => Some(Action::OpenFile(
            0, ["wav", "flac", "ogg", "wv", "aif", "aiff", "mp3", "m4a"].map(str::to_owned).to_vec(),
        )),
        crate::editor::Act::Note(key, velocity, on) => Some(Action::Note(key, velocity, on)),
        crate::editor::Act::Notes(notes) => Some(Action::Notes(notes)),
        _ => None,
    },
    |l: &mut crate::editor::Logic, input| {
        if let Input::File { id: 0, path } = input { l.load(&path.to_string_lossy()); }
        Vec::new()
    }
);

#[cfg(test)]
mod tests {
    use plugkit::inline::{Button, EditorFactory, Input, Mods, Output};

    #[test]
    fn hosted_preview_releases_without_using_the_plugin_preview_queue() {
        let path = crate::tests::loop_file("hosted-preview", &[]);
        let (plugin, captured) = plugkit::inline::capture(crate::LemonSlicer::default);
        plugin
            .shared
            .load(&path.to_string_lossy(), &plugin.params)
            .unwrap();
        let factory = captured.unwrap().downcast::<EditorFactory>().unwrap();
        let mut editor = (factory.0)();
        let mut canvas = ui::Canvas::new(crate::view::W, crate::view::H, 1.0).unwrap();
        editor.paint(&mut canvas, &plugkit::palette());
        let r = crate::view::WAVE;
        let out = editor.input(Input::Down {
            x: r.cx(),
            y: r.cy(),
            button: Button::Left,
            mods: Mods::default(),
            double: false,
        });
        let key = out
            .iter()
            .find_map(|o| match o {
                Output::Note { key, on: true, .. } => Some(*key),
                _ => None,
            })
            .unwrap();
        assert!(editor.capturing());
        let out = editor.input(Input::Cancel);
        assert!(
            out.iter()
                .any(|o| matches!(o, Output::Note { key: k, on: false, .. } if *k == key))
        );
        assert!(!editor.capturing());
        assert!(plugin.shared.previews.lock().unwrap().is_empty());
        let _ = std::fs::remove_file(path);
    }
}

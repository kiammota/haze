// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl App {
    /// A Toolbars menu switch (spec: ui/toolbar-menu.md Â§2-5, Â§8). Hide (Ctrl+F11) takes the toolbar and menu bar away
    /// and moves the browser and the workspace up to the window's top, the floating windows with them; a second Hide
    /// brings everything back.
    pub fn toolbar_switch(&mut self, sw: views::toolbar::Switch) {
        use views::toolbar::Switch;
        let s = &mut self.state;
        match sw {
            Switch::Edit => {
                let on = !s.bar.editing;
                return self.toolbar_edit(on);
            }
            Switch::Separators => s.toolbar.separators = !s.toolbar.separators,
            Switch::Flat => s.toolbar.flat = !s.toolbar.flat,
            Switch::HintBar => s.toolbar.hint_bar = !s.toolbar.hint_bar,
            Switch::Chords => s.toolbar.chords = !s.toolbar.chords,
            Switch::Hide => {
                s.toolbar.hidden = !s.toolbar.hidden;
                s.bar.editing = false;
                s.menu_open = None;
                s.menu_sub = None;
                let h = views::band_h(s);
                lift_windows(s, if s.toolbar.hidden { -h } else { h });
            }
        }
        if sw != Switch::Hide {
            s.toolbar.save();
        }
        self.invalidate();
    }

    /// The toolbar editor on or off (spec: ui/toolbar-menu.md Â§8): Toolbars â–¸ Edit, the palette's Done. While it is on,
    /// each row starts with a grip, each panel is one thing to drag, and the palette lies under the band, over the
    /// windows. A hidden toolbar comes back for it.
    pub fn toolbar_edit(&mut self, on: bool) {
        if on && self.state.toolbar.hidden {
            self.toolbar_switch(views::toolbar::Switch::Hide);
        }
        let s = &mut self.state;
        s.bar.editing = on;
        if on {
            s.bar.user = crate::toolbar::user_presets();
        }
        s.menu_open = None;
        s.menu_sub = None;
        self.invalidate();
    }

    /// Puts layout `l` on the toolbar and keeps it (`settings.txt`). When the band's height changes (one row or two),
    /// the workspace's top moves with it, the floating windows too.
    pub(in crate::app) fn set_toolbar_layout(&mut self, l: crate::toolbar::Layout) {
        let s = &mut self.state;
        let before = views::band_h(s);
        s.bar.layout = l;
        s.bar.layout.save();
        let dy = views::band_h(s) - before;
        if !s.toolbar.hidden && dy != 0.0 {
            lift_windows(s, dy);
        }
        self.invalidate();
    }

    /// A press on the toolbar editor (a click for the rows and Done, `acts_on_release`): a panel, a tile, the logo or a
    /// grip starts a drag (`bar_drop` lands it); the preset name opens the preset menu.
    pub(in crate::app) fn bar_hit(&mut self, h: crate::toolbar::BarHit) {
        use crate::toolbar::{BarDrag, BarHit, Moving};
        let (x, y) = self.mouse;
        let r = self
            .top_hit(x, y)
            .map_or(Rect::new(x, y, 0.0, 0.0), |h| h.rect);
        let k = views::band_k(&self.state);
        let moving = match h {
            BarHit::Item(row, i) => Moving::Item(row, i),
            BarHit::Tile(t) => Moving::Tile(t),
            BarHit::Logo => Moving::Logo,
            BarHit::Grip(row) => Moving::Row(row),
            BarHit::Presets => {
                self.state.bar.user = crate::toolbar::user_presets();
                self.state.playlist.popup = Some(views::menus::editor_presets_popup(
                    &self.state,
                    r.x,
                    r.bottom(),
                ));
                return self.invalidate();
            }
            BarHit::Rows(n) => {
                let mut l = self.state.bar.layout.clone();
                l.set_rows(n);
                return self.set_toolbar_layout(l);
            }
            BarHit::Done => return self.toolbar_edit(false),
            BarHit::Palette => return,
        };
        self.drag = Some(Drag::Bar(BarDrag {
            moving,
            grab: ((x - r.x) / k, (y - r.y) / k),
        }));
        self.invalidate();
    }

    /// An editor drag let go: the panel moves, comes off onto the palette or goes onto the toolbar; a row swaps places
    /// with the other (spec: ui/toolbar-menu.md Â§8).
    pub(in crate::app) fn bar_drop(&mut self, d: crate::toolbar::BarDrag) {
        let width = self.state.screen.0 / views::band_k(&self.state);
        let p = views::toolbar::palette(&self.state, width).rect;
        let to = crate::toolbar::drop_at(
            &self.state.bar,
            width,
            &d,
            self.band_mouse(),
            (p.y, p.bottom()),
        );
        let mut l = self.state.bar.layout.clone();
        if crate::toolbar::apply(&mut l, &d, to) {
            self.set_toolbar_layout(l);
        }
        self.invalidate();
    }

    /// A toolbar preset picked in the Toolbars menu or the editor's preset menu: its layout goes on the toolbar.
    pub fn toolbar_preset(&mut self, id: crate::toolbar::PresetId) {
        use crate::toolbar::{Layout, PresetId, PRESETS};
        let l = match &id {
            PresetId::Factory(i) => PRESETS.get(*i).map(|p| p.layout()),
            PresetId::User(path) => std::fs::read_to_string(path)
                .ok()
                .and_then(|t| Layout::parse(&t)),
        };
        match l {
            Some(l) => {
                self.set_toolbar_layout(l);
                self.state.message = Some(format!("Toolbar preset: {}", self.state.bar.name()));
            }
            None => self.state.message = Some("The toolbar preset could not be read".into()),
        }
        self.invalidate();
    }

    /// The editor's Save preset as...: the save dialog in the user folder's `Toolbar presets` (`toolbar_saved` writes
    /// the file).
    pub fn toolbar_save_as(&mut self) {
        use crate::filedlg::{FileDlg, Mode};
        use crate::toolbar::EXT;
        let Some(dir) = crate::toolbar::user_dir() else {
            self.state.message = Some("Toolbar presets need a user folder".into());
            return;
        };
        let _ = std::fs::create_dir_all(&dir);
        let start = self
            .state
            .bar
            .user_current()
            .map_or_else(|| "My toolbar".to_string(), |p| p.name.clone());
        let dlg = FileDlg::new(
            Mode::Save,
            "Save toolbar preset as",
            "toolbar preset",
            crate::dialog::Then::SaveToolbarPreset,
        )
        .filter("Haze toolbar preset", &[EXT])
        .start(Some(&dir))
        .name(&format!("{start}.{EXT}"));
        self.file_dialog(dlg);
    }

    /// The toolbar's layout written to `path`, chosen in the save dialog; it is then listed with the user's presets.
    pub(in crate::app) fn toolbar_saved(&mut self, path: PathBuf) {
        self.state.message = Some(
            match crate::toolbar::write_preset(&path, &self.state.bar.layout) {
                Ok(p) => format!("Toolbar preset saved: {}", crate::toolbar::preset_name(&p)),
                Err(e) => format!("Toolbar preset not saved: {e}"),
            },
        );
        self.state.bar.user = crate::toolbar::user_presets();
        self.invalidate();
    }

    /// The editor's Delete preset: asks first. Only a user preset with the current layout can go.
    pub fn toolbar_delete(&mut self) {
        use crate::dialog::{Answer, Kind, Msg, Then};
        if self.state.bar.layout.factory().is_some() {
            return;
        }
        let Some(p) = self.state.bar.user_current().cloned() else {
            return;
        };
        let text = vec![
            ("Delete the toolbar preset ".to_string(), false),
            (p.name, true),
            ("?".to_string(), false),
        ];
        self.show_msg(Msg::new(
            Kind::Question,
            "Delete preset",
            text,
            &[Answer::Yes, Answer::No],
            Then::DeleteToolbarPreset(p.path),
        ));
    }

    /// The delete question answered Yes: the preset's file goes. The layout stays on the toolbar.
    pub(in crate::app) fn toolbar_deleted(&mut self, path: PathBuf) {
        self.state.message = Some(match std::fs::remove_file(&path) {
            Ok(()) => format!(
                "Toolbar preset deleted: {}",
                crate::toolbar::preset_name(&path)
            ),
            Err(e) => format!("Toolbar preset not deleted: {e}"),
        });
        self.state.bar.user = crate::toolbar::user_presets();
        self.invalidate();
    }
}

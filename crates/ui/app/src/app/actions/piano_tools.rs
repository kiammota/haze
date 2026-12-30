// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl App {
    // ---------------------------------------------------------------- Strum dialog (spec: ui/piano-strum.md)

    /// Tools ▸ Strum… and Alt+S: open the dialog in front (centred over the main window the first time, then where it
    /// was left) on the piano roll's notes, previewing the settings last accepted (§1). Open already: to the front.
    pub fn open_strum(&mut self) {
        let s = &mut self.state;
        if !s.shown(Win::Strum) {
            if !s.strum.placed {
                let (w, h) = views::strum::SIZE;
                s.strum.pos = (
                    ((s.screen.0 - w) / 2.0).max(0.0).round(),
                    ((s.screen.1 - h) / 2.0).max(views::work_y(s)).round(),
                );
                s.strum.placed = true;
            }
            crate::strum::open(s);
        }
        s.raise(Win::Strum);
        self.invalidate();
    }

    pub(in crate::app) fn strum_act(&mut self, a: crate::strum::Act) {
        let s = &mut self.state;
        if a == crate::strum::Act::Accept {
            s.message = Some(crate::strum::accept(s));
            s.hide(Win::Strum);
        } else {
            crate::strum::act(s, a);
        }
        self.invalidate();
    }

    // ---------------------------------------------------------------- Note properties (spec: ui/piano-note-properties.md)

    /// A double-click on note `i`: the Note properties window opens in front on it, or on the selection when `i` is in
    /// it (§2); centred over the main window the first time, then where it was left. Open on other notes already: their
    /// changes are kept as they would be by Accept.
    pub fn open_note_props(&mut self, i: usize) {
        let s = &mut self.state;
        self.drag = None;
        if s.note_props.is_open() {
            s.message = Some(crate::note_props::accept(s));
        }
        if !s.note_props.placed {
            let (w, h) = views::note_props::SIZE; // centred as the full window, Step properties or not
            s.note_props.pos = (
                ((s.screen.0 - w) / 2.0).max(0.0).round(),
                ((s.screen.1 - h) / 2.0).max(views::work_y(s)).round(),
            );
            s.note_props.placed = true;
        }
        if crate::note_props::open(s, i) {
            s.raise(Win::NoteProps);
        }
        self.invalidate();
    }

    pub(in crate::app) fn note_props_act(&mut self, a: crate::note_props::Act) {
        let s = &mut self.state;
        if a == crate::note_props::Act::Accept {
            s.message = Some(crate::note_props::accept(s));
            s.hide(Win::NoteProps);
        } else {
            crate::note_props::act(s, a);
        }
        self.invalidate();
    }

    // ---------------------------------------------------------------- Arpeggiate dialog (spec: ui/piano-arpeggiate.md)

    /// Tools ▸ Arpeggiate… and Alt+A: open the dialog in front (centred over the main window the first time, then where
    /// it was left) on the piano roll's notes, previewing the settings last accepted (§1). Open already: to the front.
    pub fn open_arp(&mut self) {
        let s = &mut self.state;
        if !s.shown(Win::Arp) {
            if !s.arp.placed {
                let (w, h) = views::arpeggiate::SIZE;
                s.arp.pos = (
                    ((s.screen.0 - w) / 2.0).max(0.0).round(),
                    ((s.screen.1 - h) / 2.0).max(views::work_y(s)).round(),
                );
                s.arp.placed = true;
            }
            crate::arpeggiate::open(s);
        }
        s.raise(Win::Arp);
        self.invalidate();
    }

    pub(in crate::app) fn arp_act(&mut self, a: crate::arpeggiate::Act) {
        use crate::arpeggiate::{self as arp, Act, Menu};
        let s = &mut self.state;
        match a {
            Act::Accept => {
                s.message = Some(arp::accept(s));
                s.hide(Win::Arp);
            }
            Act::Folder => {
                let dir = s
                    .arp
                    .pattern
                    .path
                    .as_ref()
                    .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
                    .unwrap_or_else(arp::folder);
                let dlg = crate::filedlg::FileDlg::new(
                    crate::filedlg::Mode::Open,
                    "Load arpeggiator pattern",
                    "arpeggiator",
                    crate::dialog::Then::ArpPattern,
                )
                .filter("Score", &["fsc"])
                .start(Some(&dir));
                self.file_dialog(dlg);
            }
            Act::Menu(m) => {
                let items = match m {
                    Menu::Pattern => arp::pattern_menu(&s.arp.pattern, &arp::folder()),
                    m => arp::option_menu(&s.arp.set, m),
                };
                let (x, y) = self.mouse;
                self.state.playlist.popup = Some(crate::playlist::Popup {
                    x,
                    y,
                    items,
                    sub: None,
                    scroll: [0; 2],
                });
            }
            a => arp::act(s, a),
        }
        self.invalidate();
    }

    /// A template or duration mode picked for the Quantize dialog (its menus, its file dialog).
    pub fn quant_command(&mut self, c: crate::quantize::QCmd) {
        if let Some(m) = crate::piano_dlg::quant_cmd(&mut self.state, c) {
            self.state.message = Some(m);
        }
        self.invalidate();
    }

    /// A pattern picked for the Chop dialog (its ▸ menu, its file dialog); None is the built-in Default.
    pub fn chop_command(&mut self, p: Option<std::path::PathBuf>) {
        if let Some(m) = crate::piano_dlg::chop_cmd(&mut self.state, p) {
            self.state.message = Some(m);
        }
        self.invalidate();
    }

    /// A pattern, direction or sync picked for the Arpeggiate dialog (its menus, its file dialog).
    pub fn arp_command(&mut self, c: crate::arpeggiate::ACmd) {
        if let Some(m) = crate::arpeggiate::command(&mut self.state, c) {
            self.state.message = Some(m);
        }
        self.invalidate();
    }

    // ---------------------------------------------------------------- Flam, Flip and Scale levels dialogs

    /// Tools ▸ Flam… (Alt+F), Claw machine… (Alt+W), Flip… (Alt+Y), Scale levels… (Alt+X), Limit… (Alt+K), LFO…
    /// (Alt+O), Quantize… (Alt+Q) and Chop… (Alt+U): open the dialog in front (centred over the main
    /// window the first time, then where it was left) on the piano roll's notes, previewing the settings last accepted.
    /// Another of these dialogs open: its preview is put back and the window shows this one. Scale levels does not open
    /// on a channel control lane (spec: ui/piano-level-scaling.md §4).
    pub fn open_piano_tool(&mut self, tool: crate::piano_dlg::Tool) {
        let s = &mut self.state;
        if tool == crate::piano_dlg::Tool::Levels && s.piano.lane.is_channel() {
            s.message = Some("Scale levels: show a note property in the Control lane first".into());
            self.invalidate();
            return;
        }
        if !(s.shown(Win::PianoDlg) && s.piano_dlg.tool == tool) {
            let i = tool.index();
            if !s.piano_dlg.placed[i] {
                let (w, h) = views::piano_dlg::size(&s.piano_dlg, tool);
                s.piano_dlg.pos[i] = (
                    ((s.screen.0 - w) / 2.0).max(0.0).round(),
                    ((s.screen.1 - h) / 2.0).max(views::work_y(s)).round(),
                );
                s.piano_dlg.placed[i] = true;
                if tool == crate::piano_dlg::Tool::Limit {
                    s.piano_dlg.kb_scroll = crate::piano_dlg::KB_HOME;
                }
            }
            crate::piano_dlg::open(s, tool);
        }
        s.raise(Win::PianoDlg);
        self.invalidate();
    }

    pub(in crate::app) fn piano_dlg_act(&mut self, a: crate::piano_dlg::Act) {
        use crate::piano_dlg::{self as dlg, Act};
        let s = &mut self.state;
        match a {
            Act::Accept => {
                s.message = Some(dlg::accept(s));
                s.hide(Win::PianoDlg);
            }
            Act::Options
            | Act::KeyMenu
            | Act::ScaleMenu
            | Act::SnapMenu
            | Act::PeriodMenu
            | Act::TrashMenu
            | Act::ShapeMenu
            | Act::TemplateMenu
            | Act::DurMenu => {
                let (x, y) = self.mouse;
                let items = match a {
                    Act::KeyMenu => dlg::key_menu(dlg::key_scale(&s.piano_dlg).0),
                    Act::ScaleMenu => dlg::scale_menu(dlg::key_scale(&s.piano_dlg).1),
                    Act::SnapMenu => dlg::snap_menu(&s.piano_dlg.limit),
                    Act::PeriodMenu => dlg::period_menu(&s.piano_dlg.claw),
                    Act::TrashMenu => dlg::trash_menu(&s.piano_dlg.claw),
                    Act::ShapeMenu => dlg::shape_menu(&s.piano_dlg.lfo),
                    Act::TemplateMenu if s.piano_dlg.tool == dlg::Tool::Chop => {
                        crate::chop::pattern_menu(&s.piano_dlg.chop_pat.0, &crate::chop::folder())
                    }
                    Act::TemplateMenu => crate::quantize::template_menu(
                        &s.piano_dlg.quant_tpl.0,
                        &crate::quantize::folder(),
                    ),
                    Act::DurMenu => crate::quantize::mode_menu(&s.piano_dlg.quant),
                    _ => dlg::options_menu(),
                };
                s.playlist.popup = Some(crate::playlist::Popup {
                    x,
                    y,
                    items,
                    sub: None,
                    scroll: [0; 2],
                });
            }
            Act::TemplateFolder => {
                let chop = s.piano_dlg.tool == dlg::Tool::Chop;
                let (cur, home) = if chop {
                    (&s.piano_dlg.chop_pat.0, crate::chop::folder())
                } else {
                    (&s.piano_dlg.quant_tpl.0, crate::quantize::folder())
                };
                let dir = cur
                    .path
                    .as_ref()
                    .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
                    .unwrap_or(home);
                let (title, key, then) = if chop {
                    (
                        "Load chopping pattern",
                        "chopper",
                        crate::dialog::Then::ChopPattern,
                    )
                } else {
                    (
                        "Load quantize template",
                        "quantizer",
                        crate::dialog::Then::QuantTemplate,
                    )
                };
                let dlg =
                    crate::filedlg::FileDlg::new(crate::filedlg::Mode::Open, title, key, then)
                        .filter("Score", &["fsc"])
                        .start(Some(&dir));
                self.file_dialog(dlg);
            }
            Act::Keys => {
                let k = views::piano_dlg::kb_key(s, self.mouse.0, self.mouse.1, false);
                dlg::set_green(s, k);
                self.drag = Some(Drag::LimitKeys);
            }
            Act::Ruler => {
                let k = views::piano_dlg::kb_key(s, self.mouse.0, self.mouse.1, true);
                let high = dlg::nearer_end(s, k);
                dlg::set_end(s, high, k);
                self.drag = Some(Drag::LimitEnd { high });
            }
            // A press beside the handle brings its middle under the mouse first.
            Act::Scroll => {
                let h = views::piano_dlg::kb_handle(s);
                let dx = if h.outset(2.0).contains(self.mouse.0, self.mouse.1) {
                    self.mouse.0 - h.x
                } else {
                    h.w / 2.0
                };
                self.limit_scroll_handle(self.mouse.0 - dx);
                self.drag = Some(Drag::LimitScroll { dx });
            }
            a => dlg::act(s, a),
        }
        self.invalidate();
    }

    /// Scroll the Limit dialog's keyboard so its scroll bar's handle starts at screen `x`.
    pub(in crate::app) fn limit_scroll_handle(&mut self, x: f32) {
        let s = &mut self.state;
        let h = views::piano_dlg::kb_handle(s);
        let to = s.piano_dlg.kb_scroll + (x - h.x) * views::piano_dlg::kb_scroll_per_px();
        s.piano_dlg.kb_scroll = to.clamp(0.0, crate::piano_dlg::kb_max()).round();
        self.invalidate();
    }

    /// A preset picked from the Flam dialog's Options ▸ menu (spec: ui/piano-flam.md §5).
    pub fn flam_preset(&mut self, p: crate::flam::Preset) {
        crate::piano_dlg::preset(&mut self.state, p);
        self.invalidate();
    }

    // ---------------------------------------------------------------- Tempo tapper (spec: ui/tempo-tapper.md)

    /// VIEW > Tempo tapper and Ctrl+F5: open it (or bring it to the front), centred over the main window the first
    /// time and then where it was left, also in later runs (`layout`); close it when it is in front (§1, §8).
    pub(crate) fn toggle_tapper(&mut self) {
        let s = &mut self.state;
        if s.shown(Win::Tapper) && s.in_front(Win::Tapper) {
            s.hide(Win::Tapper);
        } else {
            if !s.tapper.placed {
                let (w, h) = views::tapper::SIZE;
                s.tapper.pos = (
                    ((s.screen.0 - w) / 2.0).max(0.0).round(),
                    ((s.screen.1 - h) / 2.0).max(views::work_y(s)).round(),
                );
                s.tapper.placed = true;
            }
            s.raise(Win::Tapper);
        }
        self.invalidate();
    }

    pub(in crate::app) fn tapper_act(&mut self, a: crate::tapper::TapAct) {
        use crate::tapper::TapAct;
        match a {
            TapAct::Pad => {
                let t = self.state.tapper.clock();
                self.tap(t);
            }
            // Turning Apply tempo on writes the tempo on the pad to the project at once (§5).
            TapAct::Apply => {
                if crate::tapper::toggle_apply()
                    && let Some(bpm) = self.state.tapper.count.tempo()
                {
                    self.tempo_edit(bpm, None);
                }
            }
            // Held while playing (§6): the engine runs 2 % slower / faster until the release; stopped, it does nothing.
            TapAct::Nudge(n) => {
                if self.state.session.transport.playing() && !self.state.session.transport.paused()
                {
                    crate::transport::nudge_flag()
                        .store(n.signum(), std::sync::atomic::Ordering::Relaxed);
                }
            }
        }
        self.damage_win(Win::Tapper);
    }

    pub fn piano_geom(&self) -> Option<Geom> {
        self.piano_grid.map(|g| Geom::new(&self.state, g))
    }

    /// A press on the piano roll's splitter: drags it; a double click hides / brings back the event panel (spec:
    /// ui/event-panel-splitter.md §2).
    pub(in crate::app) fn piano_split_press(&mut self) {
        let now = crate::anim::now();
        let p = &mut self.state.piano;
        let double = p
            .split_click
            .is_some_and(|t| now.duration_since(t).as_millis() < 400);
        p.split_click = if double { None } else { Some(now) };
        if double {
            p.split = p.split.toggled();
            crate::piano_split::save(p.split);
            return self.damage_piano();
        }
        let band = self
            .hits
            .iter()
            .find(|h| h.action == Action::PianoSplitter)
            .map(|h| h.rect);
        if let (Some(band), Some(g), Some(panel)) = (band, self.piano_grid, self.piano_panel) {
            let h = panel.bottom() - g.y - crate::piano_split::BAND;
            self.drag = Some(Drag::PianoSplit {
                dy: self.mouse.1 - band.y,
                top: g.y,
                h,
            });
        }
    }

    /// A row of a menu is about to act: where it is, for the ghost it leaves if that closes the menu (spec:
    /// ui/animations.md §4.2).
    pub(in crate::app) fn note_chosen_row(&mut self, a: &Action) {
        use crate::motion::Slot;
        let slot = match a {
            Action::MenuItem(..) => Slot::Dropdown,
            Action::PlPopup(_) => Slot::Popup,
            Action::PlPopupSub(_) => Slot::Sub,
            _ => return,
        };
        if let Some(h) = self.hits.iter().rev().find(|h| h.action == *a) {
            self.state.motion.get_mut().chose(slot, h.rect);
        }
    }
}

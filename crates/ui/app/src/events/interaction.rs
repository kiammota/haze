// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Route window input and commands to the event editor.

use super::*;

impl App {
    /// Edit automation on a control's menu: the editor shows that control's events in the current pattern, centred over
    /// the main window the first time (then where it was left), in front (§1).
    pub fn edit_events(
        &mut self,
        target: u32,
        name: &str,
        value: f64,
        range: Option<(f64, f64)>,
    ) -> Option<String> {
        let s = &mut self.state;
        if !open(s, target, name, value, range) {
            return None;
        }
        // A second window left from before the editor closed is not brought back.
        if !s.shown(Win::Events) {
            s.events_back = None;
        }
        if !s.events.placed {
            let (w, h) = crate::views::events::SIZE;
            s.events.pos = (
                ((s.screen.0 - w) / 2.0).max(0.0).round(),
                ((s.screen.1 - h) / 2.0)
                    .max(crate::views::work_y(s))
                    .round(),
            );
            s.events.placed = true;
        }
        s.raise(Win::Events);
        self.invalidate();
        None
    }

    /// Edit automation in a window (§3a; Haze's design after the original's "Edit events in new window"): a
    /// second editor window on the control, in front, 30 px right of and below the editor showing, which keeps its
    /// control and goes behind. With no editor showing, this is Edit automation. A second window already open gives
    /// way: there are two at most.
    pub fn edit_events_window(
        &mut self,
        target: u32,
        name: &str,
        value: f64,
        range: Option<(f64, f64)>,
    ) -> Option<String> {
        if !self.state.shown(Win::Events) {
            return self.edit_events(target, name, value, range);
        }
        let s = &mut self.state;
        let first = &s.events;
        let mut e = EventsUi {
            pos: (first.pos.0 + 30.0, first.pos.1 + 30.0),
            placed: true,
            tool: first.tool,
            px_per_beat: first.px_per_beat,
            relocate: first.relocate,
            ..EventsUi::default()
        };
        if !open_in(&mut e, target, name, value, range) {
            return None;
        }
        e.clipboard = s.events.clipboard.take();
        s.events_back = Some(std::mem::replace(&mut s.events, e));
        s.raise(Win::Events);
        self.invalidate();
        None
    }

    /// A click on the editor behind (§3a): the two editors change places, the clipboard staying with the one in front.
    fn events_front(&mut self) {
        let s = &mut self.state;
        let Some(back) = s.events_back.as_mut() else {
            return;
        };
        std::mem::swap(&mut s.events, back);
        std::mem::swap(&mut s.events.clipboard, &mut back.clipboard);
        s.raise(Win::Events);
        self.damage_win(Win::Events);
    }

    /// A control of the window, pressed.
    pub fn events_act(&mut self, a: EvAct) {
        match a {
            EvAct::Menu => {
                let r = crate::views::events::rect(&self.state);
                self.state.playlist.popup = Some(menu(&self.state, r.x + 8.0, r.y + 58.0));
                return self.invalidate();
            }
            EvAct::Tool(t) => self.state.events.tool = t,
            EvAct::Ruler => self.events_press(false, true),
            EvAct::Graph => self.events_press(false, false),
            EvAct::Front => return self.events_front(),
        }
        self.damage_win(Win::Events);
    }

    /// A press on the graph (`right`: the right button) or the ruler (`ruler`): a stroke starts (§3).
    pub fn events_press(&mut self, right: bool, ruler: bool) {
        let (x, y) = self.mouse;
        let ctrl = self.ctrl;
        let s = &mut self.state;
        let alt = self.alt || s.events.tool == Tool::Paint;
        let tick = snapped(s, crate::views::events::tick_at(s, x), alt);
        let level = crate::views::events::level_at(s, y);
        let stroke = if ruler || ctrl || (!right && s.events.tool == Tool::Select) {
            s.events.sel = None;
            Stroke::Select(tick)
        } else if s.events.tool == Tool::Zoom {
            if right {
                zoom_about(s, 1.0 / ZOOM_STEP, x);
                self.damage_win(Win::Events);
                return;
            }
            let anchor = crate::views::events::tick_at(s, x).max(0.0) as u32;
            Stroke::Zoom(anchor, s.events.sel.take())
        } else if s.events.tool == Tool::Interpolate {
            s.events.line = Some(((tick, level), (tick, level)));
            Stroke::Interpolate(right)
        } else if right {
            s.events.line = Some(((tick, level), (tick, level)));
            Stroke::Line
        } else if s.events.tool == Tool::Erase {
            piano::snapshot_as(&mut s.session, EDIT);
            let u = unit(s, alt);
            erase(s, tick, tick + u - 1);
            Stroke::Erase(tick)
        } else {
            piano::snapshot_as(&mut s.session, EDIT);
            let u = unit(s, alt);
            draw(s, (tick, level), (tick, level), u);
            Stroke::Draw((tick, level))
        };
        self.drag = Some(crate::app::Drag::Events(stroke));
        self.damage_win(Win::Events);
    }

    /// The mouse moved during a stroke.
    pub fn events_drag(&mut self, stroke: Stroke, x: f32, y: f32) {
        let s = &mut self.state;
        let alt = self.alt || s.events.tool == Tool::Paint;
        let tick = snapped(s, crate::views::events::tick_at(s, x), alt);
        let level = crate::views::events::level_at(s, y);
        let u = unit(s, alt);
        let next = match stroke {
            Stroke::Draw(last) => {
                draw(s, last, (tick, level), u);
                Stroke::Draw((tick, level))
            }
            Stroke::Erase(last) => {
                erase(s, last.min(tick), last.max(tick) + u - 1);
                Stroke::Erase(tick)
            }
            Stroke::Select(anchor) => {
                s.events.sel = Some((anchor.min(tick), anchor.max(tick) + u));
                stroke
            }
            // The stretch shows as the selection until the button goes up.
            Stroke::Zoom(anchor, _) => {
                let t = crate::views::events::tick_at(s, x).max(0.0) as u32;
                s.events.sel = Some((anchor.min(t), anchor.max(t)));
                stroke
            }
            Stroke::Line | Stroke::Interpolate(_) => {
                if let Some(l) = &mut s.events.line {
                    l.1 = (tick, level);
                }
                stroke
            }
        };
        self.drag = Some(crate::app::Drag::Events(next));
        self.damage_win(Win::Events);
    }

    /// The button went up: a line is drawn, or the events under it interpolated (one undo step).
    pub fn events_release(&mut self, stroke: Stroke) {
        let s = &mut self.state;
        let alt = self.alt || s.events.tool == Tool::Paint;
        // Zoom: a drag of 4 px or more zooms on its stretch, a click zooms in about it; the selection comes back.
        if let Stroke::Zoom(anchor, kept) = stroke {
            let dragged = s.events.sel.take().filter(|(a, b)| {
                let px = f64::from(s.events.px_per_beat) / f64::from(s.session.project.ppq.max(4));
                f64::from(b - a) * px >= 4.0
            });
            match dragged {
                Some(r) => {
                    s.events.sel = Some(r);
                    zoom_selection(s);
                }
                None => {
                    let x = crate::views::events::x_of(s, f64::from(anchor));
                    zoom_about(s, ZOOM_STEP, x);
                }
            }
            s.events.sel = kept;
            self.damage_win(Win::Events);
            return;
        }
        let line = match stroke {
            Stroke::Line | Stroke::Interpolate(_) => s.events.line.take(),
            _ => return,
        };
        if let Some((a, b)) = line {
            piano::snapshot_as(&mut s.session, EDIT);
            match stroke {
                Stroke::Interpolate(smooth) => {
                    interpolate(s, a, b, smooth);
                }
                _ => {
                    let u = unit(s, alt);
                    draw(s, a, b, u);
                }
            }
        }
        self.damage_win(Win::Events);
    }

    /// The menu's entries (§4).
    pub fn events_cmd(&mut self, c: EvCmd) -> Option<String> {
        let s = &mut self.state;
        let m = match c {
            EvCmd::Copy => {
                copy(s);
                None
            }
            EvCmd::Cut => {
                if copy(s) {
                    piano::snapshot_as(&mut s.session, EDIT);
                    delete(s);
                }
                None
            }
            EvCmd::Paste => {
                if s.events.clipboard.is_some() {
                    piano::snapshot_as(&mut s.session, EDIT);
                    paste(s);
                }
                None
            }
            EvCmd::SelectAll => {
                select_all(s);
                None
            }
            EvCmd::Delete => {
                piano::snapshot_as(&mut s.session, EDIT);
                delete(s);
                None
            }
            EvCmd::InsertValue => {
                piano::snapshot_as(&mut s.session, EDIT);
                insert_value(s);
                None
            }
            EvCmd::Duplicate => {
                piano::snapshot_as(&mut s.session, EDIT);
                duplicate(s);
                None
            }
            EvCmd::InsertSpace | EvCmd::DeleteSpace => {
                if s.events.sel.is_some() {
                    piano::snapshot_as(&mut s.session, EDIT);
                    space(s, c == EvCmd::InsertSpace);
                }
                None
            }
            EvCmd::SelectPrev | EvCmd::SelectNext => {
                select_step(s, c == EvCmd::SelectNext);
                None
            }
            EvCmd::Relocate => {
                s.events.relocate = !s.events.relocate;
                Some(format!(
                    "Relocate events {}",
                    if s.events.relocate { "on" } else { "off" }
                ))
            }
            EvCmd::ZoomIn | EvCmd::ZoomOut => {
                zoom(
                    s,
                    if c == EvCmd::ZoomIn {
                        ZOOM_STEP
                    } else {
                        1.0 / ZOOM_STEP
                    },
                );
                None
            }
            EvCmd::ZoomSelection => {
                zoom_selection(s);
                None
            }
            EvCmd::ScaleLevels | EvCmd::Lfo => {
                let tool = if c == EvCmd::Lfo {
                    crate::piano_dlg::Tool::Lfo
                } else {
                    crate::piano_dlg::Tool::Levels
                };
                self.open_events_tool(tool);
                None
            }
            EvCmd::TurnIntoClip => turn_into_clip(s),
        };
        self.invalidate();
        m
    }

    /// Tools ▸ Scale levels / LFO: the piano roll's dialog, where it was last left (centred the first time), on the
    /// control's events (§4).
    fn open_events_tool(&mut self, tool: crate::piano_dlg::Tool) {
        let s = &mut self.state;
        let i = tool.index();
        if !s.piano_dlg.placed[i] {
            let (w, h) = crate::views::piano_dlg::size(&s.piano_dlg, tool);
            s.piano_dlg.pos[i] = (
                ((s.screen.0 - w) / 2.0).max(0.0).round(),
                ((s.screen.1 - h) / 2.0)
                    .max(crate::views::work_y(s))
                    .round(),
            );
            s.piano_dlg.placed[i] = true;
        }
        crate::piano_dlg::open_events(s, tool);
        s.raise(Win::PianoDlg);
    }

    /// The editor's keys while it is in front (§4): Del, Ctrl+X / C / V, Ctrl+A, Ctrl+I, Ctrl+B, Ctrl+Ins / Del,
    /// Ctrl+Left / Right, PgUp / PgDn, Shift+5.
    pub fn events_key(&mut self, key: &crate::keys::Key, ctrl: bool, alt: bool) -> bool {
        use crate::keys::{Key, NamedKey};
        let shift = self.shift;
        let c = match key {
            Key::Named(NamedKey::ArrowLeft) if ctrl && !alt => EvCmd::SelectPrev,
            Key::Named(NamedKey::ArrowRight) if ctrl && !alt => EvCmd::SelectNext,
            Key::Named(NamedKey::PageUp) if !ctrl && !alt => EvCmd::ZoomIn,
            Key::Named(NamedKey::PageDown) if !ctrl && !alt => EvCmd::ZoomOut,
            _ if shift && !ctrl && !alt && self.shift_digit(key, 5) => EvCmd::ZoomSelection,
            Key::Named(NamedKey::Delete) if !ctrl && !alt => EvCmd::Delete,
            Key::Named(NamedKey::Delete) if ctrl && !alt => EvCmd::DeleteSpace,
            Key::Named(NamedKey::Insert) if ctrl && !alt => EvCmd::InsertSpace,
            Key::Character(c) if ctrl && !alt && c.eq_ignore_ascii_case("b") => EvCmd::Duplicate,
            Key::Character(c) if ctrl && !alt && c.eq_ignore_ascii_case("x") => EvCmd::Cut,
            Key::Character(c) if ctrl && !alt && c.eq_ignore_ascii_case("c") => EvCmd::Copy,
            Key::Character(c) if ctrl && !alt && c.eq_ignore_ascii_case("v") => EvCmd::Paste,
            Key::Character(c) if ctrl && !alt && c.eq_ignore_ascii_case("a") => EvCmd::SelectAll,
            Key::Character(c) if ctrl && !alt && c.eq_ignore_ascii_case("i") => EvCmd::InsertValue,
            Key::Character(c) if ctrl && !alt && c.eq_ignore_ascii_case("l") => EvCmd::Lfo,
            // Z: the Zoom tool (the original's key).
            Key::Character(c) if !ctrl && !alt && !shift && c.eq_ignore_ascii_case("z") => {
                self.state.events.tool = Tool::Zoom;
                return true;
            }
            _ => return false,
        };
        if let Some(m) = self.events_cmd(c) {
            self.say(m);
        }
        true
    }

    /// The wheel over the graph or the ruler: it scrolls time, a beat a notch; with Ctrl it zooms about the mouse.
    pub fn events_wheel(&mut self, d: f32, ctrl: bool) {
        let x = self.mouse.0;
        let s = &mut self.state;
        let ppq = f64::from(s.session.project.ppq.max(4));
        if ctrl {
            let at = crate::views::events::tick_at(s, x);
            s.events.px_per_beat = (s.events.px_per_beat * 1.25f32.powf(d)).clamp(ZOOM.0, ZOOM.1);
            let back = crate::views::events::tick_at(s, x) - s.events.scroll;
            s.events.scroll = (at - back).max(0.0);
        } else {
            s.events.scroll = (s.events.scroll - f64::from(d) * ppq).max(0.0);
        }
        self.damage_win(Win::Events);
    }
}

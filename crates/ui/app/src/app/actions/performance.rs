// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl App {
    /// Opens the Plugin performance monitor (or brings it to the front), in the middle of the workspace the first
    /// time (spec: ui/plugin-performance.md §1).
    pub(in crate::app) fn open_perf(&mut self) {
        let s = &mut self.state;
        if !s.perf.placed {
            let w = s.work_rect();
            let (pw, ph) = views::perf::SIZE;
            s.perf.pos = (
                (w.x + (w.w - pw) / 2.0).max(0.0).round(),
                (w.y + (w.h - ph) / 2.0).max(views::work_y(s)).round(),
            );
            s.perf.placed = true;
        }
        if !s.shown(Win::Perf) {
            s.perf.reset();
            let src = self.perf_sources();
            self.state.perf.read(std::time::Instant::now(), src);
        }
        self.state.raise(Win::Perf);
        self.invalidate();
    }

    /// VIEW > Plugin performance monitor and the panel menu's entry: open it, or close it when it is in front.
    pub(in crate::app) fn toggle_perf(&mut self) {
        if self.state.shown(Win::Perf) && self.state.in_front(Win::Perf) {
            self.close_perf();
        } else {
            self.open_perf();
        }
    }

    /// Every hosted instance for the monitor, rack rows then mixer slots.
    pub fn perf_sources(&self) -> Vec<crate::perf::Source> {
        let p = &self.state.session.project;
        self.state
            .session
            .plugins
            .hosted
            .iter()
            .map(|(&key, h)| {
                let (synth, place) = match crate::plugins::fx_of(key) {
                    None if key >= crate::plugins::MEMBER_KEY => {
                        (false, self.member_place(key).unwrap_or_default())
                    }
                    None => (
                        true,
                        p.channels.get(key).map_or_else(
                            || format!("Channel {}", key + 1),
                            |c| {
                                c.name
                                    .clone()
                                    .unwrap_or_else(|| format!("Channel {}", c.index + 1))
                            },
                        ),
                    ),
                    Some((0, slot)) => (false, format!("Master, slot {}", slot + 1)),
                    Some((track, slot)) => (false, format!("Bus {track}, slot {}", slot + 1)),
                };
                crate::perf::Source {
                    key,
                    name: h.name.clone(),
                    patch: self.state.session.plugins.preset_name(key),
                    place,
                    synth,
                    stopped: h.stopped(),
                    meter: h.meter.clone(),
                }
            })
            .collect()
    }

    pub(in crate::app) fn perf_act(&mut self, a: crate::perf::PerfAct) {
        use crate::perf::PerfAct;
        let p = &mut self.state.perf;
        match a {
            PerfAct::Sort(c) => p.sort_by(c),
            PerfAct::ResetOnTransport => p.reset_on_transport = !p.reset_on_transport,
            PerfAct::Freeze => p.freeze = !p.freeze,
            PerfAct::Find => p.finding = true,
            PerfAct::List => {}
            PerfAct::Row(i) => {
                let Some(key) = p.shown().get(i).map(|r| r.key) else {
                    return;
                };
                let now = crate::anim::now();
                let double = p
                    .last_click
                    .is_some_and(|(k, t)| k == key && now.duration_since(t).as_millis() < 400);
                p.last_click = if double { None } else { Some((key, now)) };
                if double {
                    // The channel's plugin window, or the mixer slot's.
                    match crate::plugins::fx_of(key) {
                        Some((track, slot)) => self.open_fx(track, slot),
                        None if key >= crate::plugins::MEMBER_KEY => {
                            self.state.message = self.open_member_key(key)
                        }
                        None => self.state.session.pending_open = Some(key),
                    }
                }
            }
        }
        self.damage_win(Win::Perf);
    }

    pub(in crate::app) fn perf_wheel(&mut self, notches: f32) {
        let fit = views::perf::rows_fit(&self.state);
        let p = &mut self.state.perf;
        let max = p.shown().len().saturating_sub(fit);
        p.scroll =
            (p.scroll.min(max) as f32 - (notches * 3.0).round()).clamp(0.0, max as f32) as usize;
    }

    /// Typing into the monitor's Find box. True when the key was taken.
    pub(crate) fn perf_key(
        &mut self,
        key: &crate::keys::Key,
        ctrl: bool,
        alt: bool,
        shift: bool,
    ) -> bool {
        use crate::keys::{Key, NamedKey};
        let s = &mut self.state;
        let p = &mut s.perf;
        match key {
            Key::Named(NamedKey::Escape) => {
                p.find.clear();
                p.finding = false;
                s.perf_find_cursor = 0;
                s.perf_find_anchor = None;
            }
            Key::Named(NamedKey::Enter) => p.finding = false,
            _ => {
                let outcome = crate::line_edit::handle_key(
                    &mut p.find,
                    &mut s.perf_find_cursor,
                    &mut s.perf_find_anchor,
                    key,
                    ctrl,
                    alt,
                    shift,
                );
                if !outcome.handled() {
                    return false;
                }
            }
        }
        p.scroll = 0;
        self.damage_win(Win::Perf);
        true
    }
}

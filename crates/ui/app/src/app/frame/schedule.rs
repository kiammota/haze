// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl App {
    // ---------------------------------------------------------------- CPU panel and Plugin performance monitor

    /// The CPU panel's right-click menu (spec: ui/main-window.md §13).
    pub(in crate::app) fn cpu_menu(&mut self, x: f32, y: f32) {
        use crate::cpu::{CpuCmd, Refresh};
        use crate::playlist::{Cmd, Mark, PItem, Popup};
        let c = &self.state.cpu;
        let refresh = Refresh::ALL
            .iter()
            .map(|&r| {
                PItem::new(r.label(), Cmd::Cpu(CpuCmd::Refresh(r)))
                    .mark(Mark::Radio(c.refresh == r))
            })
            .collect();
        let items = vec![
            PItem::sub("Refresh", refresh),
            PItem::sep(),
            PItem::new("View voice count", Cmd::Cpu(CpuCmd::Fps(false)))
                .mark(Mark::Radio(!c.fps_view)),
            PItem::new("View FPS", Cmd::Cpu(CpuCmd::Fps(true))).mark(Mark::Radio(c.fps_view)),
            PItem::new("Misc", Cmd::Cpu(CpuCmd::Misc)).mark(Mark::Check(c.misc)),
            PItem::sep(),
            PItem::new("Plugin performance monitor", Cmd::Cpu(CpuCmd::Monitor))
                .mark(Mark::Check(self.state.shown(Win::Perf))),
            PItem::new("Audio settings", Cmd::Cpu(CpuCmd::AudioSettings)),
        ];
        self.state.playlist.popup = Some(Popup {
            x,
            y,
            items,
            sub: None,
            scroll: [0; 2],
        });
    }

    /// The metronome button's right-click menu: the sound and the volume (spec: ui/metronome.md §2), and Recording
    /// precount (spec: ui/recording.md §3 "The metronome's menu").
    pub fn metronome_menu(&mut self, x: f32, y: f32) {
        use crate::playlist::{Cmd, Mark, PItem, Popup};
        use crate::record::{Opt, RecCmd};
        use engine::metronome::Sound;
        let now = crate::metronome::sound();
        let mut items = vec![PItem::head("Metronome sound")];
        items.extend(
            Sound::ALL.iter().map(|&s| {
                PItem::new(s.label(), Cmd::MetronomeSound(s)).mark(Mark::Radio(s == now))
            }),
        );
        let db = crate::metronome::volume();
        items.push(PItem::head("Metronome volume"));
        for v in engine::metronome::VOLUMES {
            items.push(
                PItem::new(engine::metronome::volume_label(v), Cmd::MetronomeVolume(v))
                    .mark(Mark::Radio(v == db)),
            );
        }
        let bars = if Opt::Precount.on(&self.state.session.settings) {
            crate::record::precount_bars(&self.state.session.settings)
        } else {
            0
        };
        items.push(PItem::head("Count-in"));
        for (label, n) in [("Off", 0), ("1 bar", 1), ("2 bars", 2)] {
            items.push(
                PItem::new(label, Cmd::Rec(RecCmd::Precount(n))).mark(Mark::Radio(bars == n)),
            );
        }
        self.state.playlist.popup = Some(Popup {
            x,
            y,
            items,
            sub: None,
            scroll: [0; 2],
        });
    }

    /// The auto-scrolling button's right-click menu (spec: ui/auto-scrolling.md §2).
    pub(in crate::app) fn autoscroll_menu(&mut self, x: f32, y: f32) {
        use crate::playlist::{Cmd, Mark, PItem, Popup};
        let items = vec![
            PItem::new("Continuous scrolling", Cmd::ContinuousScrolling)
                .mark(Mark::Check(crate::autoscroll::continuous())),
        ];
        self.state.playlist.popup = Some(Popup {
            x,
            y,
            items,
            sub: None,
            scroll: [0; 2],
        });
    }

    /// A command of the CPU panel's menu.
    pub fn cpu_cmd(&mut self, c: crate::cpu::CpuCmd) -> Option<String> {
        use crate::cpu::CpuCmd;
        match c {
            CpuCmd::Monitor => self.toggle_perf(),
            CpuCmd::AudioSettings => self.open_settings(views::settings::AUDIO),
            c => self.state.cpu.set(c),
        }
        self.invalidate();
        None
    }

    /// Linux: a plugin window is open (its X11 events and the editor's run loop are served on the tick).
    pub(in crate::app) fn plugin_windows_busy(&self) -> bool {
        #[cfg(all(target_os = "linux", plugin_windows))]
        return self.state.editor_host.frames.busy();
        #[cfg(not(all(target_os = "linux", plugin_windows)))]
        false
    }

    /// A key's result for the hint bar (step edit, undo): it is the message, and it replaces the hint of what the
    /// pointer rests on until the pointer moves, as step edit's song position does (else a hint over the playlist or
    /// the rack hid it).
    pub fn say(&mut self, m: String) {
        self.hint = Cow::Owned(m.clone());
        self.state.message = Some(m);
        self.damage_band(HINT_RECT);
    }
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl App {
    /// The dropout log (`crate::dropout_log`): a playback starting, and dropouts with what the audio threads were then.
    #[cfg(target_os = "linux")]
    pub(in crate::app) fn audio_log_tick(&mut self) {
        if cfg!(test) {
            return;
        }
        let playing = self.state.session.transport.playing();
        let context = |a: &App| {
            format!(
                "{} ({})",
                a.title(),
                crate::audio_cfg::AudioCfg::current()
                    .text()
                    .replace('\n', " ")
                    .trim()
            )
        };
        if playing && !self.audio_playing {
            let delay = session::device::callback_timing()
                .playback_delay_ns
                .map_or_else(
                    || "unknown".to_string(),
                    |ns| format!("{:.2} ms", ns as f64 / 1_000_000.0),
                );
            crate::dropout_log::write(&format!(
                "play: {}; backend playback delay={delay}",
                context(self)
            ));
        }
        self.audio_playing = playing;
        let (_, demoted) = crate::rt::counts();
        let drops = self.state.session.transport.drops().into();
        if let Some(line) = self
            .audio_watch
            .check(drops, demoted, crate::rt::roles(), "")
        {
            crate::dropout_log::write(&format!("{line}{}", context(self)));
        }
    }

    /// Control `which` of the channel on row `row` changed by `f` (a plugin window's strip or card, the rack's mixer
    /// box): an undo step, a run of changes of one control one step, none with Undo knob tweaks off (FL's "Knob tweak
    /// (channel volume)" ... "(target mixer track)", spec: ui/undo-steps.md).
    pub fn channel_control(
        &mut self,
        row: usize,
        which: ChannelControl,
        f: impl FnOnce(&mut model::Channel),
    ) {
        let name = match which {
            ChannelControl::Volume => "Channel volume",
            ChannelControl::Pan => "Channel panning",
            ChannelControl::Pitch => "Channel pitch",
            ChannelControl::Track => "Channel mixer track",
        };
        let run = crate::history::Run::Channel(row, which);
        let s = &mut self.state;
        crate::mixer::track_ids(s);
        let Some(mut ch) = s.session.project.channels.get(row).cloned() else {
            return;
        };
        f(&mut ch);
        let mut c = crate::control::command::Command::set_channel(ch.id.0);
        if let crate::control::command::Command::SetChannel {
            volume,
            pan,
            pitch,
            track,
            ..
        } = &mut c
        {
            match which {
                ChannelControl::Volume => *volume = Some(ch.volume.clamp(0.0, 1.0)),
                ChannelControl::Pan => *pan = Some(ch.pan.clamp(-1.0, 1.0)),
                ChannelControl::Pitch => *pitch = Some(ch.pitch_cents),
                ChannelControl::Track => match s
                    .session
                    .project
                    .mixer
                    .iter()
                    .find(|m| m.index == ch.mixer_track)
                {
                    Some(m) => *track = Some(m.id.0),
                    None => return,
                },
            }
        }
        if let Err(e) = crate::control_ui::knob_command(s, name, Some(run), vec![c]) {
            s.message = Some(e);
        }
    }

    /// Sets the project tempo, kept in the tempo box's range (10-522 BPM): playback follows from the next tick, the
    /// toolbar shows it. Returns the tempo set.
    /// The step is the caller's (a drag's, recorded at its press).
    pub fn set_tempo(&mut self, bpm: f64) -> f64 {
        let t = bpm.clamp(10.0, 522.0);
        if self.state.tempo() != t {
            let _ = crate::control_ui::run(
                &mut self.state,
                vec![crate::control::command::Command::SetTempo { bpm: t }],
            );
            self.state.session.dirty = true;
            self.damage_band(TEMPO_RECT);
        }
        t
    }

    /// `set_tempo` as one undo step, "Tempo", or as part of the step of run `run` (the tapper's taps).
    pub(in crate::app) fn tempo_edit(&mut self, bpm: f64, run: Option<crate::history::Run>) {
        let c = crate::control::command::Command::SetTempo {
            bpm: bpm.clamp(10.0, 522.0),
        };
        let _ = crate::control_ui::command(
            &mut self.state,
            crate::control::command::TEMPO,
            run,
            vec![c],
        );
        self.damage_band(TEMPO_RECT);
    }

    /// Debug panel slider `i` follows mouse x.
    pub(in crate::app) fn set_mon_param(&mut self, i: usize, x: f32) {
        let t = views::mondebug::slider(i);
        let p = &crate::monitor::PARAMS[i];
        let k = ((x - t.x) / t.w).clamp(0.0, 1.0);
        self.state.monitor.cfg.set(i, p.min + (p.max - p.min) * k);
        self.hint = Cow::Owned(format!("{}: {}", p.name, self.state.monitor.cfg.text(i)));
        self.damage_rect(views::mondebug::PANEL);
        self.damage_band(MONITOR_RECT);
        self.damage_band(HINT_RECT);
    }

    /// The cable physics panel's controls (views/cabledebug.rs).
    pub(in crate::app) fn cable_debug(&mut self, d: crate::cable::DebugAct) {
        use crate::cable::DebugAct;
        let c = self.state.cables.get_mut();
        match d {
            DebugAct::Param(i) => {
                self.drag = Some(Drag::CableParam(i));
                let x = self.mouse.0;
                return self.set_cable_param(i, x);
            }
            DebugAct::Reset => {
                for i in 0..crate::cable::PARAMS.len() {
                    c.set(i, crate::cable::PARAMS[i].default);
                }
            }
            DebugAct::Save => {
                self.state.message = Some(match save_cable_cfg(&c.tuning) {
                    Ok(p) => format!("Cable physics saved to {}", p.display()),
                    Err(e) => format!("Cable physics not saved: {e}"),
                });
            }
            DebugAct::Close => c.debug = false,
        }
        self.invalidate();
    }

    /// Cable debug panel slider `i` follows mouse x; the cables take the new value at once.
    pub(in crate::app) fn set_cable_param(&mut self, i: usize, x: f32) {
        let t = views::cabledebug::slider(i);
        let p = &crate::cable::PARAMS[i];
        let k = ((x - t.x) / t.w).clamp(0.0, 1.0);
        let c = self.state.cables.get_mut();
        c.set(i, p.min + (p.max - p.min) * k);
        self.hint = Cow::Owned(format!("{}: {}", p.name, c.tuning.text(i)));
        self.damage_rect(views::cabledebug::PANEL);
        self.damage_band(HINT_RECT);
        self.damage_win(Win::Mixer);
    }

    pub(in crate::app) fn cables_tick(&mut self, now: std::time::Instant) {
        if !self.state.shown(Win::Mixer) {
            self.state.cables.get_mut().clear();
            self.cables_at = None;
            return;
        }
        let dt = self
            .cables_at
            .map_or(0.0, |t| now.duration_since(t).as_secs_f32());
        let cables = self.state.cables.get_mut();
        let moved = cables.advance(dt);
        self.cables_at = cables.moving().then_some(now);
        if let Some(r) = moved {
            self.damage_rect(r);
        }
    }
}

/// What a detached window's drawn frame asks of its native window (Haze's design, spec: ui/mixer.md §6.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Native {
    /// The title bar was pressed: the window system moves the window.
    Move,
    /// A resize zone was pressed (`EDGE_*` bits): the window system resizes the window.
    Resize(u8),
    Minimize,
    Maximize,
}

/// Hint and message of a control or menu entry that is not implemented yet.
pub fn off_text(name: &str) -> String {
    format!("{name}: not available yet")
}

/// What is not available where plugin windows are not (`cfg(plugin_windows)`: Windows, Linux and macOS so far).
#[cfg(not(plugin_windows))]
pub const PLUGIN_WINDOWS: &str = "Plugin windows on this system";

/// What opening a plugin's window says without plugin windows: on a system that has them, the build left them out
/// (the `plugin-windows` feature).
#[cfg(not(plugin_windows))]
pub fn plugin_windows_off() -> String {
    if cfg!(any(windows, target_os = "linux", target_os = "macos")) {
        "Plugin windows are not in this build".into()
    } else {
        off_text(PLUGIN_WINDOWS)
    }
}

/// The plugin window's menus, preset list and Misc lists are app popups painted in the main window: off Windows a
/// detached window would cover them (Windows lifts them above it).
#[cfg(all(plugin_windows, not(windows)))]
pub(in crate::app) const PLUGIN_POPUPS: &str =
    "Menus of detached plugin windows on Linux (dock the window)";

/// What a plugin window's strip shows for rack row `row` (spec: ui/plugin-window.md).
#[cfg(plugin_windows)]
pub fn channel_info(p: &Project, row: usize) -> Option<crate::plugin_window::ChannelInfo> {
    let ch = p.channels.get(row)?;
    Some(crate::plugin_window::ChannelInfo {
        name: ch
            .name
            .as_deref()
            .map(|n| {
                if ch.kind.is_sampler() {
                    crate::project_plugins::display_name(n).into_owned()
                } else {
                    n.to_string()
                }
            })
            .unwrap_or_else(|| format!("Channel {}", ch.index + 1)),
        // The mixer track's own name when it has one, else "Master" / "Insert N".
        target: p
            .mixer
            .iter()
            .find(|t| t.index == ch.mixer_track)
            .and_then(|t| t.name.clone())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| views::rack::insert_name(ch.mixer_track)),
        enabled: ch.enabled,
        volume: ch.volume,
        pan: ch.pan,
        pitch_cents: ch.pitch_cents,
        range: i32::from(ch.misc.pitch_range),
        track: ch.mixer_track,
        max_track: crate::mixer::max_insert(p),
        misc: Some(crate::misc::vals_of(ch)),
        icon: None,
    })
}

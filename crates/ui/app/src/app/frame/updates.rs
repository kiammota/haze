// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

/// Structured explanation of why the UI loop is currently requesting periodic ticks instead of
/// sleeping in `ControlFlow::Wait`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WakeReasons {
    pub playing: bool,
    pub master_signal: bool,
    pub meters_active: bool,
    pub loading: bool,
    pub pending_external_io: bool,
    pub pending_ui_events_or_damage: bool,
}

impl WakeReasons {
    /// Returns true if any active subsystem requires scheduled frame ticks.
    pub const fn any(&self) -> bool {
        self.playing
            || self.master_signal
            || self.meters_active
            || self.loading
            || self.pending_external_io
            || self.pending_ui_events_or_damage
    }
}

impl App {
    /// True when short-interval scheduling is needed for playback/animations or pending UI work.
    /// One-shot CPU panel deadlines are separate; without either, the loop rests in `ControlFlow::Wait`.
    pub fn needs_schedule(&self) -> bool {
        self.animating()
            || crate::ui_events::has_pending_ui_events()
            || self.has_damage()
            || self.state.session.plugins.has_pending_sampler_precompute()
    }

    /// The next one-shot refresh needed to finish a time-based CPU panel update.
    pub fn next_cpu_panel_update(&self, now: std::time::Instant) -> Option<std::time::Instant> {
        self.state.cpu.next_panel_update(now)
    }

    /// Next deadline to expire a top-right notification or completed install bottom bar.
    pub fn next_notification_update(&self) -> Option<std::time::Instant> {
        let a = self.state.notifications.next_expiry();
        let b = self.state.plugin_install.as_ref().and_then(|s| s.bar_until);
        match (a, b) {
            (Some(x), Some(y)) => Some(x.min(y)),
            _ => a.or(b),
        }
    }

    /// Reasons the shell may need periodic scheduling. Kept for idle-wakeup diagnostics; callers
    /// should use this only for instrumentation, not to add timers or polling to the event loop.
    /// Structured diagnostics explaining why the event loop is awake vs resting in `ControlFlow::Wait`.
    pub fn wake_reasons(&self) -> WakeReasons {
        WakeReasons {
            playing: self.state.session.transport.playing(),
            master_signal: self.state.session.transport.has_master_signal(),
            meters_active: self.state.monitor.active()
                || self.state.mixer.meters.iter().any(|m| m.active()),
            loading: self.loading(),
            pending_external_io: !self.state.session.ext_pending.is_empty(),
            pending_ui_events_or_damage: crate::ui_events::has_pending_ui_events()
                || self.has_damage(),
        }
    }

    pub fn idle_wake_diagnostics(&self) -> (bool, bool, bool, bool, bool, bool) {
        let w = self.wake_reasons();
        (
            w.playing,
            w.master_signal,
            w.meters_active,
            w.loading,
            w.pending_external_io,
            w.pending_ui_events_or_damage,
        )
    }

    /// The monitor is moving (a signal or a decay), or the tapper's pad fading, or the CPU panel counting frames (View
    /// FPS): the shell should tick at animation rate.
    pub fn animating(&self) -> bool {
        self.state.session.transport.playing()
            || self.state.session.transport.has_master_signal()
            || matches!(self.drag, Some(Drag::SongPosHold { .. }))
            || self.state.monitor.active()
            || self.state.mixer.meters.iter().any(|m| m.active())
            || self.state.mixer.activity.fading()
            || crate::mixer::waves_active(&self.state)
            || self.state.playlist.activity.fading()
            || self.state.rack_activity.fading()
            || self.loading()
            || self.plugin_windows_busy()
            || self.state.editor_host.inline_animating()
            || self.state.editor_host.border_animating()
            || self.state.tapper.flash_at.is_some()
            || self.song_info_fading()
            || self.state.cables.borrow().moving()
            || self.state.motion.borrow().moving()
            || self.state.notifications.is_animating()
            || self.hold.is_some()
            || self.rack_drag_scroll_at.is_some()
            || self.playlist_drag_scroll_at.is_some()
            || self.smooth.running()
            || !self.state.session.ext_pending.is_empty()
            || self.remote.busy()
            || self.state.browser_marquee.borrow().is_some()
            || self.state.browser_play.is_some()
            || self.state.browser_fade.is_some()
            || self.state.cpu.fps_view
            || self.plugin_install_worker.is_some()
    }

    /// The current theme's rule for the colours of new audio and automation clips' channels (read-only): the applied
    /// `.flstheme`'s `OverrideClips` ("Audio and automation clips use note colors", which the Theme page toggles; off
    /// for the stock Dark theme used without a file) and its note colours.
    /// Spec: ui/settings-choices.md "Light mode and clip note colours (2026-10-16)".
    pub fn clip_colors(&self) -> crate::clip_colors::ClipColors {
        crate::clip_colors_ui::of(&self.state.fl_theme())
    }

    /// The mixer's cables and active UI transitions (`crate::motion`): what last paint drew moving is painted again,
    /// and closed menus open afresh next time.
    pub(in crate::app) fn motion_tick(&mut self) {
        let s = &mut self.state;
        let drag_target = s.browser_drag.as_ref().map(|g| (g.x, g.y));
        let screen = s.screen;
        s.note_closed_menus();
        let drag_rect = s.motion.get_mut().drag_tick(drag_target, screen);
        let live_len = self.state.motion.get_mut().damage().len();
        for i in 0..live_len {
            let l = self.state.motion.get_mut().damage()[i];
            match l.win {
                None => self.damage_rect(l.r),
                w => self.mark_detached(w),
            }
        }
        if let Some(r) = drag_rect {
            match self.state.drag_on.filter(|&w| self.state.is_detached(w)) {
                Some(w) => self.mark_detached(Some(w)),
                None => self.damage_rect(r),
            }
        }
    }

    /// Paint the whole frame (None) or only the given rects, in one pass (see `Canvas::begin_region`).
    /// What a paint shows of playback and the drags in progress.
    pub(in crate::app) fn frame_info(&self) -> views::FrameInfo {
        views::FrameInfo {
            title: self.title(),
            hint: self.hint.clone(),
            external_drop_preview: self.external_drop_preview.clone(),
            playing: self.shown.playing,
            paused: self.shown.paused,
            tick: self.shown.tick,
            song: self.shown.song,
            tempo: self.shown.tempo.unwrap_or(self.state.tempo()),
            peaks: self.state.session.transport.peaks(),
            sounding: self.shown.sounding.clone(),
            song_pos_drag: matches!(self.drag, Some(Drag::SongPos { .. })),
            clip_gain_drag: match self.drag {
                Some(Drag::Pl(crate::playlist::PlDrag::Gain { clip, .. })) => Some(clip),
                _ => None,
            },
            panel_drag: match self.drag {
                Some(Drag::Panel {
                    win,
                    start,
                    original,
                }) => Some((win, start, original)),
                _ => None,
            },
            bar_drag: match self.drag {
                Some(Drag::Bar(d)) => Some(d),
                _ => None,
            },
        }
    }
}

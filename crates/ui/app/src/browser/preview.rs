// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

impl App {
    /// Browsing auditions a short excerpt unless full previews are enabled.
    pub(crate) fn preview_sample(&mut self, path: &str) {
        let full = view::opt(&self.state, view::OPT_PREVIEW);
        self.start_sample_preview(path, full);
    }

    /// An explicit Play always plays the whole file.
    pub(crate) fn preview_sample_full(&mut self, path: &str) {
        self.start_sample_preview(path, true);
    }

    fn start_sample_preview(&mut self, path: &str, full: bool) {
        let file = crate::plugins::resolve_sample(&self.state.session.settings, path);
        let Some((frames, rate)) = engine::sample::length(std::path::Path::new(&file)) else {
            self.stop_browser_preview();
            return;
        };
        let file_secs = frames as f64 / f64::from(rate.max(1));
        if file_secs <= 0.0 {
            self.stop_browser_preview();
            return;
        }
        let tempo = self.state.tempo();
        let mut p = crate::projects::timed_preview_project(
            &self.state.session.settings,
            path,
            tempo,
            file_secs,
        );
        crate::preview_track::route(
            &mut p,
            &self.state.session.project,
            crate::prefs::number(&crate::prefs::BROWSER_PREVIEW_TRACK),
        );
        let limit = (!full).then_some(PREVIEW_LIMIT);
        self.state.session.transport.take_preview_peak();
        self.state.session.transport.preview_for(p, limit);
        // The waveform panel's cursor follows it (§7b) for the file's length, at most the cut-off.
        let file_secs = file_secs as f32;
        let secs = limit.map_or(file_secs, |l| file_secs.min(l.as_secs_f32()));
        let now = crate::anim::now();
        self.state.browser_fade = None;
        self.state.browser_play = (secs > 0.0).then(|| Play {
            path: path.to_string(),
            since: now,
            secs,
            file_secs,
            full,
            level: 0.0,
            level_at: now,
        });
        self.invalidate();
    }

    /// Stops any active browser sample audition without affecting main transport playback.
    pub(crate) fn stop_browser_preview(&mut self) {
        if let Some(p) = self.state.browser_play.take() {
            self.state.browser_fade = Some(p);
            self.state.session.transport.stop_preview();
            self.invalidate();
        }
    }

    /// The waveform panel's button (§7b): stops the preview while it sounds, else plays the selected sample.
    pub(crate) fn browser_wave_play(&mut self) {
        if self
            .state
            .browser_play
            .as_ref()
            .is_some_and(|p| p.full && p.at(crate::anim::now()).is_some())
        {
            self.stop_browser_preview();
        } else if let Some(path) = view::wave_sample(&self.state) {
            self.preview_sample_full(&path);
        }
    }

    /// While a preview sounds, the waveform panel repaints for its cursor; when it ends the cursor goes (§7b).
    pub(crate) fn browser_play_tick(&mut self, now: std::time::Instant) {
        if self.state.browser_play.is_none() && self.state.browser_fade.is_none() {
            return;
        }
        let playing = self
            .state
            .browser_play
            .as_ref()
            .is_some_and(|p| p.at(now).is_some());
        let peak = self.state.session.transport.take_preview_peak();
        if !playing && self.state.browser_play.is_some() {
            self.state.browser_fade = self.state.browser_play.take();
            self.state.session.transport.stop_preview();
        }
        if let Some(p) = self
            .state
            .browser_play
            .as_mut()
            .or(self.state.browser_fade.as_mut())
        {
            p.update_level(now, if playing { peak } else { 0.0 });
        }
        if self
            .state
            .browser_fade
            .as_ref()
            .is_some_and(|p| p.level == 0.0)
        {
            self.state.browser_fade = None;
        }
        if let Some(r) = self.state.browser_wave_rect.get() {
            self.damage_rect(r);
        }
        let top = view::list_top(&self.state);
        self.damage_rect(Rect::new(
            0.0,
            top,
            crate::views::browser_w(&self.state),
            view::list_h(&self.state),
        ));
    }
}

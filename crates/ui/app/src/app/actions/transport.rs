// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

impl App {
    /// Metronome switch (toolbar, OPTIONS menu, Ctrl+M): heard from the next beat, also while playing.
    pub fn toggle_metronome(&mut self) {
        if !crate::metronome::switch().available() {
            return;
        }
        let on = crate::metronome::toggle();
        self.state.message = Some(if on { "Metronome on" } else { "Metronome off" }.into());
        self.invalidate();
    }

    /// Auto scrolling switch (toolbar, OPTIONS menu): followed from the next move of the playhead.
    pub fn toggle_autoscroll(&mut self) {
        let on = crate::autoscroll::toggle();
        self.state.message = Some(
            if on {
                "Auto scrolling on"
            } else {
                "Auto scrolling off"
            }
            .into(),
        );
        self.invalidate();
    }

    /// Auto scrolling (spec: ui/auto-scrolling.md §5): the playlist (song) or the piano roll (pattern) scrolls so the
    /// shown playing position stays in view; in song mode the piano roll too, while a clip of its pattern plays. Left
    /// alone while the mouse drags a scroll bar.
    pub(in crate::app) fn auto_scroll(&mut self) {
        let set = crate::autoscroll::get();
        let now = &self.shown;
        if !set.on
            || !now.playing
            || now.paused
            || matches!(
                self.drag,
                Some(
                    Drag::Scroll { .. }
                        | Drag::BarZoom { .. }
                        | Drag::BarEdge { .. }
                        | Drag::BarRows { .. }
                )
            )
        {
            return;
        }
        let tick = now.tick as f32;
        let ppq = f32::from(self.state.session.project.ppq.max(4));
        let pattern_tick = if now.song {
            piano::pattern_tick_in_song(&self.state.session, now.tick).map(|t| t as f32)
        } else {
            Some(tick)
        };
        if now.song
            && let Some(g) = self.pl_grid.filter(|_| self.state.shown(Win::Playlist))
        {
            let left = self.state.playlist_scroll.0;
            let x = tick * self.state.playlist_bar_w / (ppq * 4.0);
            if let Some(v) = crate::autoscroll::follow(left, g.w, x, set.continuous) {
                // In whole steps the drawn pixels can move by (`playlist_scrolled`).
                let v = blit_step(self.px_scale).map_or(v, |q| left + ((v - left) / q).round() * q);
                let before = self.state.playlist_scroll;
                self.scroll_set(Scroll::PlaylistX, v);
                self.playlist_scrolled(before);
            }
        }
        let Some(g) = self.piano_grid.filter(|_| self.state.shown(Win::PianoRoll)) else {
            return;
        };
        let Some(tick) = pattern_tick else { return };
        let left = self.scroll_get(Scroll::PianoX);
        let x = tick * self.state.piano.px_per_beat / ppq;
        if let Some(v) = crate::autoscroll::follow(left, g.w, x, set.continuous) {
            self.scroll_set(Scroll::PianoX, v);
            if self.scroll_get(Scroll::PianoX) != left {
                self.damage_win(Win::PianoRoll);
            }
        }
    }

    /// Play and Stop clear the monitor's peaks when Reset on transport is ticked.
    pub(in crate::app) fn perf_transport(&mut self) {
        if self.state.perf.reset_on_transport {
            self.state.perf.reset_peaks();
            self.damage_win(Win::Perf);
        }
    }

    /// The playback state now, as the frame should show it.
    pub(in crate::app) fn play_state(&self) -> Shown {
        let playing = self.state.session.transport.playing();
        if playing {
            session::play_trace::mark(session::play_trace::Mark::Playhead);
        }
        Shown {
            playing,
            paused: self.state.session.transport.paused(),
            tick: self.state.session.transport.display_tick(),
            song: self.state.session.transport.song(),
            sounding: if playing {
                self.state.session.transport.sounding()
            } else {
                Vec::new()
            },
            tempo: self.state.session.transport.tempo(),
        }
    }

    /// Song playback from `tick` (Song mode; spec: ui/playlist.md §7).
    pub fn play_song_from(&mut self, tick: u32) {
        use session::play_trace::{self as trace, Mark, Span, Work};
        trace::begin();
        let controls = Span::new(Work::Controls);
        self.state.set_song_mode(true);
        // The initial values first (spec: ui/settings-choices.md "Advanced: Initialize controls automatically").
        crate::init::apply(&mut self.state.session);
        drop(controls);
        trace::mark(Mark::ControlsReady);
        let project = Span::new(Work::Project);
        let p = crate::rack::playback_snapshot(&mut self.state.session);
        drop(project);
        trace::mark(Mark::ProjectReady);
        self.state.session.transport.stop();
        self.state
            .session
            .transport
            .set_loop(self.state.playlist.range);
        self.state
            .session
            .transport
            .play_shared_counted(p, PlayMode::Song, f64::from(tick), 0);
        crate::ui_events::emit_ui_event(crate::ui_events::UiEvent::Transport);
        crate::ui_events::emit_ui_event(crate::ui_events::UiEvent::Playlist);
        self.release_transport_keys();
        self.invalidate();
    }

    /// Clip menu "Preview": play just this clip once (spec: ui/playlist.md §10).
    pub fn preview_clip(&self, c: &model::Clip) {
        let mut p = self.state.session.project.clone();
        p.tempo = Some(self.state.tempo());
        let mut clip = *c;
        clip.position = 0;
        clip.track = 0;
        clip.muted = false;
        p.arrangements = vec![model::Arrangement {
            clips: vec![clip],
            ..Default::default()
        }];
        self.state.session.transport.preview_song(p);
    }

    /// Start playback in the mode the PAT / SONG switch shows. Pattern mode loops the current pattern from the piano
    /// roll's play-start marker (§10); song mode plays the playlist from its start and stops at its end.
    pub fn start_playback(&mut self) {
        self.start_playback_counted(0);
    }

    /// `start_playback` after a recording count-in of `bars` bars (spec: ui/recording.md §3).
    pub fn start_playback_counted(&mut self, bars: u32) {
        let starting = !self.state.session.transport.playing();
        let sel = self.selection_loop();
        self.host(|ses| play_in(ses, sel, bars));
        if starting {
            self.release_transport_keys();
        }
    }

    /// TOOLS > Stop sound (Ctrl+H): stops playback and every voice, and the effects' tails.
    pub(in crate::app) fn stop_sound(&mut self) {
        self.state.session.transport.silence();
        self.stop_browser_preview();
        self.release_transport_keys();
        self.midi_release_all();
        self.state.session.midi_out.notes_off();
        self.state.message = Some("Sound stopped".into());
    }
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Samrat Dutta
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::app::*;

/// Window-level requests the shell must carry out after an event.
/// Playback starts from the song position (SONG) or the play-start marker (PAT), after a recording count-in of
/// `bars` bars (spec: ui/recording.md §3); `sel` is the time selection that loops it. An empty project runs silently.
pub fn play_in(ses: &mut crate::session::Session, sel: Option<(u32, u32)>, bars: u32) {
    use session::play_trace::{self as trace, Mark, Span, Work};
    trace::begin();
    let song = ses.song_mode();
    let controls = Span::new(Work::Controls);
    // The song starts with the project's initial values (spec: ui/settings-choices.md "Advanced: Initialize
    // controls automatically").
    if crate::init::apply(ses) {
        ses.touched.repaint = true;
    }
    if song {
        crate::perform::starting(ses);
    }
    drop(controls);
    trace::mark(Mark::ControlsReady);
    let project = Span::new(Work::Project);
    let p = crate::rack::playback_snapshot(ses);
    drop(project);
    trace::mark(Mark::ProjectReady);
    let start = if song {
        f64::from(ses.song_pos)
    } else {
        f64::from(ses.pat_pos)
    };
    // A looping time selection starts at its start unless the position is inside it (spec: ui/recording.md §5).
    let start = match sel {
        Some((a, b)) if start < f64::from(a) || start >= f64::from(b) => f64::from(a),
        _ => start,
    };
    // The engine gets the loop range before its first tick.
    ses.transport.set_loop(sel);
    let mode = if song {
        PlayMode::Song
    } else {
        PlayMode::Pattern(ses.pattern())
    };
    ses.transport.play_shared_counted(p, mode, start, bars);
}

impl App {
    /// Send the project to the live engine before the first preview note.
    pub fn sync_live(&mut self) {
        self.state.session.sync_live();
    }

    /// Start a manually played preview through the session's live stream.
    pub(in crate::app) fn preview_note_on(&mut self, row: usize, key: u16, velocity: u8) {
        self.state.session.live(crate::session::Live::NoteOn {
            row,
            key,
            velocity,
            midi: 0,
        });
    }

    /// Release a manually played preview through the same live stream.
    pub(in crate::app) fn preview_note_off(&mut self, row: usize, key: u16) {
        preview_note_off_in(&mut self.state.session, row, key);
    }
}

pub(in crate::app) fn preview_note_off_in(
    session: &mut crate::session::Session,
    row: usize,
    key: u16,
) {
    session.live(crate::session::Live::NoteOff { row, key });
}

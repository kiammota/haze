// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::{tests::project, Engine, PlayMode, SampleLibrary, Trigger};
use model::Note;

#[test]
fn schedule_origins_stay_valid_when_swing_changes_and_schedule_is_cleared() {
    let mut project = project(vec![Note::step(0, 24), Note::step(0, 72)], vec![]);
    project.swing = Some(0);
    let mut engine = Engine::new(
        &project,
        &mut SampleLibrary::default(),
        48_000,
        PlayMode::Pattern(1),
    );
    assert_eq!(engine.origins.len(), 2);
    assert!(!engine.has_audio_clips);
    for swing in [128, 64, 0] {
        engine.set_swing(swing);
        assert_eq!(
            engine.origins,
            engine.triggers.iter().map(Trigger::origin).collect()
        );
    }
    engine.clear_schedule();
    assert!(engine.origins.is_empty());
    assert!(!engine.has_audio_clips);
}

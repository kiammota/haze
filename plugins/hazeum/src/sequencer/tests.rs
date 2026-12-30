// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

fn note(key: u8) -> Note {
    Note {
        channel: 0,
        key,
        id: Some(i32::from(key)),
    }
}

fn on_keys(actions: &[Action]) -> Vec<u8> {
    actions
        .iter()
        .filter_map(|a| {
            if let Action::On(note, _) = a {
                Some(note.key)
            } else {
                None
            }
        })
        .collect()
}

#[test]
fn arp_orders_notes_and_releases_on_the_gate() {
    let settings = Settings {
        mode: Mode::Arpeggiator,
        direction: Direction::UpDown,
        ..Default::default()
    };
    let mut seq = Sequencer::default();
    let mut actions = Vec::new();
    seq.set_mode(settings.mode, |a| actions.push(a));
    seq.note_on(note(67), 1.0, |a| actions.push(a));
    seq.note_on(note(60), 0.8, |a| actions.push(a));
    for _ in 0..4 {
        seq.fire(&settings, 48000.0, 120.0, |a| actions.push(a));
        let gate = seq.frames_until_event();
        assert_eq!(gate, 4800);
        seq.advance(gate);
        seq.fire(&settings, 48000.0, 120.0, |a| actions.push(a));
        let rest = seq.frames_until_event();
        assert_eq!(rest, 1200);
        seq.advance(rest);
    }
    assert_eq!(on_keys(&actions), [60, 67, 60, 67]);
    assert_eq!(
        actions
            .iter()
            .filter(|a| matches!(a, Action::Off(_, false)))
            .count(),
        4
    );
}

#[test]
fn clip_steps_respect_rests_transpose_velocity_and_swing() {
    let mut settings = Settings {
        mode: Mode::Clip,
        length: 3,
        swing: 1.0,
        gate: 1.0,
        ..Default::default()
    };
    settings.steps[0].semitones = 12;
    settings.steps[1].enabled = false;
    settings.steps[2].semitones = -12;
    settings.steps[2].velocity = 0.5;
    let mut seq = Sequencer::default();
    let mut actions = Vec::new();
    seq.set_mode(settings.mode, |_| {});
    seq.note_on(note(60), 0.8, |_| {});
    seq.fire(&settings, 48000.0, 120.0, |a| actions.push(a));
    assert_eq!(seq.frames_until_event(), 8700);
    seq.advance(8700);
    seq.fire(&settings, 48000.0, 120.0, |a| actions.push(a));
    assert_eq!(seq.frames_until_event(), 3300);
    seq.advance(3300);
    seq.fire(&settings, 48000.0, 120.0, |a| actions.push(a));
    assert_eq!(on_keys(&actions), [72, 48]);
    assert!(
        actions
            .iter()
            .any(|a| matches!(a, Action::On(n, v) if n.key == 48 && (*v - 0.4).abs() < 1e-6))
    );
}

#[test]
fn release_and_mode_changes_end_held_inputs() {
    let mut seq = Sequencer::default();
    let settings = Settings {
        mode: Mode::Arpeggiator,
        ..Default::default()
    };
    let mut actions = Vec::new();
    seq.set_mode(settings.mode, |_| {});
    seq.note_on(note(60), 1.0, |_| {});
    seq.fire(&settings, 44100.0, 90.0, |_| {});
    seq.note_off(note(60), false, |a| actions.push(a));
    assert!(
        matches!(actions.as_slice(), [Action::Off(_, false), Action::End(n)] if *n == note(60))
    );
    assert!(!seq.running());
    seq.note_on(note(64), 1.0, |_| {});
    seq.set_mode(Mode::Off, |a| actions.push(a));
    assert!(matches!(actions.last(), Some(Action::Reset)));
    assert!(!seq.running());
}

#[test]
fn choking_an_input_chokes_its_generated_voice() {
    let settings = Settings {
        mode: Mode::Arpeggiator,
        ..Default::default()
    };
    let mut seq = Sequencer::default();
    seq.set_mode(settings.mode, |_| {});
    seq.note_on(note(60), 1.0, |_| {});
    seq.fire(&settings, 48000.0, 120.0, |_| {});
    let mut actions = Vec::new();
    seq.note_off(note(60), true, |action| actions.push(action));
    assert!(matches!(
        actions.as_slice(),
        [Action::Off(generated_note, true), Action::End(input)]
            if generated(*generated_note) && *input == note(60)
    ));
    assert!(!seq.running());
}

#[test]
fn repeated_input_releases_the_previous_generated_voice_before_retriggering() {
    let settings = Settings {
        mode: Mode::Clip,
        ..Default::default()
    };
    let mut seq = Sequencer::default();
    seq.set_mode(settings.mode, |_| {});
    seq.note_on(note(60), 1.0, |_| {});
    seq.fire(&settings, 48000.0, 120.0, |_| {});
    let mut actions = Vec::new();
    seq.note_on(note(60), 0.5, |action| actions.push(action));
    seq.fire(&settings, 48000.0, 120.0, |action| actions.push(action));
    assert!(matches!(
        actions.as_slice(),
        [Action::Off(previous, false), Action::End(input), Action::On(next, velocity)]
            if generated(*previous) && *input == note(60) && generated(*next) && (*velocity - 0.5).abs() < 1e-6
    ));
}

#[test]
fn channel_choke_only_stops_the_matching_generated_voice() {
    let settings = Settings {
        mode: Mode::Arpeggiator,
        ..Default::default()
    };
    let mut seq = Sequencer::default();
    seq.set_mode(settings.mode, |_| {});
    seq.note_on(note(60), 1.0, |_| {});
    let other = Note {
        channel: 1,
        ..note(64)
    };
    seq.note_on(other, 1.0, |_| {});
    seq.fire(&settings, 48000.0, 120.0, |_| {});
    let mut actions = Vec::new();
    seq.all_off(0, true, |action| actions.push(action));
    assert!(matches!(
        actions.as_slice(),
        [Action::Off(previous, true), Action::End(input), Action::AllOff(0, true)]
            if generated(*previous) && *input == note(60)
    ));
    assert!(seq.running());
}

#[test]
fn transport_stop_ends_sustains_but_allows_live_notes_while_stopped() {
    let mut transport = TransportState::default();
    let mut seq = Sequencer::default();
    let settings = Settings {
        mode: Mode::Arpeggiator,
        ..Default::default()
    };
    seq.set_mode(settings.mode, |_| {});

    assert!(!transport.stopped(false));
    assert!(!transport.stopped(true));
    seq.note_on(note(60), 1.0, |_| {});
    seq.fire(&settings, 48000.0, 120.0, |_| {});
    assert!(seq.running());

    let mut actions = Vec::new();
    if transport.stopped(false) {
        seq.stop(|action| actions.push(action));
    }
    assert!(matches!(actions.as_slice(), [Action::End(n), Action::Reset] if *n == note(60)));
    assert!(!seq.running());

    // New input after stopping must continue to sound across stopped blocks.
    seq.note_on(note(67), 1.0, |_| {});
    assert!(!transport.stopped(false));
    actions.clear();
    seq.fire(&settings, 48000.0, 120.0, |action| actions.push(action));
    assert_eq!(on_keys(&actions), [67]);
    assert!(!transport.stopped(true));
    assert!(seq.running(), "starting must not cut off a live audition");
    assert!(transport.stopped(false));
}

#[test]
fn fractional_step_clock_does_not_drift_over_a_long_sequence() {
    let settings = Settings {
        mode: Mode::Arpeggiator,
        swing: 0.73,
        ..Default::default()
    };
    let mut seq = Sequencer::default();
    seq.set_mode(settings.mode, |_| {});
    seq.note_on(note(60), 1.0, |_| {});
    let mut frame = 0usize;
    let mut starts = 0usize;
    loop {
        seq.fire(&settings, 48000.0, 137.4, |action| {
            if matches!(action, Action::On(_, _)) {
                starts += 1;
            }
        });
        if starts == 1001 {
            break;
        }
        let frames = seq.frames_until_event();
        assert!(frames > 0 && frames < 48000);
        seq.advance(frames);
        frame += frames;
    }
    let expected = 1000.0 * 48000.0 * 60.0 / 137.4 * settings.beats;
    assert!(
        (frame as f64 - expected).abs() <= 0.5,
        "{frame} vs {expected}"
    );
}

#[test]
fn nonfinite_controls_cannot_stall_the_sequence_clock() {
    let mut settings = Settings {
        mode: Mode::Clip,
        gate: f32::NAN,
        ..Default::default()
    };
    settings.steps[0].gate = f32::NAN;
    let mut seq = Sequencer::default();
    seq.set_mode(settings.mode, |_| {});
    seq.note_on(note(60), 1.0, |_| {});
    seq.fire(&settings, 48000.0, 120.0, |_| {});
    assert_eq!(seq.frames_until_event(), 4800);

    let mut actions = Vec::new();
    seq.note_on(note(60), f32::NAN, |action| actions.push(action));
    assert!(!seq.running());
    assert!(matches!(
        actions.as_slice(),
        [Action::Off(_, false), Action::End(_)]
    ));
}

#[test]
fn octave_and_direction_selection_are_bounded() {
    let settings = Settings {
        mode: Mode::Arpeggiator,
        direction: Direction::Down,
        octaves: 2,
        ..Default::default()
    };
    let mut seq = Sequencer::default();
    seq.set_mode(settings.mode, |_| {});
    seq.note_on(note(60), 1.0, |_| {});
    seq.note_on(note(64), 1.0, |_| {});
    let mut actions = Vec::new();
    for _ in 0..4 {
        seq.fire(&settings, 48000.0, 120.0, |a| actions.push(a));
        let frames = seq.to_step.ceil() as usize;
        seq.advance(frames);
    }
    assert_eq!(on_keys(&actions), [76, 72, 64, 60]);
}

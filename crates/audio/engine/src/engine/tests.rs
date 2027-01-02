// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

// spec: audio/pattern-controls.md (note repeat and channel control points, measured in FL)
use super::*;
use crate::instrument::Instrument;
use std::sync::Mutex;

#[derive(Default)]
struct ClipEventLog(Vec<(u64, &'static str, f32)>, u64);

impl Instrument for ClipEventLog {
    fn note_on(&mut self, offset: u32, _key: u8, _velocity: f32) {
        self.0.push((self.1 + u64::from(offset), "on", 0.0));
    }

    fn note_off(&mut self, offset: u32, _key: u8) {
        self.0.push((self.1 + u64::from(offset), "off", 0.0));
    }

    fn note_on_from(&mut self, offset: u32, _key: u8, _velocity: f32, start: f32) {
        self.0.push((self.1 + u64::from(offset), "from", start));
    }

    fn choke(&mut self, offset: u32, _key: u8) {
        self.0.push((self.1 + u64::from(offset), "choke", 0.0));
    }

    fn process(&mut self, _rate: u32, left: &mut [f32], _right: &mut [f32]) {
        self.1 += left.len() as u64;
    }
}

#[test]
fn plugin_render_mode_changes_only_outside_live_processing() {
    struct ModeProbe(Arc<Mutex<Vec<RenderMode>>>);

    impl Instrument for ModeProbe {
        fn set_render_mode(&mut self, mode: RenderMode) {
            self.0.lock().unwrap().push(mode);
        }
        fn note_on(&mut self, _: u32, _: u8, _: f32) {}
        fn note_off(&mut self, _: u32, _: u8) {}
        fn process(&mut self, _: u32, left: &mut [f32], right: &mut [f32]) {
            left.fill(0.5);
            right.fill(0.5);
        }
    }

    let mut p = project(vec![long_note(0, 384, 0)], vec![]);
    p.channels[0].kind = ChannelKind::Plugin;
    let mut e = Engine::new(
        &p,
        &mut SampleLibrary::default(),
        48000,
        PlayMode::Pattern(1),
    );
    let modes = Arc::new(Mutex::new(Vec::new()));
    e.set_instrument(0, Arc::new(Mutex::new(ModeProbe(Arc::clone(&modes)))));
    let mut live = [0.0; 256];
    e.process(&mut live);
    assert!(modes.lock().unwrap().is_empty());
    assert!(!e.render_ticks(1, &mut Vec::new()));
    assert!(!e.render_ticks(1, &mut Vec::new()));
    let hq = RenderMode::Offline { high_quality: true };
    let standard = RenderMode::Offline {
        high_quality: false,
    };
    assert_eq!(*modes.lock().unwrap(), [hq]);
    e.process(&mut live);
    assert!(live.iter().all(|&v| v == 0.0));
    assert_eq!(*modes.lock().unwrap(), [hq]);
    e.prepare_live();
    e.process(&mut live);
    assert_eq!(*modes.lock().unwrap(), [hq, RenderMode::Live]);
    e.set_export_high_quality(false);
    assert!(!e.render_ticks(1, &mut Vec::new()));
    drop(e);
    assert_eq!(
        *modes.lock().unwrap(),
        [hq, RenderMode::Live, standard, RenderMode::Live]
    );
}

#[derive(Default)]
struct MidiChannelLog(Vec<(u8, u8)>);

impl Instrument for MidiChannelLog {
    fn note_on(&mut self, _offset: u32, _key: u8, _velocity: f32) {
        panic!("notes start with their levels");
    }

    fn note_off(&mut self, _offset: u32, _key: u8) {}

    fn note_start(
        &mut self,
        _offset: u32,
        key: u8,
        _velocity: f32,
        _start: f32,
        levels: crate::NoteLevels,
    ) {
        self.0.push((key, levels.channel));
    }

    fn process(&mut self, _rate: u32, _left: &mut [f32], _right: &mut [f32]) {}
}

#[derive(Default)]
struct TuneEventLog(Vec<(u8, f32)>);

impl Instrument for TuneEventLog {
    fn note_on(&mut self, _offset: u32, _key: u8, _velocity: f32) {}

    fn note_off(&mut self, _offset: u32, _key: u8) {}

    fn tune(&mut self, _offset: u32, key: u8, semitones: f32) {
        self.0.push((key, semitones));
    }

    fn process(&mut self, _rate: u32, _left: &mut [f32], _right: &mut [f32]) {}
}

#[test]
fn a_live_plugin_lock_never_waits() {
    let m = Mutex::new(0u64);
    let held = m.lock().unwrap();
    assert!(lock_busy(&m, &mut None, Duration::from_secs(30), false).is_none());
    drop(held);
    assert!(lock_busy(&m, &mut None, Duration::from_secs(30), false).is_some());
}
use model::{Channel, Note, Pattern};

fn channel() -> Channel {
    Channel {
        id: model::Id::NONE,
        index: 0,
        kind: ChannelKind::Sampler,
        name: None,
        plugin: None,
        plugin_state: None,
        color: None,
        enabled: true,
        volume: 0.78125,
        pan: 0.0,
        pitch_cents: 0,
        mixer_track: 0,
        sample_path: None, // plays the built-in tone
        layer_children: vec![],
        envelopes: Default::default(),
        rack: Default::default(),
        misc: Default::default(),
        sound: Default::default(),
        lemon_icon: None,
    }
}

pub(super) fn project(notes: Vec<Note>, controls: Vec<ControlPoint>) -> Project {
    Project {
        ppq: 96,
        tempo: Some(130.0),
        channels: vec![channel()],
        patterns: vec![Pattern {
            number: 1,
            notes,
            controls,
            ..Pattern::default()
        }],
        ..Project::default()
    }
}

/// Records note events and outputs a constant 1.0 while any note is held.
struct Probe {
    log: Vec<(u64, bool, u8, f32)>,
    held: Vec<u8>,
    at: u64,
}

impl crate::Instrument for Probe {
    fn note_on(&mut self, offset: u32, key: u8, velocity: f32) {
        self.log
            .push((self.at + u64::from(offset), true, key, velocity));
        self.held.push(key);
    }
    fn note_off(&mut self, offset: u32, key: u8) {
        self.log
            .push((self.at + u64::from(offset), false, key, 0.0));
        self.held.retain(|&k| k != key);
    }
    fn process(&mut self, _rate: u32, l: &mut [f32], r: &mut [f32]) {
        let v = if self.held.is_empty() { 0.0 } else { 1.0 };
        l.fill(v);
        r.fill(v);
        self.at += l.len() as u64;
    }
}

/// Records the transport it is given before each block (instrument and effect).
#[derive(Default)]
struct Clock {
    seen: Vec<(TransportInfo, usize)>,
    next: Option<TransportInfo>,
}

impl crate::Instrument for Clock {
    fn note_on(&mut self, _offset: u32, _key: u8, _velocity: f32) {}
    fn note_off(&mut self, _offset: u32, _key: u8) {}
    fn transport(&mut self, info: &TransportInfo) {
        self.next = Some(*info);
    }
    fn process(&mut self, _rate: u32, l: &mut [f32], _r: &mut [f32]) {
        let t = self.next.take().expect("a transport before each block");
        self.seen.push((t, l.len()));
    }
}

impl crate::instrument::HostedEffect for Clock {
    fn transport_fx(&mut self, info: &TransportInfo) {
        self.next = Some(*info);
    }
    fn process_fx(&mut self, _rate: u32, l: &mut [f32], _r: &mut [f32]) {
        let t = self.next.take().expect("a transport before each block");
        self.seen.push((t, l.len()));
    }
}

/// spec: plugins/vst3-hosting.md §1 (transport): hosted plugins see the playing position, tempo and loop.
#[test]
fn plugins_see_the_transport() {
    let mut p = project(vec![long_note(0, 96, 0)], vec![]);
    p.channels[0].kind = ChannelKind::Plugin;
    p.channels[0].mixer_track = 1;
    p.mixer = (0..3).map(model::MixerTrack::new).collect();
    let mut lib = SampleLibrary::default();
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    let inst = Arc::new(std::sync::Mutex::new(Clock::default()));
    let fx = Arc::new(std::sync::Mutex::new(Clock::default()));
    e.set_instrument(0, inst.clone());
    e.set_effect(1, 0, fx.clone());
    // Pattern playback loops (the app turns it on for pattern mode).
    e.set_looping(true);
    let mut out = vec![0.0f32; 512 * 2];
    let blocks = 200;
    for _ in 0..blocks {
        e.process(&mut out);
    }
    // 130 BPM at 48 kHz; the pattern is one bar (4 beats) and loops.
    let fpb = 48000.0 * 60.0 / 130.0;
    let bar = 4.0 * fpb;
    let end = e.length();
    assert!((end as f64 - bar).abs() < 2.0, "one bar: {end} frames");
    for (who, seen) in [
        ("instrument", &inst.lock().unwrap().seen),
        ("effect", &fx.lock().unwrap().seen),
    ] {
        let mut frame = 0u64;
        for (t, n) in seen.iter() {
            if frame >= end {
                frame -= end;
            }
            assert!(
                t.playing && t.tempo == 130.0 && (t.numerator, t.denominator) == (4, 4),
                "{who} {t:?}"
            );
            assert_eq!(t.frame, frame, "{who}");
            assert!((t.beats - frame as f64 / fpb).abs() < 1e-9, "{who} {t:?}");
            assert_eq!(
                (t.bar, t.bar_start),
                (0, 0.0),
                "{who}: a one-bar loop stays in bar 0"
            );
            // The loop is the pattern's length in beats: 384 ticks at 96 PPQ.
            let (a, b) = t.looping.expect("pattern playback loops");
            assert!(a == 0.0 && b == 4.0, "{who} {t:?}");
            frame += *n as u64;
        }
        // Every frame handed out was rendered, in whole ticks (at most one tick ahead).
        let total: usize = seen.iter().map(|s| s.1).sum();
        assert!(
            total >= 512 * blocks && total < 512 * blocks + 231,
            "{who}: every frame is covered ({total})"
        );
        // 48000 * 60 / (130 * 96) = 230.77 samples per tick.
        assert!(
            seen.iter().all(|s| s.1 == 230 || s.1 == 231),
            "{who}: one call per tick"
        );
    }
    let t = TransportInfo {
        looping: None,
        ..fx.lock().unwrap().seen[0].0
    };
    let later = t.advanced(48000 * 3, 48000);
    assert_eq!((later.frame, later.bar), (144000, 1));
    assert!(
        (later.beats - 6.5).abs() < 1e-9 && (later.bar_start - 4.0).abs() < 1e-9,
        "{later:?}"
    );
}

#[test]
fn plugins_see_stopped_transport_during_live_audition_and_playback_transitions() {
    let mut p = project(vec![long_note(0, 96, 0)], vec![]);
    p.channels[0].kind = ChannelKind::Plugin;
    p.channels[0].mixer_track = 1;
    p.mixer = (0..2).map(model::MixerTrack::new).collect();
    let mut e = Engine::new(
        &p,
        &mut SampleLibrary::default(),
        48000,
        PlayMode::Pattern(1),
    );
    let inst = Arc::new(Mutex::new(Clock::default()));
    let fx = Arc::new(Mutex::new(Clock::default()));
    e.set_instrument(0, inst.clone());
    e.set_effect(1, 0, fx.clone());
    e.set_looping(true);
    let mut out = vec![0.0; 8192];
    let check = |e: &mut Engine, playing: bool, looping: bool| {
        inst.lock().unwrap().seen.clear();
        fx.lock().unwrap().seen.clear();
        e.process(&mut vec![0.0; 8192]);
        for clock in [&inst, &fx] {
            let seen = &clock.lock().unwrap().seen;
            assert!(!seen.is_empty());
            assert!(seen.iter().all(|(t, _)| t.playing == playing), "{seen:?}");
            assert!(
                seen.iter().all(|(t, _)| t.looping.is_some() == looping),
                "{seen:?}"
            );
        }
    };
    check(&mut e, true, true);
    e.pause();
    e.process(&mut out);
    check(&mut e, false, true);
    e.resume();
    e.process(&mut out);
    check(&mut e, true, true);
    // The live-only engine keeps processing audition notes and effects after Stop.
    e.clear_schedule();
    e.set_awake(true);
    e.note_on(0, 60, 100);
    e.process(&mut out);
    check(&mut e, false, false);
}

/// spec: plugins/vst3-hosting.md §1: the transport carries the project's time signature, and its bars and the
/// pattern loop follow it (a pattern is whole bars of the project's bar, spec: audio/song-structure.md). The bar
/// is events 17 and 18, beats per bar and steps per beat: 6/8 is (6, 2) (spec: flp/engine-events.md "Project").
#[test]
fn plugins_see_the_project_time_signature() {
    // 6/8: six beats of two sixteenths, three quarter notes. A time division of three beats of three steps has no
    // signature: told as its nine sixteenths, 9/16 (2.25 quarter notes). The 130 BPM count the bar's beats, so the
    // quarter notes the transport counts go at 130 × steps / 4 a minute (spec: audio/timing.md "The tempo counts
    // the bar's beats").
    for (bar, sig, quarters, tempo) in [((6, 2), (6, 8), 3.0, 65.0), ((3, 3), (9, 16), 2.25, 97.5)]
    {
        let fpb = 48000.0 * 60.0 / tempo;
        let mut p = project(vec![long_note(0, 96, 0)], vec![]);
        p.bar = Some(bar);
        p.channels[0].kind = ChannelKind::Plugin;
        let mut lib = SampleLibrary::default();
        let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
        let inst = Arc::new(std::sync::Mutex::new(Clock::default()));
        e.set_instrument(0, inst.clone());
        e.set_looping(true);
        let mut out = vec![0.0f32; 512 * 2];
        e.process(&mut out);
        let t = inst.lock().unwrap().seen[0].0;
        // The one-bar pattern loops after a bar, and the beat after it is in bar 1.
        assert_eq!(
            (t.numerator, t.denominator, t.looping),
            (sig.0, sig.1, Some((0.0, quarters)))
        );
        assert_eq!(t.tempo, tempo);
        let later =
            TransportInfo { looping: None, ..t }.advanced(((quarters + 1.0) * fpb) as u64, 48000);
        assert_eq!((later.bar, later.bar_start), (1, quarters), "{later:?}");
    }
}

// spec: audio/swing.md (whole ticks; notes in the first half of an odd step move towards its middle)
#[test]
fn swing_delays_off_beat_sixteenths() {
    assert_eq!(swing_delay(0, 96, 128, 128), 0);
    assert_eq!(swing_delay(24, 96, 128, 128), 12);
    assert_eq!(swing_delay(24, 96, 64, 128), 6);
    assert_eq!(swing_delay(48, 96, 128, 128), 0);
    assert_eq!(swing_delay(72, 96, 32, 128), 3);
    assert_eq!(swing_delay(24, 96, 0, 128), 0);
    // Swing 50 on the step: 50 / 128 of half a step = 4.69 ticks, truncated.
    assert_eq!(swing_delay(24, 96, 50, 128), 4);
    // The channel's share scales it.
    assert_eq!(swing_delay(24, 96, 128, 64), 6);
    // Off the grid: 6 ticks into the step at full swing lands on the step's middle; the second half stays.
    assert_eq!(swing_delay(30, 96, 128, 128), 6);
    assert_eq!(swing_delay(36, 96, 128, 128), 0);
    assert_eq!(swing_delay(40, 96, 128, 128), 0);
}

/// Main swing reaches played notes: an off-beat step starts late on an instrument channel.
#[test]
fn swing_delays_played_notes() {
    let mut p = project(vec![Note::step(0, 24), Note::step(0, 48)], vec![]);
    p.swing = Some(128);
    p.channels[0].kind = ChannelKind::Plugin;
    let mut lib = SampleLibrary::default();
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    let probe = Arc::new(std::sync::Mutex::new(Probe {
        log: vec![],
        held: vec![],
        at: 0,
    }));
    e.set_instrument(0, probe.clone());
    let mut out = vec![0.0f32; 512 * 2];
    for _ in 0..100 {
        e.process(&mut out);
    }
    let ons: Vec<u64> = probe
        .lock()
        .unwrap()
        .log
        .iter()
        .filter(|l| l.1)
        .map(|l| l.0)
        .collect();
    assert_eq!(
        ons[0],
        laws::tick_to_frame(36.0, 96, 130.0, 48000),
        "{ons:?}"
    );
    assert_eq!(
        ons[1],
        laws::tick_to_frame(48.0, 96, 130.0, 48000),
        "{ons:?}"
    );
}

// spec: audio/song-structure.md "A note": a step has no end of its own and is released with the song.
#[test]
fn a_step_on_an_instrument_is_released_with_the_song() {
    use model::{Clip, ClipSource};
    let mut p = song(
        vec![Note::step(0, 0), long_note(96, 48, 0)],
        vec![Clip::new(0, 384, 0, ClipSource::Pattern(1))],
    );
    p.channels[0].kind = ChannelKind::Plugin;
    let mut lib = SampleLibrary::default();
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    let probe = Arc::new(std::sync::Mutex::new(Probe {
        log: vec![],
        held: vec![],
        at: 0,
    }));
    e.set_instrument(0, probe.clone());
    let end = e.end_tick();
    e.render_all(512);
    drop(e);
    let at = |t: u64| laws::tick_to_frame(t as f64, 96, 130.0, 48000);
    let offs: Vec<(u64, u8)> = probe
        .lock()
        .unwrap()
        .log
        .iter()
        .filter(|l| !l.1)
        .map(|l| (l.0, l.2))
        .collect();
    // The long note ends at its end; the step only on the song's last tick, not after a sixteenth.
    assert_eq!(
        offs,
        vec![(at(144), 60), (at(end - 1), 60)],
        "song end at tick {end}"
    );
}

/// Issue #507: a looping pattern of steps (`-*-*-*-*`) on a hosted instrument never reaches the song's end; each
/// pass of the loop ends the steps it held, so the notes held never pile up. Notes with a length keep their own
/// ends.
#[test]
fn a_looping_pattern_ends_its_steps_every_pass() {
    let mut notes: Vec<Note> = (0..4).map(|k| Note::step(0, 24 + 48 * k)).collect();
    notes.push(Note {
        key: 64,
        ..long_note(0, 48, 0)
    });
    let mut p = project(notes, vec![]);
    p.channels[0].kind = ChannelKind::Plugin;
    let mut lib = SampleLibrary::default();
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    e.set_looping(true);
    let probe = Arc::new(std::sync::Mutex::new(Probe {
        log: vec![],
        held: vec![],
        at: 0,
    }));
    e.set_instrument(0, probe.clone());
    let pass = e.end_tick();
    assert_eq!(pass, 384, "one bar");
    let mut most = 0usize;
    let mut ticks = 0;
    while ticks < pass * 10 {
        let t = e.next_tick().expect("looping playback goes on").1 as u64;
        let log = &probe.lock().unwrap().log;
        let held = |k: u8| {
            log.iter().filter(|l| l.2 == k && l.1).count() as i64
                - log.iter().filter(|l| l.2 == k && !l.1).count() as i64
        };
        // What is held of key 60 is at most the four steps of one pass.
        most = most.max(held(60) as usize);
        if t == 200 {
            assert_eq!(held(64), 0, "the long note ended at its own end");
        }
        ticks += 1;
    }
    drop(e);
    let log = &probe.lock().unwrap().log;
    let ons = log.iter().filter(|l| l.2 == 60 && l.1).count();
    let offs = log.iter().filter(|l| l.2 == 60 && !l.1).count();
    assert!(ons >= 36, "ten passes of four steps: {ons}");
    assert!(most <= 4, "held steps never pile up past one pass: {most}");
    assert!(ons - offs <= 4, "{ons} ons, {offs} offs");
    // The steps' offs come at the loop point, before that tick's note on.
    let i = log.iter().position(|l| l.2 == 60 && !l.1).expect("an off");
    assert!(
        log[i + 1..]
            .iter()
            .any(|l| l.2 == 60 && l.1 && l.0 >= log[i].0)
    );
}

/// Truncate swing notes: a swung note with a length keeps its end; without it the whole note moves (spec:
/// audio/swing.md).
#[test]
fn truncate_swing_notes_keeps_the_end() {
    for (truncate, end) in [(false, 60.0), (true, 48.0)] {
        let mut p = project(vec![long_note(24, 24, 0)], vec![]);
        p.swing = Some(128);
        p.channels[0].kind = ChannelKind::Plugin;
        p.channels[0].misc.truncate_swing = truncate;
        let mut lib = SampleLibrary::default();
        let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
        let probe = Arc::new(std::sync::Mutex::new(Probe {
            log: vec![],
            held: vec![],
            at: 0,
        }));
        e.set_instrument(0, probe.clone());
        let mut out = vec![0.0f32; 512 * 2];
        for _ in 0..100 {
            e.process(&mut out);
        }
        let log = probe.lock().unwrap().log.clone();
        let on = log.iter().find(|l| l.1).map(|l| l.0);
        let off = log.iter().find(|l| !l.1).map(|l| l.0);
        assert_eq!(
            on,
            Some(laws::tick_to_frame(36.0, 96, 130.0, 48000)),
            "{log:?}"
        );
        assert_eq!(
            off,
            Some(laws::tick_to_frame(end, 96, 130.0, 48000)),
            "truncate {truncate}: {log:?}"
        );
    }
}

// spec: plugins/plugin-formats.md (hosting: notes at frame offsets; the channel's volume and pan apply)
#[test]
fn instrument_channels_get_timed_notes() {
    let mut p = project(vec![long_note(96, 48, 0)], vec![]);
    p.channels[0].kind = ChannelKind::Plugin;
    let mut lib = SampleLibrary::default();
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    let probe = Arc::new(std::sync::Mutex::new(Probe {
        log: vec![],
        held: vec![],
        at: 0,
    }));
    e.set_instrument(0, probe.clone());
    assert_eq!(e.report.plugin_channels_silent, 0);
    let mut out = vec![0.0f32; 512 * 2];
    let mut frames = Vec::new();
    for _ in 0..200 {
        e.process(&mut out);
        frames.extend_from_slice(&out);
    }
    let on = laws::tick_to_frame(96.0, 96, 130.0, 48000);
    let off = laws::tick_to_frame(144.0, 96, 130.0, 48000);
    let log = probe.lock().unwrap().log.clone();
    assert_eq!(log.len(), 2, "{log:?}");
    assert_eq!((log[0].0, log[0].1, log[0].2), (on, true, 60));
    assert!((log[0].3 - 100.0 / 128.0).abs() < 1e-6);
    assert_eq!((log[1].0, log[1].1), (off, false));
    // Output = 1.0 x channel gain x pan law while the note is held.
    let (gl, _) = laws::channel_pan(0.0);
    let g = (laws::channel_gain(0.78125) * gl) as f32;
    assert_eq!(frames[(on as usize - 1024) * 2], 0.0);
    let held = (on as usize + 256) * 2;
    assert!((frames[held] - g).abs() < 1e-6, "{} vs {g}", frames[held]);
    // (The probe holds its level for a whole process call; the next span after the note-off is silent.)
    assert_eq!(frames[(off as usize + 1024) * 2], 0.0);
}

/// Plays 1.0 on both sides; `wrapped`: what `Instrument::wrapper_levels` says.
struct Steady {
    wrapped: bool,
}

impl Instrument for Steady {
    fn note_on(&mut self, _: u32, _: u8, _: f32) {}
    fn note_off(&mut self, _: u32, _: u8) {}
    fn process(&mut self, _: u32, left: &mut [f32], right: &mut [f32]) {
        left.fill(1.0);
        right.fill(1.0);
    }
    fn wrapper_levels(&self) -> bool {
        self.wrapped
    }
}

// spec: audio/voice-levels.md "A plugin's output"
/// A third-party plugin gets the pan split of twice the channel's volume, as FL's plugin wrapper gives it (measured
/// on FL 12.5.1); Haze's own instruments get the pan split of the volume.
#[test]
fn a_third_party_plugin_gets_twice_the_channel_volume() {
    let run = |wrapped: bool, pan: f64| {
        let mut p = project(vec![long_note(0, 96, 0)], vec![]);
        p.channels[0].kind = ChannelKind::Plugin;
        p.channels[0].pan = pan;
        let mut e = Engine::new(
            &p,
            &mut SampleLibrary::default(),
            48000,
            PlayMode::Pattern(1),
        );
        e.set_instrument(0, Arc::new(std::sync::Mutex::new(Steady { wrapped })));
        let mut out = vec![0.0f32; 512 * 2];
        for _ in 0..8 {
            e.process(&mut out);
        }
        (out[0], out[1])
    };
    let v = laws::channel_gain(0.78125) as f32;
    let close = |(l, r): (f32, f32), want: (f32, f32)| {
        (l - want.0).abs() < 1e-5 && (r - want.1).abs() < 1e-5
    };
    let c = std::f32::consts::FRAC_1_SQRT_2;
    assert!(
        close(run(true, 0.0), (2.0 * v * c, 2.0 * v * c)),
        "{:?}",
        run(true, 0.0)
    );
    assert!(
        close(run(false, 0.0), (v * c, v * c)),
        "{:?}",
        run(false, 0.0)
    );
    assert!(
        close(run(true, -1.0), (2.0 * v, 0.0)),
        "{:?}",
        run(true, -1.0)
    );
    assert!(close(run(false, -1.0), (v, 0.0)), "{:?}", run(false, -1.0));
}

/// Plays 1.0 on both sides and keeps the channel levels it was given; the engine applies volume and pan.
struct LevelProbe(Vec<crate::instrument::ChannelLevels>);

impl Instrument for LevelProbe {
    fn note_on(&mut self, _: u32, _: u8, _: f32) {}
    fn note_off(&mut self, _: u32, _: u8) {}
    fn process(&mut self, _: u32, left: &mut [f32], right: &mut [f32]) {
        left.fill(1.0);
        right.fill(1.0);
    }
    fn channel_levels(&mut self, levels: crate::instrument::ChannelLevels) -> bool {
        if self.0.last() != Some(&levels) {
            self.0.push(levels);
        }
        false
    }
}

// spec: audio/voice-levels.md "The channel's levels", "Final levels", "Values from automation"
#[test]
fn level_adjustments_scale_and_offset_the_channel() {
    use model::{AutoPoint, Automation, Clip, ClipSource, target};
    let mut p = song(
        vec![long_note(0, 384 * 4, 0)],
        vec![Clip::new(0, 384 * 4, 0, ClipSource::Pattern(1))],
    );
    p.channels[0].kind = ChannelKind::Plugin;
    // Pan offset 3200, multiplier 16640 (1.3: +6.6 dB), mod X offset 64, mod Y offset -128, as the model keeps them.
    p.channels[0].misc.levels = [0.5, 0.3, 0.25, -0.5];
    p.channels[0].sound.cutoff = 200;
    let mut lib = SampleLibrary::default();
    let e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    let ch = &e.channels[0];
    let mult = dsp::level::curve(dsp::level::knob(16640, dsp::level::R12800));
    assert!((mult - 2.155).abs() < 0.01, "{mult}");
    assert_eq!(ch.volume, laws::channel_gain(0.78125) * f64::from(mult));
    assert_eq!(ch.pan_of(ch.pan), 0.5);
    assert_eq!(
        ch.levels(),
        crate::instrument::ChannelLevels {
            volume: ch.volume as f32,
            pan: 0.5,
            mod_x: 0.25,
            mod_y: -0.5
        }
    );
    // The pan and its offset are added as stored integers, then scaled once.
    assert_eq!(ch.pan_of(-0.25), f64::from(1600.0f32 * dsp::level::R6400));
    // A hosted instrument's output gets the channel's volume with the multiplier, panned with the offset.
    let render = |p: &Project| {
        let mut lib = SampleLibrary::default();
        let mut e = Engine::new(p, &mut lib, 48000, PlayMode::Song);
        let probe = Arc::new(Mutex::new(LevelProbe(vec![])));
        e.set_instrument(0, probe.clone());
        let mut out = Vec::new();
        for _ in 0..800 {
            out.extend_from_slice(e.next_tick().unwrap().0);
        }
        let levels = probe.lock().unwrap().0.clone();
        (out, levels)
    };
    let (out, _) = render(&p);
    let (l, r) = (out[1000], out[1001]);
    let (pl, pr) = laws::channel_pan(0.5);
    let g = laws::channel_gain(0.78125) * f64::from(mult);
    assert!(
        (f64::from(l) - g * pl).abs() < 1e-6 && (f64::from(r) - g * pr).abs() < 1e-6,
        "{l} {r}"
    );
    // Automation: the multiplier curve(Round(25600 v) / 12800), the pan offset Round(12800 v) - 6400, the cutoff
    // Round(256 v) moving mod X by its difference to the stored 200, the mod Y offset Round(512 v) - 256.
    let clips = [
        (target::CHANNEL_VOLUME_MULT, 0.75),
        (target::CHANNEL_PAN_OFFSET, 0.25),
        (target::CHANNEL_CUTOFF, 0.5),
        (target::CHANNEL_MOD_Y, 1.0),
    ];
    for (i, &(id, v)) in clips.iter().enumerate() {
        let index = i as u16 + 1;
        let mut c = channel();
        c.index = index;
        c.kind = ChannelKind::Automation;
        // A new clip's range, 0..1 (stored pan 0, volume 12800).
        (c.pan, c.volume) = (-1.0, 1.0);
        p.channels.push(c);
        let points = vec![AutoPoint::new(0.0, v), AutoPoint::new(8.0, v)];
        p.automations.push(Automation {
            channel: index,
            targets: vec![target::channel(0, id)],
            points,

            lfo: Default::default(),
        });
        p.arrangements[0]
            .clips
            .push(Clip::new(384, 768, index, ClipSource::Channel(index)));
    }
    let (out, levels) = render(&p);
    let last = *levels.last().unwrap();
    let mult = dsp::level::curve(dsp::level::knob(19200, dsp::level::R12800));
    let g = laws::channel_gain(0.78125) * f64::from(mult);
    assert_eq!(
        last,
        crate::instrument::ChannelLevels {
            volume: g as f32,
            pan: -0.5,
            mod_x: (64.0 + 128.0 - 200.0) / 256.0,
            mod_y: 1.0
        }
    );
    assert_eq!(levels[0].pan, 0.5, "before the clips: as stored");
    let f = 2 * laws::tick_to_frame(600.0, 96, 130.0, 48000) as usize;
    let (pl, pr) = laws::channel_pan(-0.5);
    assert!(
        (f64::from(out[f]) - g * pl).abs() < 1e-6 && (f64::from(out[f + 1]) - g * pr).abs() < 1e-6
    );
    // Starting before the clips: as stored again.
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    while e.tick <= 600 {
        e.next_tick();
    }
    e.seek_tick(10);
    assert_eq!(e.channels[0].levels().pan, 0.5);
    // Pattern control points move the filter knobs too (0..256).
    let mut ch = Engine::new(&p, &mut lib, 48000, PlayMode::Song)
        .channels
        .remove(0);
    ch.apply(target::CHANNEL_RESONANCE, 64, 48000);
    assert_eq!(ch.levels().mod_y, -0.25);
}

// spec: audio/sampler.md "Gains": a control point's change reaches the voices as one gain ramp per tick, limited by
// the instrument, not over a fixed glide time.
#[test]
fn instruments_get_a_control_points_value_on_its_tick() {
    let mut p = project(vec![long_note(0, 384, 0)], vec![]);
    p.channels[0].kind = ChannelKind::Plugin;
    p.patterns[0].controls = vec![
        ControlPoint::new(24, 0, ControlPoint::VOLUME, 3200),
        ControlPoint::new(48, 0, ControlPoint::PAN, 9600),
    ];
    let mut lib = SampleLibrary::default();
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    let probe = Arc::new(Mutex::new(LevelProbe(vec![])));
    e.set_instrument(0, probe.clone());
    while e.tick <= 60 {
        e.next_tick();
    }
    let levels = probe.lock().unwrap().0.clone();
    let ch = &e.channels[0];
    let quarter = (laws::channel_gain(0.25) * f64::from(ch.adjust.mult)) as f32;
    let vols: Vec<f32> = levels.iter().map(|l| l.volume).collect();
    let pans: Vec<f32> = levels.iter().map(|l| l.pan).collect();
    assert_eq!(
        vols.iter().filter(|&&v| v != vols[0]).collect::<Vec<_>>(),
        vec![&quarter; 2],
        "no value on the way"
    );
    assert_eq!(
        pans.iter().filter(|&&p| p != pans[0]).count(),
        1,
        "{pans:?}"
    );
    assert_eq!(*pans.last().unwrap(), ch.pan_of(0.5) as f32);
}

/// A busy instrument never blocks the audio callback and receives the missed note when available.
#[test]
fn a_busy_instrument_recovers_without_waiting() {
    let mut p = project(vec![long_note(0, 48, 0)], vec![]);
    p.channels[0].kind = ChannelKind::Plugin;
    let mut e = Engine::new(
        &p,
        &mut SampleLibrary::default(),
        48000,
        PlayMode::Pattern(1),
    );
    e.busy_wait = Duration::from_secs(30);
    let probe = Arc::new(Mutex::new(Probe {
        log: vec![],
        held: vec![],
        at: 0,
    }));
    e.set_instrument(0, probe.clone());
    let held = probe.lock().unwrap();
    let mut out = vec![0.0; 512 * 2];
    e.process(&mut out);
    assert!(e.take_missed() > 0);
    assert!(out.iter().all(|v| *v == 0.0));
    drop(held);
    e.process(&mut out);
    assert!(out.iter().any(|v| *v > 0.0));
    assert_eq!(probe.lock().unwrap().log.iter().filter(|l| l.1).count(), 1);
}

/// An instrument still busy after the wait misses the tick: its notes wait and its frames are made up when it is
/// reached again, so it plays on in time (heard as a gap, not as a shift).
#[test]
fn instruments_busy_too_long_catch_up() {
    let mut p = project(vec![long_note(0, 96, 0)], vec![]);
    p.channels[0].kind = ChannelKind::Plugin;
    let mut lib = SampleLibrary::default();
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    e.busy_wait = Duration::ZERO;
    let probe = Arc::new(std::sync::Mutex::new(Probe {
        log: vec![],
        held: vec![],
        at: 0,
    }));
    e.set_instrument(0, probe.clone());
    let mut out = vec![0.0f32; 512 * 2];
    let held = probe.lock().unwrap();
    e.process(&mut out);
    drop(held);
    let missed = e.take_missed();
    assert!(missed >= 2, "{missed}");
    assert!(out.iter().all(|v| *v == 0.0), "a gap while it is busy");
    assert_eq!(probe.lock().unwrap().at, 0);
    e.process(&mut out);
    let p = probe.lock().unwrap();
    assert_eq!(p.at, e.frame, "in time again");
    assert_eq!(
        p.log.iter().map(|l| (l.0, l.1)).collect::<Vec<_>>(),
        vec![(0, true)],
        "the note it missed, where it was due"
    );
    assert!(out[out.len() - 2] > 0.0, "playing again");
    assert_eq!(e.take_missed(), 0);
}

/// A sampler channel played by a hosted sampler (Haze's Lemon Sampler): its notes go to the instrument, the
/// engine's own voice for the channel (the empty sampler's tone) stays silent.
#[test]
fn sampler_channels_can_be_played_by_an_instrument() {
    let p = project(vec![long_note(0, 48, 0)], vec![]);
    assert_eq!(p.channels[0].kind, ChannelKind::Sampler);
    let mut lib = SampleLibrary::default();
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    let probe = Arc::new(std::sync::Mutex::new(Probe {
        log: vec![],
        held: vec![],
        at: 0,
    }));
    e.set_instrument(0, probe.clone());
    assert!(e.has_instrument(0));
    let mut out = vec![0.0f32; 512 * 2];
    let mut frames = Vec::new();
    for _ in 0..40 {
        e.process(&mut out);
        frames.extend_from_slice(&out);
    }
    let log = probe.lock().unwrap().log.clone();
    assert_eq!((log[0].1, log[0].2), (true, 60), "{log:?}");
    // Only the probe's flat level: no tone voice on top of it.
    let (gl, _) = laws::channel_pan(0.0);
    let g = (laws::channel_gain(p.channels[0].volume) * gl) as f32;
    assert!(
        frames
            .as_chunks::<2>()
            .0
            .iter()
            .all(|f| f[0] == 0.0 || (f[0] - g).abs() < 1e-6)
    );
}

#[test]
fn rack_midi_reaches_inserts_in_frame_and_channel_order() {
    struct RackMidi(u8, Vec<MixerMidi>);

    impl Instrument for RackMidi {
        fn note_on(&mut self, offset: u32, key: u8, _velocity: f32) {
            self.1.push(MixerMidi {
                offset: offset + 3,
                port: self.0,
                bytes: [0x91, key, 127],
            });
        }

        fn note_off(&mut self, offset: u32, key: u8) {
            self.1.push(MixerMidi {
                offset,
                port: self.0,
                bytes: [0x81, key, 0],
            });
        }

        fn mixer_midi(&mut self, send: &mut dyn FnMut(MixerMidi)) {
            self.1.drain(..).for_each(send);
        }

        fn process(&mut self, _: u32, l: &mut [f32], r: &mut [f32]) {
            l.fill(0.0);
            r.fill(0.0);
        }
    }

    #[derive(Default)]
    struct Input(Vec<MixerMidi>);

    impl crate::HostedEffect for Input {
        fn mixer_midi_fx(&mut self, events: &[MixerMidi]) {
            self.0.extend_from_slice(events);
        }

        fn process_fx(&mut self, _: u32, _: &mut [f32], _: &mut [f32]) {}
    }

    let mut p = project(vec![], vec![]);
    p.channels.push(Channel {
        index: 1,
        ..channel()
    });
    p.mixer = (0..2).map(model::MixerTrack::new).collect();
    let mut lib = SampleLibrary::default();
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    e.set_threads(Some(crate::parallel::Pool::new(2, None)));
    let input = Arc::new(Mutex::new(Input::default()));
    e.set_effect(1, 0, input.clone());
    for (row, port, key) in [(0, 22, 60), (1, 11, 72)] {
        e.set_instrument(
            row,
            Arc::new(Mutex::new(RackMidi(port, Vec::with_capacity(4)))),
        );
        e.note_on(row, key, 100);
    }
    e.next_tick();
    e.note_off(1, 72);
    e.note_off(0, 60);
    e.next_tick();
    e.next_tick();

    assert_eq!(
        input.lock().unwrap().0,
        [
            MixerMidi {
                offset: 3,
                port: 22,
                bytes: [0x91, 60, 127]
            },
            MixerMidi {
                offset: 3,
                port: 11,
                bytes: [0x91, 72, 127]
            },
            MixerMidi {
                offset: 0,
                port: 22,
                bytes: [0x81, 60, 0]
            },
            MixerMidi {
                offset: 0,
                port: 11,
                bytes: [0x81, 72, 0]
            },
        ]
    );
}

/// A slow-decaying tail: follows the loudest input and lets it fall away (a reverb's tail, for the test).
struct Ring(f32);

impl crate::instrument::HostedEffect for Ring {
    fn process_fx(&mut self, _rate: u32, left: &mut [f32], right: &mut [f32]) {
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            self.0 = (self.0 * 0.9995).max(l.abs());
            *l = self.0;
            *r = self.0;
        }
    }

    fn reset_fx(&mut self) {
        self.0 = 0.0;
    }
}

/// A held tick also bypasses a busy effect rather than waiting for the UI thread.
#[test]
fn held_ticks_do_not_wait_for_busy_effects() {
    let mut p = project(vec![long_note(0, 384, 0)], vec![]);
    p.channels[0].mixer_track = 1;
    p.mixer = (0..2).map(model::MixerTrack::new).collect();
    let mut e = Engine::new(
        &p,
        &mut SampleLibrary::default(),
        48000,
        PlayMode::Pattern(1),
    );
    e.busy_wait = Duration::from_secs(30);
    let fx = Arc::new(Mutex::new(Ring(0.0)));
    e.set_effect(1, 0, fx.clone());
    for _ in 0..4 {
        e.next_tick();
    }
    e.pause();
    while !e.held {
        e.next_tick();
    }
    let held = fx.lock().unwrap();
    e.next_tick();
    assert!(e.take_missed() > 0);
    drop(held);
    e.next_tick();
    assert_eq!(e.take_missed(), 0);
}

// spec: audio/transport.md "Pause", "Tails after Pause and Stop"
#[test]
fn pause_holds_the_position_and_lets_the_plugins_ring_out() {
    let mut p = project(vec![long_note(0, 384 * 4, 0)], vec![]);
    p.channels[0].kind = ChannelKind::Plugin;
    p.channels[0].mixer_track = 1;
    p.mixer = (0..2).map(model::MixerTrack::new).collect();
    let mut lib = SampleLibrary::default();
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    let probe = Arc::new(std::sync::Mutex::new(Probe {
        log: vec![],
        held: vec![],
        at: 0,
    }));
    e.set_instrument(0, probe.clone());
    e.set_effect(1, 0, Arc::new(Mutex::new(Ring(0.0))));
    let peak = |e: &mut Engine, ticks: usize| {
        let mut m = 0.0f32;
        for _ in 0..ticks {
            if let Some((s, ..)) = e.next_tick() {
                m = s.iter().fold(m, |m, v| m.max(v.abs()));
            }
        }
        m
    };
    let playing = peak(&mut e, 20);
    assert!(
        playing > 0.1,
        "the note sounds through the effect: {playing}"
    );
    e.pause();
    // About 6 ms of fade (a tick is about 230 frames), then the channels are held where they are.
    peak(&mut e, 4);
    let (tick, at) = (e.tick, probe.lock().unwrap().at);
    assert!(e.paused() && !e.finished());
    // Held ticks are handed out at the held position, which stays put all through them.
    for _ in 0..3 {
        let (_, t, f, held, _) = e.next_tick().unwrap();
        assert_eq!((t, f, held), (tick as f64, e.frame, true), "a held tick");
        assert_eq!(
            (e.tick_position(), e.position()),
            (tick as f64, e.frame),
            "the position holds"
        );
    }
    let tail = peak(&mut e, 40);
    assert!(
        tail > 0.01 && tail < playing,
        "the effect's tail rings on while paused: {tail}"
    );
    let probe_now = probe.lock().unwrap();
    assert_eq!(e.tick, tick, "the position is held");
    assert!(probe_now.at > at, "the instrument goes on being processed");
    assert!(
        probe_now.held.is_empty(),
        "its note was let go of: {:?}",
        probe_now.held
    );
    drop(probe_now);
    // Resume: playback goes on from where it was held; the note let go of does not come back.
    e.resume();
    assert!(!e.paused());
    let frame = e.frame;
    let (_, t, f, held, _) = e.next_tick().unwrap();
    assert_eq!(
        (t, f, held),
        (tick as f64, frame, false),
        "goes on from the held tick and frame"
    );
    peak(&mut e, 20);
    assert!(
        e.tick > tick && probe.lock().unwrap().held.is_empty(),
        "the note is not started again"
    );
}

/// A key held twice at a pause (a note still sounding as another starts the same key, as two clips meeting do):
/// the instrument gets a note off for each, so neither voice rings on while paused.
#[test]
fn a_key_held_twice_gets_two_note_offs_at_a_pause() {
    /// Holds one voice per note on, and lets one go per note off.
    struct Voices(Vec<u8>);
    impl crate::Instrument for Voices {
        fn note_on(&mut self, _offset: u32, key: u8, _velocity: f32) {
            self.0.push(key);
        }
        fn note_off(&mut self, _offset: u32, key: u8) {
            if let Some(i) = self.0.iter().position(|&k| k == key) {
                self.0.remove(i);
            }
        }
        fn process(&mut self, _rate: u32, l: &mut [f32], r: &mut [f32]) {
            let v = if self.0.is_empty() { 0.0 } else { 1.0 };
            l.fill(v);
            r.fill(v);
        }
    }
    let mut p = project(vec![long_note(0, 384, 0), long_note(96, 384, 0)], vec![]);
    p.channels[0].kind = ChannelKind::Plugin;
    let mut lib = SampleLibrary::default();
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    let inst = Arc::new(std::sync::Mutex::new(Voices(Vec::new())));
    e.set_instrument(0, inst.clone());
    while e.tick < 120 {
        e.next_tick();
    }
    assert_eq!(inst.lock().unwrap().0.len(), 2, "both notes sound");
    e.pause();
    for _ in 0..10 {
        e.next_tick();
    }
    assert!(e.held());
    assert_eq!(
        inst.lock().unwrap().0,
        Vec::<u8>::new(),
        "every voice let go of"
    );
}

/// An instrument whose notes fade out over its release: a level that falls by `fall` each frame once let go of.
struct Release {
    level: f32,
    on: bool,
    fall: f32,
}

impl crate::Instrument for Release {
    fn note_on(&mut self, _offset: u32, _key: u8, _velocity: f32) {
        (self.level, self.on) = (1.0, true);
    }
    fn note_off(&mut self, _offset: u32, _key: u8) {
        self.on = false;
    }
    fn process(&mut self, _rate: u32, l: &mut [f32], r: &mut [f32]) {
        for (a, b) in l.iter_mut().zip(r.iter_mut()) {
            (*a, *b) = (self.level, self.level);
            if !self.on {
                self.level *= self.fall;
            }
        }
    }
}

/// A hosted instrument's release rings on through a pause, decaying as it would have, and is not cut by the
/// pause's fade (spec: audio/transport.md "Tails after Pause and Stop": FL processes the instruments while paused).
#[test]
fn an_instruments_release_rings_on_while_paused() {
    let mut p = project(vec![long_note(0, 384 * 4, 0)], vec![]);
    p.channels[0].kind = ChannelKind::Plugin;
    let mut lib = SampleLibrary::default();
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    // About -60 dB after one second.
    let fall = (1e-3f32).powf(1.0 / 48000.0);
    e.set_instrument(
        0,
        Arc::new(std::sync::Mutex::new(Release {
            level: 0.0,
            on: false,
            fall,
        })),
    );
    let peaks = |e: &mut Engine, ticks: usize| -> Vec<f32> {
        let mut v = Vec::new();
        for _ in 0..ticks {
            if let Some((s, ..)) = e.next_tick() {
                v.push(s.iter().fold(0.0f32, |m, x| m.max(x.abs())));
            }
        }
        v
    };
    let playing = peaks(&mut e, 20);
    assert!(
        playing.iter().all(|&v| v > 0.1),
        "the note sounds: {playing:?}"
    );
    e.pause();
    let paused = peaks(&mut e, 60);
    assert!(e.held(), "held");
    // Every tick of the pause: no drop to silence at the fade, a release decaying smoothly.
    assert!(
        paused[0] >= playing[0] * 0.99,
        "not faded out: {} of {}",
        paused[0],
        playing[0]
    );
    assert!(
        paused.windows(2).all(|w| w[1] <= w[0] && w[1] > 0.0),
        "decays: {paused:?}"
    );
    let last = *paused.last().unwrap();
    assert!(
        last < paused[5] * 0.9,
        "the release goes on while paused: {} -> {last}",
        paused[5]
    );
}

/// An instrument's editor is open: the live engine keeps processing it with no note from the host, so a note
/// from the editor's own keyboard sounds; closed, the engine is over once silent.
#[test]
fn an_awake_live_engine_processes_its_instruments() {
    let mut p = project(vec![], vec![]);
    p.channels[0].kind = ChannelKind::Plugin;
    let mut lib = SampleLibrary::default();
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    e.clear_schedule();
    let probe = Arc::new(std::sync::Mutex::new(Probe {
        log: vec![],
        held: vec![],
        at: 0,
    }));
    e.set_instrument(0, probe.clone());
    assert!(e.next_tick().is_none(), "idle live engine renders nothing");
    e.set_awake(true);
    let quiet = e.next_tick().map(|(s, ..)| s.iter().all(|&v| v == 0.0));
    assert_eq!(quiet, Some(true), "awake: rendered, silent");
    assert!(probe.lock().unwrap().at > 0, "the instrument was processed");
    // A key pressed in the plugin's editor (the host sent no note).
    probe.lock().unwrap().held.push(70);
    let loud = e.next_tick().map(|(s, ..)| s.iter().any(|&v| v != 0.0));
    assert_eq!(loud, Some(true), "the editor's note is heard");
    probe.lock().unwrap().held.clear();
    e.set_awake(false);
    let mut ticks = 0;
    while e.next_tick().is_some() {
        ticks += 1;
        assert!(ticks < 10_000, "finishes once silent");
    }
}

/// A paused playback whose instruments another stream processes lets go of its held notes, once.
#[test]
fn released_instrument_notes_end_once() {
    let mut p = project(vec![], vec![]);
    p.channels[0].kind = ChannelKind::Plugin;
    let mut lib = SampleLibrary::default();
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    let probe = Arc::new(std::sync::Mutex::new(Probe {
        log: vec![],
        held: vec![],
        at: 0,
    }));
    e.set_instrument(0, probe.clone());
    e.note_on(0, 64, 100);
    let mut out = vec![0.0f32; 256];
    e.process(&mut out);
    assert_eq!(probe.lock().unwrap().held, [64]);
    e.release_instruments();
    assert!(probe.lock().unwrap().held.is_empty(), "released at once");
    e.note_off(0, 64);
    drop(e);
    let offs = probe.lock().unwrap().log.iter().filter(|l| !l.1).count();
    assert_eq!(offs, 1, "one note off");
}

#[test]
fn pausing_does_not_block_on_a_busy_instrument() {
    let mut p = project(vec![long_note(0, 384, 0)], vec![]);
    p.channels[0].kind = ChannelKind::Plugin;
    let mut e = Engine::new(
        &p,
        &mut SampleLibrary::default(),
        48000,
        PlayMode::Pattern(1),
    );
    let probe = Arc::new(std::sync::Mutex::new(Probe {
        log: vec![],
        held: vec![],
        at: 0,
    }));
    e.set_instrument(0, probe.clone());
    e.render_tick();
    assert_eq!(probe.lock().unwrap().held, [60]);
    e.pause();
    // The last fade tick runs while another thread owns the plugin. A blocking lock here would deadlock.
    let guard = probe.lock().unwrap();
    e.fade_out = 1;
    e.render_tick();
    assert!(e.held);
    assert!(!e.deferred_releases.is_empty());
    assert_eq!(guard.held, [60]);
    drop(guard);
    e.render_tick();
    assert!(e.deferred_releases.is_empty());
    assert!(probe.lock().unwrap().held.is_empty());
}

/// A controller's pitch bend (spec: ui/midi-settings.md §4): a native channel bends ±200 cents linearly; an
/// instrument channel's plugin gets the message on the next tick instead.
#[test]
fn pitch_bend_from_a_controller() {
    let mut p = project(vec![], vec![]);
    let mut lib = SampleLibrary::default();
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    let base = e.channels[0].pitch_from_60();
    for (bytes, cents) in [
        ([0xe0, 0x7f, 0x7f], 200.0),
        ([0xe0, 0, 0], -200.0),
        ([0xe0, 0, 0x60], 100.0),
        ([0xe0, 0, 0x40], 0.0),
    ] {
        e.midi(0, bytes, 200.0);
        let got = e.channels[0].pitch_from_60() - base;
        assert!(
            (got - cents).abs() < 0.1,
            "{bytes:?}: {got} cents, not {cents}"
        );
    }
    p.channels[0].kind = ChannelKind::Plugin;
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    let probe = Arc::new(std::sync::Mutex::new(Probe {
        log: vec![],
        held: vec![],
        at: 0,
    }));
    e.set_instrument(0, probe.clone());
    e.midi(0, [0xe0, 0x7f, 0x7f], 200.0);
    assert_eq!(
        (e.inst_midi.len(), e.channels[0].bend),
        (1, 0.0),
        "queued for the plugin"
    );
    let mut out = vec![0.0f32; 256];
    e.process(&mut out);
    assert!(e.inst_midi.is_empty(), "delivered");
}

/// Paused, the playback still plays what is played live: a typed note sounds and stops with its note off, and a
/// tap's click is heard, while the song's own voices stay where they were held. So the paused (or stopped and
/// ringing) playback stays the stream's engine, and no other has to take its plugins over.
#[test]
fn a_held_engine_plays_live_notes() {
    let p = project(vec![long_note(0, 384 * 4, 0)], vec![]);
    let mut lib = SampleLibrary::default();
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    let peaks = |e: &mut Engine, ticks: usize| -> Vec<f32> {
        (0..ticks)
            .filter_map(|_| {
                e.next_tick()
                    .map(|(s, ..)| s.iter().fold(0.0f32, |m, x| m.max(x.abs())))
            })
            .collect()
    };
    assert!(
        peaks(&mut e, 20).iter().any(|&v| v > 0.05),
        "the song sounds"
    );
    e.pause();
    let held = peaks(&mut e, 20);
    assert!(
        e.held() && held[10..].iter().all(|&v| v == 0.0),
        "held, silent: {held:?}"
    );
    let song: Vec<f64> = e
        .voices
        .iter()
        .filter(|v| v.live.is_none())
        .map(|v| v.pos)
        .collect();
    e.note_on(0, 72, 100);
    assert!(
        peaks(&mut e, 10).iter().all(|&v| v > 0.05),
        "the typed note sounds"
    );
    e.note_off(0, 72);
    let after = peaks(&mut e, 200);
    assert!(
        *after.last().unwrap() == 0.0,
        "and stops: {:?}",
        &after[..20]
    );
    let still: Vec<f64> = e
        .voices
        .iter()
        .filter(|v| v.live.is_none())
        .map(|v| v.pos)
        .collect();
    assert_eq!(song, still, "the song's voices stay where they were held");
    e.tap_click(true, 0);
    assert!(
        peaks(&mut e, 4).iter().any(|&v| v > 0.01),
        "a tap's click is heard"
    );
    // A key held through Resume is cancelled before the song comes back in.
    e.note_on(0, 76, 100);
    peaks(&mut e, 4);
    e.resume();
    peaks(&mut e, 4);
    assert!(
        !e.voices.iter().any(|v| v.live == Some(76)),
        "the held key ends on Resume"
    );
}

#[test]
fn dropping_an_engine_releases_held_instrument_notes() {
    let mut p = project(vec![], vec![]);
    p.channels[0].kind = ChannelKind::Plugin;
    let mut lib = SampleLibrary::default();
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    let probe = Arc::new(std::sync::Mutex::new(Probe {
        log: vec![],
        held: vec![],
        at: 0,
    }));
    e.set_instrument(0, probe.clone());
    e.note_on(0, 64, 100);
    let mut out = vec![0.0f32; 256];
    e.process(&mut out);
    drop(e);
    assert!(
        probe.lock().unwrap().held.is_empty(),
        "note released on drop"
    );
}

fn long_note(position: u32, length: u32, repeat: u8) -> Note {
    Note {
        length,
        repeat,
        ..Note::step(0, position)
    }
}

fn render(p: &Project) -> Vec<f32> {
    let mut lib = SampleLibrary::new(None);
    Engine::new(p, &mut lib, 44100, PlayMode::Pattern(1)).render_all(512)
}

fn peak(x: &[f32], ch: usize) -> f32 {
    x.as_chunks::<2>()
        .0
        .iter()
        .map(|f| f[ch].abs())
        .fold(0.0, f32::max)
}

// spec: audio/song-structure.md "Slide notes", audio/note-rules.md "Glides"
#[test]
fn slide_notes_glide_the_sounding_voice_and_make_no_sound() {
    let slide = |position: u32, length: u32, key: u16, velocity: u8| Note {
        key,
        velocity,
        flags: 0x4000 | Note::SLIDE,
        ..long_note(position, length, 0)
    };
    // A note on key 60, a slide note to 72 at tick 96 lasting 3 ticks with a lower velocity, then one back to 60.
    let p = project(
        vec![
            long_note(0, 384, 0),
            slide(96, 3, 72, 50),
            slide(200, 0, 60, 100),
        ],
        vec![],
    );
    let mut lib = SampleLibrary::new(None);
    let mut e = Engine::new(&p, &mut lib, 44100, PlayMode::Pattern(1));
    let after = |e: &mut Engine, tick: u64| {
        while e.tick <= tick {
            e.next_tick();
        }
        assert_eq!(e.voices.len(), 1, "slide notes start no voice");
        (e.voices[0].step, e.voices[0].vel)
    };
    let (rate, vel) = after(&mut e, 95);
    // Four steps of 300 cents, the first on the slide's own tick: an octave up after tick 99.
    let (r96, v96) = after(&mut e, 96);
    assert!(
        (r96 / rate - 2f64.powf(0.25)).abs() < 1e-6,
        "{}",
        r96 / rate
    );
    assert!(v96 < vel);
    let (r99, v99) = after(&mut e, 99);
    assert!((r99 / rate - 2.0).abs() < 1e-5, "{}", r99 / rate);
    assert!((v99 - laws::velocity_gain(50)).abs() < 1e-6);
    assert_eq!(after(&mut e, 150).0, r99, "the glide is over");
    // Length 0: the whole way in one step on its tick; the velocity goes back too.
    let (r200, v200) = after(&mut e, 200);
    assert!((r200 / rate - 1.0).abs() < 1e-5 && (v200 - vel).abs() < 1e-6);
    // Without a sounding voice a slide note does nothing and is not heard.
    let quiet = project(vec![slide(0, 96, 72, 100)], vec![]);
    assert_eq!(peak(&render(&quiet), 0), 0.0);
    // Only the voices of the slide note's colour move: one of colour 2 leaves a voice of colour 0 where it is.
    let other = Note {
        group: 2,
        ..slide(96, 0, 72, 50)
    };
    let p = project(vec![long_note(0, 384, 0), other], vec![]);
    let mut e = Engine::new(&p, &mut lib, 44100, PlayMode::Pattern(1));
    assert_eq!(
        after(&mut e, 95),
        after(&mut e, 120),
        "another colour's slide moves nothing"
    );
}

#[test]
fn repeat_retriggers_inside_the_note() {
    let mut report = EngineReport::default();
    let mut ticks = |p: &Project| -> Vec<(u64, u64)> {
        let (t, _) = schedule(p, PlayMode::Pattern(1), &mut report);
        t.iter().map(|s| (s.tick, s.len)).collect()
    };
    // 1/8 (48 ticks) over 384 ticks: eight triggers, the last one 48 ticks long.
    let t = ticks(&project(vec![long_note(0, 384, 4)], vec![]));
    assert_eq!(t.len(), 8);
    assert_eq!(t[1], (48, 336));
    assert_eq!(t[7], (336, 48));
    // Counts measured in FL for a 384-tick note (index 1..=14).
    let counts = [4, 6, 6, 8, 11, 12, 16, 22, 24, 32, 43, 48, 64, 96];
    for (i, want) in counts.iter().enumerate() {
        let got = ticks(&project(vec![long_note(0, 384, i as u8 + 1)], vec![])).len();
        assert_eq!(got, *want, "repeat index {}", i + 1);
    }
    // No repeat, and a plain step (one step long) with a step-sized repeat: one trigger.
    assert_eq!(ticks(&project(vec![long_note(0, 384, 0)], vec![])).len(), 1);
    assert_eq!(ticks(&project(vec![long_note(48, 0, 7)], vec![])).len(), 1);
}

fn last_sound(x: &[f32]) -> usize {
    x.as_chunks::<2>()
        .0
        .iter()
        .rposition(|f| f[0].abs() > 1e-5)
        .unwrap_or(0)
}

fn with_envelope(index: usize, e: model::Envelope) -> Project {
    let mut p = project(vec![long_note(0, 24, 0)], vec![]);
    p.channels[0].envelopes[index] = e;
    p
}

#[test]
fn volume_envelope_shapes_and_ends_the_note() {
    // spec: audio/channel-envelopes.md
    let plain = render(&project(vec![long_note(0, 24, 0)], vec![]));
    assert!(
        last_sound(&plain) > 44100,
        "the plain tone rings past a second"
    );
    let off = model::Envelope {
        enabled: true,
        delay: 100,
        attack: 100,
        hold: 100,
        decay: 100,
        sustain: 128,
        release: 100,
        ..Default::default()
    };
    // Envelope on, nothing set: full level, and the note ends with its length (24 ticks = 0.115 s) plus a short fade.
    let on = render(&with_envelope(model::Envelope::VOLUME, off));
    let end = last_sound(&on);
    assert!(end < ((0.115 + 0.02) * 44100.0) as usize, "ended at {end}");
    assert!(end > (0.115 * 44100.0) as usize, "ended at {end}");
    // A 0.83 s attack keeps the start quiet.
    let slow = render(&with_envelope(
        model::Envelope::VOLUME,
        model::Envelope {
            attack: 25000,
            ..off
        },
    ));
    let head = |x: &[f32]| {
        x[..4410]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|f| f[0].abs())
            .fold(0.0, f32::max)
    };
    assert!(
        head(&slow) < 0.12 * head(&on),
        "{} vs {}",
        head(&slow),
        head(&on)
    );
    // A release of 0.47 s lets the note ring on after its length.
    let rel = render(&with_envelope(
        model::Envelope::VOLUME,
        model::Envelope {
            release: 20000,
            ..off
        },
    ));
    assert!(last_sound(&rel) > 44100 / 2 && last_sound(&rel) > end + 10_000);
}

#[test]
fn pitch_envelope_shifts_the_sample() {
    let plain = render(&project(vec![long_note(0, 24, 0)], vec![]));
    let up = model::Envelope {
        enabled: true,
        delay: 100,
        attack: 100,
        hold: 100,
        decay: 100,
        sustain: 128,
        release: 20000,
        amount: 1200,
        ..Default::default()
    };
    let high = render(&with_envelope(model::Envelope::PITCH, up));
    // An octave up while the note is held, falling back over the release: the 1.5 s tone ends sooner.
    assert!(
        last_sound(&plain) > 60_000 && last_sound(&high) + 8_000 < last_sound(&plain),
        "{} vs {}",
        last_sound(&plain),
        last_sound(&high)
    );
}

#[test]
fn controls_are_scheduled_per_pattern_and_clip() {
    let pts = vec![
        ControlPoint::new(24, 0, ControlPoint::VOLUME, 6400),
        ControlPoint::new(96, 3, ControlPoint::PAN, 0),
    ];
    let p = project(vec![long_note(0, 96, 0)], pts);
    let c = schedule_controls(&p, PlayMode::Pattern(1));
    assert_eq!(
        c,
        vec![
            (24, u32::from(ControlPoint::VOLUME), 6400),
            (96, 3 << 16 | u32::from(ControlPoint::PAN), 0)
        ]
    );
}

#[test]
fn song_without_clips_is_silent_and_pattern_still_plays() {
    let mut p = project(
        vec![long_note(0, 96, 0)],
        vec![ControlPoint::new(24, 0, ControlPoint::PAN, 0)],
    );
    p.current_pattern = Some(1);
    let render_mode = |p: &Project, mode| {
        let mut engine = Engine::new(p, &mut SampleLibrary::new(None), 48000, mode);
        let mut out = vec![1.0; 2 * 8192];
        engine.process(&mut out);
        out
    };
    // A missing arrangement and an existing empty arrangement both contain no clips.
    for has_arrangement in [false, true] {
        if has_arrangement {
            p.arrangements.push(model::Arrangement::default());
        }
        assert!(scheduled_notes(&p, PlayMode::Song).is_empty());
        assert!(schedule_controls(&p, PlayMode::Song).is_empty());
        assert!(
            render_mode(&p, PlayMode::Song)
                .iter()
                .all(|&sample| sample == 0.0)
        );
        assert_eq!(scheduled_notes(&p, PlayMode::Pattern(1)).len(), 1);
        assert_eq!(schedule_controls(&p, PlayMode::Pattern(1)).len(), 1);
        assert!(peak(&render_mode(&p, PlayMode::Pattern(1)), 0) > 0.01);
    }
}

#[test]
fn song_places_only_explicit_pattern_clips_and_their_controls() {
    use model::{Clip, ClipSource};
    let mut p = project(
        vec![long_note(0, 96, 0)],
        vec![ControlPoint::new(24, 0, ControlPoint::PAN, 0)],
    );
    p.current_pattern = Some(1);
    p.arrangements.push(model::Arrangement {
        clips: vec![Clip::new(192, 384, 0, ClipSource::Pattern(1))],
        ..Default::default()
    });
    assert_eq!(
        scheduled_notes(&p, PlayMode::Song)
            .iter()
            .map(|n| n.0)
            .collect::<Vec<_>>(),
        [192]
    );
    assert_eq!(
        schedule_controls(&p, PlayMode::Song),
        [(216, u32::from(ControlPoint::PAN), 0)]
    );
    let mut engine = Engine::new(&p, &mut SampleLibrary::new(None), 48000, PlayMode::Song);
    let mut out = vec![0.0; 2 * 60000];
    engine.process(&mut out);
    assert!(out[..2 * 8192].iter().all(|&sample| sample == 0.0));
    assert!(peak(&out, 0) > 0.01);

    p.arrangements[0].clips[0].muted = true;
    assert!(scheduled_notes(&p, PlayMode::Song).is_empty());
    assert!(schedule_controls(&p, PlayMode::Song).is_empty());
}

#[test]
fn song_markers_remain_independent_of_clips_and_pattern_markers() {
    use model::TimeMarker;
    let signature = |numerator| TimeMarker {
        kind: TimeMarker::SIGNATURE,
        numerator,
        denominator: 4,
        ..TimeMarker::new(0, "")
    };
    let mut p = project(vec![], vec![]);
    p.patterns[0].markers = vec![signature(5)];
    p.arrangements.push(model::Arrangement {
        markers: vec![
            signature(3),
            TimeMarker {
                kind: TimeMarker::START,
                ..TimeMarker::new(96, "")
            },
        ],
        ..Default::default()
    });
    assert_eq!(click_bars(&p, PlayMode::Song)[0].2, 3);
    assert_eq!(click_bars(&p, PlayMode::Pattern(1))[0].2, 5);
    let song = Engine::new(&p, &mut SampleLibrary::new(None), 48000, PlayMode::Song);
    assert_eq!(song.marks.start(), Some(96));
    let pattern = Engine::new(
        &p,
        &mut SampleLibrary::new(None),
        48000,
        PlayMode::Pattern(1),
    );
    assert!(pattern.marks.is_empty());
}

#[test]
fn volume_point_replaces_channel_volume() {
    let note = vec![long_note(0, 96, 0)];
    let plain = render(&project(note.clone(), vec![]));
    // v = 0.5 from the first tick: the note plays at law(0.5) / law(0.78125) = 0.4204 of the default.
    let quiet = render(&project(
        note.clone(),
        vec![ControlPoint::new(0, 0, ControlPoint::VOLUME, 6400)],
    ));
    let ratio = peak(&quiet, 0) / peak(&plain, 0);
    assert!((ratio - 0.4204).abs() < 0.002, "ratio {ratio}");
    // A point equal to the channel's own volume changes nothing.
    let same = render(&project(
        note,
        vec![ControlPoint::new(0, 0, ControlPoint::VOLUME, 10000)],
    ));
    assert_eq!(same, plain);
}

#[test]
fn pan_point_moves_the_note() {
    let note = vec![long_note(0, 96, 0)];
    let left = render(&project(
        note,
        vec![ControlPoint::new(0, 0, ControlPoint::PAN, 0)],
    ));
    assert!(peak(&left, 0) > 0.05);
    assert!(peak(&left, 1) < 1e-6, "right is silent at full left");
}

#[test]
fn pitch_point_shifts_by_cents() {
    let note = vec![long_note(0, 96, 0)];
    let end = |x: &[f32]| {
        x.as_chunks::<2>()
            .0
            .iter()
            .rposition(|f| f[0].abs() > 1e-4)
            .unwrap_or(0) as f64
    };
    let plain = render(&project(note.clone(), vec![]));
    let up = render(&project(
        note,
        vec![ControlPoint::new(0, 0, ControlPoint::PITCH, 1200)],
    ));
    // An octave up plays the sample twice as fast, so it ends in half the time.
    let ratio = end(&up) / end(&plain);
    assert!((ratio - 0.5).abs() < 0.03, "ratio {ratio}");
}

#[test]
fn seeking_past_a_point_applies_it() {
    let p = project(
        vec![long_note(0, 384, 0)],
        vec![ControlPoint::new(24, 0, ControlPoint::VOLUME, 6400)],
    );
    let mut lib = SampleLibrary::new(None);
    let mut e = Engine::new(&p, &mut lib, 44100, PlayMode::Pattern(1));
    e.seek(laws::tick_to_frame(48.0, 96, 130.0, 44100));
    assert!((e.channels[0].volume - laws::channel_gain(0.5)).abs() < 1e-12);
    e.seek(0);
    assert!(
        (e.channels[0].volume - laws::channel_gain(0.78125)).abs() < 1e-12,
        "back before the point"
    );
}

/// Control points on a mixer track's volume, a slot's mix level and the tempo set them in their own units from
/// their tick on; seeking back before them puts the track's own values back (spec: audio/automation.md "Pattern
/// control points").
#[test]
fn points_set_mixer_values_and_the_tempo() {
    use model::target;
    let point = |position: u32, kind: u32, value: i32| ControlPoint {
        id: model::Id::NONE,
        position,
        kind,
        value,
    };
    let mut p = project(vec![long_note(0, 384, 0)], vec![]);
    p.mixer = (0..3).map(model::MixerTrack::new).collect();
    p.patterns[0].controls = vec![
        point(24, target::mixer(1, target::MIXER_VOLUME), 8000),
        point(24, target::mixer(2, target::MIXER_PAN), -3200),
        point(24, target::slot(1, 2, target::SLOT_MIX), 6400),
        point(48, target::TEMPO, 150_000),
    ];
    let mut lib = SampleLibrary::new(None);
    let mut e = Engine::new(&p, &mut lib, 44100, PlayMode::Pattern(1));
    let mut out = vec![0.0f32; 512];
    while e.tick < 30 {
        e.process(&mut out);
    }
    assert_eq!(
        (e.tracks[1].vol, e.tracks[2].pan, e.tracks[1].slot_mix[2]),
        (8000, -3200, 6400)
    );
    assert_eq!(e.tempo, 130.0);
    while e.tick < 50 {
        e.process(&mut out);
    }
    assert_eq!(e.tempo, 150.0);
    e.seek(0);
    assert_eq!(
        (e.tracks[1].vol, e.tracks[1].slot_mix[2]),
        (12800, 12800),
        "back before the points"
    );
}

fn song(notes: Vec<Note>, clips: Vec<model::Clip>) -> Project {
    let mut p = project(notes, vec![]);
    p.arrangements = vec![model::Arrangement {
        clips,
        tracks: (1..=4).map(model::PlaylistTrack::new).collect(),
        ..Default::default()
    }];
    p
}

/// A pattern's bars are its own (spec: audio/song-structure.md, "Time signatures and a pattern's length"): the
/// table's rows at 96 PPQ, the last note ending at 300, as the pattern's length in pattern mode.
#[test]
fn pattern_length_follows_the_patterns_own_time_signature() {
    use model::{Clip, TimeMarker};
    let sig = |position: u32, n: u8, d: u8| TimeMarker {
        kind: TimeMarker::SIGNATURE,
        numerator: n,
        denominator: d,
        ..TimeMarker::new(position, &format!("{n}/{d}"))
    };
    let ending = |end: u32| {
        vec![Note {
            length: end - 192,
            ..Note::step(0, 192)
        }]
    };
    let len = |p: &Project| {
        Engine::new(
            p,
            &mut SampleLibrary::new(None),
            48000,
            PlayMode::Pattern(1),
        )
        .end_tick()
    };
    // The arrangement has a clip of the pattern at bar 3.
    let at = |notes: Vec<Note>,
              project_sig: Option<(u16, u16)>,
              pattern: Vec<TimeMarker>,
              arrangement: Vec<TimeMarker>| {
        let mut p = song(notes, vec![Clip::new(768, 384, 0, ClipSource::Pattern(1))]);
        p.bar = project_sig.map(|(n, d)| (n, 16 / d));
        p.patterns[0].markers = pattern;
        p.arrangements[0].markers = arrangement;
        len(&p)
    };
    assert_eq!(at(ending(300), None, vec![], vec![]), 384, "4/4, no marker");
    assert_eq!(
        at(ending(300), Some((3, 4)), vec![], vec![]),
        576,
        "project in 3/4"
    );
    assert_eq!(
        at(ending(300), None, vec![], vec![sig(0, 3, 4)]),
        384,
        "3/4 marker in the arrangement at 0"
    );
    assert_eq!(
        at(ending(300), None, vec![], vec![sig(768, 3, 4)]),
        384,
        "3/4 marker in the arrangement at the clip"
    );
    assert_eq!(
        at(ending(300), None, vec![sig(0, 3, 4)], vec![]),
        576,
        "3/4 marker at the pattern's start"
    );
    assert_eq!(
        at(ending(500), None, vec![sig(0, 3, 4)], vec![]),
        576,
        "a note ending at 500"
    );
    assert_eq!(
        at(ending(300), None, vec![sig(192, 3, 4)], vec![]),
        480,
        "3/4 marker at tick 192: 192 + 288"
    );
    // Ending exactly on a bar line; an empty pattern is one bar of its own signature; the explicit length wins.
    assert_eq!(at(ending(384), None, vec![], vec![]), 384);
    assert_eq!(at(vec![], None, vec![sig(0, 3, 8)], vec![]), 144);
    let mut p = project(ending(300), vec![]);
    p.patterns[0].markers = vec![sig(0, 3, 4)];
    p.patterns[0].length = Some(192);
    assert_eq!(len(&p), 192);
}

fn song_triggers(p: &Project) -> Vec<u64> {
    let mut lib = SampleLibrary::new(None);
    Engine::new(p, &mut lib, 48000, PlayMode::Song)
        .triggers
        .iter()
        .map(|t| t.tick)
        .collect()
}

// spec: ui/playlist.md §2, §6 (muted clips / tracks are silent), flp/events/playlist.md "Clip offsets"
#[test]
fn song_respects_mutes_and_clip_windows() {
    use model::{Clip, ClipSource};
    let notes = vec![Note::step(0, 0), Note::step(0, 96), Note::step(0, 192)];
    // A clip at bar 2 with the window [96, 288): the notes at 96 and 192 play at 384 and 480.
    let mut c = Clip::new(384, 192, 0, ClipSource::Pattern(1));
    c.window = Some((96.0, 288.0));
    assert_eq!(song_triggers(&song(notes.clone(), vec![c])), vec![384, 480]);
    let mut m = c;
    m.muted = true;
    assert!(
        song_triggers(&song(notes.clone(), vec![m])).is_empty(),
        "muted clip"
    );
    let mut p = song(notes.clone(), vec![c]);
    p.arrangements[0].tracks[0].enabled = false;
    assert!(song_triggers(&p).is_empty(), "muted track");
    // An uncut clip plays the whole pattern, whatever length its record stores (spec: audio/song-structure.md).
    let plain = Clip::new(0, 100, 1, ClipSource::Pattern(1));
    assert_eq!(song_triggers(&song(notes, vec![plain])), vec![0, 96, 192]);
}

#[test]
fn fractional_pattern_positions_reach_note_scheduling() {
    use model::{Clip, ClipSource};

    let mut first = Clip::new(96, 384, 0, ClipSource::Pattern(1));
    first.set_precise_range(96.25, 480.25);
    let mut second = Clip::new(96, 384, 1, ClipSource::Pattern(1));
    second.set_precise_range(96.75, 480.75);
    let project = song(
        vec![Note::step(0, 0), Note::step(0, 48)],
        vec![first, second],
    );
    let (notes, _) = schedule(&project, PlayMode::Song, &mut EngineReport::default());
    let positions: Vec<_> = notes
        .iter()
        .map(|note| (note.tick, note.start_phase))
        .collect();
    assert_eq!(positions, vec![(96, 16384), (96, 49152), (144, 49152)]);
}

fn song_notes(p: &Project) -> Vec<(u64, Option<u64>)> {
    let mut lib = SampleLibrary::new(None);
    Engine::new(p, &mut lib, 48000, PlayMode::Song)
        .triggers
        .iter()
        .map(|t| (t.tick, t.end))
        .collect()
}

/// spec: audio/song-structure.md "One play position per pattern": a later clip of the same pattern takes it over
/// (the earlier one starts no more notes, started notes keep their length); of two clips on one tick only the
/// later one in the file plays; a clip of another pattern takes nothing over.
#[test]
fn a_pattern_has_one_play_position() {
    use model::{Clip, ClipSource};
    let notes = vec![
        long_note(0, 300, 0),
        long_note(96, 48, 0),
        long_note(192, 48, 0),
        long_note(288, 48, 0),
    ];
    // The second clip starts at 150, inside the first: the first plays 0 (keeping its 300 ticks) and 96.
    let first = Clip::new(0, 384, 0, ClipSource::Pattern(1));
    let second = Clip::new(150, 384, 1, ClipSource::Pattern(1));
    assert_eq!(
        song_notes(&song(notes.clone(), vec![first, second])),
        vec![
            (0, Some(300)),
            (96, Some(144)),
            (150, Some(450)),
            (246, Some(294)),
            (342, Some(390)),
            (438, Some(486))
        ]
    );
    // Two clips on one tick sound once.
    assert_eq!(
        song_triggers(&song(notes.clone(), vec![first, first])).len(),
        4
    );
    // Another pattern's clip does not interrupt.
    let mut p = song(
        notes,
        vec![first, Clip::new(150, 384, 1, ClipSource::Pattern(2))],
    );
    p.patterns.push(Pattern {
        number: 2,
        notes: vec![Note::step(0, 0)],
        ..Pattern::default()
    });
    assert_eq!(song_triggers(&p), vec![0, 96, 150, 192, 288]);
}

/// spec: audio/song-structure.md "Play truncated notes": on, a note that began before the window starts at the
/// clip for its part inside the window, and notes end at the clip's end at the latest; off, neither.
#[test]
fn truncated_notes_follow_the_option() {
    use model::{Clip, ClipSource};
    let notes = vec![long_note(0, 200, 0), long_note(150, 200, 0)];
    let mut c = Clip::new(384, 100, 0, ClipSource::Pattern(1));
    c.window = Some((100.0, 200.0));
    let mut p = song(notes, vec![c]);
    assert_eq!(
        song_notes(&p),
        vec![(434, Some(634))],
        "off: only the note starting inside, at full length"
    );
    p.play_truncated = true;
    assert_eq!(
        song_notes(&p),
        vec![(384, Some(484)), (434, Some(484))],
        "on: the earlier note from the clip start, both cut at its end"
    );
}

// spec: plugins/lemon-sampler.md §7 (playlist clips through a hosted sampler: sample start and choke)
#[test]
fn audio_clips_on_instruments_start_late_and_are_choked() {
    use model::{Clip, ClipSource};
    // A one-second sample; the first clip starts 250 ms into it, the second plays it from the top.
    let wav = std::env::temp_dir().join(format!("engine-clip-start-{}.wav", std::process::id()));
    crate::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &vec![0.25; 96000],
    )
    .unwrap();
    let mut trimmed = Clip::new(0, 96, 0, ClipSource::Channel(0));
    trimmed.window = Some((250.0, 711.0));
    let mut p = song(
        vec![],
        vec![trimmed, Clip::new(384, 96, 0, ClipSource::Channel(0))],
    );
    p.channels[0].kind = ChannelKind::AudioClip;
    p.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
    let mut lib = SampleLibrary::new(None);
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    let log = Arc::new(std::sync::Mutex::new(ClipEventLog::default()));
    e.set_instrument(0, log.clone());
    e.render_all(480);
    let f = |t: f64| laws::tick_to_frame(t, 96, 130.0, 48000);
    let got = log.lock().unwrap().0.clone();
    assert_eq!(
        got,
        vec![
            (0, "from", 0.25),
            (f(96.0), "choke", 0.0),
            (f(384.0), "on", 0.0),
            (f(480.0), "choke", 0.0)
        ]
    );
}

// spec: plugins/lemon-sampler.md "Keep on disk (Haze)"
/// A channel its hosted instrument plays from the start keeps only its sample's length and rate, not the decoded
/// frames, where the library's reader gives them. The instrument is told the same notes at the same frames and the
/// same places in the sample as when the engine holds the decode (trimmed clips, playback started inside a clip, a
/// file at another rate than the output, a stretch time the instrument makes or the engine would), and the render
/// is the same to the bit. The library lets go of a decode it held, and reads a file again when it changes. A
/// channel without an instrument still decodes its sample, and so does every channel when there is no reader.
#[test]
fn hosted_samples_keep_only_their_length() {
    use model::{stretch_mode, Clip, ClipSource};
    #[derive(Default)]
    struct Log(Vec<(u64, &'static str, u8, f32)>, u64);
    impl crate::Instrument for Log {
        fn note_on(&mut self, o: u32, k: u8, _v: f32) {
            self.0.push((self.1 + u64::from(o), "on", k, 0.0));
        }
        fn note_off(&mut self, o: u32, k: u8) {
            self.0.push((self.1 + u64::from(o), "off", k, 0.0));
        }
        fn note_on_from(&mut self, o: u32, k: u8, _v: f32, start: f32) {
            self.0.push((self.1 + u64::from(o), "from", k, start));
        }
        fn choke(&mut self, o: u32, k: u8) {
            self.0.push((self.1 + u64::from(o), "choke", k, 0.0));
        }
        fn process(&mut self, _rate: u32, l: &mut [f32], _r: &mut [f32]) {
            self.1 += l.len() as u64;
        }
    }
    fn read(path: &std::path::Path) -> Option<(usize, u32)> {
        crate::sample::length(path).map(|(n, r)| (n as usize, r))
    }
    // `frames` frames of a ramp at `rate`.
    let write = |wav: &std::path::Path, rate: u32, frames: u32| {
        let ramp: Vec<f32> = (0..frames)
            .flat_map(|i| [i as f32 / frames as f32; 2])
            .collect();
        crate::wav::write_f32_stereo(&mut std::fs::File::create(wav).unwrap(), rate, &ramp)
            .unwrap();
    };
    // The hosted channels' file: one second at 44.1 kHz (the output runs at 48 kHz). The channel without an
    // instrument has a file of its own.
    let hosted_wav =
        std::env::temp_dir().join(format!("engine-hosted-length-{}.wav", std::process::id()));
    let own_wav =
        std::env::temp_dir().join(format!("engine-hosted-own-{}.wav", std::process::id()));
    write(&hosted_wav, 44100, 44100);
    write(&own_wav, 48000, 48000);
    // Channel 0 plays audio clips: one trimmed 250 ms in, one from the top. Channel 1 is a sampler whose notes are
    // fitted to two beats, channel 2 one without an instrument.
    let mut trimmed = Clip::new(0, 96, 0, ClipSource::Channel(0));
    trimmed.window = Some((250.0, 711.0));
    let notes = vec![
        Note {
            channel: 1,
            ..long_note(0, 96, 0)
        },
        Note {
            channel: 2,
            key: 64,
            ..long_note(96, 96, 0)
        },
    ];
    let mut p = song(
        notes,
        vec![
            trimmed,
            Clip::new(192, 192, 0, ClipSource::Channel(0)),
            Clip::new(0, 384, 1, ClipSource::Pattern(1)),
        ],
    );
    p.channels = (0..3u16)
        .map(|i| Channel {
            index: i,
            ..channel()
        })
        .collect();
    p.channels[0].kind = ChannelKind::AudioClip;
    for (c, wav) in [(0, &hosted_wav), (1, &hosted_wav), (2, &own_wav)] {
        p.channels[c].sample_path = Some(wav.to_string_lossy().into_owned());
    }
    p.channels[1].sound.stretch[0] = (2.0f32 * 192.0).to_bits();
    let logs = || {
        [
            Arc::new(std::sync::Mutex::new(Log::default())),
            Arc::new(std::sync::Mutex::new(Log::default())),
        ]
    };
    // The engine with the decode (the instruments attached once it is built, as before) or with the length alone.
    let build = |p: &Project,
                 lib: &mut SampleLibrary,
                 hosted: bool,
                 logs: &[Arc<std::sync::Mutex<Log>>; 2]|
     -> Engine {
        let list: Vec<(usize, SharedInstrument)> = logs
            .iter()
            .enumerate()
            .map(|(row, l)| (row, l.clone() as SharedInstrument))
            .collect();
        if hosted {
            return Engine::with_instruments(p, lib, 48000, PlayMode::Song, &list);
        }
        let mut e = Engine::new(p, lib, 48000, PlayMode::Song);
        for (row, i) in list {
            e.set_instrument(row, i);
        }
        e
    };
    // What the channels' lengths decide, and the notes' places in their samples.
    let shape = |e: &Engine| {
        let channels: Vec<_> = e
            .channels
            .iter()
            .map(|c| {
                (
                    c.played(),
                    c.src_ratio,
                    c.base_rate,
                    c.from_scale,
                    c.rules.ring,
                )
            })
            .collect();
        let triggers: Vec<_> = e
            .triggers
            .iter()
            .map(|t| (t.tick, t.channel, t.from, t.start))
            .collect();
        (channels, triggers)
    };
    let bits = |a: &[f32], b: &[f32]| {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits())
    };
    // A realtime method the instrument plays (the host's library resamples it), and the same with the engine making
    // its copies, a method that stretches the whole sample, and resampling.
    for (mode, resample) in [
        (stretch_mode::STRETCH, true),
        (stretch_mode::STRETCH, false),
        (stretch_mode::E3_GENERIC, false),
        (stretch_mode::RESAMPLE, false),
    ] {
        p.channels[1].sound.stretch[3] = mode as u32;
        let what = format!("mode {mode}, resampled {resample}");
        let mut runs = Vec::new();
        for hosted in [false, true] {
            let mut lib = SampleLibrary::new(None);
            lib.resample_stretches = resample;
            lib.length_reader = Some(read);
            let (top, inside) = (logs(), logs());
            let mut e = build(&p, &mut lib, hosted, &top);
            let summary = shape(&e);
            if hosted {
                assert!(
                    e.channels[..2]
                        .iter()
                        .all(|c| c.sample.is_none() && c.keyed.is_empty()),
                    "{what}: no frames held"
                );
            } else {
                assert!(e.channels[..2].iter().all(|c| c.sample.is_some()), "{what}");
            }
            assert!(
                e.channels[2].sample.is_some(),
                "{what}: the channel without an instrument decodes its sample"
            );
            let out = e.render_all(480);
            // Started inside the second clip (ticks 192 to 384).
            let mut e = build(&p, &mut lib, hosted, &inside);
            e.seek_tick(240);
            let late = e.render_all(480);
            let events = |l: &[Arc<std::sync::Mutex<Log>>; 2]| {
                l.iter()
                    .map(|l| l.lock().unwrap().0.clone())
                    .collect::<Vec<_>>()
            };
            runs.push((summary, out, late, events(&top), events(&inside)));
        }
        let (memory, length) = (&runs[0], &runs[1]);
        assert_eq!(memory.0, length.0, "{what}: lengths, rates, trims");
        assert!(
            bits(&memory.1, &length.1) && bits(&memory.2, &length.2),
            "{what}: the same render"
        );
        assert_eq!(memory.3, length.3, "{what}: the notes from the top");
        assert_eq!(
            memory.4, length.4,
            "{what}: the notes started inside a clip"
        );
        assert_eq!(
            length.3[0][0],
            (0, "from", 60, 0.25),
            "{what}: the trimmed clip starts 250 ms in"
        );
        assert!(
            length.4[0].iter().any(|n| n.1 == "from" && n.3 > 0.0),
            "{what}: the clip under way starts where it has got to"
        );
        assert!(
            length.3[1].iter().any(|n| n.1 == "on"),
            "{what}: the sampler's note"
        );
    }

    // The library lets go of the decode it held once a hosted channel needs only the length.
    let mut lib = SampleLibrary::new(None);
    lib.resample_stretches = true;
    lib.length_reader = Some(read);
    let e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    let decode = Arc::downgrade(e.channels[0].sample.as_ref().unwrap());
    drop(e);
    assert!(
        decode.upgrade().is_some() && crate::sample::held(&hosted_wav),
        "the library keeps what it decoded"
    );
    let e = build(&p, &mut lib, true, &logs());
    assert!(
        decode.upgrade().is_none() && !crate::sample::held(&hosted_wav),
        "nothing holds the decode any more"
    );
    assert_eq!(e.channels[0].played(), Some((44100, 44100)));
    // A changed file is read again.
    write(&hosted_wav, 44100, 22050);
    let e = build(&p, &mut lib, true, &logs());
    assert_eq!(e.channels[0].played(), Some((22050, 44100)));
    // Without a reader, hosted channels decode their sample.
    let e = build(&p, &mut SampleLibrary::new(None), true, &logs());
    assert!(
        e.channels
            .iter()
            .all(|c| c.sample.is_some() && c.length.is_none())
    );
    for wav in [hosted_wav, own_wav] {
        let _ = std::fs::remove_file(wav);
    }
}

/// A hosted sampler that loops its sample (user report 2026-10-26: a single-cycle wave with its file's `smpl` loop
/// rang on for ever): its voices are not one-shot voices, so the note's end reaches the instrument when the note
/// ends, however short the sample. A sample without a loop, or with "Use loop points" off, keeps its one-shot
/// voices, whose note ends never reach it. The channel's own loop points loop it too.
#[test]
fn a_looping_hosted_sampler_gets_its_note_ends() {
    #[derive(Default)]
    struct Log(Vec<(u64, bool)>, u64);
    impl crate::Instrument for Log {
        fn note_on(&mut self, o: u32, _k: u8, _v: f32) {
            self.0.push((self.1 + u64::from(o), true));
        }
        fn note_off(&mut self, o: u32, _k: u8) {
            self.0.push((self.1 + u64::from(o), false));
        }
        fn process(&mut self, _rate: u32, l: &mut [f32], _r: &mut [f32]) {
            self.1 += l.len() as u64;
        }
    }
    fn read(path: &std::path::Path) -> Option<(usize, u32)> {
        crate::sample::length(path).map(|(n, r)| (n as usize, r))
    }
    // 550 frames: about 11 ms, played out long before the note's end.
    let wav = std::env::temp_dir().join(format!("engine-looped-{}.wav", std::process::id()));
    crate::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &vec![0.25; 1100],
    )
    .unwrap();
    let mut p = project(vec![long_note(0, 96, 0)], vec![]);
    p.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
    // The note ends one beat in, at 130 BPM.
    let end = (48000.0 * 60.0 / 130.0) as u64;
    let offs = |p: &Project, loops: fn(&std::path::Path) -> bool| {
        let mut lib = SampleLibrary::new(None);
        lib.length_reader = Some(read);
        lib.loop_reader = Some(loops);
        let log = Arc::new(std::sync::Mutex::new(Log::default()));
        let mut e = Engine::with_instruments(
            p,
            &mut lib,
            48000,
            PlayMode::Pattern(1),
            &[(0, log.clone() as SharedInstrument)],
        );
        e.render_all(480);
        let offs: Vec<u64> = log
            .lock()
            .unwrap()
            .0
            .iter()
            .filter(|n| !n.1)
            .map(|n| n.0)
            .collect();
        offs
    };
    let at_end = |o: &[u64]| o.len() == 1 && o[0].abs_diff(end) < 480;
    let o = offs(&p, |_| true);
    assert!(at_end(&o), "the file's loop: {o:?} (end {end})");
    assert!(offs(&p, |_| false).is_empty(), "no loop: a one-shot voice");
    p.channels[0].sound.sampler_flags = Some(model::ChannelSound::LOAD_REGIONS);
    assert!(offs(&p, |_| true).is_empty(), "Use loop points off");
    p.channels[0].sound.sampler_flags = None;
    p.channels[0].sound.loop_points = Some([100, 400]);
    let o = offs(&p, |_| false);
    assert!(at_end(&o), "the channel's own loop: {o:?}");
    let _ = std::fs::remove_file(&wav);
}

/// A paused playback whose hosted instruments another stream processes lets go of them: an audio clip's voice is
/// choked (a note off leaves a sample without a volume envelope playing on), and resuming starts the clip again
/// where the song has got to.
// spec: audio/transport.md "Pause"
#[test]
fn a_released_pause_chokes_hosted_clips_and_resume_starts_them_again() {
    use model::{Clip, ClipSource};
    let wav = std::env::temp_dir().join(format!("engine-pause-clip-{}.wav", std::process::id()));
    crate::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &vec![0.25; 4 * 96000],
    )
    .unwrap();
    let mut p = song(vec![], vec![Clip::new(0, 384, 0, ClipSource::Channel(0))]);
    p.channels[0].kind = ChannelKind::AudioClip;
    p.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
    let mut lib = SampleLibrary::new(None);
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    let log = Arc::new(std::sync::Mutex::new(ClipEventLog::default()));
    e.set_instrument(0, log.clone());
    for _ in 0..48 {
        e.render_tick();
    }
    e.pause();
    for _ in 0..8 {
        e.render_tick();
    }
    assert!(e.paused());
    e.release_instruments();
    let names = |l: &ClipEventLog| l.0.iter().map(|x| x.1).collect::<Vec<_>>();
    let before = names(&log.lock().unwrap());
    assert_eq!(
        before[..2],
        ["on", "choke"],
        "the clip is choked (a note off would leave it playing)"
    );
    let at = e.tick;
    e.resume();
    e.render_tick();
    let l = log.lock().unwrap();
    assert_eq!(
        names(&l)[before.len()..],
        ["from"],
        "resuming starts the clip again"
    );
    let start = l.0[before.len()].2;
    // The 4 s sample, at the song's place (within a few ticks: 5 ms each).
    let want = at as f32 / 96.0 * 60.0 / 130.0 / 4.0;
    assert!(
        (start - want).abs() < 0.004,
        "where the song has got to: {start} vs {want}"
    );
    drop(l);
    drop(e);
    assert!(
        names(&log.lock().unwrap())[before.len() + 1..].contains(&"choke"),
        "and is choked again when playback goes"
    );
}

// spec: audio/audio-clips.md "Level"
#[test]
fn playlist_pattern_activity_follows_its_track() {
    let wav = std::env::temp_dir().join(format!(
        "engine-pattern-activity-{}.wav",
        std::process::id()
    ));
    crate::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &vec![0.5; 96000],
    )
    .unwrap();
    let mut p = song(
        vec![long_note(0, 192, 0)],
        vec![model::Clip::new(0, 192, 2, ClipSource::Pattern(1))],
    );
    p.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
    let mut lib = SampleLibrary::new(None);
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    e.render_ticks(15, &mut Vec::new());
    assert!(e.playlist_peaks()[2] > 0.0, "{:?}", e.playlist_peaks());
    assert_eq!(e.playlist_peaks()[0], 0.0);
    assert_eq!(e.playlist_peaks()[1], 0.0);
    assert!(
        e.channel_peaks()[0] > 0.0,
        "sample channel: {:?}",
        e.channel_peaks()
    );
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    e.set_instrument(
        0,
        Arc::new(Mutex::new(Probe {
            log: Vec::new(),
            held: Vec::new(),
            at: 0,
        })),
    );
    e.render_ticks(15, &mut Vec::new());
    assert!(
        e.playlist_peaks()[2] > 0.0,
        "hosted instrument: {:?}",
        e.playlist_peaks()
    );
    assert!(
        e.channel_peaks()[0] > 0.0,
        "hosted channel: {:?}",
        e.channel_peaks()
    );
    let _ = std::fs::remove_file(wav);
}

#[test]
fn mixer_wave_capture_tracks_post_fader_audio_time() {
    use model::{Clip, ClipSource};
    let wav = std::env::temp_dir().join(format!("engine-wave-history-{}.wav", std::process::id()));
    let samples: Vec<_> = (0..48000)
        .flat_map(|i| {
            let v = if i < 12000 { 0.5 } else { 0.125 };
            [v, -v]
        })
        .collect();
    crate::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 48000, &samples)
        .unwrap();
    let mut p = song(vec![], vec![Clip::new(0, 192, 0, ClipSource::Channel(0))]);
    p.channels[0].kind = ChannelKind::AudioClip;
    p.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
    let mut lib = SampleLibrary::new(None);
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    e.set_wave_capture(true);
    e.render_ticks(80, &mut Vec::new());
    assert!(e.wave_frame().unwrap() >= 300 * e.wave_bin_frames());
    let early = e.wave_bin(2)[0];
    let late = e.wave_bin(300)[0];
    assert!(
        (early[0] + 0.5).abs() < 1e-4 && (early[1] - 0.5).abs() < 1e-4,
        "{early:?}"
    );
    assert!(
        (late[0] + 0.125).abs() < 1e-4 && (late[1] - 0.125).abs() < 1e-4,
        "{late:?}"
    );
    e.set_wave_capture(false);
    assert!(e.wave_frame().is_none());
    let _ = std::fs::remove_file(wav);
}

#[test]
fn mixer_wave_capture_follows_mute_and_volume() {
    let capture = |enabled, volume| {
        let mut p = io_project(0, model::MONITOR_ON, false);
        p.mixer[1].enabled = enabled;
        p.mixer[1].volume = Some(volume);
        let mut lib = SampleLibrary::new(None);
        let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
        e.set_looping(true);
        e.set_device(1, Some(Box::new(Held(vec![0.5, -0.25]))));
        e.set_wave_capture(true);
        e.process(&mut vec![0.0; 96000]);
        let last = e.wave_frame().unwrap() / e.wave_bin_frames() - 1;
        e.wave_bin(last)[1]
    };
    let full = capture(true, 0.8);
    let quiet = capture(true, 0.4);
    assert!(full[0] < 0.0 && full[1] > 0.0);
    assert!(quiet[1] > 0.0 && quiet[1] < full[1]);
    assert_eq!(capture(false, 0.8), [0.0; 2]);
}

#[test]
fn playlist_activity_measures_rendered_clip_gain() {
    use model::{Clip, ClipSource};
    let wav = std::env::temp_dir().join(format!("engine-activity-{}.wav", std::process::id()));
    crate::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &vec![0.5; 96000],
    )
    .unwrap();
    let mut p = song(vec![], vec![Clip::new(0, 192, 0, ClipSource::Channel(0))]);
    p.channels[0].kind = ChannelKind::AudioClip;
    p.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
    let mut lib = SampleLibrary::new(None);
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    let mut out = Vec::new();
    e.render_ticks(30, &mut out);
    assert!(
        (e.playlist_peaks()[0] - 0.5).abs() < 1e-4,
        "{:?}",
        e.playlist_peaks()
    );
    assert!(
        (e.channel_peaks()[0] - 0.5).abs() < 1e-4,
        "{:?}",
        e.channel_peaks()
    );
    assert!((out.iter().copied().map(f32::abs).fold(0.0, f32::max) - 0.5).abs() < 1e-4);
    p.arrangements[0].clips[0].set_gain(0.25);
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    e.render_ticks(30, &mut Vec::new());
    assert!(
        (e.playlist_peaks()[0] - 0.125).abs() < 1e-4,
        "{:?}",
        e.playlist_peaks()
    );
    assert!(
        (e.channel_peaks()[0] - 0.125).abs() < 1e-4,
        "{:?}",
        e.channel_peaks()
    );
    let _ = std::fs::remove_file(&wav);
}

#[test]
fn playlist_activity_follows_audio_inside_a_clip() {
    use model::{Clip, ClipSource};
    let wav = std::env::temp_dir().join(format!(
        "engine-activity-silence-{}.wav",
        std::process::id()
    ));
    let samples: Vec<_> = (0..48000)
        .flat_map(|frame| {
            let value = if (12000..24000).contains(&frame) {
                0.5
            } else {
                0.0
            };
            [value, value]
        })
        .collect();
    crate::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 48000, &samples)
        .unwrap();
    let mut p = song(vec![], vec![Clip::new(0, 192, 0, ClipSource::Channel(0))]);
    p.channels[0].kind = ChannelKind::AudioClip;
    p.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
    let mut lib = SampleLibrary::new(None);
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    let mut out = Vec::new();
    e.render_ticks(20, &mut out);
    assert_eq!(e.playlist_peaks()[0], 0.0, "the clip starts with silence");
    e.render_ticks(50, &mut out);
    assert!(
        (e.playlist_peaks()[0] - 0.5).abs() < 1e-4,
        "{:?}",
        e.playlist_peaks()
    );
    e.render_ticks(50, &mut out);
    assert_eq!(e.playlist_peaks()[0], 0.0, "the clip returns to silence");
    let _ = std::fs::remove_file(wav);
}

#[test]
fn audio_clips_play_at_unity_through_a_default_channel() {
    use model::{Clip, ClipSource};
    /// Plays 0.5 on both sides while a note sounds, as a sampler plays a constant sample at velocity 100.
    #[derive(Default)]
    struct Held(bool);
    impl crate::Instrument for Held {
        fn note_on(&mut self, _o: u32, _k: u8, v: f32) {
            assert_eq!(
                v,
                100.0 / 128.0,
                "the clip's voice reaches the sampler at velocity 100"
            );
            self.0 = true;
        }
        fn note_off(&mut self, _o: u32, _k: u8) {}
        fn choke(&mut self, _o: u32, _k: u8) {
            self.0 = false;
        }
        fn process(&mut self, _rate: u32, l: &mut [f32], r: &mut [f32]) {
            let v = if self.0 { 0.5 } else { 0.0 };
            l.fill(v);
            r.fill(v);
        }
    }
    let wav = std::env::temp_dir().join(format!("engine-clip-level-{}.wav", std::process::id()));
    crate::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &vec![0.5; 96000],
    )
    .unwrap();
    let mut p = song(vec![], vec![Clip::new(0, 192, 0, ClipSource::Channel(0))]);
    p.channels[0].kind = ChannelKind::AudioClip;
    p.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
    assert_eq!(
        (p.channels[0].volume, p.channels[0].pan),
        (0.78125, 0.0),
        "the channel's default volume, centred"
    );
    let mut lib = SampleLibrary::new(None);
    let mid = 2 * 24000;
    // The engine's own voice: the sample's 0.5 comes out as 0.5.
    let out = Engine::new(&p, &mut lib, 48000, PlayMode::Song).render_all(480);
    assert!(
        (out[mid] - 0.5).abs() < 1e-4 && (out[mid + 1] - 0.5).abs() < 1e-4,
        "{} {}",
        out[mid],
        out[mid + 1]
    );
    // A hosted sampler on the clip's channel likewise.
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    e.set_instrument(0, Arc::new(std::sync::Mutex::new(Held::default())));
    let out = e.render_all(480);
    assert!(
        (out[mid] - 0.5).abs() < 1e-4 && (out[mid + 1] - 0.5).abs() < 1e-4,
        "{} {}",
        out[mid],
        out[mid + 1]
    );
    // Other channel volumes scale it by curve(volume) / curve(0.78125).
    p.channels[0].volume = 1.0;
    let out = Engine::new(&p, &mut lib, 48000, PlayMode::Song).render_all(480);
    assert!(
        (out[mid] - 0.5 / laws::channel_gain(0.78125) as f32).abs() < 1e-3,
        "{}",
        out[mid]
    );
    // A note on a sampler channel keeps its velocity level: 0.5 times the channel's 0.39.
    let mut n = song(
        vec![long_note(0, 192, 0)],
        vec![Clip::new(0, 192, 0, ClipSource::Pattern(1))],
    );
    n.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
    let out = Engine::new(&n, &mut lib, 48000, PlayMode::Song).render_all(480);
    assert!((out[mid] - 0.5 * 0.38961).abs() < 1e-3, "{}", out[mid]);
    let _ = std::fs::remove_file(&wav);
}

/// Each note's own pan and mod X / Y go to the hosted instrument with the note (spec: audio/voice-levels.md "The
/// note's own levels"); an audio clip's note is centred.
#[test]
fn hosted_notes_carry_their_pan_and_mods() {
    use model::{Clip, ClipSource};
    #[derive(Default)]
    struct Log(Vec<(u8, crate::NoteLevels)>);
    impl crate::Instrument for Log {
        fn note_on(&mut self, _o: u32, _k: u8, _v: f32) {
            panic!("notes start with their levels");
        }
        fn note_off(&mut self, _o: u32, _k: u8) {}
        fn note_start(
            &mut self,
            _o: u32,
            key: u8,
            _v: f32,
            _start: f32,
            levels: crate::NoteLevels,
        ) {
            self.0.push((key, levels));
        }
        fn process(&mut self, _rate: u32, _l: &mut [f32], _r: &mut [f32]) {}
    }
    let mut panned = long_note(0, 48, 0);
    (panned.pan, panned.mod_x, panned.mod_y) = (96, 192, 64);
    let plain = Note {
        key: 62,
        ..long_note(48, 48, 0)
    };
    let p = song(
        vec![panned, plain],
        vec![Clip::new(0, 96, 0, ClipSource::Pattern(1))],
    );
    let mut e = Engine::new(&p, &mut SampleLibrary::new(None), 48000, PlayMode::Song);
    let log = Arc::new(std::sync::Mutex::new(Log::default()));
    e.set_instrument(0, log.clone());
    e.render_all(480);
    let got = log.lock().unwrap().0.clone();
    let half = crate::NoteLevels {
        pan: 0.5,
        mod_x: 0.5,
        mod_y: -0.5,
        channel: 0,
        reverse: false,
    };
    let centred = crate::NoteLevels::of_bytes(64, 128, 128);
    assert_eq!(centred, crate::NoteLevels::default());
    assert_eq!(got, vec![(60, half), (62, centred)]);
    assert_eq!(
        crate::NoteLevels::of_bytes(0, 0, 255),
        crate::NoteLevels {
            pan: -1.0,
            mod_x: -1.0,
            mod_y: 127.0 / 128.0,
            channel: 0,
            reverse: false
        }
    );
}

/// MIDI channel through (spec: ui/channel-rack.md §18): a live note's MIDI channel reaches the hosted instrument
/// with the note; a plain live note is on channel 1.
#[test]
fn live_notes_carry_their_midi_channel() {
    let mut p = project(vec![], vec![]);
    p.channels[0].kind = ChannelKind::Plugin;
    let mut e = Engine::new(
        &p,
        &mut SampleLibrary::default(),
        48000,
        PlayMode::Pattern(1),
    );
    let log = Arc::new(std::sync::Mutex::new(MidiChannelLog::default()));
    e.set_instrument(0, log.clone());
    e.note_on_midi(0, 64, 100, 5);
    e.note_on(0, 67, 100);
    e.note_on_midi(0, 69, 100, 0x13);
    let mut out = vec![0.0f32; 256];
    e.process(&mut out);
    assert_eq!(
        log.lock().unwrap().0,
        [(64, 5), (67, 0), (69, 3)],
        "the channel's low nibble"
    );
}

#[test]
fn tagged_live_notes_release_only_their_own_voice() {
    #[derive(Default)]
    struct NamedProbe(Vec<(u32, u8)>);

    impl crate::Instrument for NamedProbe {
        fn note_on(&mut self, _: u32, _: u8, _: f32) {
            panic!("expected a named live voice");
        }
        fn note_off(&mut self, _: u32, _: u8) {
            panic!("expected a named live release");
        }
        fn voice_start(
            &mut self,
            _: u32,
            key: u8,
            _: f32,
            _: f32,
            _: f32,
            _: crate::NoteLevels,
            id: u32,
        ) {
            self.0.push((id, key));
        }
        fn voice_off(&mut self, _: u32, _: u8, id: u32) {
            self.0.retain(|&(v, _)| v != id);
        }
        fn voice_choke(&mut self, _: u32, _: u8, id: u32) {
            self.0.retain(|&(v, _)| v != id);
        }
        fn process(&mut self, _: u32, left: &mut [f32], right: &mut [f32]) {
            left.fill(0.0);
            right.fill(0.0);
        }
    }

    let mut p = project(vec![], vec![]);
    p.channels[0].kind = ChannelKind::Plugin;
    let mut e = Engine::new(
        &p,
        &mut SampleLibrary::default(),
        48000,
        PlayMode::Pattern(1),
    );
    let probe = Arc::new(std::sync::Mutex::new(NamedProbe::default()));
    e.set_instrument(0, probe.clone());
    e.note_on_tagged(0, 60, 100, 0, 1);
    e.note_on_tagged(0, 60, 100, 0, 2);
    e.note_on(0, 60, 100);
    e.render_tick();
    assert_eq!(probe.lock().unwrap().0.len(), 3);
    let first = e
        .keyboard_voices
        .iter()
        .find(|v| v.token == Some(1))
        .unwrap()
        .id;
    e.note_off_tagged(0, 60, 2);
    e.render_tick();
    assert!(probe.lock().unwrap().0.contains(&(first, 60)));
    assert_eq!(probe.lock().unwrap().0.len(), 2);
    e.note_off(0, 60);
    e.render_tick();
    assert_eq!(probe.lock().unwrap().0, [(first, 60)]);
    e.note_off_tagged(0, 60, 1);
    e.render_tick();
    assert!(probe.lock().unwrap().0.is_empty());
}

#[test]
fn tagged_sampler_notes_release_only_their_own_voice() {
    let mut e = Engine::new(
        &project(vec![], vec![]),
        &mut SampleLibrary::default(),
        48000,
        PlayMode::Pattern(1),
    );
    e.note_on_tagged(0, 60, 100, 0, 1);
    e.note_on_tagged(0, 60, 100, 0, 2);
    e.note_on(0, 60, 100);
    let held = |v: &Voice| v.live.is_some() && v.off.is_none() && v.release.is_none();
    assert_eq!(e.voices.iter().filter(|v| held(v)).count(), 3);
    e.note_off_tagged(0, 60, 2);
    assert_eq!(e.voices.iter().filter(|v| held(v)).count(), 2);
    assert!(e.voices.iter().any(|v| held(v) && v.live_token == Some(1)));
    e.note_off(0, 60);
    assert_eq!(e.voices.iter().filter(|v| held(v)).count(), 1);
    e.note_on_tagged(0, 60, 100, 0, 1);
    assert_eq!(
        e.voices.iter().filter(|v| held(v)).count(),
        1,
        "same token retriggers its own voice"
    );
    e.note_off_tagged(0, 60, 1);
    assert_eq!(e.voices.iter().filter(|v| held(v)).count(), 0);
}

#[test]
fn cancelling_previews_preserves_scheduled_notes() {
    let mut p = project(
        vec![
            long_note(0, 384, 0),
            Note {
                key: 62,
                ..long_note(96, 96, 0)
            },
        ],
        vec![],
    );
    p.channels[0].kind = ChannelKind::Plugin;
    let mut e = Engine::new(
        &p,
        &mut SampleLibrary::default(),
        48000,
        PlayMode::Pattern(1),
    );
    let probe = Arc::new(std::sync::Mutex::new(Probe {
        log: vec![],
        held: vec![],
        at: 0,
    }));
    e.set_instrument(0, probe.clone());
    let mut out = vec![0.0; 512];
    e.process(&mut out);
    e.note_on(0, 67, 100);
    e.process(&mut out);
    assert!(probe.lock().unwrap().held.contains(&67));
    e.note_on(0, 69, 100);
    e.process(&mut out);
    e.note_off(0, 69); // Its note-off is queued when Play arrives.
    e.cancel_live_notes();
    assert_eq!(probe.lock().unwrap().held, [60]);
    assert!(e.sounding().any(|(_, key)| key == 60));
    assert!(!e.live_notes_held());
    e.render_all(200);
    let log = &probe.lock().unwrap().log;
    assert!(
        log.iter().any(|l| l.1 && l.2 == 62),
        "later project notes still start"
    );
    assert_eq!(
        log.iter().filter(|l| !l.1 && l.2 == 67).count(),
        1,
        "{log:?}"
    );
    assert_eq!(
        log.iter().filter(|l| !l.1 && l.2 == 69).count(),
        1,
        "{log:?}"
    );
}

#[test]
fn cancelling_sample_previews_keeps_playlist_voices() {
    let wav =
        std::env::temp_dir().join(format!("engine-cancel-preview-{}.wav", std::process::id()));
    crate::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &vec![0.25; 96000],
    )
    .unwrap();
    let mut p = song(
        vec![long_note(0, 192, 0)],
        vec![model::Clip::new(0, 192, 0, ClipSource::Pattern(1))],
    );
    p.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
    let mut e = Engine::new(&p, &mut SampleLibrary::new(None), 48000, PlayMode::Song);
    e.render_ticks(2, &mut Vec::new());
    e.note_on(0, 67, 100);
    assert!(e.voices.iter().any(|v| v.live.is_some()));
    assert!(e.voices.iter().any(|v| v.live.is_none()));
    e.cancel_live_notes();
    assert!(e.voices.iter().all(|v| v.live.is_none()));
    assert!(e.voices.iter().any(|v| v.live.is_none()));
    let _ = std::fs::remove_file(wav);
}

/// A pattern note reaches a hosted instrument on the MIDI channel of its colour group, as FL sends it (measured on
/// FL 12.5.1 with a VST 2 plugin).
#[test]
fn pattern_notes_carry_their_colour_as_the_midi_channel() {
    let mut notes = vec![
        Note {
            key: 60,
            ..Note::step(0, 0)
        },
        Note {
            key: 62,
            group: 12 | Note::PORTA,
            ..Note::step(0, 24)
        },
    ];
    notes[0].group = 1;
    let mut p = project(notes, vec![]);
    p.channels[0].kind = ChannelKind::Plugin;
    let mut e = Engine::new(
        &p,
        &mut SampleLibrary::default(),
        48000,
        PlayMode::Pattern(1),
    );
    let log = Arc::new(std::sync::Mutex::new(MidiChannelLog::default()));
    e.set_instrument(0, log.clone());
    e.render_all(480);
    assert_eq!(log.lock().unwrap().0, [(60, 1), (62, 12)]);
}

/// A plugin that bends gets the bend before each note starts, at the note's frame, as FL's wrapper has it in place
/// before its notes.
#[test]
fn a_bending_plugin_gets_the_bend_before_the_note() {
    #[derive(Default)]
    struct Log(Vec<&'static str>);
    impl crate::Instrument for Log {
        fn note_on(&mut self, _o: u32, _k: u8, _v: f32) {
            self.0.push("on");
        }
        fn note_off(&mut self, _o: u32, _k: u8) {}
        fn tune(&mut self, _o: u32, _k: u8, _s: f32) {
            self.0.push("tune");
        }
        fn tunes_by_bend(&self) -> bool {
            true
        }
        fn process(&mut self, _rate: u32, _l: &mut [f32], _r: &mut [f32]) {}
    }
    let mut p = project(vec![Note::step(0, 0), Note::step(0, 24)], vec![]);
    p.channels[0].kind = ChannelKind::Plugin;
    p.channels[0].pitch_cents = -80;
    let mut e = Engine::new(
        &p,
        &mut SampleLibrary::default(),
        48000,
        PlayMode::Pattern(1),
    );
    let log = Arc::new(std::sync::Mutex::new(Log::default()));
    e.set_instrument(0, log.clone());
    e.render_all(480);
    let l = log.lock().unwrap().0.clone();
    assert_eq!(&l[..4], ["tune", "on", "tune", "on"], "{l:?}");
}

/// Records what a layer's child is given, by frame: note ons (velocity), offs, chokes and tunings (semitones); it
/// outputs 1.0 while a note is held.
#[derive(Default)]
struct Rec {
    at: u64,
    log: Vec<(u64, &'static str, u8, f32)>,
    held: Vec<u8>,
}

impl crate::Instrument for Rec {
    fn note_on(&mut self, o: u32, key: u8, v: f32) {
        self.log.push((self.at + u64::from(o), "on", key, v));
        self.held.push(key);
    }
    fn note_off(&mut self, o: u32, key: u8) {
        self.log.push((self.at + u64::from(o), "off", key, 0.0));
        self.held.retain(|&k| k != key);
    }
    fn choke(&mut self, o: u32, key: u8) {
        self.log.push((self.at + u64::from(o), "choke", key, 0.0));
        self.held.retain(|&k| k != key);
    }
    fn tune(&mut self, o: u32, key: u8, semitones: f32) {
        self.log
            .push((self.at + u64::from(o), "tune", key, semitones));
    }
    fn process(&mut self, _rate: u32, l: &mut [f32], r: &mut [f32]) {
        let v = if self.held.is_empty() { 0.0 } else { 1.0 };
        l.fill(v);
        r.fill(v);
        self.at += l.len() as u64;
    }
}

/// A project whose channel 0 is a layer with `flags` over the channels of `kinds` (1, 2, ...).
fn layered(flags: u32, notes: Vec<Note>, kinds: &[ChannelKind]) -> Project {
    let mut p = project(notes, vec![]);
    p.channels[0].kind = ChannelKind::Layer;
    p.channels[0].layer_children = (1..=kinds.len() as u16).collect();
    p.channels[0].misc.layer.flags = flags;
    for (i, &kind) in kinds.iter().enumerate() {
        p.channels.push(Channel {
            index: i as u16 + 1,
            kind,
            ..channel()
        });
    }
    p
}

/// The engine for `p` with every channel but the first played by a recorder.
fn recorded(p: &Project) -> (Engine, Vec<Arc<std::sync::Mutex<Rec>>>) {
    let mut e = Engine::new(
        p,
        &mut SampleLibrary::new(None),
        48000,
        PlayMode::Pattern(1),
    );
    let recs: Vec<_> = (1..p.channels.len())
        .map(|c| {
            let r = Arc::new(std::sync::Mutex::new(Rec::default()));
            e.set_instrument(c, r.clone());
            r
        })
        .collect();
    (e, recs)
}

/// The events of kind `kind` a recorder got: (frame, key, value).
fn got(r: &Arc<std::sync::Mutex<Rec>>, kind: &str) -> Vec<(u64, u8, f32)> {
    r.lock()
        .unwrap()
        .log
        .iter()
        .filter(|l| l.1 == kind)
        .map(|l| (l.0, l.2, l.3))
        .collect()
}

/// A layer's note makes no sound of its own: every child plays it as its own note, with the layer's pitch on its
/// pitch (here a key 3 semitones up: the children ignore a tuning) and the layer's volume and pan on its levels
/// (spec: audio/note-rules.md "Layer channels").
#[test]
fn layer_notes_play_on_every_child_with_the_layers_levels() {
    let kinds = [ChannelKind::Plugin, ChannelKind::Plugin];
    let mut p = layered(0, vec![long_note(0, 48, 0)], &kinds);
    (
        p.channels[0].volume,
        p.channels[0].pitch_cents,
        p.channels[0].pan,
    ) = (1.0, 300, 0.5);
    let (mut e, recs) = recorded(&p);
    let out = e.render_all(512);
    let end = laws::tick_to_frame(48.0, 96, 130.0, 48000);
    for r in &recs {
        assert_eq!(got(r, "on"), vec![(0, 63, 100.0 / 128.0)]);
        assert_eq!(got(r, "tune"), vec![]);
        assert_eq!(got(r, "off"), vec![(end, 63, 0.0)]);
    }
    // The same notes written on the children themselves: the layer's volume and pan are what differs.
    let mut direct = p.clone();
    direct.patterns[0].notes = vec![
        Note {
            channel: 1,
            ..long_note(0, 48, 0)
        },
        Note {
            channel: 2,
            ..long_note(0, 48, 0)
        },
    ];
    let (mut e, _) = recorded(&direct);
    let plain = e.render_all(512);
    let (pl, pr) = laws::channel_pan(0.5);
    let (cl, cr) = laws::channel_pan(0.0);
    let layer = laws::channel_gain(1.0);
    let f = 1000;
    assert!(plain[f * 2] > 0.1);
    assert!(
        (f64::from(out[f * 2]) - f64::from(plain[f * 2]) * layer * pl / cl).abs() < 1e-5,
        "{} {}",
        out[f * 2],
        plain[f * 2]
    );
    assert!(
        (f64::from(out[f * 2 + 1]) - f64::from(plain[f * 2 + 1]) * layer * pr / cr).abs() < 1e-5
    );
}

/// Every note a recorder got has ended: per key, as many note offs or chokes as note ons, and none started last.
fn all_ended(r: &Arc<std::sync::Mutex<Rec>>, what: &str) {
    let log = r.lock().unwrap().log.clone();
    for key in 0..=127u8 {
        let of: Vec<&str> = log
            .iter()
            .filter(|l| l.2 == key && l.1 != "tune")
            .map(|l| l.1)
            .collect();
        let ons = of.iter().filter(|k| **k == "on").count();
        assert!(
            of.len() - ons >= ons && of.last() != Some(&"on"),
            "{what}: key {key} left sounding: {log:?}"
        );
    }
}

/// Plays `p` to `tick`, pauses, and holds for a while: every note its plugin channels got has ended (spec:
/// audio/transport.md "Pause": the paused playback lets go of every note it holds at the instruments).
fn paused_at(p: &Project, tick: u64, what: &str) {
    let (mut e, recs) = recorded(p);
    while e.tick < tick {
        e.next_tick();
    }
    assert!(
        recs.iter().any(|r| !r.lock().unwrap().held.is_empty()),
        "{what}: notes sound before the pause"
    );
    e.pause();
    for _ in 0..10 {
        e.next_tick();
    }
    assert!(e.held(), "{what}: held");
    for r in &recs {
        all_ended(r, what);
    }
}

/// The note rules keep their own records of what is held (a mono channel's list, portamento, a slide, a layer's
/// children): a pause in the middle of each lets go of every note.
#[test]
fn a_pause_lets_go_of_every_note_whatever_the_note_rules() {
    let on = |c: u16, position: u32, length: u32, key: u16| Note {
        channel: c,
        key,
        ..long_note(position, length, 0)
    };
    // One plugin channel (1) behind an unused first channel, as `recorded` plays every channel but the first.
    let plugin = |notes: Vec<Note>| {
        let mut p = project(notes, vec![]);
        p.channels.push(Channel {
            index: 1,
            kind: ChannelKind::Plugin,
            ..channel()
        });
        p
    };
    let mut mono = plugin(vec![
        on(1, 0, 384, 60),
        on(1, 48, 384, 64),
        on(1, 96, 384, 67),
    ]);
    mono.channels[1].misc.mono = true;
    paused_at(&mono, 120, "mono");
    let mut porta = plugin(vec![on(1, 0, 384, 60), on(1, 48, 384, 64)]);
    porta.channels[1].misc.porta = true;
    paused_at(&porta, 120, "portamento");
    let slide = Note {
        flags: 0x4000 | Note::SLIDE,
        ..on(1, 48, 24, 72)
    };
    paused_at(&plugin(vec![on(1, 0, 384, 60), slide]), 60, "slide");
    let kinds = [ChannelKind::Plugin, ChannelKind::Plugin];
    paused_at(
        &layered(0, vec![long_note(0, 384, 0), long_note(48, 384, 0)], &kinds),
        120,
        "layer",
    );
}

/// An instrument busy (held by the UI) as a note is due misses it; the note waits for it. A pause letting go of the
/// notes then drops that waiting note on, or it would start after its note off and sound for as long as the
/// playback stays paused.
#[test]
fn a_note_an_instrument_missed_does_not_start_after_the_pause() {
    let mut p = project(vec![long_note(1, 384, 0)], vec![]);
    p.channels.push(Channel {
        index: 1,
        kind: ChannelKind::Plugin,
        ..channel()
    });
    p.patterns[0].notes[0].channel = 1;
    let (mut e, recs) = recorded(&p);
    e.busy_wait = Duration::ZERO;
    e.next_tick();
    // Held elsewhere through the note's start and the end of the pause's fade.
    let rec = recs[0].clone();
    let (tx, rx) = std::sync::mpsc::channel();
    let holder = std::thread::spawn(move || {
        let _g = rec.lock().unwrap();
        tx.send(()).unwrap();
        std::thread::sleep(Duration::from_millis(200));
    });
    rx.recv().unwrap();
    e.pause();
    for _ in 0..4 {
        e.next_tick();
    }
    assert!(e.held(), "held");
    holder.join().unwrap();
    for _ in 0..4 {
        e.next_tick();
    }
    all_ended(&recs[0], "missed");
}

/// The same for a note due on the very tick the pause's fade ends, where the instrument is let go of its notes: a
/// riff of back-to-back notes (a note off and the next note on every tick, as a mono or legato line plays them) on
/// an instrument busy through the pause. That tick's note on, missed, must not reach it after the pause's note
/// offs: a synth with a full sustain would hold it for as long as the playback stays paused.
#[test]
fn a_note_missed_on_the_tick_the_pause_holds_does_not_start_after_it() {
    let riff = (0..24)
        .map(|i| Note {
            channel: 1,
            key: 60 + (i % 2) as u16 * 2,
            ..long_note(i, 1, 0)
        })
        .collect();
    let mut p = project(riff, vec![]);
    p.channels.push(Channel {
        index: 1,
        kind: ChannelKind::Plugin,
        ..channel()
    });
    let (mut e, recs) = recorded(&p);
    e.busy_wait = Duration::ZERO;
    for _ in 0..3 {
        e.next_tick();
    }
    // Held elsewhere from the pause through the end of its fade.
    let rec = recs[0].clone();
    let (tx, rx) = std::sync::mpsc::channel();
    let holder = std::thread::spawn(move || {
        let _g = rec.lock().unwrap();
        tx.send(()).unwrap();
        std::thread::sleep(Duration::from_millis(200));
    });
    rx.recv().unwrap();
    e.pause();
    for _ in 0..10 {
        if e.held() {
            break;
        }
        e.next_tick();
    }
    assert!(e.held(), "held");
    holder.join().unwrap();
    for _ in 0..4 {
        e.next_tick();
    }
    all_ended(&recs[0], "missed on the hold");
}

/// Flag 4: one child per note in turn, from the first; flag 1: one at random, drawn from the project's generator
/// (seeded and one output taken at the start).
#[test]
fn layers_hand_notes_on_in_turn_or_at_random() {
    let notes: Vec<Note> = (0..12).map(|i| long_note(i * 24, 12, 0)).collect();
    let order = |flags: u32| {
        let p = layered(
            flags,
            notes.clone(),
            &[
                ChannelKind::Plugin,
                ChannelKind::Plugin,
                ChannelKind::Plugin,
            ],
        );
        let (mut e, recs) = recorded(&p);
        e.render_all(512);
        let mut ons: Vec<(u64, usize)> = recs
            .iter()
            .enumerate()
            .flat_map(|(c, r)| got(r, "on").into_iter().map(move |o| (o.0, c)))
            .collect();
        ons.sort_unstable();
        ons.into_iter().map(|o| o.1).collect::<Vec<usize>>()
    };
    assert_eq!(
        order(model::LayerSettings::IN_TURN),
        [0, 1, 2, 0, 1, 2, 0, 1, 2, 0, 1, 2]
    );
    let mut g = layers::Mt19937::for_playback();
    let drawn: Vec<usize> = (0..12).map(|_| layers::place(g.next_u32(), 3)).collect();
    assert_eq!(order(model::LayerSettings::RANDOM), drawn);
    assert_eq!(
        order(model::LayerSettings::RANDOM | model::LayerSettings::IN_TURN),
        drawn
    );
    // Flags 0: every child gets every note.
    assert_eq!(order(0).len(), 36);
}

/// The note goes from child to child with its cut numbers: a first child of one-shot voices set to cut itself
/// makes the second child's voices belong to its group, so the next layer note cuts both; a layer set to cut
/// itself cuts nothing (notes with a length); another channel cuts the children through the layer's "cut by".
#[test]
fn a_layer_note_carries_its_cut_numbers_from_child_to_child() {
    let notes = vec![long_note(0, 96, 0), long_note(48, 96, 0)];
    let at = laws::tick_to_frame(48.0, 96, 130.0, 48000);
    let mut p = layered(
        0,
        notes.clone(),
        &[ChannelKind::Sampler, ChannelKind::Plugin],
    );
    (p.channels[1].misc.cut, p.channels[1].misc.cut_by) = (1, 1);
    let (mut e, recs) = recorded(&p);
    e.render_all(512);
    assert_eq!(got(&recs[0], "choke").first().map(|c| c.0), Some(at));
    assert_eq!(got(&recs[1], "off").first().map(|c| c.0), Some(at));
    assert_eq!(got(&recs[1], "on").len(), 2);

    let mut p = layered(
        0,
        notes.clone(),
        &[ChannelKind::Plugin, ChannelKind::Plugin],
    );
    (p.channels[0].misc.cut, p.channels[0].misc.cut_by) = (1, 1);
    let (mut e, recs) = recorded(&p);
    e.render_all(512);
    let first_end = laws::tick_to_frame(96.0, 96, 130.0, 48000);
    for r in &recs {
        assert_eq!(got(r, "off").first().map(|c| c.0), Some(first_end));
    }

    // Channel 3 is not a child; its note at tick 48 cuts group 2, which the layer's notes belong to.
    let mut p = layered(
        0,
        vec![
            long_note(0, 96, 0),
            Note {
                channel: 3,
                ..long_note(48, 12, 0)
            },
        ],
        &[
            ChannelKind::Plugin,
            ChannelKind::Plugin,
            ChannelKind::Plugin,
        ],
    );
    p.channels[0].layer_children = vec![1, 2];
    p.channels[0].misc.cut_by = 2;
    p.channels[3].misc.cut = 2;
    let (mut e, recs) = recorded(&p);
    e.render_all(512);
    for r in &recs[..2] {
        assert_eq!(got(r, "off").first().map(|c| c.0), Some(at));
    }
}

/// A slide note on the layer moves the voices of the layer's notes on all children; a slide note on a child moves
/// that child's own voices, not the layer's.
#[test]
fn a_layers_slide_note_moves_the_voices_of_its_notes() {
    let slide = |position: u32, key: u16, channel: u16| Note {
        key,
        channel,
        flags: 0x4000 | Note::SLIDE,
        ..long_note(position, 0, 0)
    };
    let notes = vec![
        long_note(0, 192, 0),
        Note {
            key: 64,
            channel: 1,
            ..long_note(0, 192, 0)
        },
        slide(24, 67, 0),
        slide(48, 76, 1),
    ];
    let p = layered(0, notes, &[ChannelKind::Plugin, ChannelKind::Plugin]);
    let (mut e, recs) = recorded(&p);
    e.render_all(512);
    let (t24, t48) = (
        laws::tick_to_frame(24.0, 96, 130.0, 48000),
        laws::tick_to_frame(48.0, 96, 130.0, 48000),
    );
    assert_eq!(got(&recs[0], "tune"), vec![(t24, 60, 7.0), (t48, 64, 12.0)]);
    assert_eq!(got(&recs[1], "tune"), vec![(t24, 60, 7.0)]);
}

/// The engine's own sampler voices of a layer's note: the layer's volume and the crossfade gain multiply the
/// child's level (crossfade 64 over two children: 0.75 and 0.25; one child alone gets the position, 0.25).
#[test]
fn engine_voices_of_a_layer_take_its_volume_and_crossfade() {
    let kinds = [ChannelKind::Sampler, ChannelKind::Sampler];
    let mut alone = layered(
        0,
        vec![Note {
            channel: 1,
            ..long_note(0, 48, 0)
        }],
        &kinds,
    );
    alone.channels[0].volume = 1.0;
    let reference = peak(&render(&alone), 0);
    assert!(reference > 0.05);
    let layer = laws::channel_gain(1.0) as f32;
    for (children, want) in [(vec![1, 2], 1.0f32), (vec![1], 0.25), (vec![2, 1], 1.0)] {
        let mut p = alone.clone();
        p.patterns[0].notes = vec![long_note(0, 48, 0)];
        p.channels[0].layer_children = children.clone();
        p.channels[0].misc.layer = model::LayerSettings {
            flags: model::LayerSettings::CROSSFADE,
            crossfade: 64,
        };
        let got = peak(&render(&p), 0);
        assert!(
            (got - reference * layer * want).abs() < 1e-4,
            "{children:?}: {got} vs {}",
            reference * layer * want
        );
    }
    // Without the crossfade both children play at full level.
    let mut p = alone.clone();
    p.patterns[0].notes = vec![long_note(0, 48, 0)];
    let got = peak(&render(&p), 0);
    assert!((got - reference * layer * 2.0).abs() < 1e-4, "{got}");
}

/// A hosted instrument is given the channel's envelopes, LFOs and filter before every tick's `process` call, whose
/// frames are that tick's; a volume record the file did not have is a new channel's (spec: plugins/fruity-abi.md
/// "Voices").
#[test]
fn hosted_instruments_get_the_channels_voicing_every_tick() {
    use dsp::articulator::Record;
    #[derive(Default)]
    struct V {
        got: Vec<crate::instrument::ChannelVoicing>,
        frames: Vec<usize>,
        pending: bool,
    }
    impl crate::Instrument for V {
        fn note_on(&mut self, _o: u32, _k: u8, _v: f32) {}
        fn note_off(&mut self, _o: u32, _k: u8) {}
        fn channel_voicing(&mut self, voicing: &crate::instrument::ChannelVoicing) {
            assert!(!self.pending, "one call per process call");
            self.got.push(*voicing);
            self.pending = true;
        }
        fn process(&mut self, _rate: u32, l: &mut [f32], _r: &mut [f32]) {
            assert!(
                std::mem::take(&mut self.pending),
                "a tick's process call follows its voicing"
            );
            self.frames.push(l.len());
        }
    }
    let mut p = project(vec![long_note(0, 48, 0)], vec![]);
    p.channels[0].kind = ChannelKind::Plugin;
    let pitch = &mut p.channels[0].envelopes[model::Envelope::PITCH];
    (pitch.enabled, pitch.amount, pitch.flags) = (true, 700, 1);
    (
        p.channels[0].sound.cutoff,
        p.channels[0].sound.resonance,
        p.channels[0].sound.filter_type,
    ) = (100, 30, 6);
    let mut e = Engine::new(
        &p,
        &mut SampleLibrary::new(None),
        48000,
        PlayMode::Pattern(1),
    );
    let v = Arc::new(std::sync::Mutex::new(V::default()));
    e.set_instrument(0, v.clone());
    e.render_all(512);
    let v = v.lock().unwrap();
    assert!(v.got.len() >= 48, "{}", v.got.len());
    let spt = 48000.0 * 60.0 / 130.0 / 96.0;
    assert!(
        v.frames.iter().all(|&f| (f as f64 - spt).abs() < 1.0),
        "{:?}",
        &v.frames[..4]
    );
    let g = v.got[0];
    assert_eq!(
        g.records[Record::VOLUME],
        Record::new_channel(Record::VOLUME)
    );
    let r = g.records[Record::PITCH];
    assert_eq!((r.on, r.amount, r.flags, r.attack), (true, 700, 1, 20000));
    assert_eq!(
        (g.cutoff, g.resonance, g.filter_type, g.ppq),
        (100, 30, 6, 96)
    );
    // A volume record from the file stays as it was.
    let mut q = p.clone();
    q.channels[0].envelopes[model::Envelope::VOLUME].flags = 2;
    let g = crate::instrument::ChannelVoicing::of(&q.channels[0], 96);
    assert_eq!(
        (
            g.records[Record::VOLUME].flags,
            g.records[Record::VOLUME].release_tension
        ),
        (2, 0)
    );
}

/// Logs the keys of its notes (true: on) and its tunings; `tunes`: what `takes_tuning` says, `bends`: what
/// `tunes_by_bend` says.
#[derive(Default)]
struct TuneLog {
    tunes: bool,
    bends: bool,
    keys: Vec<(u8, bool)>,
    tuned: Vec<(u8, f32)>,
}

impl crate::Instrument for TuneLog {
    fn note_on(&mut self, _o: u32, key: u8, _v: f32) {
        self.keys.push((key, true));
    }
    fn note_off(&mut self, _o: u32, key: u8) {
        self.keys.push((key, false));
    }
    fn tune(&mut self, _o: u32, key: u8, semitones: f32) {
        self.tuned.push((key, semitones));
    }
    fn takes_tuning(&self) -> bool {
        self.tunes
    }
    fn tunes_by_bend(&self) -> bool {
        self.bends
    }
    fn process(&mut self, _rate: u32, _l: &mut [f32], _r: &mut [f32]) {}
}

/// A hosted instrument hears the channel pitch as each note's tuning (the engine's own voices apply it themselves).
/// On a plugin channel, one that ignores a tuning (most VST and CLAP instruments) hears the pitch's whole
/// semitones as a moved key, and is tuned by what is left.
#[test]
fn channel_pitch_tunes_hosted_notes() {
    use model::{Clip, ClipSource};
    let mut p = song(
        vec![long_note(0, 96, 0)],
        vec![Clip::new(0, 96, 0, ClipSource::Pattern(1))],
    );
    let run = |p: &Project, tunes: bool| {
        let mut e = Engine::new(p, &mut SampleLibrary::new(None), 48000, PlayMode::Song);
        let log = Arc::new(std::sync::Mutex::new(TuneLog {
            tunes,
            ..TuneLog::default()
        }));
        e.set_instrument(0, log.clone());
        e.render_all(480);
        let l = log.lock().unwrap();
        (l.keys.clone(), l.tuned.clone())
    };
    let close = |got: &[(u8, f32)], key: u8, semitones: f32| {
        got.len() == 1 && got[0].0 == key && (got[0].1 - semitones).abs() < 1e-3
    };
    for tunes in [false, true] {
        assert_eq!(
            run(&p, tunes),
            (vec![(60, true), (60, false)], vec![]),
            "no pitch, no tuning"
        );
    }
    p.channels[0].pitch_cents = -250;
    // A sampler channel's instrument (Lemon Sampler) takes its tuning whatever it says.
    let (keys, got) = run(&p, false);
    assert!(
        keys == [(60, true), (60, false)] && close(&got, 60, -2.5),
        "{keys:?} {got:?}"
    );
    // It applies root note and fine tune itself: the tuning leaves them out. A plugin channel's tuning holds them.
    (p.channels[0].misc.root, p.channels[0].misc.fine) = (48, 30);
    let (_, got) = run(&p, false);
    assert!(close(&got, 60, -2.5), "{got:?}");
    p.channels[0].kind = ChannelKind::Plugin;
    let (keys, got) = run(&p, true);
    assert!(
        keys == [(60, true), (60, false)] && close(&got, 60, 12.0 - 2.5 + 0.3),
        "{keys:?} {got:?}"
    );
    // 9.8 semitones: 10 of them move the key, -0.2 is tuned; the note off goes to the moved key.
    let (keys, got) = run(&p, false);
    assert!(
        keys == [(70, true), (70, false)] && close(&got, 70, -0.2),
        "{keys:?} {got:?}"
    );
    // A plugin that plays its tuning as pitch bend: the root note (C4, 12 up) moves the key, the bend carries the
    // knob and fine tune (-2.2), as FL's wrapper sends them.
    let bent = |p: &Project| {
        let mut e = Engine::new(p, &mut SampleLibrary::new(None), 48000, PlayMode::Song);
        let log = Arc::new(std::sync::Mutex::new(TuneLog {
            bends: true,
            ..TuneLog::default()
        }));
        e.set_instrument(0, log.clone());
        e.render_all(480);
        let l = log.lock().unwrap();
        (l.keys.clone(), l.tuned.clone())
    };
    let (keys, got) = bent(&p);
    assert!(
        keys == [(72, true), (72, false)] && close(&got, 72, -2.2),
        "{keys:?} {got:?}"
    );
    // Whole semitones only: no tuning.
    (p.channels[0].pitch_cents, p.channels[0].misc.fine) = (0, 0);
    assert_eq!(
        run(&p, false),
        (vec![(72, true), (72, false)], vec![]),
        "root note C4: an octave up"
    );
    p.main_pitch = Some(-300);
    assert_eq!(
        run(&p, false),
        (vec![(69, true), (69, false)], vec![]),
        "and the main pitch"
    );
    p.channels[0].misc.main_pitch = false;
    assert_eq!(
        run(&p, false).0,
        [(72, true), (72, false)],
        "unless the channel does not follow it"
    );
    // Keys stay inside MIDI's: what is beyond is left to the tuning (72 semitones up from key 60).
    (
        p.channels[0].misc.root,
        p.channels[0].misc.main_pitch,
        p.main_pitch,
    ) = (0, true, Some(1200));
    let (keys, got) = run(&p, false);
    assert!(
        keys == [(127, true), (127, false)] && close(&got, 127, 5.0),
        "{keys:?} {got:?}"
    );
}

/// A note held on a moved key keeps it: a channel pitch that changes while it sounds retunes it there, and its
/// note off goes there, also when the engine goes away.
#[test]
fn moved_keys_keep_their_notes() {
    let mut p = project(vec![], vec![]);
    p.channels[0].kind = ChannelKind::Plugin;
    p.channels[0].misc.root = 55;
    let mut lib = SampleLibrary::default();
    let log = Arc::new(std::sync::Mutex::new(TuneLog::default()));
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    e.set_instrument(0, log.clone());
    e.note_on(0, 64, 100);
    let mut out = vec![0.0f32; 4096];
    e.process(&mut out);
    assert_eq!(log.lock().unwrap().keys, [(69, true)], "five semitones up");
    // The main pitch moves (the knob rebuilds the playing engine): the sounding note is tuned where it plays.
    p.main_pitch = Some(200);
    let mut e2 = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    e2.set_instrument(0, log.clone());
    e2.continue_from(&mut e);
    drop(e);
    e2.process(&mut out);
    assert_eq!(log.lock().unwrap().tuned, [(69, 2.0)]);
    // A new note takes the new pitch as its key; the engine going away ends both where they play.
    e2.note_on(0, 60, 100);
    e2.process(&mut out);
    drop(e2);
    assert_eq!(
        log.lock().unwrap().keys,
        [(69, true), (67, true), (67, false), (69, false)]
    );
}

// spec: audio/voice-levels.md "The main pitch": sounding voices follow a change, here a hosted sampler's note
// stretched by Lemon Sampler, while the song plays on.
#[test]
fn main_pitch_moved_while_playing_retunes_hosted_notes() {
    use model::{Clip, ClipSource};
    let mut p = song(
        vec![long_note(0, 384, 0)],
        vec![Clip::new(0, 384, 0, ClipSource::Pattern(1))],
    );
    p.channels[0].sound.stretch = [0, 0, 0, model::stretch_mode::STRETCH as u32];
    let mut lib = SampleLibrary::new(None);
    lib.resample_stretches = true;
    let log = Arc::new(std::sync::Mutex::new(TuneEventLog::default()));
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    e.set_instrument(0, log.clone());
    let mut out = Vec::new();
    e.render_ticks(48, &mut out);
    assert!(log.lock().unwrap().0.is_empty(), "no pitch, no tuning");
    // The main pitch moves (the knob rebuilds the playing engine): the note already sounding follows it.
    p.main_pitch = Some(300);
    let mut e2 = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    e2.set_instrument(0, log.clone());
    e2.continue_from(&mut e);
    e2.render_ticks(48, &mut out);
    assert_eq!(log.lock().unwrap().0, vec![(60, 3.0)]);
    // A channel that does not follow the main pitch is left alone.
    p.channels[0].misc.main_pitch = false;
    let mut e3 = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    e3.set_instrument(0, log.clone());
    e3.continue_from(&mut e2);
    e3.render_ticks(48, &mut out);
    assert_eq!(
        log.lock().unwrap().0,
        vec![(60, 3.0), (60, 0.0)],
        "back to its own pitch"
    );
}

/// spec: audio/transport.md "Edits while playing": an audio clip deleted or moved while it sounds ends at once,
/// faded out as a live note is; one still where it was plays on, also when it was made longer.
#[test]
fn clips_deleted_or_moved_while_playing_stop_sounding() {
    use model::{Clip, ClipSource};
    let wav = std::env::temp_dir().join(format!("engine-playing-edit-{}.wav", std::process::id()));
    crate::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &vec![0.25; 192000],
    )
    .unwrap();
    // A two-second sample in a clip from 0 to 192, and one more at 384 that keeps the song going.
    let with = |clip: Option<Clip>| {
        let mut p = song(
            vec![],
            clip.into_iter()
                .chain([Clip::new(384, 96, 0, ClipSource::Channel(0))])
                .collect(),
        );
        p.channels[0].kind = ChannelKind::AudioClip;
        p.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
        p
    };
    let clip = Clip::new(0, 192, 0, ClipSource::Channel(0));
    let playing = with(Some(clip));
    let mut lib = SampleLibrary::new(None);
    // 48 ticks into the clip the edited project takes over: the loudest sample of its next 24 ticks after 30 ms.
    let mut loudest = |edited: &Project| {
        let mut e = Engine::new(&playing, &mut lib, 48000, PlayMode::Song);
        e.render_ticks(48, &mut Vec::new());
        let mut e2 = Engine::new(edited, &mut lib, 48000, PlayMode::Song);
        e2.continue_from(&mut e);
        let mut out = Vec::new();
        e2.render_ticks(24, &mut out);
        out[2880..].iter().fold(0.0f32, |m, x| m.max(x.abs()))
    };
    assert!(loudest(&playing) > 0.05, "unchanged: plays on");
    assert!(
        loudest(&with(Some(Clip {
            length: 300,
            ..clip
        }))) > 0.05,
        "made longer: plays on"
    );
    assert_eq!(loudest(&with(None)), 0.0, "deleted");
    assert_eq!(
        loudest(&with(Some(Clip {
            position: 200,
            ..clip
        }))),
        0.0,
        "moved later"
    );
    // Moved, still under the play position: it plays on from its new place; so does one added there.
    assert!(
        loudest(&playing) < 0.3,
        "one voice, not started again on top of itself"
    );
    assert!(
        loudest(&with(Some(Clip {
            position: 24,
            ..clip
        }))) > 0.05,
        "moved under the play position"
    );
    let quiet = with(None);
    let mut e = Engine::new(&quiet, &mut lib, 48000, PlayMode::Song);
    e.render_ticks(48, &mut Vec::new());
    let mut e2 = Engine::new(&playing, &mut lib, 48000, PlayMode::Song);
    e2.continue_from(&mut e);
    let mut out = Vec::new();
    e2.render_ticks(24, &mut out);
    assert!(
        out[2880..].iter().any(|x| x.abs() > 0.05),
        "added under the play position"
    );
    let _ = std::fs::remove_file(&wav);
}

/// The same through a hosted instrument (spec: audio/transport.md "Edits while playing"): a deleted or moved audio
/// clip is choked, and a deleted pattern clip's held note gets its note off, on the next tick; what is still there
/// ends where it did.
#[test]
fn hosted_notes_of_deleted_clips_end_while_playing() {
    use model::{Clip, ClipSource};
    #[derive(Default)]
    struct Log(Vec<(u64, &'static str)>, u64);
    impl crate::Instrument for Log {
        fn note_on(&mut self, o: u32, _k: u8, _v: f32) {
            self.0.push((self.1 + u64::from(o), "on"));
        }
        fn note_off(&mut self, o: u32, _k: u8) {
            self.0.push((self.1 + u64::from(o), "off"));
        }
        fn note_on_from(&mut self, o: u32, _k: u8, _v: f32, _start: f32) {
            self.0.push((self.1 + u64::from(o), "from"));
        }
        fn choke(&mut self, o: u32, _k: u8) {
            self.0.push((self.1 + u64::from(o), "choke"));
        }
        fn process(&mut self, _rate: u32, l: &mut [f32], _r: &mut [f32]) {
            self.1 += l.len() as u64;
        }
    }
    let wav = std::env::temp_dir().join(format!(
        "engine-playing-edit-hosted-{}.wav",
        std::process::id()
    ));
    crate::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &vec![0.25; 192000],
    )
    .unwrap();
    let f = |t: f64| laws::tick_to_frame(t, 96, 130.0, 48000);
    let mut lib = SampleLibrary::new(None);
    // 48 ticks of `playing`, then `edited` takes over up to tick 400: the tick of the note's end, rounded down.
    let mut end = |playing: &Project, edited: &Project| {
        let log = Arc::new(std::sync::Mutex::new(Log::default()));
        let mut e = Engine::new(playing, &mut lib, 48000, PlayMode::Song);
        e.set_instrument(0, log.clone());
        e.render_ticks(48, &mut Vec::new());
        let mut e2 = Engine::new(edited, &mut lib, 48000, PlayMode::Song);
        e2.set_instrument(0, log.clone());
        e2.continue_from(&mut e);
        e2.render_ticks(352, &mut Vec::new());
        let got = log.lock().unwrap().0.clone();
        let at = got
            .iter()
            .find(|g| g.1 == "off" || g.1 == "choke")
            .map(|g| g.0);
        at.map(|a| {
            (0..)
                .take_while(|&t| f(f64::from(t)) <= a)
                .last()
                .unwrap_or(0)
        })
    };
    // An audio clip from 0 to 192 and one at 384 that keeps the song going.
    let audio = |clip: Option<Clip>| {
        let mut p = song(
            vec![],
            clip.into_iter()
                .chain([Clip::new(384, 96, 0, ClipSource::Channel(0))])
                .collect(),
        );
        p.channels[0].kind = ChannelKind::AudioClip;
        p.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
        p
    };
    let clip = Clip::new(0, 192, 0, ClipSource::Channel(0));
    assert_eq!(
        end(&audio(Some(clip)), &audio(Some(clip))),
        Some(192),
        "unchanged: choked at its end"
    );
    assert_eq!(end(&audio(Some(clip)), &audio(None)), Some(48), "deleted");
    assert_eq!(
        end(
            &audio(Some(clip)),
            &audio(Some(Clip {
                position: 200,
                ..clip
            }))
        ),
        Some(48),
        "moved"
    );
    // A pattern clip from 0 holding a note to 300, and one at 384.
    let pattern = |first: bool| {
        let mut p = song(
            vec![long_note(0, 300, 0)],
            first
                .then(|| Clip::new(0, 384, 0, ClipSource::Pattern(1)))
                .into_iter()
                .chain([Clip::new(384, 384, 1, ClipSource::Pattern(1))])
                .collect(),
        );
        p.channels[0].kind = ChannelKind::Plugin;
        p
    };
    assert_eq!(
        end(&pattern(true), &pattern(true)),
        Some(300),
        "unchanged: its note off at its end"
    );
    assert_eq!(end(&pattern(true), &pattern(false)), Some(48), "deleted");
    let _ = std::fs::remove_file(&wav);
}

/// A note queued by a seek must not start if the edit removes it before the next tick.
#[test]
fn deleting_a_truncated_note_before_the_seek_is_rendered_does_not_start_it() {
    use model::{Clip, ClipSource};
    let mut playing = song(
        vec![long_note(0, 300, 0)],
        vec![Clip::new(0, 384, 0, ClipSource::Pattern(1))],
    );
    playing.channels[0].kind = ChannelKind::Plugin;
    let mut edited = playing.clone();
    edited.patterns[0].notes.clear();
    let mut lib = SampleLibrary::default();
    let log = Arc::new(std::sync::Mutex::new(Rec::default()));
    let mut old = Engine::new(&playing, &mut lib, 48000, PlayMode::Song);
    old.set_instrument(0, log.clone());
    old.set_truncated_on_transport(true);
    old.seek_tick(48);
    assert!(!old.late.is_empty(), "the seek queued the held note");
    let mut new = Engine::new(&edited, &mut lib, 48000, PlayMode::Song);
    new.set_instrument(0, log.clone());
    new.continue_from(&mut old);
    new.render_ticks(24, &mut Vec::new());
    assert!(
        got(&log, "on").is_empty(),
        "a deleted note cannot start from the old seek queue"
    );
}

// spec: audio/voice-levels.md "The main pitch", audio/automation.md "Project targets": a control point holds the
// cents, a clip's value v gives -1200 + Round(2400 v); a channel that follows the main pitch has its sounding notes
// retuned, one that does not is left alone.
#[test]
fn main_pitch_automation_retunes_the_channels_that_follow_it() {
    use model::{target, Clip, ClipSource, ControlPoint};
    assert_eq!(
        target::decode(target::MAIN_PITCH),
        target::Target::MainPitch
    );
    assert_eq!(
        [0.0, 0.25, 0.5, 0.75, 1.0].map(target::main_pitch_of),
        [-1200, -600, 0, 600, 1200]
    );
    assert_eq!(
        point_level(target::Target::MainPitch, 700).map(target::main_pitch_of),
        Some(700)
    );
    let mut p = song(
        vec![long_note(0, 384 * 2, 0)],
        vec![Clip::new(0, 384 * 2, 0, ClipSource::Pattern(1))],
    );
    p.channels[0].sound.stretch = [0, 0, 0, model::stretch_mode::STRETCH as u32];
    p.patterns[0]
        .controls
        .push(ControlPoint::new(48, 0x4000, 2, 700));
    add_auto(&mut p, target::MAIN_PITCH, flat(0.25), 192, 96);
    let run = |p: &Project| {
        let mut lib = SampleLibrary::new(None);
        lib.resample_stretches = true;
        let log = Arc::new(std::sync::Mutex::new(TuneEventLog::default()));
        let mut e = Engine::new(p, &mut lib, 48000, PlayMode::Song);
        e.set_instrument(0, log.clone());
        e.render_ticks(384, &mut Vec::new());

        log.lock().unwrap().0.clone()
    };
    assert_eq!(
        run(&p),
        vec![(60, 7.0), (60, -6.0)],
        "the point's 700 cents, then the clip's -600"
    );
    // Back before the point: the stored main pitch (0) again.
    let mut e = Engine::new(&p, &mut SampleLibrary::default(), 48000, PlayMode::Song);
    e.render_ticks(96, &mut Vec::new());
    assert_eq!(e.channels[0].main, Some(700));
    e.seek(0);
    assert_eq!(e.channels[0].main, Some(0));
    // Past it again: the point is replayed.
    e.seek_tick(120);
    assert_eq!(e.channels[0].main, Some(700));
    p.channels[0].misc.main_pitch = false;
    assert_eq!(
        run(&p),
        vec![],
        "a channel that does not follow the main pitch"
    );
}

// spec: audio/audio-clips.md "Starting inside a clip"
#[test]
fn playback_started_inside_an_audio_clip_plays_it_from_there() {
    use model::{Clip, ClipSource};
    // A one-second ramp (each frame's value is its time) in a clip from tick 0 to 192 (0.92 s at 130 BPM).
    let wav = std::env::temp_dir().join(format!("engine-clip-inside-{}.wav", std::process::id()));
    let ramp: Vec<f32> = (0..48000).flat_map(|i| [i as f32 / 48000.0; 2]).collect();
    crate::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 48000, &ramp).unwrap();
    let mut p = song(vec![], vec![Clip::new(0, 192, 0, ClipSource::Channel(0))]);
    p.channels[0].kind = ChannelKind::AudioClip;
    p.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
    let mut lib = SampleLibrary::new(None);
    let f = |t: u64| crate::clock::Clock::frame_of_tick(48000, 96, 130.0, t) as usize;
    // From the top, then from tick 96: the second sounds as the first does from that tick on.
    let whole = Engine::new(&p, &mut lib, 48000, PlayMode::Song).render_all(480);
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    e.seek_tick(96);
    let inside = e.render_all(480);
    assert!(whole[f(96) * 2] > 0.1, "the clip sounds at tick 96");
    // After the 5 ms fade a late start begins with (240 frames at 48 kHz), the two agree.
    let worst = inside[480..2480]
        .iter()
        .zip(&whole[f(96) * 2 + 480..])
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(
        worst < 1e-6,
        "started inside, the clip plays from where it had got to (off by {worst})"
    );
    assert!(
        inside[0].abs() < 1e-6 && inside[240] < whole[f(96) * 2 + 240],
        "the late start fades in"
    );
    // A hosted sampler is told where in the sample to start.
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    let log = Arc::new(std::sync::Mutex::new(ClipEventLog::default()));
    e.set_instrument(0, log.clone());
    e.seek_tick(96);
    e.render_all(480);
    let start = f(96) as f32 / 48000.0;
    assert_eq!(
        log.lock().unwrap().0,
        vec![(0, "from", start), ((f(192) - f(96)) as u64, "choke", 0.0)]
    );
    // A clip that is over, or whose sample has run out, does not start.
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    e.seek_tick(192);
    assert!(
        e.render_all(480).iter().all(|&v| v == 0.0),
        "a clip that is over stays silent"
    );
    p.arrangements[0].clips[0].length = 384;
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    e.seek_tick(300);
    assert!(e.late.is_empty(), "the sample has run out by tick 300");
    let _ = std::fs::remove_file(&wav);
}

#[test]
fn seeking_stretched_audio_clips_ignores_pitch_but_resample_keeps_it() {
    use model::{stretch_mode, Clip, ClipSource};
    #[derive(Default)]
    struct Starts(Vec<f32>);
    impl crate::Instrument for Starts {
        fn note_on(&mut self, _o: u32, _k: u8, _v: f32) {
            self.0.push(0.0);
        }
        fn note_off(&mut self, _o: u32, _k: u8) {}
        fn note_on_from(&mut self, _o: u32, _k: u8, _v: f32, start: f32) {
            self.0.push(start);
        }
        fn process(&mut self, _rate: u32, _l: &mut [f32], _r: &mut [f32]) {}
    }
    fn read(path: &std::path::Path) -> Option<(usize, u32)> {
        crate::sample::length(path).map(|(n, rate)| (n as usize, rate))
    }

    let wav = std::env::temp_dir().join(format!("engine-stretch-seek-{}.wav", std::process::id()));
    crate::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &[0.25; 96000],
    )
    .unwrap();
    let mut p = song(vec![], vec![Clip::new(0, 384, 0, ClipSource::Channel(0))]);
    p.tempo = Some(120.0);
    p.main_pitch = Some(600);
    p.channels[0].kind = ChannelKind::AudioClip;
    p.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
    p.channels[0].pitch_cents = 500;
    p.channels[0].misc.fine = 100;
    p.channels[0].misc.root = 60;
    p.channels[0].misc.main_pitch = true;
    p.channels[0].sound.set_stretch_time(4.0);

    for (mode, seek) in [
        (stretch_mode::STRETCH, 192),
        (stretch_mode::STRETCH_PRO, 192),
        (stretch_mode::E3_GENERIC, 192),
        (stretch_mode::RESAMPLE, 96),
    ] {
        p.channels[0].sound.stretch[3] = mode as u32;
        let mut library = SampleLibrary::new(None);
        library.resample_stretches = true;
        library.length_reader = Some(read);
        let starts = Arc::new(std::sync::Mutex::new(Starts::default()));
        let mut engine = Engine::with_instruments(
            &p,
            &mut library,
            48000,
            PlayMode::Song,
            &[(0, starts.clone() as SharedInstrument)],
        );
        engine.seek_tick(seek);
        engine.render_all(1);
        let got = starts.lock().unwrap().0.clone();
        assert_eq!(got.len(), 1, "mode {mode}: the clip should start");
        assert!(
            (got[0] - 0.5).abs() < 1e-6,
            "mode {mode}: expected source position 0.5, got {}",
            got[0]
        );
    }
    let _ = std::fs::remove_file(&wav);
}

/// Frame of tick `t` at 48 kHz, PPQ 96, 130 BPM (the test projects').
fn frame_48k(t: u64) -> u64 {
    crate::clock::Clock::frame_of_tick(48000, 96, 130.0, t)
}

type NoteEvent = (u64, u8);

/// `p` played by a recorder on channel 0 from tick `at`, with "Play truncated notes on transport" `on`: its note
/// ons and note offs as (frame from the start, key).
fn started_at(
    p: &Project,
    mode: PlayMode,
    on: bool,
    at: u64,
) -> (Vec<NoteEvent>, Vec<NoteEvent>, Vec<f32>) {
    let mut e = Engine::new(p, &mut SampleLibrary::default(), 48000, mode);
    let rec = Arc::new(std::sync::Mutex::new(Rec::default()));
    e.set_instrument(0, rec.clone());
    e.set_truncated_on_transport(on);
    e.seek_tick(at);
    let out = e.render_all(512);
    let keys = |kind: &str| got(&rec, kind).into_iter().map(|g| (g.0, g.1)).collect();
    (keys("on"), keys("off"), out)
}

// spec: ui/settings-choices.md "Transport: Play truncated notes and Reset plugins"
/// "Play truncated notes on transport", on: started in the middle of a 2-bar note, the note sounds at once (a new
/// note on at the first frame) and ends at its own end. Off, it is skipped and the channel stays silent. A note
/// that is over is not started, one that starts on the place plays once, and a note repeat starts again once.
#[test]
fn truncated_notes_on_transport_start_the_notes_under_way() {
    let mut p = project(vec![long_note(0, 768, 0)], vec![]);
    p.channels[0].kind = ChannelKind::Plugin;
    // Four bars: the note does not end with the song (which lets go of every note on its last tick).
    p.patterns[0].length = Some(4 * 384);
    let (on, off, out) = started_at(&p, PlayMode::Pattern(1), true, 384);
    assert_eq!(on, vec![(0, 60)], "sounds at once");
    assert_eq!(
        off,
        vec![(frame_48k(768) - frame_48k(384), 60)],
        "ends at its own end"
    );
    assert!(
        out[..1024].iter().any(|&v| v != 0.0),
        "heard in the first block"
    );
    let (on, off, out) = started_at(&p, PlayMode::Pattern(1), false, 384);
    assert!(
        on.is_empty() && off.is_empty() && out.iter().all(|&v| v == 0.0),
        "off: skipped"
    );
    p.patterns[0].notes = vec![
        long_note(0, 96, 0),
        Note {
            key: 62,
            ..long_note(384, 96, 0)
        },
    ];
    let (on, _, _) = started_at(&p, PlayMode::Pattern(1), true, 384);
    assert_eq!(
        on,
        vec![(0, 62)],
        "the note that is over is not started, the one on the place plays once"
    );
    // Repeats every 96 ticks (0, 96, 192, 288), all to tick 384: from 200, one note now, the next repeat at 288.
    p.patterns[0].notes = vec![long_note(0, 384, 1)];
    let (on, _, _) = started_at(&p, PlayMode::Pattern(1), true, 200);
    assert_eq!(on, vec![(0, 60), (frame_48k(288) - frame_48k(200), 60)]);
}

/// On a sampler channel the voice started in the middle of a note starts afresh: its sample from frame 0 and its
/// envelopes from the top, frame for frame as the note sounded from its own start. A step and a slide note under
/// way are not started again. A layer's note goes through the layer to its children. In song mode, the notes are
/// those the clip-edge rule (event 30) placed.
#[test]
fn truncated_notes_on_transport_start_afresh() {
    use model::{Clip, ClipSource};
    // A one-second ramp (each frame's value is its time): any other place in the sample sounds different.
    let wav = std::env::temp_dir().join(format!(
        "engine-truncated-transport-{}.wav",
        std::process::id()
    ));
    let ramp: Vec<f32> = (0..48000).flat_map(|i| [i as f32 / 48000.0; 2]).collect();
    crate::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 48000, &ramp).unwrap();
    let mut p = project(vec![long_note(0, 768, 0)], vec![]);
    p.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
    let mut lib = SampleLibrary::new(None);
    let whole = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1)).render_all(480);
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    e.set_truncated_on_transport(true);
    e.seek_tick(384);
    let inside = e.render_all(480);
    assert!(whole[4000] > 0.01, "the note sounds");
    let worst = inside[..20000]
        .iter()
        .zip(&whole[..20000])
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(
        worst < 1e-6,
        "from sample frame 0, envelopes from the top (off by {worst})"
    );
    // A step and a slide note under way: nothing starts.
    let slide = Note {
        key: 67,
        flags: 0x4000 | Note::SLIDE,
        ..long_note(0, 768, 0)
    };
    p.patterns[0].notes = vec![Note::step(0, 0), slide];
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    e.set_truncated_on_transport(true);
    e.seek_tick(12);
    assert!(
        e.late.is_empty(),
        "neither the step nor the slide note starts again"
    );
    assert!(e.render_all(480).iter().all(|&v| v == 0.0));
    let _ = std::fs::remove_file(&wav);

    // A layer's note under way: each child gets it, to its end.
    let mut lp = layered(
        0,
        vec![long_note(0, 768, 0)],
        &[ChannelKind::Plugin, ChannelKind::Plugin],
    );
    lp.patterns[0].length = Some(4 * 384);
    let (mut e, recs) = recorded(&lp);
    e.set_truncated_on_transport(true);
    e.seek_tick(384);
    e.render_all(512);
    for r in &recs {
        assert_eq!(got(r, "on"), vec![(0, 60, 100.0 / 128.0)]);
        assert_eq!(
            got(r, "off"),
            vec![(frame_48k(768) - frame_48k(384), 60, 0.0)]
        );
    }

    // Song mode: a clip from tick 384 showing pattern ticks 100..200 (spec: audio/song-structure.md "Play truncated
    // notes"). Started at 420, the note that began before the window (key 60) is under way only when event 30 put
    // it in the clip.
    let mut c = Clip::new(384, 100, 0, ClipSource::Pattern(1));
    c.window = Some((100.0, 200.0));
    let mut sp = song(
        vec![
            long_note(0, 200, 0),
            Note {
                key: 62,
                ..long_note(150, 200, 0)
            },
        ],
        vec![c],
    );
    sp.channels[0].kind = ChannelKind::Plugin;
    let later = frame_48k(434) - frame_48k(420);
    assert_eq!(
        started_at(&sp, PlayMode::Song, true, 420).0,
        vec![(later, 62)],
        "event 30 off: not in the clip"
    );
    sp.play_truncated = true;
    assert_eq!(
        started_at(&sp, PlayMode::Song, true, 420).0,
        vec![(0, 60), (later, 62)],
        "event 30 on"
    );
    assert_eq!(
        started_at(&sp, PlayMode::Song, false, 420).0,
        vec![(later, 62)],
        "the transport setting off"
    );
}

#[test]
fn clip_gain_changes_rendered_amplitude_during_playback_and_export() {
    use model::{Clip, ClipSource};
    let wav =
        std::env::temp_dir().join(format!("engine-live-clip-gain-{}.wav", std::process::id()));
    crate::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &vec![0.125; 192000],
    )
    .unwrap();
    let mut p = song(vec![], vec![Clip::new(0, 384, 0, ClipSource::Channel(0))]);
    p.channels[0].kind = ChannelKind::AudioClip;
    p.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
    let gain = 10f32.powf(6.0 / 20.0);
    let mut louder = p.clone();
    louder.arrangements[0].clips[0].set_gain(gain);
    let mut sent = p.clone();
    let edits = live_edits(&mut sent, &louder).expect("gain is a live edit");
    assert_eq!(sent, louder);
    assert_eq!(edits, vec![LiveEdit::ClipGain(0, gain)]);
    let rms = |samples: &[f32]| {
        (samples.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>() / samples.len() as f64).sqrt()
    };
    let take = |e: &mut Engine, ticks: usize| {
        let mut out = Vec::new();
        for _ in 0..ticks {
            out.extend_from_slice(e.next_tick().expect("audio continues").0);
        }
        out
    };
    for hosted in [false, true] {
        let make = |project: &Project| {
            let mut e = Engine::new(
                project,
                &mut SampleLibrary::new(None),
                48000,
                PlayMode::Song,
            );
            if hosted {
                e.set_instrument(0, Arc::new(std::sync::Mutex::new(VoicedSampler::default())));
            }
            e
        };
        let mut e = make(&p);
        take(&mut e, 10);
        let before = rms(&take(&mut e, 10));
        for &edit in &edits {
            e.apply_edit(edit);
        }
        let transition = take(&mut e, 8);
        let after = rms(&take(&mut e, 10));
        assert!(before > 0.01);
        assert!(
            (after / before - f64::from(gain)).abs() < 0.001,
            "hosted={hosted}: {before} -> {after}"
        );
        assert!(transition.iter().all(|v| v.is_finite()));
        let max_step = transition
            .windows(4)
            .map(|w| (w[2] - w[0]).abs())
            .fold(0.0f32, f32::max);
        assert!(
            max_step < before as f32 * 0.15,
            "gain should ramp: {max_step}"
        );
        let plain = make(&p).render_all(480);
        let boosted = make(&louder).render_all(480);
        let ratio = rms(&boosted[10000..20000]) / rms(&plain[10000..20000]);
        assert!(
            (ratio - f64::from(gain)).abs() < 0.001,
            "export hosted={hosted}: {ratio}"
        );
    }
    let _ = std::fs::remove_file(wav);
}

#[test]
fn live_clip_gain_does_not_change_an_overlapping_clip_on_the_same_channel() {
    use model::{Clip, ClipSource};
    let wav = std::env::temp_dir().join(format!("engine-overlap-gain-{}.wav", std::process::id()));
    crate::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &vec![0.125; 192000],
    )
    .unwrap();
    let mut p = song(
        vec![],
        vec![
            Clip::new(0, 384, 0, ClipSource::Channel(0)),
            Clip::new(0, 384, 1, ClipSource::Channel(0)),
        ],
    );
    p.channels[0].kind = ChannelKind::AudioClip;
    p.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
    for hosted in [false, true] {
        let mut e = Engine::new(&p, &mut SampleLibrary::new(None), 48000, PlayMode::Song);
        if hosted {
            e.set_instrument(0, Arc::new(std::sync::Mutex::new(VoicedSampler::default())));
        }
        for _ in 0..20 {
            e.next_tick().unwrap();
        }
        let before = e.next_tick().unwrap().0[0];
        e.apply_edit(LiveEdit::ClipGain(0, 2.0));
        for _ in 0..8 {
            e.next_tick().unwrap();
        }
        let after = e.next_tick().unwrap().0[0];
        assert!(
            (after / before - 1.5).abs() < 0.001,
            "hosted={hosted}: {before} -> {after}"
        );
    }
    let _ = std::fs::remove_file(wav);
}

// spec: audio/audio-clips.md "Fades and clip gain"
#[test]
fn audio_clip_fades_and_gain() {
    use model::{Clip, ClipSource};
    let wav = std::env::temp_dir().join(format!("engine-clip-fades-{}.wav", std::process::id()));
    crate::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &vec![0.25; 96000],
    )
    .unwrap();
    // A one-bar clip (1.846 s at 130 BPM) of a one-second DC sample: plain, then with fades and gain.
    let mut p = song(vec![], vec![Clip::new(0, 384, 0, ClipSource::Channel(0))]);
    p.channels[0].kind = ChannelKind::AudioClip;
    p.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
    let mut lib = SampleLibrary::new(None);
    let plain = Engine::new(&p, &mut lib, 48000, PlayMode::Song).render_all(480);
    let c = &mut p.arrangements[0].clips[0];
    c.set_fade_in(Some((100.0, 0.0)));
    c.set_fade_out(Some((50.0, 3.0)));
    c.set_gain(2.0);
    let faded = Engine::new(&p, &mut lib, 48000, PlayMode::Song).render_all(480);
    let g = |f: usize| faded[f * 2] / plain[f * 2];
    assert!(g(0).abs() < 1e-4, "starts silent: {}", g(0));
    let want = |x: f64| 2.0 * model::fade_curve(x, 0.0) as f32;
    for f in [1200, 2400, 3600] {
        assert!(
            (g(f) - want(f as f64 / 4800.0)).abs() < 1e-4,
            "fade-in at {f}: {} vs {}",
            g(f),
            want(f as f64 / 4800.0)
        );
    }
    assert!(
        (g(24000) - 2.0).abs() < 1e-4,
        "the gain in the middle: {}",
        g(24000)
    );
    // The sample ends after one second, before the clip and its fade-out: the fade-out is measured from the clip end.
    let clip_frames = crate::clock::Clock::frame_of_tick(48000, 96, 130.0, 384) as usize;
    assert!(clip_frames > 48000);
    // The same on a hosted instrument (constant 1.0 while a note is held).
    struct Held(bool);
    impl crate::Instrument for Held {
        fn note_on(&mut self, _o: u32, _k: u8, _v: f32) {
            self.0 = true;
        }
        fn note_off(&mut self, _o: u32, _k: u8) {
            self.0 = false;
        }
        fn choke(&mut self, _o: u32, _k: u8) {
            self.0 = false;
        }
        fn process(&mut self, _rate: u32, l: &mut [f32], r: &mut [f32]) {
            let v = if self.0 { 1.0 } else { 0.0 };
            l.fill(v);
            r.fill(v);
        }
    }
    let run = |p: &Project, lib: &mut SampleLibrary| {
        let mut e = Engine::new(p, lib, 48000, PlayMode::Song);
        e.set_instrument(0, Arc::new(std::sync::Mutex::new(Held(false))));
        e.render_all(480)
    };
    let faded = run(&p, &mut lib);
    let mut q = p.clone();
    let c = &mut q.arrangements[0].clips[0];
    c.set_fade_in(None);
    c.set_fade_out(None);
    c.set_gain(1.0);
    let plain = run(&q, &mut lib);
    let g = |f: usize| faded[f * 2] / plain[f * 2];
    assert!(
        (g(2400) - want(0.5)).abs() < 1e-4,
        "instrument fade-in midway: {}",
        g(2400)
    );
    assert!(
        (g(24000) - 2.0).abs() < 1e-4,
        "instrument gain: {}",
        g(24000)
    );
    let end = clip_frames - 1200; // half way through the 50 ms fade-out
    let w = 2.0 * model::fade_curve(1200.0 / 2400.0, 3.0) as f32;
    assert!(
        (g(end) - w).abs() < 2e-3,
        "instrument fade-out half way: {} vs {w}",
        g(end)
    );
    // An instrument that takes voice gains plays the same on its voice, from silence at the start.
    let voiced = |p: &Project, lib: &mut SampleLibrary| {
        let mut e = Engine::new(p, lib, 48000, PlayMode::Song);
        e.set_instrument(0, Arc::new(std::sync::Mutex::new(VoicedSampler::default())));
        e.render_all(480)
    };
    let (faded, plain) = (voiced(&p, &mut lib), voiced(&q, &mut lib));
    let g = |f: usize| faded[f * 2] / plain[f * 2];
    assert!(g(0).abs() < 1e-6, "voice gain at the start: {}", g(0));
    assert!(
        (g(2400) - want(0.5)).abs() < 1e-3,
        "voice fade-in midway: {}",
        g(2400)
    );
    assert!((g(24000) - 2.0).abs() < 1e-4, "voice gain: {}", g(24000));
    assert!(
        (g(end) - w).abs() < 2e-3,
        "voice fade-out half way: {} vs {w}",
        g(end)
    );
    let _ = std::fs::remove_file(&wav);
}

// spec: ui/playlist-clip-properties.md "How it plays"
#[test]
fn audio_clip_pitch_and_reverse_play() {
    use model::{Clip, ClipSource};
    let wav = std::env::temp_dir().join(format!("engine-clip-rev-{}.wav", std::process::id()));
    // Half a second of a ramp from 0 up (the same on both sides).
    let ramp: Vec<f32> = (0..24000).flat_map(|k| [k as f32 / 24000.0; 2]).collect();
    crate::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 48000, &ramp).unwrap();
    let mut p = song(vec![], vec![Clip::new(0, 384, 0, ClipSource::Channel(0))]);
    p.channels[0].kind = ChannelKind::AudioClip;
    p.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
    let mut lib = SampleLibrary::new(None);
    let at = |p: &Project, lib: &mut SampleLibrary, f: usize| {
        Engine::new(p, lib, 48000, PlayMode::Song).render_all(480)[f * 2]
    };
    let plain = at(&p, &mut lib, 4800);
    assert!((plain - 0.2).abs() < 0.01, "forward, 0.1 s in: {plain}");
    p.arrangements[0].clips[0].set_reversed(true);
    let rev = at(&p, &mut lib, 4800) / plain * 0.2;
    assert!((rev - 0.8).abs() < 0.01, "reversed, 0.1 s in: {rev}");
    // An engine built again (after an edit) plays the same reversed copy, not one made again.
    let copy = |p: &Project, lib: &mut SampleLibrary| {
        Engine::new(p, lib, 48000, PlayMode::Song).channels[0]
            .reversed
            .first()
            .map(|r| r.1.clone())
    };
    let (a, b) = (
        copy(&p, &mut lib).expect("a reversed copy"),
        copy(&p, &mut lib).expect("a reversed copy"),
    );
    assert!(Arc::ptr_eq(&a, &b), "made once");
    p.arrangements[0].clips[0].set_reversed(false);
    p.arrangements[0].clips[0].set_pitch_semitones(12);
    let up = at(&p, &mut lib, 4800) / plain * 0.2;
    assert!((up - 0.4).abs() < 0.01, "an octave up, 0.1 s in: {up}");
    let _ = std::fs::remove_file(&wav);
}

// spec: audio/audio-clips.md "Automatic crossfades"
#[test]
fn automatic_crossfades_play_at_unity() {
    use model::{Clip, ClipSource};
    let wav = std::env::temp_dir().join(format!("engine-crossfades-{}.wav", std::process::id()));
    crate::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &vec![0.25; 2 * 96000],
    )
    .unwrap();
    // Two one-bar clips of a two-second DC sample on one track, the second from beat 3: 192 ticks of overlap.
    let mut p = song(
        vec![],
        vec![
            Clip::new(0, 384, 0, ClipSource::Channel(0)),
            Clip::new(192, 384, 0, ClipSource::Channel(0)),
        ],
    );
    p.channels[0].kind = ChannelKind::AudioClip;
    p.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
    let mut lib = SampleLibrary::new(None);
    let alone = {
        let mut q = p.clone();
        q.arrangements[0].clips.truncate(1);
        Engine::new(&q, &mut lib, 48000, PlayMode::Song).render_all(480)
    };
    let level = alone[24000 * 2];
    assert!(level > 0.1);
    let at = |t: u64| crate::clock::Clock::frame_of_tick(48000, 96, 130.0, t) as usize;
    // Off (a file without event 44): the clips add up where they overlap, no fades.
    let plain = Engine::new(&p, &mut lib, 48000, PlayMode::Song).render_all(480);
    assert!((plain[2 * at(288)] - 2.0 * level).abs() < 1e-4);
    // On: the records hold no fades (the app writes them), the engine plays the crossfade the overlap makes; the two
    // gains add up to 1 at any tension of the later clip's fade-in.
    p.auto_crossfades = Some(true);
    for t in [0.0f32, 2.289, -4.736] {
        p.arrangements[0].clips[1].set_fade_in_tension(t);
        let xf = Engine::new(&p, &mut lib, 48000, PlayMode::Song).render_all(480);
        for tick in [194, 220, 240, 288, 330, 380] {
            let f = at(tick);
            assert!(
                (xf[2 * f] - level).abs() < 2e-4,
                "t {t} tick {tick}: {} vs {level}",
                xf[2 * f]
            );
        }
        // Before the overlap the first clip is at full level. The first clip muted (it still makes the crossfade):
        // the second clip's fade-in alone, at the law's middle in the overlap's middle.
        assert!((xf[2 * at(100)] - level).abs() < 1e-5);
        let mut q = p.clone();
        q.arrangements[0].clips[0].muted = true;
        let second = Engine::new(&q, &mut lib, 48000, PlayMode::Song).render_all(480);
        let mid = level * model::fade_curve(0.5, f64::from(t)) as f32;
        assert!(
            (second[2 * at(288)] - mid).abs() < 2e-4,
            "t {t}: {} vs {mid}",
            second[2 * at(288)]
        );
    }
    // An edge set by hand plays as stored, and the switch leaves it: the first clip's fade-out at 50 ms.
    p.arrangements[0].clips[0].set_fade_out(Some((50.0, 0.0)));
    p.arrangements[0].clips[1].set_fade_in_tension(0.0);
    let fx = model::crossfade::playing(&p, &p.arrangements[0].clips, 130.0);
    assert_eq!(fx[0].1, Some((50.0, 0.0)));
    assert_eq!(
        fx[1].0.map(|f| f.0),
        Some(model::crossfade::ms(192, 130.0, 96))
    );
    let _ = std::fs::remove_file(&wav);
}

/// A hosted sampler that takes voice gains as `Instrument::voice_gain` asks (Lemon Sampler's way): every voice
/// plays 0.5 on both sides (a DC sample) at its own gain, the first it is given at once and each later one reached
/// over `VOICE_GAIN_FRAMES` frames; a voice's choke ends that voice alone, a key's choke all of them.
#[derive(Default)]
struct VoicedSampler {
    /// Takes no voice gains (chokes still reach one voice): the engine shapes the whole output.
    no_gains: bool,
    /// Ends its clip voices at their end itself (`Instrument::voice_ends`; this one does not, it only says so).
    ends: bool,
    /// The ends its voices were given, the voices choked and the frame each choke came on, the frames played.
    stops: Vec<f32>,
    chokes: Vec<(u32, u64)>,
    frames: u64,
    queue: Vec<(u32, VoicedEvent)>,
    /// (name, gain, glide step, glide target, frames left of the glide, a gain was given)
    voices: Vec<(Option<u32>, f32, f32, f32, u32, bool)>,
    /// Voices started, by name.
    started: Vec<Option<u32>>,
}

#[derive(Clone, Copy)]
enum VoicedEvent {
    Start(Option<u32>),
    Gain(u32, f32),
    End(u32),
    EndAll,
}

impl crate::Instrument for VoicedSampler {
    fn note_on(&mut self, o: u32, _k: u8, _v: f32) {
        self.queue.push((o, VoicedEvent::Start(None)));
    }
    fn note_off(&mut self, _o: u32, _k: u8) {}
    fn voice_start(
        &mut self,
        o: u32,
        _k: u8,
        _v: f32,
        _start: f32,
        end: f32,
        _l: crate::NoteLevels,
        voice: u32,
    ) {
        self.queue.push((o, VoicedEvent::Start(Some(voice))));
        self.stops.push(end);
    }
    fn voice_gains(&self) -> bool {
        !self.no_gains
    }
    fn voice_ends(&self) -> bool {
        self.ends
    }
    fn voice_gain(&mut self, o: u32, voice: u32, gain: f32) {
        self.queue.push((o, VoicedEvent::Gain(voice, gain)));
    }
    fn voice_choke(&mut self, o: u32, _k: u8, voice: u32) {
        self.queue.push((o, VoicedEvent::End(voice)));
        self.chokes.push((voice, self.frames + u64::from(o)));
    }
    fn choke(&mut self, o: u32, _k: u8) {
        self.queue.push((o, VoicedEvent::EndAll));
    }
    fn process(&mut self, _rate: u32, l: &mut [f32], r: &mut [f32]) {
        let ramp = crate::instrument::VOICE_GAIN_FRAMES;
        self.queue.sort_by_key(|e| e.0);
        let mut queue = std::mem::take(&mut self.queue).into_iter().peekable();
        for f in 0..l.len() {
            while let Some((_, e)) = queue.next_if(|e| e.0 as usize <= f) {
                match e {
                    VoicedEvent::Start(id) => {
                        self.voices.push((id, 1.0, 0.0, 1.0, 0, false));
                        self.started.push(id);
                    }
                    VoicedEvent::Gain(id, g) => {
                        for v in self.voices.iter_mut().filter(|v| v.0 == Some(id)) {
                            if v.5 {
                                (v.2, v.3, v.4) = ((g - v.1) / ramp as f32, g, ramp);
                            } else {
                                (v.1, v.4, v.5) = (g, 0, true);
                            }
                        }
                    }
                    VoicedEvent::End(id) => self.voices.retain(|v| v.0 != Some(id)),
                    VoicedEvent::EndAll => self.voices.clear(),
                }
            }
            let mut sum = 0.0;
            for v in &mut self.voices {
                sum += 0.5 * v.1;
                if v.4 > 0 {
                    v.1 += v.2;
                    v.4 -= 1;
                    if v.4 == 0 {
                        v.1 = v.3;
                    }
                }
            }
            (l[f], r[f]) = (sum, sum);
        }
        self.frames += l.len() as u64;
    }
}

// spec: audio/audio-clips.md "What a clip plays", "The end of the song"
/// An instrument that ends a clip's voice at its trimmed end (Lemon Sampler's way) gets that end with the voice, as
/// a fraction of the sample, and no choke at the clip's end tick: the voice ends by itself. One still sounding at
/// the song's end is choked on that tick. An instrument that does not is choked at the clip's end tick.
#[test]
fn a_clip_voice_that_ends_itself_is_choked_only_at_the_song_end() {
    use model::{Clip, ClipSource};
    let wav = std::env::temp_dir().join(format!("engine-clip-ends-{}.wav", std::process::id()));
    crate::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &vec![0.25; 2 * 96000],
    )
    .unwrap();
    let mut first = Clip::new(0, 192, 0, ClipSource::Channel(0));
    first.window = Some((250.0, 1000.0));
    let mut p = song(
        vec![],
        vec![first, Clip::new(384, 192, 0, ClipSource::Channel(0))],
    );
    p.channels[0].kind = ChannelKind::AudioClip;
    p.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
    let mut lib = SampleLibrary::new(None);
    let at = |t: u64| crate::clock::Clock::frame_of_tick(48000, 96, 130.0, t);
    for ends in [true, false] {
        let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
        let inst = Arc::new(std::sync::Mutex::new(VoicedSampler {
            ends,
            ..Default::default()
        }));
        e.set_instrument(0, inst.clone());
        e.render_all(480);
        drop(e);
        let s = inst.lock().unwrap();
        assert_eq!(s.stops, vec![0.5, 0.0], "the first clip ends 1 s into 2");
        let (a, b) = (s.started[0].unwrap(), s.started[1].unwrap());
        let first_end = if ends { at(576) } else { at(192) };
        let mut chokes = s.chokes.clone();
        chokes.sort_unstable();
        assert_eq!(chokes, vec![(a, first_end), (b, at(576))], "ends {ends}");
    }
    let _ = std::fs::remove_file(&wav);
}

// spec: audio/audio-clips.md "Automatic crossfades", "Fades and clip gain"
/// Two clips of one sample overlap on a hosted sampler: one channel, one key. Each voice gets its own fades, so the
/// crossfade adds up to 1 as on the engine's own voices, and the first clip's end leaves the second playing to its
/// own end.
#[test]
fn automatic_crossfades_on_a_hosted_sampler_play_at_unity() {
    use model::{Clip, ClipSource};
    let wav = std::env::temp_dir().join(format!(
        "engine-hosted-crossfades-{}.wav",
        std::process::id()
    ));
    crate::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &vec![0.25; 2 * 96000],
    )
    .unwrap();
    let mut p = song(
        vec![],
        vec![
            Clip::new(0, 384, 0, ClipSource::Channel(0)),
            Clip::new(192, 384, 0, ClipSource::Channel(0)),
        ],
    );
    p.channels[0].kind = ChannelKind::AudioClip;
    p.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
    p.auto_crossfades = Some(true);
    let mut lib = SampleLibrary::new(None);
    let run = |p: &Project, lib: &mut SampleLibrary| {
        let mut e = Engine::new(p, lib, 48000, PlayMode::Song);
        let inst = Arc::new(std::sync::Mutex::new(VoicedSampler::default()));
        e.set_instrument(0, inst.clone());
        let out = e.render_all(480);
        let started = inst.lock().unwrap().started.clone();
        (out, started)
    };
    let alone = {
        let mut q = p.clone();
        q.arrangements[0].clips.truncate(1);
        run(&q, &mut lib).0
    };
    let level = alone[24000 * 2];
    assert!(level > 0.1);
    let at = |t: u64| crate::clock::Clock::frame_of_tick(48000, 96, 130.0, t) as usize;
    for t in [0.0f32, 2.289, -4.736] {
        p.arrangements[0].clips[1].set_fade_in_tension(t);
        let (xf, started) = run(&p, &mut lib);
        assert_eq!(started.len(), 2);
        assert!(
            started[0].is_some() && started[1].is_some() && started[0] != started[1],
            "each clip's voice has its own name: {started:?}"
        );
        // Flat from the first clip's start to the second's end: no dip in the overlap, no gap after the first ends.
        let worst = (0..at(576))
            .map(|f| (xf[2 * f] - level).abs())
            .fold(0.0f32, f32::max);
        assert!(worst < 2e-4, "t {t}: off by {worst} (level {level})");
        assert!(
            xf[2 * (at(576) + 10)].abs() < 1e-6,
            "silent after the second clip"
        );
        // The second clip alone (the first muted, it still makes the crossfade): its fade-in.
        let mut q = p.clone();
        q.arrangements[0].clips[0].muted = true;
        let second = run(&q, &mut lib).0;
        let mid = level * model::fade_curve(0.5, f64::from(t)) as f32;
        assert!(
            (second[2 * at(288)] - mid).abs() < 2e-4,
            "t {t}: {} vs {mid}",
            second[2 * at(288)]
        );
        assert!(
            second[2 * at(100)].abs() < 1e-6,
            "nothing before the second clip"
        );
    }
    let _ = std::fs::remove_file(&wav);
}

// spec: audio/audio-clips.md "Level"
/// On a hosted sampler that takes voice gains, an audio clip channel's own level reaches its playlist clips' voices
/// alone: a clip plays at unity through the channel at its default volume, centred, and a pattern note of the same
/// channel at a sampler note's level (measured on FL 12.5.1: "It's TV Time!", whose kick and snare are pattern
/// notes on audio clip channels).
#[test]
fn a_pattern_note_on_an_audio_clip_channel_plays_without_the_clips_level() {
    use model::{Clip, ClipSource};
    let wav = std::env::temp_dir().join(format!(
        "engine-pattern-note-level-{}.wav",
        std::process::id()
    ));
    crate::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &vec![0.25; 2 * 96000],
    )
    .unwrap();
    let mut p = song(
        vec![Note {
            length: 96,
            ..Note::step(0, 0)
        }],
        vec![
            Clip::new(0, 96, 0, ClipSource::Channel(0)),
            Clip::new(384, 192, 0, ClipSource::Pattern(1)),
        ],
    );
    p.channels[0].kind = ChannelKind::AudioClip;
    p.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
    let mut e = Engine::new(&p, &mut SampleLibrary::new(None), 48000, PlayMode::Song);
    e.set_instrument(0, Arc::new(std::sync::Mutex::new(VoicedSampler::default())));
    let out = e.render_all(480);
    let at = |t: u64| crate::clock::Clock::frame_of_tick(48000, 96, 130.0, t) as usize;
    // A voice plays 0.5 at its gain; the channel's default volume, centred, is curve(0.78125) * cos(pi / 4).
    let channel = laws::channel_gain(10000.0 / 12800.0) * std::f64::consts::FRAC_1_SQRT_2;
    assert!(
        (out[2 * at(48)] - 0.5).abs() < 1e-4,
        "the clip at unity: {}",
        out[2 * at(48)]
    );
    let note = (0.5 * channel) as f32;
    assert!(
        (out[2 * at(432)] - note).abs() < 1e-4,
        "the pattern note: {} vs {note}",
        out[2 * at(432)]
    );
    let _ = std::fs::remove_file(&wav);
}

// spec: audio/audio-clips.md "Fades and clip gain"
/// An instrument without voice gains gets the clips' shapes on its whole output. Where the first of two overlapping
/// clips ends, the second plays on at its own gain (the first's end no longer silences the channel for its choke's
/// tail), and once both have ended the channel is silent. In the overlap the two share one gain (not tested: it
/// dips, a known limit of such instruments).
#[test]
fn an_instrument_without_voice_gains_plays_the_second_clip_on() {
    use model::{Clip, ClipSource};
    let wav = std::env::temp_dir().join(format!(
        "engine-unvoiced-crossfades-{}.wav",
        std::process::id()
    ));
    crate::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &vec![0.25; 2 * 96000],
    )
    .unwrap();
    let mut p = song(
        vec![],
        vec![
            Clip::new(0, 384, 0, ClipSource::Channel(0)),
            Clip::new(192, 384, 0, ClipSource::Channel(0)),
        ],
    );
    p.channels[0].kind = ChannelKind::AudioClip;
    p.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
    p.auto_crossfades = Some(true);
    let mut lib = SampleLibrary::new(None);
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    e.set_instrument(
        0,
        Arc::new(std::sync::Mutex::new(VoicedSampler {
            no_gains: true,
            ..Default::default()
        })),
    );
    let out = e.render_all(480);
    let at = |t: u64| crate::clock::Clock::frame_of_tick(48000, 96, 130.0, t) as usize;
    // A voice plays 0.5; before the overlap and after the first clip's end one voice plays at gain 1.
    assert!(
        (out[2 * at(100)] - 0.5).abs() < 1e-4,
        "before the overlap: {}",
        out[2 * at(100)]
    );
    for tick in [390, 420, 480, 560] {
        assert!(
            (out[2 * at(tick)] - 0.5).abs() < 1e-4,
            "tick {tick}, after the first clip: {}",
            out[2 * at(tick)]
        );
    }
    assert!(
        out[2 * (at(576) + 10)].abs() < 1e-6,
        "silent after the second clip"
    );
    let _ = std::fs::remove_file(&wav);
}

// spec: audio/audio-clips.md "Stretching by resampling (mode 0)"
#[test]
fn resample_stretch_multiplier_slows_the_clip() {
    use model::{Clip, ClipSource};
    let wav = std::env::temp_dir().join(format!("engine-stretch-{}.wav", std::process::id()));
    let ramp: Vec<f32> = (0..48000).flat_map(|i| [i as f32 / 48000.0; 2]).collect();
    crate::wav::write_f32_stereo(&mut std::fs::File::create(&wav).unwrap(), 48000, &ramp).unwrap();
    let mut p = song(vec![], vec![Clip::new(0, 384, 0, ClipSource::Channel(0))]);
    p.channels[0].kind = ChannelKind::AudioClip;
    p.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
    let mut lib = SampleLibrary::new(None);
    let plain = Engine::new(&p, &mut lib, 48000, PlayMode::Song).render_all(480);
    p.channels[0].sound.set_stretch_multiplier(2.0);
    assert_eq!(
        p.channels[0].sound.stretch,
        [0, 0, 10000, 0],
        "stored as log2(2) * 10000"
    );
    let slow = Engine::new(&p, &mut lib, 48000, PlayMode::Song).render_all(480);
    // Twice as long: frame 2f of the stretched clip is frame f of the plain one.
    for f in [1000usize, 4000, 12000] {
        assert!(
            (slow[4 * f] - plain[2 * f]).abs() < 1e-3,
            "frame {}: {} vs {}",
            2 * f,
            slow[4 * f],
            plain[2 * f]
        );
    }
    let _ = std::fs::remove_file(&wav);
}

/// A 48 kHz wav of sine parts (Hz, seconds), removed on drop.
struct Sines(std::path::PathBuf);

impl Sines {
    fn new(name: &str, parts: &[(f64, f64)]) -> Sines {
        let path = std::env::temp_dir().join(format!("engine-{name}-{}.wav", std::process::id()));
        let mut frames = Vec::new();
        for &(hz, secs) in parts {
            for i in 0..(secs * 48000.0) as usize {
                let v = (2.0 * std::f64::consts::PI * hz * i as f64 / 48000.0).sin() as f32 * 0.5;
                frames.extend_from_slice(&[v, v]);
            }
        }
        crate::wav::write_f32_stereo(&mut std::fs::File::create(&path).unwrap(), 48000, &frames)
            .unwrap();
        Sines(path)
    }

    fn path(&self) -> Option<String> {
        Some(self.0.to_string_lossy().into_owned())
    }
}

impl Drop for Sines {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The left channel of interleaved `out` (`rate` Hz) between two times in seconds.
fn left(out: &[f32], rate: f64, from: f64, to: f64) -> Vec<f32> {
    let (a, b) = (
        (from * rate) as usize,
        ((to * rate) as usize).min(out.len() / 2),
    );
    (a..b).map(|i| out[2 * i]).collect()
}

/// Frequency from the rising zero crossings.
fn hz(x: &[f32], rate: f64) -> f64 {
    let ups: Vec<usize> = x
        .windows(2)
        .enumerate()
        .filter(|(_, w)| w[0] < 0.0 && w[1] >= 0.0)
        .map(|(i, _)| i)
        .collect();
    assert!(ups.len() > 2, "no tone");
    (ups.len() - 1) as f64 * rate / (ups[ups.len() - 1] - ups[0]) as f64
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

// spec: audio/time-stretch.md "How each method plays"
#[test]
fn stretch_methods_change_the_length_not_the_pitch() {
    use model::{Clip, ClipSource, stretch_mode};
    let wav = Sines::new("stretch-len", &[(440.0, 1.0)]);
    for mode in [
        stretch_mode::AUTO,
        stretch_mode::E3_GENERIC,
        stretch_mode::STRETCH,
    ] {
        let mut p = song(
            vec![],
            vec![Clip::new(0, 384 * 2, 0, ClipSource::Channel(0))],
        );
        p.channels[0].kind = ChannelKind::AudioClip;
        p.channels[0].sample_path = wav.path();
        // Twice as long.
        p.channels[0].sound.stretch = [0, 0, 10000, mode as u32];
        let mut lib = SampleLibrary::new(None);
        let out = Engine::new(&p, &mut lib, 48000, PlayMode::Song).render_all(480);
        let f = hz(&left(&out, 48000.0, 0.3, 1.7), 48000.0);
        assert!((f - 440.0).abs() < 2.0, "mode {mode}: {f} Hz");
        assert!(
            rms(&left(&out, 48000.0, 1.5, 1.9)) > 0.1,
            "mode {mode}: still playing after the source's length"
        );
        assert!(
            rms(&left(&out, 48000.0, 2.2, 2.6)) < 0.01,
            "mode {mode}: over after twice its length"
        );
    }
}

/// Knobs and switches moved while a note plays: the engine that takes them in place renders what a new engine takes
/// over with, and keeps them when playback starts again from the top.
#[test]
fn an_edit_in_place_sounds_as_a_new_engine() {
    let wav = Sines::new("live-edit", &[(440.0, 3.0)]);
    let mut p = project(vec![long_note(0, 384 * 4, 0)], vec![]);
    p.channels[0].sample_path = wav.path();
    p.mixer = (0..3).map(model::MixerTrack::new).collect();
    p.mixer[1].routes = vec![0, 2];
    p.mixer[1].send_levels = vec![(0, 0.8), (2, 0.8)];
    p.mixer[2].routes = vec![0];
    p.channels[0].mixer_track = 1;
    let levels = vec![
        LiveEdit::ChannelVolume(0, 0.3),
        LiveEdit::ChannelPan(0, -0.4),
        LiveEdit::ChannelPitch(0, 700),
        LiveEdit::MixerSeparation(0, 0.5),
        LiveEdit::MixerVolume(1, 0.5),
        LiveEdit::MixerPan(1, 0.25),
    ];
    let switches = vec![
        LiveEdit::MixerSlots(1, false),
        LiveEdit::SlotOn(1, 1, false),
        LiveEdit::SlotMix(1, 0, 0.4),
        LiveEdit::Send(1, 0, 0.6),
        LiveEdit::Send(1, 2, 0.3),
        LiveEdit::MixerEnabled(2, false),
    ];
    for edits in [
        levels,
        switches,
        vec![LiveEdit::ChannelEnabled(0, false)],
        vec![LiveEdit::ChannelTrack(0, 2)],
    ] {
        let mut edited = p.clone();
        for e in &edits {
            e.apply_to(&mut edited);
        }
        let mut sent = p.clone();
        assert_eq!(
            live_edits(&mut sent, &edited).as_deref(),
            Some(&edits[..]),
            "found by comparing the projects"
        );
        let mut lib = SampleLibrary::new(None);
        let (mut a, mut b) = (
            Engine::new(&p, &mut lib, 44100, PlayMode::Pattern(1)),
            Engine::new(&p, &mut lib, 44100, PlayMode::Pattern(1)),
        );
        let (mut x, mut y) = (Vec::new(), Vec::new());
        a.render_ticks(96, &mut x);
        b.render_ticks(96, &mut y);
        assert_eq!(x, y);
        for &e in &edits {
            a.apply_edit(e);
        }
        let mut c = Engine::new(&edited, &mut lib, 44100, PlayMode::Pattern(1));
        c.continue_from(&mut b);
        let (mut x, mut y) = (Vec::new(), Vec::new());
        a.render_ticks(192, &mut x);
        c.render_ticks(192, &mut y);
        assert_eq!(x.len(), y.len());
        // A live route edit crossfades from the old bus; a freshly built engine starts on the new one.
        // Once the fade ends, both renderings must agree. The transition itself is covered by
        // routing::fade_tests on serial and parallel renderers.
        let skip = if matches!(edits.as_slice(), [LiveEdit::ChannelTrack(..)]) {
            let frames = (44_100.0 * routing::ROUTE_FADE_SECONDS).round() as usize;
            (frames * 2).min(x.len())
        } else {
            0
        };
        let worst = x[skip..]
            .iter()
            .zip(&y[skip..])
            .map(|(m, n)| (m - n).abs())
            .fold(0.0f32, f32::max);
        assert!(
            worst < 1e-5,
            "{edits:?}: differ by {worst} after the transition"
        );
        assert!(
            rms(&x) > 0.001,
            "{edits:?}: something plays (the tick under way, at least)"
        );
        // Started again from the top (a seek, as a loop's wrap does), the edits hold.
        a.seek(0);
        c.seek(0);
        let (mut x, mut y) = (Vec::new(), Vec::new());
        a.render_ticks(192, &mut x);
        c.render_ticks(192, &mut y);
        let worst = x
            .iter()
            .zip(&y)
            .map(|(m, n)| (m - n).abs())
            .fold(0.0f32, f32::max);
        assert!(worst < 1e-5, "{edits:?}: after a seek, differ by {worst}");
    }
}

#[test]
fn equalizer_edits_are_applied_in_place_and_survive_seeks() {
    let mut p = project(vec![long_note(0, 384, 0)], vec![]);
    p.mixer = (0..3).map(model::MixerTrack::new).collect();
    let mut edited = p.clone();
    edited.mixer[1].eq[1] = [900, 30000, 25000];
    let mut sent = p.clone();
    let edits = live_edits(&mut sent, &edited).expect("EQ changes are live edits");
    assert_eq!(sent, edited);
    let mut lib = SampleLibrary::new(None);
    let mut playing = Engine::new(&p, &mut lib, 44100, PlayMode::Pattern(1));
    for edit in edits {
        playing.apply_edit(edit);
    }
    assert_eq!(playing.tracks[1].eq.settings(1), edited.mixer[1].eq[1]);
    playing.seek(0);
    assert_eq!(playing.tracks[1].eq.settings(1), edited.mixer[1].eq[1]);
}

#[test]
fn stereo_and_latency_controls_update_the_playing_mixer() {
    let mut p = project(vec![long_note(0, 384, 0)], vec![]);
    p.mixer = (0..3).map(model::MixerTrack::new).collect();
    let edits = vec![
        LiveEdit::MixerPolarity(1, true),
        LiveEdit::MixerSwap(1, true),
        LiveEdit::MixerLatency(1, 12.5, -3.0),
        LiveEdit::MixerDelayOutput(1, !p.mixer[1].delay_output),
    ];
    let mut edited = p.clone();
    for &edit in &edits {
        edit.apply_to(&mut edited);
    }
    let mut sent = p.clone();
    assert_eq!(live_edits(&mut sent, &edited), Some(edits.clone()));
    assert_eq!(sent, edited);

    let mut lib = SampleLibrary::new(None);
    let mut playing = Engine::new(&p, &mut lib, 44100, PlayMode::Pattern(1));
    let reference = Engine::new(&edited, &mut lib, 44100, PlayMode::Pattern(1));
    for edit in edits {
        playing.apply_edit(edit);
    }
    assert_eq!(playing.tracks[1].matrix, reference.tracks[1].matrix);
    assert_eq!(playing.tracks[1].latency, reference.tracks[1].latency);
    assert_eq!(
        playing.tracks[1].delay_output,
        reference.tracks[1].delay_output
    );
    assert!(playing.pdc.due);
}

/// Mixer levels and channel settings are edits in place; other changes require a new engine.
#[test]
fn only_levels_are_edits_in_place() {
    let mut p = project(vec![long_note(0, 384, 0)], vec![]);
    p.mixer = (0..3).map(model::MixerTrack::new).collect();
    let mut sent = p.clone();
    let mut new = p.clone();
    new.channels[0].volume = 0.25;
    new.mixer[1].pan = Some(0.5);
    assert_eq!(
        live_edits(&mut sent, &new),
        Some(vec![
            LiveEdit::ChannelVolume(0, 0.25),
            LiveEdit::MixerPan(1, 0.5)
        ])
    );
    assert!(sent == new, "taken into what was sent");
    assert_eq!(live_edits(&mut sent, &new), None, "nothing changed");
    new.channels[0].volume = 0.5;
    new.channels[0].name = Some("x".into());
    assert_eq!(live_edits(&mut sent, &new), None, "a name too");
    let mut sent = p.clone();
    let mut new = p.clone();
    new.channels[0].volume = 0.5;
    new.patterns[0].notes.clear();
    assert_eq!(live_edits(&mut sent, &new), None, "notes too");
}

// spec: audio/time-stretch.md "How each method plays" (realtime methods: the key moves the pitch, not the length)
#[test]
fn realtime_stretch_keeps_the_length_when_the_key_moves() {
    use model::stretch_mode;
    let wav = Sines::new("stretch-key", &[(440.0, 1.0)]);
    // An octave up by the key, then by the channel pitch: both play 880 Hz for the whole second.
    for (key, cents) in [(72u16, 0i32), (60, 1200)] {
        let mut p = project(
            vec![Note {
                key,
                ..long_note(0, 384, 0)
            }],
            vec![],
        );
        p.channels[0].sample_path = wav.path();
        p.channels[0].pitch_cents = cents;
        p.channels[0].sound.stretch = [0, 0, 0, stretch_mode::STRETCH as u32];
        let out = render(&p);
        let f = hz(&left(&out, 44100.0, 0.1, 0.9), 44100.0);
        assert!((f - 880.0).abs() < 4.0, "key {key} pitch {cents}: {f} Hz");
        assert!(
            rms(&left(&out, 44100.0, 0.7, 0.9)) > 0.1,
            "key {key} pitch {cents}: one second long"
        );
        assert!(
            rms(&left(&out, 44100.0, 1.2, 1.4)) < 0.01,
            "key {key} pitch {cents}: and no longer"
        );
    }
    // Plain playback for comparison: the key resamples, half as long.
    let mut p = project(
        vec![Note {
            key: 72,
            ..long_note(0, 384, 0)
        }],
        vec![],
    );
    p.channels[0].sample_path = wav.path();
    let out = render(&p);
    assert!(
        rms(&left(&out, 44100.0, 0.6, 0.8)) < 0.01,
        "resampled: over after half a second"
    );
}

// spec: audio/time-stretch.md "Trims"
#[test]
fn trims_of_a_stretched_clip_are_source_time() {
    use model::{Clip, ClipSource, stretch_mode};
    let wav = Sines::new("stretch-trim", &[(440.0, 0.5), (880.0, 0.5)]);
    let mut clip = Clip::new(0, 384, 0, ClipSource::Channel(0));
    // Starts half a second into the source: its 880 Hz half, stretched to a second.
    clip.window = Some((500.0, 1000.0));
    let mut p = song(vec![], vec![clip]);
    p.channels[0].kind = ChannelKind::AudioClip;
    p.channels[0].sample_path = wav.path();
    p.channels[0].sound.stretch = [0, 0, 10000, stretch_mode::AUTO as u32];
    let mut lib = SampleLibrary::new(None);
    let out = Engine::new(&p, &mut lib, 48000, PlayMode::Song).render_all(480);
    let f = hz(&left(&out, 48000.0, 0.1, 0.8), 48000.0);
    assert!((f - 880.0).abs() < 4.0, "{f} Hz");
}

// spec: audio/timing.md "Tempo that changes"
#[test]
fn tempo_automation_resizes_the_ticks() {
    use model::{AutoPoint, Automation, ChannelKind, Clip, ClipSource, target};
    let mut p = song(
        vec![long_note(0, 384 * 4, 0)],
        vec![Clip::new(0, 384 * 4, 0, ClipSource::Pattern(1))],
    );
    let mut auto_ch = channel();
    auto_ch.index = 1;
    auto_ch.kind = ChannelKind::Automation;
    // A new clip's range, 0..1 (stored pan 0, volume 12800).
    (auto_ch.pan, auto_ch.volume) = (-1.0, 1.0);
    p.channels.push(auto_ch);
    // A flat tempo clip at 0.25: (10000 + Round(0.25 * 512000)) / 1000 = 138 BPM.
    p.automations.push(Automation {
        channel: 1,
        targets: vec![target::TEMPO],
        points: vec![AutoPoint::new(0.0, 0.25), AutoPoint::new(16.0, 0.25)],

        lfo: Default::default(),
    });
    p.arrangements[0]
        .clips
        .push(Clip::new(0, 384 * 4, 1, ClipSource::Channel(1)));
    let mut lib = SampleLibrary::new(None);
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    let mut out = vec![0.0f32; 480 * 2];
    while e.tick < 384 * 4 {
        e.process(&mut out);
    }
    // The first tick is sized at 130 BPM, every later one at 138.
    let mut c = crate::clock::Clock::new(48000, 96, 130.0);
    c.advance();
    c.set_tempo(48000, 96, 138.0);
    // (Processing runs in blocks, so the engine may be a tick or two past the four bars.)
    for _ in 1..e.tick {
        c.advance();
    }
    assert_eq!(
        e.clock.next_start(),
        c.next_start(),
        "{} ticks, all but the first at 138 BPM",
        e.tick
    );
    assert_eq!(e.tempo, 138.0);
}

// spec: ui/playlist.md §8 (automation clips drive their target), flp/events/automation.md (value scaling)
#[test]
fn automation_clips_drive_channel_and_mixer() {
    use model::{AutoPoint, Automation, ChannelKind, Clip, ClipSource, target};
    let mut p = song(
        vec![long_note(0, 384 * 4, 0)],
        vec![Clip::new(0, 384 * 4, 0, ClipSource::Pattern(1))],
    );
    let mut auto_ch = channel();
    auto_ch.index = 1;
    auto_ch.kind = ChannelKind::Automation;
    // A new clip's range, 0..1 (stored pan 0, volume 12800).
    (auto_ch.pan, auto_ch.volume) = (-1.0, 1.0);
    p.channels.push(auto_ch);
    p.mixer = (0..2).map(model::MixerTrack::new).collect();
    // Channel volume falls from 1.0 to 0.0 over 8 beats, starting at bar 2.
    let a = Automation {
        channel: 1,
        targets: vec![target::channel(0, 0)],
        points: vec![AutoPoint::new(0.0, 1.0), AutoPoint::new(8.0, 0.0)],

        lfo: Default::default(),
    };
    p.automations.push(a);
    p.arrangements[0]
        .clips
        .push(Clip::new(384, 768, 1, ClipSource::Channel(1)));
    let mut lib = SampleLibrary::new(None);
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    assert_eq!(e.autos.len(), 1);
    let mut out = vec![0.0f32; 480 * 2];
    let at = |e: &mut Engine, tick: f64| {
        let frame = laws::tick_to_frame(tick, 96, 130.0, 48000);
        while e.frame < frame {
            e.process(&mut out.clone());
        }
        e.channels[0].vol_v
    };
    assert!(
        (at(&mut e, 100.0) - 0.78125).abs() < 1e-9,
        "before the clip: the channel's own volume"
    );
    let mid = at(&mut e, 384.0 + 384.0);
    assert!((mid - 0.5).abs() < 0.02, "half way: {mid}");
    let end = at(&mut e, 384.0 + 760.0);
    assert!(end < 0.03, "near the end: {end}");
    let after = at(&mut e, 384.0 * 3.5);
    assert!(
        after < 0.03,
        "after the clip it keeps the last value: {after}"
    );
    // A mixer pan clip moves the track's matrix.
    p.automations[0].targets = vec![target::mixer(1, target::MIXER_PAN)];
    p.automations[0].points = vec![AutoPoint::new(0.0, 0.0), AutoPoint::new(8.0, 0.0)];
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    e.seek(laws::tick_to_frame(400.0, 96, 130.0, 48000));
    e.process(&mut out);
    let m = e.tracks[1].matrix;
    assert!(
        m[1][0].abs() < 1e-6 && m[1][1].abs() < 1e-6,
        "full left: no right output {m:?}"
    );
    let _ = &mut out;
}

/// Adds an automation clip channel (the next rack row) driving `target` along `points`, and its clip at `start` for
/// `len` ticks on playlist track 2.
fn add_auto(p: &mut Project, target: u32, points: Vec<model::AutoPoint>, start: u32, len: u32) {
    use model::{Automation, Clip, ClipSource};
    let index = p.channels.len() as u16;
    let mut c = channel();
    (c.index, c.kind) = (index, ChannelKind::Automation);
    // A new clip's range, 0..1 (stored pan 0, volume 12800).
    (c.pan, c.volume) = (-1.0, 1.0);
    p.channels.push(c);
    p.automations.push(Automation {
        channel: index,
        targets: vec![target],
        points,

        lfo: Default::default(),
    });
    p.arrangements[0]
        .clips
        .push(Clip::new(start, len, 1, ClipSource::Channel(index)));
}

/// A flat curve at `v`.
fn flat(v: f64) -> Vec<model::AutoPoint> {
    vec![
        model::AutoPoint::new(0.0, v),
        model::AutoPoint::new(64.0, v),
    ]
}

/// Plays `p` (channel 0 a probe instrument) from tick `from` for `ticks` ticks; the note ons' and offs' ticks.
fn probe_ticks(p: &Project, mode: PlayMode, from: u64, ticks: f64) -> (Vec<f64>, Vec<f64>) {
    let mut e = Engine::new(p, &mut SampleLibrary::default(), 48000, mode);
    let probe = Arc::new(std::sync::Mutex::new(Probe {
        log: vec![],
        held: vec![],
        at: 0,
    }));
    e.set_instrument(0, probe.clone());
    e.seek_tick(from);
    let start = e.frame;
    let mut out = vec![0.0f32; 256 * 2];
    while e.tick_position() < from as f64 + ticks {
        e.process(&mut out);
    }
    // Back from frames to ticks (the tempo does not change).
    let tick = |f: u64| ((f + start) as f64 * 130.0 * 96.0 / (60.0 * 48000.0)).round();
    let log = probe.lock().unwrap().log.clone();
    (
        log.iter().filter(|l| l.1).map(|l| tick(l.0)).collect(),
        log.iter().filter(|l| !l.1).map(|l| tick(l.0)).collect(),
    )
}

/// The main swing as a target (spec: flp/events/automation.md "Targets": `v × 128`). A change while the song plays
/// places the notes not started yet again (Haze's design, `Engine::set_swing`): before the clip the stored
/// swing, from it on the clip's, after it the clip's last value, and a new position past it starts with that value
/// (audio/automation.md "A new position"). A note the change moves to before now starts now. A control point
/// (event 11's unit) does the same.
#[test]
fn main_swing_automation_places_the_notes_not_started_yet() {
    use model::{target, Clip, ClipSource, ControlPoint};
    // Off-beat sixteenths of a bar played twice; swing 32 moves them 3 ticks, 64 six, 128 twelve.
    let notes: Vec<Note> = [24, 72, 120, 168]
        .into_iter()
        .map(|t| Note::step(0, t))
        .collect();
    let mut p = song(
        notes.clone(),
        vec![
            Clip::new(0, 384, 0, ClipSource::Pattern(1)),
            Clip::new(384, 384, 0, ClipSource::Pattern(1)),
        ],
    );
    p.channels[0].kind = ChannelKind::Plugin;
    p.swing = Some(32);
    add_auto(&mut p, target::MAIN_SWING, flat(1.0), 96, 192);
    let (ons, _) = probe_ticks(&p, PlayMode::Song, 0, 760.0);
    assert_eq!(ons, [27.0, 75.0, 132.0, 180.0, 420.0, 468.0, 516.0, 564.0]);
    let (ons, _) = probe_ticks(&p, PlayMode::Song, 300, 400.0);
    assert_eq!(
        ons,
        [420.0, 468.0, 516.0, 564.0],
        "a new position past the clip"
    );
    // 0.25 → 32: the swing the project has, nothing moves.
    p.automations[0].points = flat(0.25);
    assert_eq!(
        probe_ticks(&p, PlayMode::Song, 0, 380.0).0,
        [27.0, 75.0, 123.0, 171.0]
    );
    // Down to 0 at tick 30, with the first note due at 36 at full swing: it starts at once.
    p.swing = Some(128);
    p.automations[0].points = flat(0.0);
    p.arrangements[0].clips[2].position = 30;
    assert_eq!(
        probe_ticks(&p, PlayMode::Song, 0, 380.0).0,
        [30.0, 72.0, 120.0, 168.0]
    );

    // A control point at tick 48: 64 for the notes from there.
    let mut p = project(notes, vec![ControlPoint::new(48, 0x4000, 1, 64)]);
    p.channels[0].kind = ChannelKind::Plugin;
    p.swing = Some(32);
    assert_eq!(
        probe_ticks(&p, PlayMode::Pattern(1), 0, 380.0).0,
        [27.0, 78.0, 126.0, 174.0]
    );
}

/// A channel's mixer track as a target (the rack's mixer box; spec: flp/events/automation.md "Targets": `v × 500` to
/// the nearest track, at most the last insert): the channel's voices go to that track from the tick the value
/// arrives, those already sounding included; after the clip the track stays, and a new position past the clip
/// starts there. A control point holds the track number.
#[test]
fn mixer_track_automation_routes_the_channel() {
    use model::{target, Clip, ClipSource, ControlPoint, MixerTrack};
    let mut p = song(
        vec![long_note(0, 384 * 2, 0)],
        vec![Clip::new(0, 384 * 2, 0, ClipSource::Pattern(1))],
    );
    // Master, 16 inserts and the last track; what goes to Insert 2 is not heard (its switch is off).
    p.mixer = (0..18).map(MixerTrack::new).collect();
    p.mixer[2].enabled = false;
    add_auto(
        &mut p,
        target::channel(0, target::CHANNEL_MIXER_TRACK),
        flat(0.004),
        96,
        96,
    );
    let mut e = Engine::new(&p, &mut SampleLibrary::new(None), 48000, PlayMode::Song);
    let mut out = Vec::new();
    e.render_ticks(90, &mut out);
    assert_eq!(e.channels[0].insert, 0);
    assert!(rms(&out[out.len() - 2000..]) > 0.01, "heard on the master");
    out.clear();
    e.render_ticks(200, &mut out);
    assert_eq!(
        e.channels[0].insert, 2,
        "Insert 2 (0.004), and after the clip too"
    );
    assert!(
        rms(&out[out.len() / 2..]) < 1e-5,
        "the sounding note went there"
    );
    // A new position past the clip: Insert 2 at once; before it, the channel's own track.
    e.seek_tick(500);
    assert_eq!(e.channels[0].insert, 2);
    e.seek_tick(50);
    assert_eq!(e.channels[0].insert, 0);
    // The measured values: 0.0051 → 3; 0.05 and 1 → 16, the last insert.
    for (v, track) in [(0.0051, 3), (0.05, 16), (1.0, 16), (0.0, 0)] {
        p.automations[0].points = flat(v);
        let mut e = Engine::new(&p, &mut SampleLibrary::new(None), 48000, PlayMode::Song);
        e.seek_tick(400);
        assert_eq!(e.channels[0].insert, track, "{v}");
    }
    // A control point: Insert 5 from tick 96.
    let mut p = project(
        vec![long_note(0, 384, 0)],
        vec![ControlPoint::new(96, 0, target::CHANNEL_MIXER_TRACK, 5)],
    );
    p.mixer = (0..18).map(MixerTrack::new).collect();
    let mut e = Engine::new(
        &p,
        &mut SampleLibrary::new(None),
        48000,
        PlayMode::Pattern(1),
    );
    e.render_ticks(96, &mut Vec::new());
    assert_eq!(e.channels[0].insert, 0);
    e.render_ticks(1, &mut Vec::new());
    assert_eq!(e.channels[0].insert, 5);
}

/// A channel's switch as a target (the rack's LED; spec: flp/events/automation.md "Targets": on from 0.5;
/// audio/voice-levels.md, the switch): off, its sounding notes end on that tick and the notes that start while it is
/// off do not play; on again, its later notes play. By clip and by control point alike.
#[test]
fn channel_switch_automation_mutes_and_unmutes_the_channel() {
    use model::{target, Clip, ClipSource, ControlPoint};
    let notes = vec![
        Note {
            key: 60,
            ..long_note(0, 192, 0)
        },
        Note {
            key: 62,
            ..long_note(96, 48, 0)
        },
        Note {
            key: 64,
            ..long_note(288, 48, 0)
        },
    ];
    let mut p = song(
        notes.clone(),
        vec![Clip::new(0, 384, 0, ClipSource::Pattern(1))],
    );
    p.channels[0].kind = ChannelKind::Plugin;
    let on = target::channel(0, target::CHANNEL_ON);
    add_auto(&mut p, on, flat(0.4999), 48, 96);
    add_auto(&mut p, on, flat(0.5), 240, 24);
    let (ons, offs) = probe_ticks(&p, PlayMode::Song, 0, 380.0);
    assert_eq!(
        (ons.clone(), offs.clone()),
        (vec![0.0, 288.0], vec![48.0, 336.0]),
        "off at 48 (its note ends there), on at 240"
    );
    // Pattern control points: 0 at tick 48, 1 at tick 240.
    let mut q = project(
        notes,
        vec![
            ControlPoint::new(48, 0, target::CHANNEL_ON, 0),
            ControlPoint::new(240, 0, target::CHANNEL_ON, 1),
        ],
    );
    q.channels[0].kind = ChannelKind::Plugin;
    assert_eq!(probe_ticks(&q, PlayMode::Pattern(1), 0, 380.0), (ons, offs));
    // A sampler channel goes silent at once and stays so while off.
    let mut p = song(
        vec![long_note(0, 384, 0)],
        vec![Clip::new(0, 384, 0, ClipSource::Pattern(1))],
    );
    add_auto(&mut p, on, flat(0.0), 96, 96);
    let mut e = Engine::new(&p, &mut SampleLibrary::new(None), 48000, PlayMode::Song);
    let mut out = Vec::new();
    e.render_ticks(90, &mut out);
    assert!(rms(&out[out.len() - 2000..]) > 0.01);
    out.clear();
    e.render_ticks(100, &mut out);
    assert!(!e.channels[0].enabled);
    assert!(rms(&out[out.len() / 2..]) < 1e-6, "off");
}

// spec: flp/events/automation.md "Event 227" (one link per target); audio/automation.md "The link", "When a clip acts"
#[test]
fn an_automation_clip_drives_every_target_it_is_linked_to() {
    use model::{AutoPoint, Automation, ChannelKind, Clip, ClipSource, target};
    let mut p = song(
        vec![long_note(0, 384 * 4, 0)],
        vec![Clip::new(0, 384 * 4, 0, ClipSource::Pattern(1))],
    );
    for i in [1u16, 2] {
        let mut c = channel();
        c.index = i;
        c.kind = ChannelKind::Automation;
        // A new clip's range, 0..1 (stored pan 0, volume 12800).
        (c.pan, c.volume) = (-1.0, 1.0);
        p.channels.push(c);
    }
    p.mixer = (0..3).map(model::MixerTrack::new).collect();
    let flat = |v| vec![AutoPoint::new(0.0, v), AutoPoint::new(8.0, v)];
    // One clip on the channel volume and two mixer volumes, an unknown target (`0x6FFF_FFFF`, outside all
    // channel/mixer/slot ranges) among them.
    let targets = vec![
        target::channel(0, 0),
        target::mixer(1, target::MIXER_VOLUME),
        0x6FFF_FFFF,
        target::mixer(2, target::MIXER_VOLUME),
    ];
    p.automations.push(Automation {
        channel: 1,
        targets,
        points: flat(0.25),

        lfo: Default::default(),
    });
    // A later clip on mixer track 2 only: it decides that target while the first keeps the others.
    p.automations.push(Automation {
        channel: 2,
        targets: vec![target::mixer(2, target::MIXER_VOLUME)],
        points: flat(0.5),

        lfo: Default::default(),
    });
    p.arrangements[0]
        .clips
        .push(Clip::new(0, 768, 1, ClipSource::Channel(1)));
    p.arrangements[0]
        .clips
        .push(Clip::new(96, 768, 2, ClipSource::Channel(2)));
    let mut lib = SampleLibrary::new(None);
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    assert_eq!(e.report.automation_clips_ignored, 0);
    e.next_tick();
    // Round(16000 v) for the mixer, Round(12800 v) through the level curve for the channel.
    assert_eq!((e.tracks[1].vol, e.tracks[2].vol), (4000, 4000));
    assert!(
        (e.channels[0].vol_v - f64::from(dsp::level::knob(3200, dsp::level::R12800))).abs() < 1e-9
    );
    while e.tick <= 100 {
        e.next_tick();
    }
    assert_eq!((e.tracks[1].vol, e.tracks[2].vol), (4000, 8000));
    // A clip whose targets are all unknown is ignored.
    p.automations[1].targets = vec![0x6FFF_FFFF];
    let e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    assert_eq!((e.autos.len(), e.report.automation_clips_ignored), (1, 1));
}

/// Passes the sound through and counts how often it was emptied.
struct Emptied(Arc<std::sync::atomic::AtomicUsize>);

impl crate::instrument::HostedEffect for Emptied {
    fn process_fx(&mut self, _rate: u32, _left: &mut [f32], _right: &mut [f32]) {}

    fn reset_fx(&mut self) {
        self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

// spec: audio/mixer.md "Changes while the song plays", "An effect slot", "Equaliser"; flp/events/automation.md "Targets"
#[test]
fn automation_drives_mixer_slots_equaliser_sends_and_separation() {
    use model::{AutoPoint, Automation, ChannelKind, Clip, ClipSource, target};
    let mut p = song(
        vec![long_note(0, 384 * 4, 0)],
        vec![Clip::new(0, 384 * 4, 0, ClipSource::Pattern(1))],
    );
    p.channels[0].mixer_track = 1;
    p.mixer = (0..3).map(model::MixerTrack::new).collect();
    // A send at level 0 (sidechain only) passes nothing until automation raises it.
    p.mixer[1].routes = vec![0, 2];
    p.mixer[1].send_levels = vec![(2, 0.0)];
    let clips = [
        (target::slot(1, 0, target::SLOT_MIX), 0.5),
        (target::slot(1, 1, target::SLOT_ON), 0.5),
        (target::mixer(1, target::EQ_GAIN + 1), 0.75),
        (target::mixer(1, target::EQ_FREQ + 2), 0.5),
        (target::send(1, 2), 0.8),
        (target::mixer(1, target::MIXER_SEPARATION), 1.0),
    ];
    for (i, &(t, v)) in clips.iter().enumerate() {
        let index = i as u16 + 1;
        let mut c = channel();
        c.index = index;
        c.kind = ChannelKind::Automation;
        // A new clip's range, 0..1 (stored pan 0, volume 12800).
        (c.pan, c.volume) = (-1.0, 1.0);
        p.channels.push(c);
        let points = vec![AutoPoint::new(0.0, v), AutoPoint::new(8.0, v)];
        p.automations.push(Automation {
            channel: index,
            targets: vec![t],
            points,

            lfo: Default::default(),
        });
        p.arrangements[0]
            .clips
            .push(Clip::new(384, 768, index, ClipSource::Channel(index)));
    }
    let mut lib = SampleLibrary::new(None);
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    assert_eq!(e.report.automation_clips_ignored, 0);
    let resets = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    e.set_effect(1, 0, Arc::new(Mutex::new(Halve)));
    e.set_effect(1, 1, Arc::new(Mutex::new(Emptied(resets.clone()))));
    let ticks = |e: &mut Engine, tick: u64| {
        while e.tick <= tick {
            e.next_tick();
        }
    };
    let dry = dsp::mixer::dry_level;
    ticks(&mut e, 383);
    let t = &e.tracks[1];
    assert_eq!(
        (t.slot_mix[0], t.slot_on[1], t.eq.settings(1)[0], t.sep),
        (12800, true, 0, 0),
        "before the clips: as stored"
    );
    assert_eq!(
        t.routes
            .iter()
            .map(|r| (r.dest, r.gain))
            .collect::<Vec<_>>(),
        vec![(0, 1.0), (2, 0.0)]
    );
    ticks(&mut e, 384);
    let t = &e.tracks[1];
    // Mix Round(12800 v); the switch Round(v) = 1 with halves to even (0.5 is off); EQ gain Round((2 v - 1) * 1800),
    // frequency Round(65536 v); send curve(single(v * 1.25)); separation Round((2 v - 1) * 64).
    assert_eq!((t.slot_mix[0], t.effects[0].mix), (6400, 6400));
    assert!(!t.slot_on[1] && !t.effects[1].on);
    assert_eq!((t.eq.settings(1)[0], t.eq.settings(2)[1]), (900, 32768));
    assert!(!t.eq.is_flat());
    assert_eq!(t.routes[1].gain, dsp::mixer::send_gain_auto(0.8));
    assert_eq!(t.sep, 64);
    // The dry level and the send glide there: by at most the engine's limit per sample.
    assert!(
        t.effects[0].dry.current < dry(6400) && t.effects[0].dry.current > 0.0,
        "dry: {:?}",
        t.effects[0].dry
    );
    assert!(t.routes[1].glide.current > 0.0 && t.routes[1].glide.current < t.routes[1].gain);
    ticks(&mut e, 600);
    let t = &e.tracks[1];
    assert_eq!(
        (t.effects[0].dry.current, t.routes[1].glide.current),
        (dry(6400), t.routes[1].gain)
    );
    // Starting before the clips puts the stored settings back at once; the slot switched on again is emptied first.
    e.seek_tick(100);
    let t = &e.tracks[1];
    assert_eq!(
        (
            t.slot_mix[0],
            t.slot_on[1],
            t.eq.settings(1)[0],
            t.eq.settings(2)[1],
            t.sep
        ),
        (12800, true, 0, 55825, 0)
    );
    assert_eq!(
        (
            t.effects[0].dry.current,
            t.routes[1].gain,
            t.routes[1].glide.current
        ),
        (0.0, 0.0, 0.0)
    );
    assert_eq!(resets.load(std::sync::atomic::Ordering::Relaxed), 0);
    ticks(&mut e, 100);
    assert_eq!(resets.load(std::sync::atomic::Ordering::Relaxed), 1);
    // Playback starting inside the clips: every level at its target from the first tick.
    e.seek_tick(500);
    ticks(&mut e, 500);
    let t = &e.tracks[1];
    assert_eq!(
        (t.effects[0].dry.current, t.routes[1].glide.current),
        (dry(6400), t.routes[1].gain)
    );
    assert_eq!(t.gains.map(|r| r.map(|g| g.current)), t.matrix);
}

// spec: audio/automation.md "When a clip acts", "Walking the curve"; audio/voice-levels.md "Values from automation"
#[test]
fn automation_values_are_one_tick_ahead_and_passed_on_when_changed() {
    use model::{AutoMode, AutoPoint, Automation, ChannelKind, Clip, ClipSource, target};
    let mut p = song(
        vec![long_note(0, 384 * 4, 0)],
        vec![Clip::new(0, 384 * 4, 0, ClipSource::Pattern(1))],
    );
    let mut auto_ch = channel();
    auto_ch.index = 1;
    auto_ch.kind = ChannelKind::Automation;
    // A new clip's range, 0..1 (stored pan 0, volume 12800).
    (auto_ch.pan, auto_ch.volume) = (-1.0, 1.0);
    p.channels.push(auto_ch);
    // Channel pitch from the bottom, jumping to the top at beat 1 of a clip at tick 384, staying there for half a
    // beat, then falling to 0.75 at beat 2.
    let jump = AutoPoint {
        mode: AutoMode::Hold,
        ..AutoPoint::new(1.0, 1.0)
    };
    let points = vec![
        AutoPoint::new(0.0, 0.0),
        jump,
        AutoPoint::new(1.5, 1.0),
        AutoPoint::new(2.0, 0.75),
    ];
    let a = Automation {
        channel: 1,
        targets: vec![target::channel(0, target::CHANNEL_PITCH)],
        points,

        lfo: Default::default(),
    };
    p.automations.push(a);
    p.arrangements[0]
        .clips
        .push(Clip::new(384, 768, 1, ClipSource::Channel(1)));
    let mut lib = SampleLibrary::new(None);
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    let knob_after = |e: &mut Engine, tick: u64| {
        while e.tick <= tick {
            e.next_tick();
        }
        e.channels[0].knob
    };
    assert_eq!(
        knob_after(&mut e, 383),
        0.0,
        "before the clip: the channel's own pitch"
    );
    // Round(9600 v) - 4800 cents: the whole ±48 semitones, whatever the channel's range.
    assert_eq!(knob_after(&mut e, 384), -4800.0);
    // The jump at beat 1 (tick 480) is handed on one tick early.
    assert_eq!(knob_after(&mut e, 478), -4800.0);
    assert_eq!(knob_after(&mut e, 479), 4800.0);
    // A value is passed on only when it changes: something else moving the knob is left alone meanwhile.
    e.channels[0].knob = 0.0;
    assert_eq!(knob_after(&mut e, 481), 0.0);
    // The last point's level, 0.75 = +24 semitones, is applied on the clip's last tick and kept after it.
    assert_eq!(knob_after(&mut e, 384 + 767), 2400.0);
    assert_eq!(knob_after(&mut e, 384 * 3 + 10), 2400.0);
    // A seek puts the channel back to its own settings and hands the value on again.
    e.seek_tick(500);
    assert_eq!(e.channels[0].knob, 0.0);
    assert_eq!(knob_after(&mut e, 500), 4800.0);
    // Channel volume set in place on playback's first tick: no glide.
    p.automations[0].targets = vec![target::channel(0, target::CHANNEL_VOLUME)];
    p.automations[0].points = vec![AutoPoint::new(0.0, 0.5), AutoPoint::new(2.0, 0.5)];
    p.arrangements[0].clips[1] = Clip::new(0, 768, 1, ClipSource::Channel(1));
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    e.next_tick();
    assert!(e.channels[0].ramp.is_none());
    assert_eq!(e.channels[0].vol_v, 0.5);
}

/// A hosted instrument's output follows automated pan without a step at each tick.
// spec: audio/automation.md "When a clip acts"
#[test]
fn automated_levels_reach_a_hosted_instrument_without_steps() {
    use model::{AutoPoint, Automation, ChannelKind, Clip, ClipSource, target};
    let mut p = song(
        vec![long_note(0, 384 * 4, 0)],
        vec![Clip::new(0, 384 * 4, 0, ClipSource::Pattern(1))],
    );
    p.channels[0].kind = ChannelKind::Plugin;
    let run = |p: &Project| {
        let mut lib = SampleLibrary::default();
        let mut e = Engine::new(p, &mut lib, 48000, PlayMode::Song);
        e.set_instrument(0, Arc::new(Mutex::new(LevelProbe(vec![]))));
        (0..200)
            .map(|_| e.next_tick().unwrap().0.to_vec())
            .collect::<Vec<_>>()
    };
    // Nothing automated: one gain throughout.
    let still = run(&p).concat();
    assert!(
        still
            .as_chunks::<2>()
            .0
            .iter()
            .all(|f| f.as_slice() == &still[..2])
    );
    let mut auto_ch = channel();
    auto_ch.index = 1;
    auto_ch.kind = ChannelKind::Automation;
    (auto_ch.pan, auto_ch.volume) = (-1.0, 1.0);
    p.channels.push(auto_ch);
    let points = vec![AutoPoint::new(0.0, 0.0), AutoPoint::new(4.0, 1.0)];
    p.automations.push(Automation {
        channel: 1,
        targets: vec![target::channel(0, target::CHANNEL_PAN)],
        points,

        lfo: Default::default(),
    });
    p.arrangements[0]
        .clips
        .push(Clip::new(0, 384 * 4, 1, ClipSource::Channel(1)));
    // The pan sweeps: frame to frame the output moves by a small part of what it moves in a tick.
    let ticks = run(&p);
    for side in 0..2 {
        let at = |o: &[f32], f: usize| o[f * 2 + side];
        let ends: Vec<f32> = ticks.iter().map(|t| at(t, t.len() / 2 - 1)).collect();
        let per_tick = ends
            .windows(2)
            .map(|w| (w[1] - w[0]).abs())
            .fold(0.0, f32::max);
        let all = ticks.concat();
        let per_frame = (1..all.len() / 2)
            .map(|f| (at(&all, f) - at(&all, f - 1)).abs())
            .fold(0.0, f32::max);
        assert!(
            per_tick > 0.0 && per_frame < per_tick / 8.0,
            "side {side}: {per_frame} a frame, {per_tick} a tick"
        );
    }
}

/// A clip's range and LFO, as the values handed on to a mixer volume, tick by tick, against the page's formulas
/// worked out here: the default LFO (amount 64, multiplying, one cycle a beat, a triangle starting where it passes
/// 0 going up) on a level of 0.5 swings 0.25..0.75; a range of 0.2..0.8 (stored 2560 / 10240) with an adding LFO
/// at amount 128 swings 0.2..0.8 around 0.5; a clip started part-way restarts the phase at its own start.
// spec: audio/automation.md "Range", "What a clip hands on", "The LFO's value"
#[test]
fn a_clips_range_and_lfo_shape_the_values_handed_on() {
    use model::clip_lfo::ClipLfo;
    use model::{AutoPoint, Automation, ChannelKind, Clip, ClipSource, target};
    let tgt = target::mixer(1, target::MIXER_VOLUME);
    let make = |pan: f64, volume: f64, lfo: ClipLfo, clip: Clip| {
        let mut p = song(
            vec![long_note(0, 384 * 4, 0)],
            vec![Clip::new(0, 384 * 8, 0, ClipSource::Pattern(1))],
        );
        let mut auto_ch = channel();
        auto_ch.index = 1;
        auto_ch.kind = ChannelKind::Automation;
        (auto_ch.pan, auto_ch.volume) = (pan, volume);
        p.channels.push(auto_ch);
        let points = vec![AutoPoint::new(0.0, 0.5), AutoPoint::new(16.0, 0.5)];
        p.automations.push(Automation {
            channel: 1,
            targets: vec![tgt],
            points,

            lfo,
        });
        p.arrangements[0].clips.push(clip);
        p
    };
    // What the page says: the step per tick, the triangle, every operation a single.
    let b = f64::from((1.0f64 / 96.0) as f32);
    let q = (45819.0f64 / 65536.0) as f32;
    let e = ((f64::from(q) * 10001f64.ln()).exp() - 1.0) as f32;
    let step = (f64::from(e) * (4294967296.0 / 625.0) * b)
        .min(805306368.0)
        .round_ties_even() as u32;
    let tri = |ph: u32| -> f32 {
        let half = 1u32 << 31;
        if ph < half {
            1.0 - ph as f32 * (2.0f64 / f64::from(half)) as f32
        } else {
            (ph - half) as f32 * (2.0f64 / f64::from(half - 1)) as f32 - 1.0
        }
    };
    let phase = |k: u64| (3u32 << 30).wrapping_add((k as u32).wrapping_mul(step));
    let r = 1.0f32 / 12800.0;
    let n = |out: f32| ((f64::from(out) * 1073741824.0).round_ties_even() as i64).clamp(0, 1 << 30);
    let run = |p: &Project, from: u64, to: u64| -> Vec<(u64, i64)> {
        let mut lib = SampleLibrary::new(None);
        let mut e = Engine::new(p, &mut lib, 48000, PlayMode::Song);
        let mut v = Vec::new();
        while e.tick <= to {
            e.next_tick();
            if e.tick > from {
                v.push((
                    e.tick - 1,
                    e.auto_last
                        .iter()
                        .find(|l| l.0 == target::decode(tgt))
                        .map_or(-1, |l| l.1),
                ));
            }
        }
        v
    };
    let on = ClipLfo {
        switch: -1,
        ..ClipLfo::default()
    };

    // The default LFO multiplying, from a clip at tick 96: the k-th tick of the clip (from 1) takes phase start + k step.
    let p = make(
        -1.0,
        1.0,
        on.clone(),
        Clip::new(96, 384 * 4, 1, ClipSource::Channel(1)),
    );
    let got = run(&p, 96, 96 + 384 * 4 - 1);
    let (mut lo, mut hi) = (1.0f32, 0.0f32);
    for &(tick, v) in &got {
        let k = tick + 1 - 96;
        let lfo = 0.5 * tri(phase(k));
        let out = (0.0 + 0.5 * (r * 12800.0))
            * (lfo * (64.0 * (1.0 / 128.0) * (r * 12800.0)) * 2.0 + 1.0);
        assert_eq!(v, n(out), "tick {tick}");
        (lo, hi) = (lo.min(out), hi.max(out));
    }
    assert!(
        (lo - 0.25).abs() < 2e-3 && (hi - 0.75).abs() < 2e-3,
        "{lo} {hi}"
    );

    // A range of 0.2..0.8 and an LFO adding at amount 128.
    let (pan, vol) = (2560.0 / 6400.0 - 1.0, 10240.0 / 12800.0);
    let add = ClipLfo {
        mode: 1,
        amount: 128,
        ..on.clone()
    };
    let p = make(
        pan,
        vol,
        add,
        Clip::new(0, 384 * 4, 1, ClipSource::Channel(1)),
    );
    let (min, range) = (2560.0f32 * r, 10240.0f32 * r - 2560.0f32 * r);
    let (mut lo, mut hi) = (1.0f32, 0.0f32);
    for &(tick, v) in &run(&p, 0, 384 * 4 - 1) {
        let out = min + 0.5 * range;
        let out = out + 0.5 * tri(phase(tick + 1)) * (128.0 * (1.0 / 128.0) * range);
        assert_eq!(v, n(out), "tick {tick}");
        (lo, hi) = (lo.min(out), hi.max(out));
    }
    assert!(
        (lo - 0.2).abs() < 2e-3 && (hi - 0.8).abs() < 2e-3,
        "{lo} {hi}"
    );
    // Without the LFO the range alone: 0.2 + 0.5 * 0.6.
    let p = make(
        pan,
        vol,
        ClipLfo::default(),
        Clip::new(0, 384, 1, ClipSource::Channel(1)),
    );
    assert!(
        run(&p, 0, 300)
            .iter()
            .all(|&(_, v)| v == n(min + 0.5 * range))
    );

    // A clip whose window starts 2 beats in: the curve starts there, the LFO's phase at the clip's own start.
    let mut c = Clip::new(192, 384, 1, ClipSource::Channel(1));
    c.window = Some((2.0, 6.0));
    let p = make(-1.0, 1.0, on, c);
    for &(tick, v) in &run(&p, 192, 300) {
        let out = 0.5f32 * (0.5 * tri(phase(tick + 1 - 192)) * 0.5 * 2.0 + 1.0);
        assert_eq!(v, n(out), "tick {tick}");
    }
}

/// A five-bar song (one clip to tick 1920, a note every beat) with time markers (tick, kind), at 125 BPM and 48 kHz,
/// where a tick is exactly 240 samples.
fn marker_song(markers: &[(u32, u8)]) -> Project {
    use model::{Clip, ClipSource, TimeMarker};
    let notes = (0..20)
        .map(|i| Note {
            key: 48 + i as u16,
            ..long_note(96 * i, 48, 0)
        })
        .collect();
    let mut p = song(notes, vec![Clip::new(0, 1920, 0, ClipSource::Pattern(1))]);
    p.tempo = Some(125.0);
    p.arrangements[0].markers = markers
        .iter()
        .map(|&(t, k)| TimeMarker {
            kind: k,
            ..TimeMarker::new(t, "")
        })
        .collect();
    p
}

/// The ticks live song playback hands out from `from`, `n` of them, with whether each is held.
fn live_ticks(p: &Project, from: u64, n: usize) -> Vec<(u64, bool)> {
    let mut e = Engine::new(p, &mut SampleLibrary::new(None), 48000, PlayMode::Song);
    e.set_looping(true);
    if from > 0 {
        e.seek_tick(from);
    }
    (0..n)
        .map(|_| e.next_tick().map(|t| (t.1 as u64, t.3)).unwrap())
        .collect()
}

fn ticks_only(v: &[(u64, bool)]) -> Vec<u64> {
    v.iter().map(|t| t.0).collect()
}

/// spec: audio/transport.md "Time markers in SONG mode": the song's end goes on at the Loop marker, else the Start
/// marker, else tick 0; playback started before a Start marker plays through what lies before it.
#[test]
fn the_song_end_goes_on_at_the_loop_or_start_marker() {
    use model::TimeMarker as M;
    let at_end = |markers: &[(u32, u8)]| {
        ticks_only(&live_ticks(&marker_song(markers), 0, 1922))[1918..].to_vec()
    };
    assert_eq!(at_end(&[]), [1918, 1919, 0, 1]);
    assert_eq!(at_end(&[(768, M::START)]), [1918, 1919, 768, 769]);
    assert_eq!(
        at_end(&[(384, M::START), (1152, M::LOOP)]),
        [1918, 1919, 1152, 1153]
    );
    assert_eq!(
        at_end(&[(384, M::LOOP), (1152, M::LOOP)]),
        [1918, 1919, 1152, 1153]
    );
    assert_eq!(
        ticks_only(&live_ticks(&marker_song(&[(768, M::START)]), 0, 3)),
        [0, 1, 2],
        "the pre-roll plays"
    );
}

/// A skip jumps to the next marker when it is reached, not when playback starts on it; a marker loop goes back at
/// its section's end, also when playback started inside it.
#[test]
fn skips_and_marker_loops_jump_when_reached() {
    use model::TimeMarker as M;
    let skip = marker_song(&[(384, M::SKIP), (1152, M::PLAIN)]);
    let t = ticks_only(&live_ticks(&skip, 0, 400));
    assert_eq!(&t[382..386], &[382, 383, 1152, 1153]);
    assert_eq!(
        &ticks_only(&live_ticks(&skip, 384, 2)),
        &[384, 385],
        "started on the skip"
    );
    // After the song's end, it acts again.
    let round = ticks_only(&live_ticks(&skip, 1900, 420));
    assert_eq!(&round[18..22], &[1918, 1919, 0, 1]);
    assert_eq!(&round[402..406], &[382, 383, 1152, 1153]);

    let mloop = marker_song(&[(768, M::MARKER_LOOP), (1152, M::PLAIN)]);
    let t = ticks_only(&live_ticks(&mloop, 0, 1152 + 384 + 2));
    assert_eq!(&t[1150..1154], &[1150, 1151, 768, 769]);
    assert_eq!(
        &t[1150 + 384..1154 + 384],
        &[1150, 1151, 768, 769],
        "over and over"
    );
    let inside = ticks_only(&live_ticks(&mloop, 900, 255));
    assert_eq!(&inside[250..254], &[1150, 1151, 768, 769]);
    // The time selection loops instead: no marker acts.
    let mut e = Engine::new(&skip, &mut SampleLibrary::new(None), 48000, PlayMode::Song);
    e.set_looping(true);
    e.set_loop_range(Some((0, 960)));
    let t: Vec<u64> = (0..400).map(|_| e.next_tick().unwrap().1 as u64).collect();
    assert_eq!(&t[382..386], &[382, 383, 384, 385]);
}

/// A quantized song jump waits for the next multiple of its unit, then lands on its target; markers there do not
/// act. A tick on the unit jumps at once.
#[test]
fn a_quantized_jump_waits_for_its_unit() {
    use model::TimeMarker as M;
    let p = marker_song(&[(1152, M::SKIP), (1536, M::PLAIN)]);
    let mut e = Engine::new(&p, &mut SampleLibrary::new(None), 48000, PlayMode::Song);
    e.set_looping(true);
    let mut tick = || e.next_tick().unwrap().1 as u64;
    let t: Vec<u64> = (0..100).map(|_| tick()).collect();
    assert_eq!(t[99], 99);
    e.jump_on(384, 1152);
    let t: Vec<u64> = (0..300).map(|_| e.next_tick().unwrap().1 as u64).collect();
    assert_eq!(
        &t[282..288],
        &[382, 383, 1152, 1153, 1154, 1155],
        "on to 384, then the target; its skip did not act"
    );
    let mut e = Engine::new(&p, &mut SampleLibrary::new(None), 48000, PlayMode::Song);
    e.set_looping(true);
    for _ in 0..96 {
        e.next_tick();
    }
    e.jump_on(96, 0);
    assert_eq!(e.next_tick().unwrap().1 as u64, 0, "on the unit: at once");
}

/// A Marker pause holds playback on the marker (the fade ends there), once; Resume plays on from it. A Start
/// recording marker makes the song run on past its end.
#[test]
fn a_pause_marker_holds_and_a_punch_in_runs_on() {
    use model::TimeMarker as M;
    let p = marker_song(&[(768, M::PAUSE)]);
    let mut e = Engine::new(&p, &mut SampleLibrary::new(None), 48000, PlayMode::Song);
    e.set_looping(true);
    let mut last = Vec::new();
    let mut held_at = None;
    for _ in 0..800 {
        let (s, tick, _, held, _) = e.next_tick().unwrap();
        let tick = tick as u64;
        if held {
            held_at = Some(tick);
            break;
        }
        assert!(tick < 768);
        last = s.to_vec();
    }
    assert_eq!(held_at, Some(768));
    assert_eq!(e.take_marker_pause(), Some(768));
    assert_eq!(e.take_marker_pause(), None);
    assert!(e.paused());
    // The tick before the marker fades to silence at its end.
    assert!(
        last[last.len() - 2..].iter().all(|v| v.abs() < 1e-3),
        "{:?}",
        &last[last.len() - 2..]
    );
    e.resume();
    let after: Vec<(u64, bool)> = (0..3)
        .map(|_| e.next_tick().map(|t| (t.1 as u64, t.3)).unwrap())
        .collect();
    assert_eq!(after, [(768, false), (769, false), (770, false)]);
    assert_eq!(e.take_marker_pause(), None);

    let punch = marker_song(&[(384, M::PUNCH_IN), (1152, M::PUNCH_OUT)]);
    assert_eq!(
        &ticks_only(&live_ticks(&punch, 0, 1922))[1918..],
        &[1918, 1919, 1920, 1921]
    );
    let out_only = marker_song(&[(1152, M::PUNCH_OUT)]);
    assert_eq!(
        &ticks_only(&live_ticks(&out_only, 0, 1922))[1918..],
        &[1918, 1919, 0, 1]
    );
}

/// spec: audio/song-structure.md "Time markers": a render starts at the Start marker with its clock at 0 there,
/// and a skip goes on at the next marker with the clock running on; both files are the distance shorter, and
/// after the jump they are the plain render's samples.
#[test]
fn a_render_starts_at_the_start_marker_and_jumps_at_skips() {
    use model::TimeMarker as M;
    const T: u64 = 240;
    // Renders on an instrument that logs its notes: (sample, key) of every note start, the file's length in
    // frames, and the frames the render said were left before it began.
    let render = |markers: &[(u32, u8)]| {
        let mut p = marker_song(markers);
        p.channels[0].kind = ChannelKind::Plugin;
        let mut e = Engine::new(&p, &mut SampleLibrary::new(None), 48000, PlayMode::Song);
        let probe = Arc::new(std::sync::Mutex::new(Probe {
            log: vec![],
            held: vec![],
            at: 0,
        }));
        e.set_instrument(0, probe.clone());
        e.follow_markers();
        let left = e.frames_left();
        let len = e.render_all(512).len() as u64 / 2;
        let ons: Vec<(u64, u8)> = probe
            .lock()
            .unwrap()
            .log
            .iter()
            .filter(|l| l.1)
            .map(|l| (l.0, l.2))
            .collect();
        (ons, len, left)
    };
    let note = |i: u64, shift: u64| ((96 * i - shift) * T, 48 + i as u8);
    let (plain, plain_len, plain_left) = render(&[]);
    assert_eq!(plain, (0..20).map(|i| note(i, 0)).collect::<Vec<_>>());
    assert_eq!(plain_left, 1920 * T);

    let (start, start_len, start_left) = render(&[(768, M::START)]);
    assert_eq!(
        start,
        (8..20).map(|i| note(i, 768)).collect::<Vec<_>>(),
        "from the marker, its clock at 0 there"
    );
    assert_eq!(
        (start_left, start_len),
        ((1920 - 768) * T, plain_len - 768 * T)
    );

    let (skip, skip_len, skip_left) = render(&[(384, M::SKIP), (1152, M::PLAIN)]);
    let want: Vec<_> = (0..4)
        .map(|i| note(i, 0))
        .chain((12..20).map(|i| note(i, 768)))
        .collect();
    assert_eq!(skip, want, "the goal's note starts on the jump's sample");
    assert_eq!(
        (skip_left, skip_len),
        ((1920 - 768) * T, plain_len - 768 * T)
    );

    // A goal at or past the song's end ends the song at the skip; a skip back is passed over.
    let (ends, _, ends_left) = render(&[(384, M::SKIP), (2304, M::PLAIN)]);
    assert_eq!(ends, (0..4).map(|i| note(i, 0)).collect::<Vec<_>>());
    assert_eq!(ends_left, 384 * T);
    let (back, back_len, _) = render(&[(384, M::PLAIN), (1152, M::SKIP)]);
    assert_eq!((back, back_len), (plain, plain_len));
}

/// A looping song with loop points plays them over and over: from before the range it runs on to the range's end,
/// from past it to the song's end, then from the range's start.
#[test]
fn a_song_loops_over_its_loop_points() {
    use model::{Clip, ClipSource};
    let p = song(
        vec![long_note(0, 96, 0)],
        vec![Clip::new(0, 384, 0, ClipSource::Pattern(1))],
    );
    let mut lib = SampleLibrary::new(None);
    let ticks = |from: u64, n: usize| {
        let mut e = Engine::new(&p, &mut SampleLibrary::new(None), 48000, PlayMode::Song);
        e.set_looping(true);
        e.set_loop_range(Some((96, 192)));
        e.seek_tick(from);
        (0..n)
            .map(|_| e.next_tick().unwrap().1 as u64)
            .collect::<Vec<_>>()
    };
    let from_start = ticks(0, 400);
    assert_eq!(
        &from_start[190..194],
        &[190, 191, 96, 97],
        "from before the range: back at its end"
    );
    assert_eq!(from_start[192 + 96], 96, "and again");
    let past = ticks(300, 90);
    assert_eq!(
        &past[82..86],
        &[382, 383, 96, 97],
        "from past the range: back at the song's end"
    );
    // No range (or an empty one): the whole song.
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    e.set_looping(true);
    e.set_loop_range(Some((96, 96)));
    let whole: Vec<u64> = (0..386).map(|_| e.next_tick().unwrap().1 as u64).collect();
    assert_eq!(&whole[383..], &[383, 0, 1]);
}

/// An audio clip running on past the loop's end ends there: the replay starts it again, once (it used to sound
/// twice, then three times, louder every loop).
#[test]
fn audio_clips_end_at_the_loop_point() {
    use model::{Clip, ClipSource};
    let wav = std::env::temp_dir().join(format!("engine-loop-clip-{}.wav", std::process::id()));
    crate::wav::write_f32_stereo(
        &mut std::fs::File::create(&wav).unwrap(),
        48000,
        &vec![0.25; 2 * 48000 * 4],
    )
    .unwrap();
    for range in [(0, 192), (96, 192)] {
        let mut p = song(vec![], vec![Clip::new(0, 384, 0, ClipSource::Channel(0))]);
        p.channels[0].kind = ChannelKind::AudioClip;
        p.channels[0].sample_path = Some(wav.to_string_lossy().into_owned());
        let mut e = Engine::new(&p, &mut SampleLibrary::new(None), 48000, PlayMode::Song);
        e.set_looping(true);
        e.set_loop_range(Some(range));
        let mut peak_first = 0.0f32;
        let mut peak_later = 0.0f32;
        for i in 0..1000 {
            let (s, tick, ..) = e.next_tick().unwrap();
            let p = s.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            if i < 150 && tick > (range.0 + 5) as f64 {
                peak_first = peak_first.max(p);
            } else if i > 600 {
                peak_later = peak_later.max(p);
            }
            assert!(
                e.voices.iter().filter(|v| v.cut.is_some()).count() <= 1,
                "{range:?}: one clip voice at tick {tick}"
            );
        }
        assert!(
            peak_first > 0.1 && peak_later < peak_first * 1.1,
            "{range:?}: {peak_first} then {peak_later}"
        );
    }
}

/// A song that loops sets the project's initial values again at its start, before its automation clips act; a
/// pattern doesn't (spec: ui/settings-choices.md "Advanced: Initialize controls automatically").
#[test]
fn initial_values_are_set_where_the_song_loops() {
    use model::{AutoPoint, Automation, ChannelKind, Clip, ClipSource, InitControl, target};
    let mut p = song(
        vec![long_note(0, 96, 0)],
        vec![Clip::new(0, 384, 0, ClipSource::Pattern(1))],
    );
    p.channels[0].volume = 0.25;
    let init = |t: u32, value: i32| InitControl {
        head: 0,
        target: t,
        value,
    };
    p.init_controls = vec![
        init(target::channel(0, target::CHANNEL_VOLUME), 6400),
        init(target::channel(0, target::CHANNEL_PITCH), 1200),
        init(target::channel_param(0, 3), 99),
    ];
    // A clip on the pitch from tick 0: it acts after the initial value.
    let mut auto_ch = channel();
    auto_ch.index = 1;
    auto_ch.kind = ChannelKind::Automation;
    // A new clip's range, 0..1 (stored pan 0, volume 12800).
    (auto_ch.pan, auto_ch.volume) = (-1.0, 1.0);
    p.channels.push(auto_ch);
    let points = vec![AutoPoint::new(0.0, 0.75), AutoPoint::new(4.0, 0.75)];
    p.automations.push(Automation {
        channel: 1,
        targets: vec![target::channel(0, target::CHANNEL_PITCH)],
        points,

        lfo: Default::default(),
    });
    p.arrangements[0]
        .clips
        .push(Clip::new(0, 384, 1, ClipSource::Channel(1)));
    let mut lib = SampleLibrary::new(None);
    let to_loop = |e: &mut Engine| {
        let mut last = 0;
        while e.tick >= last && e.tick < 10_000 {
            last = e.tick;
            e.next_tick();
        }
    };
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    e.set_looping(true);
    e.next_tick();
    assert_eq!(
        (e.channels[0].vol_v, e.channels[0].knob),
        (0.25, 2400.0),
        "the start is the app's: the channel's own volume"
    );
    e.channels[0].knob = 0.0;
    to_loop(&mut e);
    assert_eq!(e.init.len(), 2, "a plugin parameter's record is left out");
    assert_eq!(
        e.channels[0].vol_v, 0.5,
        "the initial volume where the song starts again"
    );
    assert_eq!(e.channels[0].knob, 2400.0, "then the clip");
    // Pattern mode: no initial values.
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    e.set_looping(true);
    to_loop(&mut e);
    assert!(e.init.is_empty());
    assert_eq!(e.channels[0].vol_v, 0.25);
}

/// A jump past a clip that is over finds its target at the clip's last value, as in the reference and as playing up
/// to there would, and a later clip on the same target decides. Before the first clip it finds the channel's own (a
/// Haze difference: the reference leaves the target as it was).
#[test]
fn seeking_past_a_finished_clip_keeps_its_last_value() {
    use model::{target, AutoPoint, Automation, Clip, ClipSource};
    let mut p = song(
        vec![long_note(0, 960, 0)],
        vec![Clip::new(0, 960, 0, ClipSource::Pattern(1))],
    );
    for (index, level) in [(1, 0.75), (2, 0.25)] {
        let mut auto_ch = channel();
        auto_ch.index = index;
        auto_ch.kind = ChannelKind::Automation;
        (auto_ch.pan, auto_ch.volume) = (-1.0, 1.0);
        p.channels.push(auto_ch);
        let points = vec![AutoPoint::new(0.0, level), AutoPoint::new(4.0, level)];
        p.automations.push(Automation {
            channel: index,
            targets: vec![target::channel(0, target::CHANNEL_PITCH)],
            points,

            lfo: Default::default(),
        });
    }
    p.arrangements[0]
        .clips
        .push(Clip::new(96, 96, 1, ClipSource::Channel(1)));
    p.arrangements[0]
        .clips
        .push(Clip::new(480, 96, 1, ClipSource::Channel(2)));
    let mut lib = SampleLibrary::new(None);
    let played = |until: u64, lib: &mut SampleLibrary| {
        let mut e = Engine::new(&p, lib, 48000, PlayMode::Song);
        while e.tick < until {
            e.next_tick();
        }
        e.channels[0].knob
    };
    assert_eq!(
        (played(288, &mut lib), played(768, &mut lib)),
        (2400.0, -2400.0),
        "playing there"
    );
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Song);
    e.seek_tick(48);
    assert_eq!(e.channels[0].knob, 0.0, "before the clips");
    e.seek_tick(288);
    assert_eq!(e.channels[0].knob, 2400.0, "past the first");
    e.seek_tick(768);
    assert_eq!(e.channels[0].knob, -2400.0, "past the second");
    e.seek_tick(48);
    assert_eq!(e.channels[0].knob, 0.0, "back before them");
}

/// Halves what passes through (a stand-in for a hosted effect plugin).
struct Halve;

impl crate::instrument::HostedEffect for Halve {
    fn process_fx(&mut self, _rate: u32, left: &mut [f32], right: &mut [f32]) {
        left.iter_mut()
            .chain(right.iter_mut())
            .for_each(|v| *v *= 0.5);
    }
}

fn insert_project() -> Project {
    let mut p = project(vec![long_note(0, 96, 0)], vec![]);
    p.channels[0].mixer_track = 1;
    p.mixer = (0..3).map(model::MixerTrack::new).collect();
    p
}

#[test]
fn built_in_effect_state_continues_only_for_the_same_saved_instance() {
    use crate::effects::{reverb, soft_clipper};
    let mut p = insert_project();
    let source = model::SlotPlugin {
        id: model::Id::NONE,
        name: "Fruity Soft Clipper".into(),
        state: soft_clipper::Settings::default().to_state(),
    };
    p.mixer[1].slots[0] = Some(source.clone());
    let pointer = |e: &Engine| match &e.tracks[1].effects[0].fx {
        Fx::Own(fx) => &**fx as *const dyn Effect as *const (),
        _ => panic!("expected a built-in effect"),
    };
    let mut library = SampleLibrary::default();
    for (slot, same) in [
        (source.clone(), true),
        (
            model::SlotPlugin {
                state: soft_clipper::Settings { v: [70, 128] }.to_state(),
                ..source.clone()
            },
            false,
        ),
        (
            model::SlotPlugin {
                name: "Fruity Reeverb 2".into(),
                state: reverb::Settings::default().to_state(),
                ..source.clone()
            },
            false,
        ),
    ] {
        let mut old = Engine::new(&p, &mut library, 48000, PlayMode::Pattern(1));
        let old_fx = pointer(&old);
        let mut edited = p.clone();
        edited.mixer[1].slots[0] = Some(slot);
        let mut new = Engine::new(&edited, &mut library, 48000, PlayMode::Pattern(1));
        assert_ne!(pointer(&new), old_fx, "separate instances before transfer");
        new.continue_from(&mut old);
        assert_eq!(
            pointer(&new) == old_fx,
            same,
            "only an unchanged slot carries DSP state"
        );
    }
}

fn render_with(p: &Project, fx: bool) -> Vec<f32> {
    let mut lib = SampleLibrary::new(None);
    let mut e = Engine::new(p, &mut lib, 44100, PlayMode::Pattern(1));
    if fx {
        e.set_effect(1, 0, std::sync::Arc::new(std::sync::Mutex::new(Halve)));
    }
    e.render_all(512)
}

/// spec: ui/mixer.md §7: a slot's plugin processes its track; the LED bypasses it, the mix knob blends it.
#[test]
fn hosted_slot_effects_follow_led_and_mix() {
    let p = insert_project();
    let dry = peak(&render_with(&p, false), 0);
    assert!(dry > 0.01);
    let wet = peak(&render_with(&p, true), 0);
    assert!((wet / dry - 0.5).abs() < 1e-3, "halved: {wet} / {dry}");
    let mut off = p.clone();
    off.mixer[1].slot_on[0] = false;
    assert!(
        (peak(&render_with(&off, true), 0) - dry).abs() < 1e-6,
        "LED off = bypass"
    );
    // The track's "effect slots enabled" switch off: no slot runs (spec: audio/mixer.md).
    let mut disabled = p.clone();
    disabled.mixer[1].slots_enabled = false;
    assert!(
        (peak(&render_with(&disabled, true), 0) - dry).abs() < 1e-6,
        "slots disabled = bypass"
    );
    let mut half = p.clone();
    half.mixer[1].slot_mix[0] = 0.5;
    assert!(
        (peak(&render_with(&half, true), 0) / dry - 0.75).abs() < 1e-3,
        "mix 50 %"
    );
    let mut lib = SampleLibrary::new(None);
    let mut e = Engine::new(&p, &mut lib, 44100, PlayMode::Pattern(1));
    let mut buf = vec![0.0f32; 1024];
    e.process(&mut buf);
    let mut peaks = Vec::new();
    e.take_track_peaks(&mut peaks);
    assert!(
        peaks[1][0] > 0.0 && peaks[0][0] > 0.0 && peaks[2][0] == 0.0,
        "track meters: {peaks:?}"
    );
}

/// Removed effects from projects are retained as slot data but are not constructed, so playback stays dry.
#[test]
fn removed_effect_slots_pass_audio_dry() {
    let plain = render_with(&insert_project(), false);
    assert!(peak(&plain, 0) > 0.01);
    for name in [
        "Fruity Chorus",
        "Fruity Flanger",
        "Fruity Phaser",
        "Vocodex",
        "Fruity Fast Dist",
        "Transient Processor",
        "Fruity Balance",
        "Fruity Stereo Enhancer",
        "Fruity Stereo Shaper",
        "Fruity Love Philter",
        "Maximus",
        "Wave Candy",
        "Fruity Formula Controller",
    ] {
        let mut project = insert_project();
        project.mixer[1].slots[0] = Some(model::SlotPlugin {
            id: model::Id::NONE,
            name: name.into(),
            state: Vec::new(),
        });
        assert_eq!(render_with(&project, false), plain, "{name}");
    }
}

#[test]
fn extended_mixer_slots_process_without_empty_slot_overhead_or_live_rebuild() {
    let mut base = insert_project();
    let dry = peak(&render_with(&base, false), 0);
    assert!(dry > 0.01);

    // Expanding trailing empty slots stays a live edit without triggering an engine rebuild.
    let mut sent = base.clone();
    base.mixer[1].ensure_slots(35);
    let edits = live_edits(&mut sent, &base).expect("adding empty slots stays a live edit");
    assert_eq!(edits, vec![LiveEdit::SlotCount(1, 35)]);
    assert_eq!(live_edits(&mut sent, &base), None);

    // Moving the effect into slot 33 keeps empty slots uninstantiated while honoring bypass & mix.
    let mut ext = base.clone();
    ext.mixer[1].slots[33] = Some(model::SlotPlugin {
        id: model::Id::NONE,
        name: "TestFX".into(),
        state: Vec::new(),
    });
    let mut lib = SampleLibrary::new(None);
    let mut e = Engine::new(&ext, &mut lib, 44100, PlayMode::Pattern(1));
    assert_eq!(
        e.tracks[1].effects.len(),
        0,
        "empty slots never allocate DSP slots before attachment"
    );
    e.set_effect(1, 33, Arc::new(Mutex::new(Halve)));
    assert_eq!(
        e.tracks[1].effects.len(),
        1,
        "only the occupied slot 33 is in effects"
    );
    assert_eq!(e.tracks[1].effects[0].slot, 33);

    let wet = e.render_all(512);
    assert!(
        (peak(&wet, 0) / dry - 0.5).abs() < 1e-3,
        "slot 33 halved gain cleanly"
    );

    // Live bypass and mix adjustments work cleanly on slot 33 without rebuilding.
    e.apply_edit(LiveEdit::SlotOn(1, 33, false));
    assert!(!e.tracks[1].slot_on[33]);
    e.apply_edit(LiveEdit::SlotMix(1, 33, 0.25));
    assert_eq!(e.tracks[1].slot_mix[33], 3200);
}

/// Plays 1.0 on both sides while a key is held, and counts its process calls.
#[derive(Default)]
struct GateProbe {
    held: usize,
    calls: usize,
}

impl Instrument for GateProbe {
    fn note_on(&mut self, _: u32, _: u8, _: f32) {
        self.held += 1;
    }
    fn note_off(&mut self, _: u32, _: u8) {
        self.held = self.held.saturating_sub(1);
    }
    fn process(&mut self, _: u32, left: &mut [f32], right: &mut [f32]) {
        self.calls += 1;
        let v = if self.held > 0 { 1.0 } else { 0.0 };
        left.fill(v);
        right.fill(v);
    }
}

/// A clip's preview on an instrument: each note starts and ends in its own time on an engine with no schedule, and
/// the engine isn't over until they have played (`notes_for`).
#[test]
fn timed_live_notes_start_and_end_by_themselves() {
    let mut p = insert_project();
    p.patterns[0].notes.clear();
    p.channels[0].kind = ChannelKind::Plugin;
    let mut lib = SampleLibrary::new(None);
    let mut e = Engine::new(&p, &mut lib, 44100, PlayMode::Pattern(1));
    e.clear_schedule();
    let probe = Arc::new(Mutex::new(GateProbe::default()));
    e.set_instrument(0, probe.clone());
    // Plays 0.2 to 0.4 s from now.
    e.notes_for(&[(8820, 8820, 0, 60, 100)]);
    let held_at = |e: &mut Engine, frames: usize| {
        let mut block = vec![0.0f32; 512];
        for _ in 0..frames.div_ceil(256) {
            e.process(&mut block);
        }
        probe.lock().unwrap().held
    };
    assert_eq!(held_at(&mut e, 4410), 0, "not yet");
    assert_eq!(held_at(&mut e, 8820), 1, "sounding");
    assert_eq!(held_at(&mut e, 11025), 0, "over");
}

/// A clip's notes come out where the song plays them, a step a sixteenth long.
#[test]
fn scheduled_notes_follow_the_clip() {
    let mut p = song(
        vec![Note::step(0, 0), long_note(96, 960, 0)],
        vec![model::Clip::new(192, 384, 0, model::ClipSource::Pattern(1))],
    );
    p.ppq = 96;
    let notes = scheduled_notes(&p, PlayMode::Song);
    assert_eq!(
        notes.iter().map(|n| (n.0, n.1)).collect::<Vec<_>>(),
        [(192, 24), (288, 960)]
    );
}

/// spec: audio/auto-bypass.md "Instruments": a plugin channel with Auto-bypass when silent on stops running its
/// instrument once it has had nothing to play and been silent for the hosted hold, and runs it again with the next
/// note; what is heard does not change. With the switch off it always runs.
#[test]
fn a_silent_instrument_is_bypassed_until_its_next_note() {
    let run = |smart: bool| -> (Vec<f32>, usize) {
        // A short note, about six seconds of silence, another note.
        let mut p = insert_project();
        p.patterns[0].notes = vec![long_note(0, 48, 0), long_note(32 * 96, 48, 0)];
        p.channels[0].kind = ChannelKind::Plugin;
        p.channels[0].misc.cpu.smart_disable = smart;
        let mut lib = SampleLibrary::new(None);
        let mut e = Engine::new(&p, &mut lib, 44100, PlayMode::Pattern(1));
        let probe = Arc::new(Mutex::new(GateProbe::default()));
        e.set_instrument(0, probe.clone());
        let (mut out, mut block) = (Vec::new(), vec![0.0f32; 1024]);
        for _ in 0..44100 * 16 / 512 {
            e.process(&mut block);
            out.extend_from_slice(&block);
        }
        let calls = probe.lock().unwrap().calls;
        (out, calls)
    };
    let (plain, all) = run(false);
    let (out, fewer) = run(true);
    assert!(peak(&plain, 0) > 0.1, "the notes sound");
    assert!(
        out.iter().zip(&plain).all(|(a, b)| a == b),
        "what is heard does not change"
    );
    // The pattern's two notes are 32 beats apart; the hold is four seconds of them.
    assert!(
        fewer < all * 3 / 4,
        "bypassed while silent: {fewer} of {all} calls"
    );
    assert!(
        fewer > all / 4,
        "run again for the second note: {fewer} of {all}"
    );
}

/// spec: audio/auto-bypass.md: with Auto-bypass when silent on, a slot stops running its effect once its track has
/// been silent for the hold (a second for Haze's own effects) and runs it again with the next note; what is
/// heard does not change. With the slot's switch off, or the program's setting off, the effect always runs.
#[test]
fn a_silent_slot_is_bypassed_until_sound_returns() {
    let clipper = model::SlotPlugin {
        id: model::Id::NONE,
        name: "Fruity Soft Clipper".into(),
        state: crate::effects::soft_clipper::Settings {
            v: crate::effects::soft_clipper::DEFAULTS,
        }
        .to_state(),
    };
    let run = |smart: bool| -> (Vec<f32>, Vec<bool>) {
        // A note, about three seconds of silence after its release, and another note.
        let mut p = insert_project();
        p.patterns[0].notes.push(long_note(16 * 96, 96, 0));
        p.mixer[1].slots[0] = Some(clipper.clone());
        p.mixer[1].slot_cpu[0].smart_disable = smart;
        let mut lib = SampleLibrary::new(None);
        let mut e = Engine::new(&p, &mut lib, 44100, PlayMode::Pattern(1));
        let (mut out, mut skipped, mut block) = (Vec::new(), Vec::new(), vec![0.0f32; 1024]);
        for _ in 0..44100 * 9 / 512 {
            e.process(&mut block);
            out.extend_from_slice(&block);
            skipped.push(e.slot_bypassed(1, 0));
        }
        (out, skipped)
    };
    let (plain, never) = run(false);
    assert!(
        peak(&plain, 0) > 0.01 && !never.contains(&true),
        "the switch off: always run"
    );
    let (out, skipped) = run(true);
    let first = skipped
        .iter()
        .position(|&s| s)
        .expect("bypassed once the track is silent");
    // The first note and its release sound for about three seconds: the hold starts when they end.
    let silent_from = out.chunks(1024).position(auto_bypass::silent).unwrap();
    // A second is 86 blocks; the silence may start inside the block before.
    assert!(
        (silent_from + 84..silent_from + 88).contains(&first),
        "after the hold: {first} vs {silent_from}"
    );
    assert!(
        skipped[first..].contains(&false),
        "the next note runs it again"
    );
    assert!(
        out.iter()
            .zip(&plain)
            .all(|(a, b)| (a - b).abs() <= auto_bypass::SILENT),
        "what is heard does not change"
    );

    auto_bypass::set_enabled(false);
    let (_, off) = run(true);
    auto_bypass::set_enabled(true);
    assert!(
        !off.contains(&true),
        "the program's setting off: always run"
    );
}

/// A hosted effect that puts out its sidechain bus, or with `own` its main input.
struct KeyOut {
    own: bool,
}

impl crate::instrument::HostedEffect for KeyOut {
    fn process_fx(&mut self, _rate: u32, _left: &mut [f32], _right: &mut [f32]) {
        unreachable!("hosted slots always get a sidechain bus");
    }

    fn process_fx_keyed(
        &mut self,
        _rate: u32,
        left: &mut [f32],
        right: &mut [f32],
        key: (&[f32], &[f32]),
    ) {
        if !self.own {
            left.copy_from_slice(key.0);
            right.copy_from_slice(key.1);
        }
    }
}

/// spec: audio/sidechain.md "Hosted plugins' input buses": on insert 1, which plays in both beats, a hosted plugin's
/// auxiliary port N hears the track's N-th input (insert 2 plays in the first beat, insert 3 in the second, both
/// routed in at level 0), port 0 or one past the last input the track's own audio; a main port takes that input
/// instead of the track's own audio (the auxiliary port 0 then hears it too), and past the last input leaves the
/// track's own.
#[test]
fn hosted_ports_pick_the_tracks_inputs() {
    let mut p = insert_project();
    p.mixer.push(model::MixerTrack::new(3));
    p.patterns[0].notes = vec![
        long_note(0, 96, 0),
        long_note(96, 96, 0),
        Note {
            channel: 1,
            ..long_note(0, 96, 0)
        },
        Note {
            channel: 2,
            ..long_note(96, 96, 0)
        },
    ];
    p.channels.push(Channel {
        index: 1,
        mixer_track: 2,
        ..channel()
    });
    p.channels.push(Channel {
        index: 2,
        mixer_track: 3,
        ..channel()
    });
    for t in [2, 3] {
        p.mixer[t].routes = vec![1];
        p.mixer[t].send_levels = vec![(1, 0.0)];
    }
    let render = |own: bool, main: usize, aux: usize| {
        let mut lib = SampleLibrary::new(None);
        let mut e = Engine::new(&p, &mut lib, 44100, PlayMode::Pattern(1));
        e.set_effect(
            1,
            0,
            std::sync::Arc::new(std::sync::Mutex::new(KeyOut { own })),
        );
        e.set_effect_ports(1, 0, main, aux);
        e.render_all(512)
    };
    // Each beat's sound, away from the notes' ends.
    let beat = (44100.0 * 60.0 / 130.0) as usize;
    let halves = |x: &[f32]| {
        (
            peak(&x[2000..12000], 0),
            peak(&x[2 * beat + 2000..2 * beat + 12000], 0),
        )
    };
    // The first beat's release still sounds early in the second, below a tenth of the notes.
    let heard = |(a, b): (f32, f32)| (a > 0.1, b > 0.1);
    assert_eq!(
        heard(halves(&render(false, 0, 0))),
        (true, true),
        "no port: the track's own audio"
    );
    assert_eq!(
        heard(halves(&render(false, 0, 1))),
        (true, false),
        "input 1"
    );
    assert_eq!(
        heard(halves(&render(false, 0, 2))),
        (false, true),
        "input 2"
    );
    assert_eq!(
        heard(halves(&render(false, 0, 3))),
        (true, true),
        "past the last input"
    );
    assert_eq!(
        heard(halves(&render(false, 1, 0))),
        (true, false),
        "the main bus's input"
    );
    assert_eq!(
        heard(halves(&render(true, 0, 0))),
        (true, true),
        "the track's own audio"
    );
    assert_eq!(
        heard(halves(&render(true, 1, 0))),
        (true, false),
        "main port 1"
    );
    assert_eq!(
        heard(halves(&render(true, 2, 0))),
        (false, true),
        "main port 2"
    );
    assert_eq!(
        heard(halves(&render(true, 3, 0))),
        (true, true),
        "main port past the last input"
    );
}

/// A version 7 Fruity Limiter state: `p`, the spare bank, editor bytes, sidechain input `key`, no flags.
fn limiter_slot(p: [i32; 18], key: i32) -> model::SlotPlugin {
    let mut v = vec![7];
    v.extend_from_slice(&p);
    v.extend_from_slice(&p);
    v.extend_from_slice(&[0, 0, 0, 0, key]);
    let mut state = crate::effects::state_of(&v);
    state.push(0);
    model::SlotPlugin {
        id: model::Id::NONE,
        name: "Fruity Limiter".into(),
        state,
    }
}

/// spec: audio/sidechain.md "Settings", "Sidechain input"; plugins/fruity-limiter-dsp.md: a Fruity Limiter on
/// insert 1 keyed from insert 2, which is routed into it at level 0 only (FL's "sidechain to this track"): its
/// compressor ducks insert 1 while insert 2 sounds and leaves it alone while insert 2 is silent.
#[test]
fn a_limiter_is_keyed_from_its_tracks_sidechain_input() {
    use crate::effects::dynamics::{COMP_RATIO, COMP_THRES, DEFAULTS, LIM_ATT};
    // Insert 1 plays quietly in both halves; insert 2 loud in the second.
    let mut p = insert_project();
    p.patterns[0].notes = vec![long_note(0, 96, 0), long_note(96, 96, 0)];
    p.channels[0].volume = 0.05;
    p.channels.push(Channel {
        index: 1,
        mixer_track: 2,
        ..channel()
    });
    p.mixer[2].routes = vec![1];
    p.mixer[2].send_levels = vec![(1, 0.0)];
    let mut lim = DEFAULTS;
    (lim[COMP_THRES], lim[COMP_RATIO], lim[LIM_ATT]) = (200, 1000, 0);
    let render = |key: i32, kick: bool| {
        let mut q = p.clone();
        q.mixer[1].slots[0] = Some(limiter_slot(lim, key));
        if kick {
            q.patterns[0].notes.push(Note {
                channel: 1,
                ..long_note(96, 96, 0)
            });
        }
        render_with(&q, false)
    };
    // The two beats (96 ticks at 130 BPM each), each note's first 4000 frames.
    let beat = (44100.0 * 60.0 / 130.0) as usize;
    let half = |x: &[f32]| (peak(&x[..8000], 0), peak(&x[2 * beat..2 * beat + 8000], 0));
    let own = render(0, true);
    let (a, b) = half(&own);
    assert!(
        a > 0.005 && (b - a).abs() < 0.001,
        "insert 1 alone is heard: {a} {b}"
    );
    // Keyed from a silent track: the compressor hears nothing, as the quiet own input it hears without a key.
    let silent = render(1, false);
    assert!(
        own.iter().zip(&silent).all(|(a, b)| (a - b).abs() < 1e-4),
        "a silent key"
    );
    // Keyed from the loud track: insert 1 drops while it sounds; numbers past the last input mean the last.
    for key in [1, 2, 7] {
        let keyed = half(&render(key, true));
        assert!(
            (keyed.0 - half(&own).0).abs() < 1e-4,
            "{key}: first half untouched: {keyed:?}"
        );
        assert!(
            keyed.1 < half(&own).1 * 0.75,
            "{key}: ducked: {keyed:?} {:?}",
            half(&own)
        );
    }
}

/// spec: audio/sidechain.md "Sidechain input": the input waits for the slots above the keyed one (a look-ahead),
/// minus how late its source already is; the inputs are counted in track order.
#[test]
fn a_sidechain_input_is_delayed_to_the_slot() {
    use crate::effects::dynamics::{DEFAULTS, LIM_ATT};
    let look = |p: &[i32; 18]| crate::effects::dynamics::Dynamics::new(44100.0, *p, 0).latency();
    let mut p = insert_project();
    p.mixer.push(model::MixerTrack::new(3));
    p.channels.push(Channel {
        index: 1,
        mixer_track: 2,
        ..channel()
    });
    p.mixer[2].routes = vec![1];
    p.mixer[3].routes = vec![1];
    let mut short = DEFAULTS;
    short[LIM_ATT] = 500;
    // Insert 1: an unkeyed limiter, then one keyed from input 2 (insert 3); insert 3 has its own short look-ahead.
    p.mixer[1].slots[0] = Some(limiter_slot(DEFAULTS, 0));
    p.mixer[1].slots[1] = Some(limiter_slot(DEFAULTS, 2));
    p.mixer[3].slots[0] = Some(limiter_slot(short, 0));
    let mut lib = SampleLibrary::new(None);
    let mut e = Engine::new(&p, &mut lib, 44100, PlayMode::Pattern(1));
    e.render_all(512);
    let keyed = &e.tracks[1].effects[1];
    assert_eq!(keyed.key, Some(3));
    // Insert 1 arrives as late as insert 3 leaves; the slot above adds its look-ahead.
    assert_eq!(keyed.key_pad.len(), look(&DEFAULTS));
    assert!(look(&short) > 0 && look(&short) < look(&DEFAULTS));
    assert_eq!(e.tracks[1].effects[0].key, None);
    assert!(e.key_out[3].is_some() && e.key_out[2].is_none());
}

/// spec: audio/sidechain.md "Settings": a track's inputs are the tracks routed into it, in track order.
#[test]
fn a_tracks_inputs_count_in_track_order() {
    let mut tracks: Vec<MixTrack> = (0..5).map(|_| MixTrack::unity()).collect();
    let route = |dest| Route {
        dest,
        gain: 0.0,
        glide: Glide::new(0.0),
        pad: pdc::Pad::default(),
    };
    tracks[4].routes = vec![route(1)];
    tracks[2].routes = vec![route(0), route(1)];
    assert_eq!(
        [1, 2, 3].map(|k| input(&tracks, 1, k)),
        [Some(2), Some(4), Some(4)]
    );
    assert_eq!(input(&tracks, 3, 1), None);
}

/// spec: audio/gain-laws.md "Panning law: Triangular": event 23 = 2 changes the channel pan and the mixer track
/// pan (the louder side stays at the centre level, the quieter one falls in a straight line); 0 or no event keeps
/// the circular laws. Heard end to end: a channel panned right 0.5 into an insert panned left 0.5.
#[test]
fn panning_law_triangular_moves_channel_and_mixer_pans() {
    let mut p = insert_project();
    p.channels[0].pan = 0.5;
    p.mixer[1].pan = Some(-0.5);
    let engine = |law: Option<u8>| {
        let mut q = p.clone();
        q.panning_law = law;
        Engine::new(
            &q,
            &mut SampleLibrary::new(None),
            44100,
            PlayMode::Pattern(1),
        )
    };
    let near = |a: f32, b: f64, tol: f64| (f64::from(a) - b).abs() < tol;
    // The channel: 0.7071 × (0.5, 1) of its volume under Triangular, cos / sin under Circular (also for 0).
    for (law, want) in [
        (
            Some(2),
            laws::channel_pan_law(0.5, laws::PanLaw::Triangular),
        ),
        (None, laws::channel_pan(0.5)),
        (Some(0), laws::channel_pan(0.5)),
    ] {
        let e = engine(law);
        let ch = &e.channels[0];
        let (l, r) = ch.gain(1.0, 0.0);
        assert!(
            near(l, ch.volume * want.0, 1e-6) && near(r, ch.volume * want.1, 1e-6),
            "{law:?}: {l} {r}"
        );
    }
    let c = laws::channel_pan(0.0).0;
    let (l, r) = laws::channel_pan_law(0.5, laws::PanLaw::Triangular);
    assert!((l / c - 0.5).abs() < 1e-12 && (r / c - 1.0).abs() < 1e-12);
    // The insert: [[L←L, L←R], [R←L, R←R]] = [[0.75, 0.25], [0, 0.5]] under Triangular, the measured circular
    // values otherwise.
    let m = engine(Some(2)).tracks[1].matrix;
    assert!(
        near(m[0][0], 0.75, 2e-4)
            && near(m[0][1], 0.25, 2e-4)
            && near(m[1][0], 0.0, 2e-4)
            && near(m[1][1], 0.5, 2e-4),
        "{m:?}"
    );
    let m = engine(None).tracks[1].matrix;
    assert!(
        near(m[0][0], 1.0068, 1e-4) && near(m[0][1], 0.2997, 1e-3) && near(m[1][1], 0.5412, 1e-4),
        "{m:?}"
    );
    // End to end: left over right at the loudest frame is (0.75 × 0.5 + 0.25 × 1) / (0.5 × 1) = 1.25 under
    // Triangular; circular gives (1.0068 × 0.4142 + 0.2997) / 0.5412.
    let ratio = |law: Option<u8>| {
        let mut q = p.clone();
        q.panning_law = law;
        let out = render_with(&q, false);
        let i = (0..out.len() / 2)
            .max_by(|&a, &b| out[2 * a + 1].abs().total_cmp(&out[2 * b + 1].abs()))
            .unwrap();
        f64::from(out[2 * i]) / f64::from(out[2 * i + 1])
    };
    assert!((ratio(Some(2)) - 1.25).abs() < 1e-3, "{}", ratio(Some(2)));
    let (cl, cr) = laws::channel_pan(0.5);
    let m = engine(None).tracks[1].matrix;
    let circular = (f64::from(m[0][0]) * cl + f64::from(m[0][1]) * cr) / (f64::from(m[1][1]) * cr);
    assert!(
        (ratio(None) - circular).abs() < 1e-3,
        "{} {circular}",
        ratio(None)
    );
}

/// spec: audio/mixer.md "Fader matrix": polarity flips the sign, swap exchanges the outputs, separation merges.
#[test]
fn polarity_swap_and_separation() {
    let p = insert_project();
    let base = render_with(&p, false);
    let mut q = p.clone();
    q.mixer[1].polarity = true;
    let flipped = render_with(&q, false);
    assert!(
        base.iter().zip(&flipped).all(|(a, b)| (a + b).abs() < 1e-6),
        "polarity"
    );
    // Swap exchanges the outputs after pan: a track panned hard left with the swap sounds on the right only.
    let m = MixTrack {
        swap: true,
        ..MixTrack::unity()
    }
    .compute_matrix();
    assert!(
        m[0][0].abs() < 1e-6 && m[1][1].abs() < 1e-6 && m[0][1] > 0.5 && m[1][0] > 0.5,
        "swapped: {m:?}"
    );
    let left = MixTrack {
        pan: -6400,
        ..MixTrack::unity()
    }
    .compute_matrix();
    let m = MixTrack {
        pan: -6400,
        swap: true,
        ..MixTrack::unity()
    }
    .compute_matrix();
    assert!(
        m[0].iter().all(|g| g.abs() < 1e-9),
        "left output silent: {m:?}"
    );
    assert_eq!(m[1], left[0], "the right output is the old left output");
    // A positive separation merges: fully mono at 64 (spec: audio/mixer.md).
    let mut t = MixTrack {
        sep: 64,
        ..MixTrack::unity()
    };
    let m = t.compute_matrix();
    assert!(
        (m[0][0] - m[0][1]).abs() < 1e-6 && (m[1][0] - m[1][1]).abs() < 1e-6,
        "merged: {m:?}"
    );
    t.sep = 0;
    let m = t.compute_matrix();
    assert!(
        m[0][1].abs() < 1e-6 && m[1][0].abs() < 1e-6,
        "original: {m:?}"
    );
}
/// Master main volume applies the exact same gain curve to both real-time playback and offline export,
/// so offline export matches the real-time Master output and scales tail length accordingly.
#[test]
fn main_volume_scales_playback_and_export_equally() {
    let mut base = insert_project();
    base.patterns[0].notes[0] = long_note(300, 80, 0);
    let at = |v: u16| Project {
        main_volume: Some(v),
        ..base.clone()
    };
    let unity = render(&base);
    for v in [1u16, 800, 6400, 16000] {
        let out = render(&at(v));
        let g = dsp::level::curve(f32::from(v) * dsp::level::R12800);
        let n = out.len().min(unity.len());
        assert!(
            out[..n]
                .iter()
                .zip(&unity[..n])
                .all(|(x, y)| (y * g - x).abs() < 1e-5),
            "main volume {v}: export scaled by {g}"
        );
    }
    assert!(render(&at(1)).len() <= unity.len() && render(&at(16000)).len() >= unity.len());
    assert!(
        render(&at(1)).len() < unity.len(),
        "a tiny gain ends the file sooner"
    );
    // Real-time playback and offline export produce matching Master output at non-unity main volume.
    let live = |p: &Project| {
        let mut lib = SampleLibrary::new(None);
        let mut e = Engine::new(p, &mut lib, 44100, PlayMode::Pattern(1));
        let mut buf = vec![0.0f32; 8192];
        e.process(&mut buf);
        buf
    };
    let early = insert_project();
    let p_half = Project {
        main_volume: Some(6400),
        ..early.clone()
    };
    let (a, b) = (live(&early), live(&p_half));
    let g = dsp::level::curve(6400.0 * dsp::level::R12800);
    assert!(peak(&a, 0) > 0.01);
    assert!(
        a.iter().zip(&b).all(|(x, y)| (x * g - y).abs() < 1e-6),
        "playback scaled by {g}"
    );
    let exp_half = render(&p_half);
    let n = b.len().min(exp_half.len());
    assert!(
        b[..n]
            .iter()
            .zip(&exp_half[..n])
            .all(|(x, y)| (x - y).abs() < 2e-5),
        "playback vs export parity"
    );
}

/// spec: audio/voice-levels.md "The channel's levels": the root note, fine tune and main pitch (when the channel
/// follows it) move the channel's pitch; the note's fine pitch is the voice's own offset.
#[test]
fn root_fine_tune_and_main_pitch_set_the_channel_pitch() {
    let rate_of = |p: &Project| {
        let mut lib = SampleLibrary::new(None);
        let e = Engine::new(p, &mut lib, 44100, PlayMode::Pattern(1));
        e.channels[0].base_rate / e.channels[0].src_ratio
    };
    let base = project(vec![long_note(0, 96, 0)], vec![]);
    assert!((rate_of(&base) - 1.0).abs() < 1e-9);
    let mut p = base.clone();
    p.channels[0].misc.root = 72;
    assert!(
        (rate_of(&p) - 0.5).abs() < 1e-9,
        "root an octave up plays an octave down"
    );
    let mut p = base.clone();
    p.channels[0].misc.fine = 100;
    assert!(
        (rate_of(&p) - 2f64.powf(1.0 / 12.0)).abs() < 1e-6,
        "fine tune in cents"
    );
    let mut p = base.clone();
    p.main_pitch = Some(1200);
    assert!((rate_of(&p) - 2.0).abs() < 1e-9, "main pitch");
    p.channels[0].misc.main_pitch = false;
    assert!(
        (rate_of(&p) - 1.0).abs() < 1e-9,
        "the switch cleared: no main pitch"
    );
    let mut p = base.clone();
    p.patterns[0].notes[0].fine_pitch = 220;
    let mut lib = SampleLibrary::new(None);
    let e = Engine::new(&p, &mut lib, 44100, PlayMode::Pattern(1));
    assert!(
        (e.triggers[0].rate - 2f64.powf(1000.0 / 1200.0)).abs() < 1e-9,
        "fine pitch 220 = +1000 cents"
    );
    assert!(
        (e.channels[0].base_rate / e.channels[0].src_ratio - 1.0).abs() < 1e-9,
        "the channel is not moved"
    );
}

// spec: ui/metronome.md §4
fn metronome_on() -> std::sync::Arc<crate::metronome::Switch> {
    let sw = std::sync::Arc::new(crate::metronome::Switch::default());
    sw.set_on(true);
    sw.set_sound(crate::metronome::Sound::Beep);
    sw
}

/// Frames where sound starts after at least 100 silent ones, with the peak of the next 5 ms.
fn click_onsets(out: &[f32], rate: u32) -> Vec<(u64, f32)> {
    let left: Vec<f32> = out.as_chunks::<2>().0.iter().map(|f| f[0]).collect();
    let mut v = Vec::new();
    let mut last: Option<usize> = None;
    for (i, &s) in left.iter().enumerate() {
        if s.abs() < 1e-6 {
            continue;
        }
        if last.is_none_or(|l| i - l > 100) {
            let n = (rate / 200) as usize;
            v.push((
                i as u64,
                left[i..(i + n).min(left.len())]
                    .iter()
                    .fold(0.0f32, |m, x| m.max(x.abs())),
            ));
        }
        last = Some(i);
    }
    v
}

#[test]
fn metronome_clicks_every_beat_of_a_playing_pattern_and_accents_the_bar() {
    // An empty pattern in 3/4 loops a bar of three beats: accented, plain, plain, accented, ...
    let mut p = project(vec![], vec![]);
    p.bar = Some((3, 4));
    p.mixer = (0..2).map(model::MixerTrack::new).collect();
    let mut lib = SampleLibrary::new(None);
    let rate = 48000;
    let mut e = Engine::new(&p, &mut lib, rate, PlayMode::Pattern(1));
    e.set_looping(true);
    e.set_metronome(metronome_on());
    // Three seconds: seven beats.
    let mut out = vec![0.0; 2 * rate as usize * 3];
    e.process(&mut out);
    let on = click_onsets(&out, rate);
    // 130 BPM: a beat every 0.4615 s. Ticks are whole samples (the loop restarts the clock) and a sine's first
    // sample is 0, so an onset is within a few frames of the beat's exact time.
    let beats: Vec<u64> = (0..7)
        .map(|b| crate::clock::Clock::frame_of_tick(rate, 96, 130.0, 96 * b))
        .collect();
    assert_eq!(on.len(), beats.len(), "{on:?}");
    for ((f, _), b) in on.iter().zip(&beats) {
        assert!(f.abs_diff(*b) <= 3, "{f} vs beat {b}");
    }
    let accented: Vec<bool> = on.iter().map(|o| o.1 > on[1].1 * 1.3).collect();
    assert_eq!(accented, [true, false, false, true, false, false, true]);
}

// spec: ui/tempo-tapper.md §6
#[test]
fn a_held_nudge_runs_playback_two_percent_slower_or_faster() {
    use std::sync::atomic::{AtomicI8, Ordering};
    // A pattern long enough not to end or loop (a note at bar 6 on a channel switched off).
    let mut p = project(
        vec![Note {
            length: 96,
            ..Note::step(0, 1904)
        }],
        vec![],
    );
    p.channels[0].enabled = false;
    let ticks = |n: i8| {
        let mut e = Engine::new(
            &p,
            &mut SampleLibrary::new(None),
            48000,
            PlayMode::Pattern(1),
        );
        let flag = std::sync::Arc::new(AtomicI8::new(n));
        e.set_nudge(flag.clone());
        let mut out = vec![0.0; 2 * 48000 * 4];
        e.process(&mut out);
        let held = e.tick_position();
        // Let go: the ticks after run at the tempo again.
        flag.store(0, Ordering::Relaxed);
        e.process(&mut out);
        (held, e.tick_position() - held)
    };
    // Four seconds at 130 BPM, PPQ 96: 832 ticks; 2 % fewer or more while nudged (the first tick runs before the
    // nudge takes hold), then 832 again.
    let ((slow, slow_after), (plain, _), (fast, fast_after)) = (ticks(-1), ticks(0), ticks(1));
    assert!((plain - 832.0).abs() < 2.0, "{plain}");
    assert!(
        (slow / plain - 0.98).abs() < 0.003 && (fast / plain - 1.02).abs() < 0.003,
        "{slow} {plain} {fast}"
    );
    assert!(
        (slow_after - plain).abs() < 2.0 && (fast_after - plain).abs() < 2.0,
        "{slow_after} {fast_after}"
    );
}

// spec: ui/tempo-menu.md "Half speed"
#[test]
fn half_speed_runs_playback_at_half_the_tempo() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let mut p = project(
        vec![Note {
            length: 96,
            ..Note::step(0, 1904)
        }],
        vec![],
    );
    p.channels[0].enabled = false;
    let mut e = Engine::new(
        &p,
        &mut SampleLibrary::new(None),
        48000,
        PlayMode::Pattern(1),
    );
    let flag = std::sync::Arc::new(AtomicBool::new(true));
    e.set_half_speed(flag.clone());
    let mut out = vec![0.0; 2 * 48000 * 4];
    e.process(&mut out);
    let halved = e.tick_position();
    // Switched off: the ticks after run at the tempo again.
    flag.store(false, Ordering::Relaxed);
    e.process(&mut out);
    let after = e.tick_position() - halved;
    // Four seconds at 130 BPM, PPQ 96: 832 ticks, half of them at half speed (the first tick runs before it takes
    // hold).
    assert!((halved - 416.0).abs() < 2.0, "{halved}");
    assert!((after - 832.0).abs() < 2.0, "{after}");
}

/// The clicks of three seconds of `p`'s pattern 1, looping, and which of them are accented.
fn pattern_clicks(p: &Project, rate: u32) -> (Vec<(u64, f32)>, Vec<bool>) {
    let mut lib = SampleLibrary::new(None);
    let mut e = Engine::new(p, &mut lib, rate, PlayMode::Pattern(1));
    e.set_looping(true);
    e.set_metronome(metronome_on());
    let mut out = vec![0.0; 2 * rate as usize * 3];
    e.process(&mut out);
    let on = click_onsets(&out, rate);
    let accented = on.iter().map(|o| o.1 > on[1].1 * 1.3).collect();
    (on, accented)
}

// spec: ui/metronome.md §4, audio/song-structure.md "Time signatures and a pattern's length"
#[test]
fn metronome_follows_the_patterns_time_signature_markers() {
    use model::TimeMarker;
    let sig = |position: u32, n: u8, d: u8| TimeMarker {
        kind: TimeMarker::SIGNATURE,
        numerator: n,
        denominator: d,
        ..TimeMarker::new(position, &format!("{n}/{d}"))
    };
    let rate = 48000;
    let mut p = project(vec![], vec![]);
    p.mixer = (0..2).map(model::MixerTrack::new).collect();
    // A 4/4 project whose pattern is in 3/4: the accent comes every third beat, as in a 3/4 project.
    p.patterns[0].markers = vec![sig(0, 3, 4)];
    let (on, accented) = pattern_clicks(&p, rate);
    assert_eq!(on.len(), 7, "{on:?}");
    assert_eq!(accented, [true, false, false, true, false, false, true]);
    // 6/8: a click every eighth (48 ticks at 130 quarters a minute), accented every sixth; its bar loops.
    p.patterns[0].markers = vec![sig(0, 6, 8)];
    let (on, accented) = pattern_clicks(&p, rate);
    let beats: Vec<u64> = (0..13)
        .map(|b| crate::clock::Clock::frame_of_tick(rate, 96, 130.0, 48 * b))
        .collect();
    assert_eq!(on.len(), beats.len(), "{on:?}");
    for ((f, _), b) in on.iter().zip(&beats) {
        assert!(f.abs_diff(*b) <= 3, "{f} vs beat {b}");
    }
    assert_eq!(accented, (0..13).map(|b| b % 6 == 0).collect::<Vec<_>>());
    // A marker later in the pattern starts a bar there: 4/4 for a bar, then 2/4 (a note to 2:3 on a channel switched off makes it six beats).
    p.patterns[0].markers = vec![sig(384, 2, 4)];
    p.patterns[0].notes = vec![Note {
        length: 96,
        ..Note::step(0, 480)
    }];
    p.channels[0].enabled = false;
    let (_, accented) = pattern_clicks(&p, rate);
    assert_eq!(&accented[..6], [true, false, false, false, true, false]);
    // Arrangement markers play no part in pattern mode.
    p.patterns[0].markers.clear();
    p.arrangements = vec![model::Arrangement {
        markers: vec![sig(0, 3, 4)],
        ..Default::default()
    }];
    let (_, accented) = pattern_clicks(&p, rate);
    assert_eq!(&accented[..5], [true, false, false, false, true]);
}

// spec: ui/recording.md §3
#[test]
fn a_count_in_holds_the_position_and_clicks_with_the_metronome_off() {
    // 3/4, one bar: three clicks (accented, plain, plain) while the position stays at 0, then playback moves on
    // and, the switch being off, clicks no more.
    let mut p = project(vec![], vec![]);
    p.bar = Some((3, 4));
    p.mixer = (0..2).map(model::MixerTrack::new).collect();
    let mut lib = SampleLibrary::new(None);
    let rate = 48000;
    let mut e = Engine::new(&p, &mut lib, rate, PlayMode::Pattern(1));
    e.set_looping(true);
    let off = metronome_on();
    off.set_on(false);
    e.set_metronome(off);
    e.set_count_in(1);
    assert_eq!(e.counting_in(), 3 * 96);
    let mut out = vec![0.0; 2 * rate as usize];
    e.process(&mut out);
    assert_eq!(e.tick_position(), 0.0, "held through the count-in");
    let mut more = vec![0.0; 2 * rate as usize * 2];
    e.process(&mut more);
    out.extend(more);
    assert_eq!(e.counting_in(), 0);
    assert!(e.tick_position() > 0.0, "playing again");
    let on = click_onsets(&out, rate);
    let beats: Vec<u64> = (0..3)
        .map(|b| crate::clock::Clock::frame_of_tick(rate, 96, 130.0, 96 * b))
        .collect();
    assert_eq!(on.len(), 3, "{on:?}");
    for ((f, _), b) in on.iter().zip(&beats) {
        assert!(f.abs_diff(*b) <= 3, "{f} vs beat {b}");
    }
    assert!(on[0].1 > on[1].1 * 1.3 && on[1].1 < on[2].1 * 1.3);
}

// spec: ui/recording.md §4
#[test]
fn run_on_plays_past_the_loop_end_while_set() {
    let mut p = project(vec![], vec![]);
    p.mixer = (0..2).map(model::MixerTrack::new).collect();
    let mut lib = SampleLibrary::new(None);
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    e.set_looping(true);
    let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    e.set_run_on(flag.clone());
    // Three seconds at 130 BPM: past the one-bar pattern's end (1.85 s).
    let mut out = vec![0.0; 2 * 48000 * 3];
    e.process(&mut out);
    assert!(e.tick_position() > 384.0, "ran on: {}", e.tick_position());
    assert!(!e.finished());
    flag.store(false, std::sync::atomic::Ordering::Relaxed);
    let mut out = vec![0.0; 2 * 4800];
    e.process(&mut out);
    assert!(
        e.tick_position() < 384.0,
        "back to the start: {}",
        e.tick_position()
    );
}

#[test]
fn metronome_clicks_every_beat_of_the_bar_at_the_tempo() {
    // 3/8 at 130 BPM: a click on every eighth (48 ticks), still 60 / 130 s apart, accented every three.
    let mut p = project(vec![], vec![]);
    p.bar = Some((3, 2));
    p.mixer = (0..2).map(model::MixerTrack::new).collect();
    let mut lib = SampleLibrary::new(None);
    let rate = 48000;
    let mut e = Engine::new(&p, &mut lib, rate, PlayMode::Pattern(1));
    e.set_looping(true);
    e.set_metronome(metronome_on());
    let mut out = vec![0.0; 2 * rate as usize * 3];
    e.process(&mut out);
    let on = click_onsets(&out, rate);
    let beats: Vec<u64> = (0..7)
        .map(|b| (f64::from(rate) * 60.0 / 130.0 * b as f64).round() as u64)
        .collect();
    assert_eq!(on.len(), beats.len(), "{on:?}");
    for ((f, _), b) in on.iter().zip(&beats) {
        assert!(f.abs_diff(*b) <= 3, "{f} vs beat {b}");
    }
    let accented: Vec<bool> = on.iter().map(|o| o.1 > on[1].1 * 1.3).collect();
    assert_eq!(accented, [true, false, false, true, false, false, true]);
}

/// spec: audio/timing.md "The tempo counts the bar's beats": a tick lasts `60 / (tempo × steps / 4) / PPQ`
/// seconds, so in 3/8 (2 steps per beat) a note a quarter note in plays twice as late as in 4/4, and in 3/2 (8
/// steps) half as late.
#[test]
fn notes_play_at_the_bars_beat() {
    for (bar, tempo) in [(None, 130.0), (Some((3, 2)), 65.0), (Some((3, 8)), 260.0)] {
        let mut p = project(vec![Note::step(0, 96), Note::step(0, 192)], vec![]);
        p.bar = bar;
        p.channels[0].kind = ChannelKind::Plugin;
        let mut lib = SampleLibrary::default();
        let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
        let probe = Arc::new(std::sync::Mutex::new(Probe {
            log: vec![],
            held: vec![],
            at: 0,
        }));
        e.set_instrument(0, probe.clone());
        let mut out = vec![0.0f32; 512 * 2];
        for _ in 0..400 {
            e.process(&mut out);
        }
        let ons: Vec<u64> = probe
            .lock()
            .unwrap()
            .log
            .iter()
            .filter(|l| l.1)
            .map(|l| l.0)
            .collect();
        assert_eq!(
            ons[0],
            laws::tick_to_frame(96.0, 96, tempo, 48000),
            "{bar:?} {ons:?}"
        );
        assert_eq!(
            ons[1],
            laws::tick_to_frame(192.0, 96, tempo, 48000),
            "{bar:?} {ons:?}"
        );
    }
}

#[test]
fn metronome_is_never_in_an_export_and_follows_the_master_track() {
    let mut p = project(vec![], vec![]);
    p.mixer = (0..2).map(model::MixerTrack::new).collect();
    let mut lib = SampleLibrary::new(None);
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    e.set_metronome(metronome_on());
    let mut out = Vec::new();
    e.render_ticks(400, &mut out);
    assert!(out.iter().all(|&s| s == 0.0), "an export never clicks");
    // The master track muted: playback is silent too.
    p.mixer[0].enabled = false;
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    e.set_looping(true);
    e.set_metronome(metronome_on());
    let mut out = vec![0.0; 2 * 48000];
    e.process(&mut out);
    assert!(out.iter().all(|&s| s == 0.0), "muted master");
}

/// Settings > Audio "Metronome track": the clicks enter that insert track, so muting it silences them; a track the
/// project does not have (or the hidden last one) is the master. The count-in and a tap go the same way.
#[test]
fn metronome_enters_its_mixer_track() {
    let mut p = project(vec![], vec![]);
    p.mixer = (0..4).map(model::MixerTrack::new).collect();
    let mut lib = SampleLibrary::new(None);
    let play = |p: &Project, lib: &mut SampleLibrary, track: u16| {
        let sw = metronome_on();
        sw.set_track(track);
        let mut e = Engine::new(p, lib, 48000, PlayMode::Pattern(1));
        e.set_looping(true);
        e.set_metronome(sw);
        let mut out = vec![0.0; 2 * 48000];
        e.process(&mut out);
        out
    };
    assert!(
        play(&p, &mut lib, 2).iter().any(|&s| s != 0.0),
        "insert 2 goes on to the master"
    );
    p.mixer[2].enabled = false;
    assert!(
        play(&p, &mut lib, 2).iter().all(|&s| s == 0.0),
        "insert 2 muted"
    );
    assert!(
        play(&p, &mut lib, 1).iter().any(|&s| s != 0.0),
        "another track"
    );
    for missing in [3, 9] {
        assert!(
            play(&p, &mut lib, missing).iter().any(|&s| s != 0.0),
            "track {missing}: the master"
        );
    }
    // The count-in (the switch off: it clicks anyway) and a tap.
    for (track, heard) in [(2, false), (0, true)] {
        let sw = metronome_on();
        sw.set_on(false);
        sw.set_track(track);
        let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
        e.set_metronome(sw);
        e.set_count_in(1);
        let mut out = vec![0.0; 2 * 48000];
        e.process(&mut out);
        assert_eq!(
            out.iter().any(|&s| s != 0.0),
            heard,
            "count-in into track {track}"
        );
    }
    let sw = metronome_on();
    sw.set_track(2);
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    e.set_metronome(sw.clone());
    e.clear_schedule();
    e.tap_click(true, 0);
    let mut out = vec![0.0; 2 * 2000];
    e.process(&mut out);
    assert!(out.iter().all(|&s| s == 0.0), "a tap into muted insert 2");
    sw.set_track(0);
    e.tap_click(true, 0);
    e.process(&mut out);
    assert!(out.iter().any(|&s| s != 0.0), "a tap into the master");
}

// spec: ui/tempo-tapper.md §8
#[test]
fn a_tap_clicks_on_a_stream_of_live_notes_and_carries_over_a_rebuild() {
    let p = project(vec![], vec![]);
    let mut lib = SampleLibrary::new(None);
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    e.clear_schedule();
    assert!(e.finished());
    e.tap_click(true, 0);
    assert!(!e.finished(), "a click keeps a stream of live notes going");
    let mut out = vec![0.0; 2 * 240];
    e.process(&mut out);
    let on = click_onsets(&out, 48000);
    assert_eq!(on.len(), 1);
    assert!(
        on[0].0 < 2 && (on[0].1 - 1.0).abs() < 0.05,
        "accented Tick from the start: {on:?}"
    );
    // The tempo changes while it sounds: the rebuilt engine plays the rest of it.
    let mut p2 = p.clone();
    p2.tempo = Some(90.0);
    let mut e2 = Engine::new(&p2, &mut lib, 48000, PlayMode::Pattern(1));
    e2.clear_schedule();
    e2.continue_from(&mut e);
    let mut rest = vec![0.0; 2 * 2000];
    e2.process(&mut rest);
    assert!(rest.iter().any(|&s| s != 0.0));
    assert!(e2.finished(), "silent again once the click is over");
}

/// A device's inputs held at fixed levels.
struct Held(Vec<f32>);

impl DeviceInput for Held {
    fn channels(&self) -> usize {
        self.0.len()
    }
    fn read(&mut self, out: &mut [f32]) {
        for f in out.chunks_exact_mut(self.0.len()) {
            f.copy_from_slice(&self.0);
        }
    }
}

/// Plays `p` for a second on a device of `pairs` output pairs whose two inputs hold `inputs`; the last frame.
fn on_device(p: &Project, pairs: usize, inputs: [f32; 2]) -> Vec<f32> {
    let mut lib = SampleLibrary::new(None);
    let mut e = Engine::new(p, &mut lib, 48000, PlayMode::Pattern(1));
    e.set_looping(true);
    e.set_device(pairs, Some(Box::new(Held(inputs.to_vec()))));
    assert_eq!(e.width(), 2 * pairs);
    let mut out = vec![0.0; 2 * pairs * 48000];
    e.process(&mut out);
    out[out.len() - 2 * pairs..].to_vec()
}

/// What the armed tracks hand to the recorder: every push, in order.
#[derive(Default)]
struct Takes(std::sync::Mutex<Vec<(usize, Vec<f32>)>>);

impl RecordTap for Takes {
    fn push(&self, track: usize, _: u64, frames: &[f32]) {
        self.0.lock().unwrap().push((track, frames.to_vec()));
    }
}

/// Records a second of `p` on a device with `inputs` held: the pushes per track (frames), and the last frame
/// track 1 took (L, R).
fn record_takes(
    p: &Project,
    inputs: [f32; 2],
    count_in: u32,
) -> (Vec<(usize, usize)>, Option<[f32; 2]>) {
    let mut lib = SampleLibrary::new(None);
    let mut e = Engine::new(p, &mut lib, 48000, PlayMode::Pattern(1));
    e.set_looping(true);
    e.set_device(1, Some(Box::new(Held(inputs.to_vec()))));
    let takes = Arc::new(Takes::default());
    e.set_record_tap(Some(takes.clone()));
    e.set_count_in(count_in);
    let mut out = vec![0.0; 2 * 48000];
    e.process(&mut out);
    let got = takes.0.lock().unwrap();
    let mut frames: Vec<(usize, usize)> = Vec::new();
    for (t, f) in got.iter() {
        match frames.iter_mut().find(|(k, _)| k == t) {
            Some(e) => e.1 += f.len() / 2,
            None => frames.push((*t, f.len() / 2)),
        }
    }
    let last = got
        .iter()
        .rev()
        .find(|(t, _)| *t == 1)
        .map(|(_, f)| [f[f.len() - 2], f[f.len() - 1]]);
    (frames, last)
}

// spec: audio/track-io.md §2.5: only armed tracks record, each where its record source says.
#[test]
fn armed_tracks_record_at_their_source() {
    let (frames, _) = record_takes(&io_project(0, model::MONITOR_ARMED, false), [0.5, 0.25], 0);
    assert!(frames.is_empty(), "nothing armed: {frames:?}");
    // External input only: the input as it came in, heard or not.
    let mut p = io_project(0, model::MONITOR_OFF, true);
    p.mixer[1].rec_source = model::REC_EXTERNAL;
    let (frames, last) = record_takes(&p, [0.5, 0.25], 0);
    assert_eq!(frames.len(), 1, "track 1 alone: {frames:?}");
    assert!(
        frames[0].0 == 1 && frames[0].1 >= 47000,
        "a second of it: {frames:?}"
    );
    assert_eq!(last, Some([0.5, 0.25]));
    // In 2 alone: on both sides.
    p.mixer[1].audio_in = 2;
    assert_eq!(record_takes(&p, [0.5, 0.25], 0).1, Some([0.25, 0.25]));
    // External and mixer input, heard: the input once, not twice.
    let mut p = io_project(0, model::MONITOR_ARMED, true);
    p.mixer[1].rec_source = 1;
    assert_eq!(record_takes(&p, [0.5, 0.25], 0).1, Some([0.5, 0.25]));
    // Post level and panning: after the fader.
    p.mixer[1].rec_source = 4;
    p.mixer[1].volume = Some(0.4);
    let [l, r] = record_takes(&p, [0.5, 0.25], 0).1.unwrap();
    assert!(l > 0.0 && l < 0.4 && r < 0.2, "faded: {l} {r}");
    // Post EQ (the default): before the fader.
    p.mixer[1].rec_source = model::REC_POST_EQ;
    assert_eq!(record_takes(&p, [0.5, 0.25], 0).1, Some([0.5, 0.25]));
    // No input and Post EQ: what reaches the track (silence here), still a take.
    p.mixer[1].audio_in = -1;
    let (frames, last) = record_takes(&p, [0.5, 0.25], 0);
    assert!(
        frames.len() == 1 && last == Some([0.0, 0.0]),
        "{frames:?} {last:?}"
    );
}

// spec: audio/track-io.md §2.5: a count-in records nothing.
#[test]
fn a_count_in_is_not_recorded() {
    let mut p = io_project(0, model::MONITOR_ARMED, true);
    p.tempo = Some(60.0);
    let (frames, _) = record_takes(&p, [0.5, 0.25], 1);
    assert!(
        frames.is_empty(),
        "a bar at 60 BPM outlasts the second: {frames:?}"
    );
}

fn io_project(input: i32, monitor: u8, armed: bool) -> Project {
    let mut p = project(vec![], vec![]);
    p.mixer = (0..3).map(model::MixerTrack::new).collect();
    (p.mixer[1].audio_in, p.mixer[1].monitor, p.mixer[1].armed) = (input, monitor, armed);
    p
}

// spec: audio/track-io.md §1 "Signal", §2.1: a pair is heard left / right, one input alone on both sides.
#[test]
fn a_monitored_input_reaches_the_master() {
    let f = on_device(&io_project(0, model::MONITOR_ON, false), 1, [0.5, 0.0]);
    assert!(f[0] > 0.1 && f[1].abs() < 1e-6, "the pair: {f:?}");
    let f = on_device(&io_project(2, model::MONITOR_ON, false), 1, [0.0, 0.5]);
    assert!(
        f[0] > 0.1 && (f[0] - f[1]).abs() < 1e-6,
        "In 2 on both sides: {f:?}"
    );
    assert!(
        on_device(&io_project(-1, model::MONITOR_ON, false), 1, [0.5, 0.5])
            .iter()
            .all(|&s| s == 0.0),
        "(none)"
    );
    let mut muted = io_project(0, model::MONITOR_ON, false);
    muted.mixer[1].enabled = false;
    assert!(
        on_device(&muted, 1, [0.5, 0.5]).iter().all(|&s| s == 0.0),
        "muted"
    );
}

// spec: audio/track-io.md §1 "Monitor external input".
#[test]
fn monitoring_follows_the_setting_and_the_arm() {
    let heard = |monitor, armed| {
        on_device(&io_project(0, monitor, armed), 1, [0.5, 0.5])
            .iter()
            .any(|&s| s != 0.0)
    };
    assert_eq!(
        [
            heard(model::MONITOR_OFF, false),
            heard(model::MONITOR_OFF, true)
        ],
        [false, false]
    );
    assert_eq!(
        [
            heard(model::MONITOR_ARMED, false),
            heard(model::MONITOR_ARMED, true)
        ],
        [false, true]
    );
    assert_eq!(
        [
            heard(model::MONITOR_ON, false),
            heard(model::MONITOR_ON, true)
        ],
        [true, true]
    );
}

// spec: audio/track-io.md §1 "Signal": a direct output plays besides the routing; the master's (none) silences it.
#[test]
fn direct_outputs_play_on_their_pair() {
    let mut p = io_project(0, model::MONITOR_ON, false);
    p.mixer[1].audio_out = 1;
    let f = on_device(&p, 2, [0.5, 0.5]);
    assert!(
        f[0] > 0.1 && f[2] > 0.1,
        "the master on pair 1, the track on pair 2: {f:?}"
    );
    // Both faders at unity: the master hears the track as the pair does.
    assert!((f[0] - f[2]).abs() < 1e-5, "both at unity: {f:?}");
    p.mixer[0].audio_out = -1;
    let f = on_device(&p, 2, [0.5, 0.5]);
    assert!(f[0] == 0.0 && f[1] == 0.0 && f[2] > 0.1, "{f:?}");
    // A pair the device does not have plays nowhere.
    p.mixer[1].audio_out = 5;
    assert!(on_device(&p, 2, [0.5, 0.5]).iter().all(|&s| s == 0.0));
    p.mixer[1].enabled = false;
    p.mixer[1].audio_out = 1;
    assert!(
        on_device(&p, 2, [0.5, 0.5]).iter().all(|&s| s == 0.0),
        "muted"
    );
}

#[test]
fn input_numbers_are_pairs_then_single_inputs() {
    assert_eq!(
        (0..7).map(|n| input_channels(n, 4)).collect::<Vec<_>>(),
        [
            Some((0, 1)),
            Some((2, 3)),
            Some((0, 0)),
            Some((1, 1)),
            Some((2, 2)),
            Some((3, 3)),
            None
        ]
    );
    assert_eq!(
        [
            input_channels(-1, 4),
            input_channels(0, 0),
            input_channels(0, 1)
        ],
        [None, None, Some((0, 0))]
    );
}

/// A multi-output instrument: a constant on its main output and another on each extra one, with a delay it reports.
struct Outs {
    levels: Vec<f32>,
    delay: u32,
}

impl crate::Instrument for Outs {
    fn note_on(&mut self, _offset: u32, _key: u8, _velocity: f32) {}
    fn note_off(&mut self, _offset: u32, _key: u8) {}
    fn process(&mut self, _rate: u32, l: &mut [f32], r: &mut [f32]) {
        l.fill(self.levels[0]);
        r.fill(self.levels[0]);
    }
    fn extra_outputs(&self) -> usize {
        self.levels.len() - 1
    }
    fn process_extra(&mut self, rate: u32, l: &mut [f32], r: &mut [f32], extra: &mut [f32]) {
        self.process(rate, l, r);
        for (k, side) in extra.chunks_mut(l.len()).enumerate() {
            side.fill(self.levels.get(k / 2 + 1).copied().unwrap_or(0.0));
        }
    }
    fn active(&self) -> bool {
        true
    }
    fn reported_delay(&self) -> u32 {
        self.delay
    }
}

fn outs_engine(channels: usize, delay: u32) -> (Engine, Vec<Arc<std::sync::Mutex<Outs>>>) {
    let mut p = project(vec![long_note(0, 96, 0)], vec![]);
    p.channels = (0..channels)
        .map(|i| Channel {
            index: i as u16,
            kind: ChannelKind::Plugin,
            mixer_track: 1 + i as u16,
            ..channel()
        })
        .collect();
    p.mixer = (0..6).map(model::MixerTrack::new).collect();
    let mut lib = SampleLibrary::default();
    let mut e = Engine::new(&p, &mut lib, 48000, PlayMode::Pattern(1));
    e.set_looping(true);
    let insts: Vec<_> = (0..channels)
        .map(|i| {
            Arc::new(std::sync::Mutex::new(Outs {
                levels: vec![0.25, 0.5, 0.125],
                delay: if i == 0 { delay } else { 0 },
            }))
        })
        .collect();
    for (i, inst) in insts.iter().enumerate() {
        e.set_instrument(i, inst.clone());
    }
    (e, insts)
}

fn track_peaks(e: &mut Engine) -> Vec<f32> {
    let mut out = vec![0.0f32; 512 * 2];
    for _ in 0..20 {
        e.process(&mut out);
    }
    let mut peaks = Vec::new();
    e.take_track_peaks(&mut peaks);
    peaks.iter().map(|p| p[0]).collect()
}

#[test]
fn muted_mixer_track_meters_without_routing_audio() {
    let (mut e, _) = outs_engine(1, 0);
    let mut out = vec![0.0; 1024];
    e.process(&mut out);
    assert!(out.iter().any(|v| v.abs() > 0.01));
    e.apply_edit(LiveEdit::MixerEnabled(1, false));
    for _ in 0..20 {
        e.process(&mut out);
    }
    assert!(out.iter().all(|v| v.abs() < 1e-6), "muted output");
    e.take_track_peaks(&mut Vec::new());
    let peaks = track_peaks(&mut e);
    assert!(
        peaks[1] > 0.01 && peaks[0] < 1e-6,
        "post-fader meter only: {peaks:?}"
    );
    e.apply_edit(LiveEdit::MixerEnabled(1, true));
    for _ in 0..20 {
        e.process(&mut out);
    }
    assert!(
        out.iter().any(|v| v.abs() > 0.01),
        "original route restored"
    );
}

/// spec: audio/multi-output.md: an instrument's extra output with port N plays into the mixer track N after the
/// channel's own, with the channel's levels; one with port 0 goes nowhere, nor does one past the last track.
#[test]
fn extra_outputs_play_into_the_tracks_after_the_channels() {
    let (mut e, _insts) = outs_engine(1, 0);
    let alone = track_peaks(&mut e);
    assert!(alone[1] > 0.01, "the main output on track 1: {alone:?}");
    assert!(
        alone[2..].iter().all(|&p| p == 0.0),
        "no extra output is heard before it has a port: {alone:?}"
    );

    // Extra output 1 (bus 2) two tracks on, output 2 (bus 3) not at all.
    e.set_channel_outputs(0, vec![2, 0]);
    let routed = track_peaks(&mut e);
    assert!(
        (routed[3] / routed[1] - 2.0).abs() < 1e-3,
        "track 3 hears the extra output at the main output's gain: {routed:?}"
    );
    assert_eq!((routed[2], routed[4]), (0.0, 0.0), "{routed:?}");

    // Both, one of them past the last track.
    e.set_channel_outputs(0, vec![1, 9]);
    let both = track_peaks(&mut e);
    assert!(
        (both[2] / both[1] - 2.0).abs() < 1e-3 && both[3] == 0.0,
        "{both:?}"
    );
}

/// spec: audio/multi-output.md "Delay compensation": what the extra output plays into waits for the instrument's
/// delay as its own track does: another channel on that track is padded by it.
#[test]
fn extra_outputs_count_for_delay_compensation() {
    let (mut e, _insts) = outs_engine(2, 64);
    track_peaks(&mut e);
    assert_eq!(
        (e.pdc.chan_pad[0].len(), e.pdc.chan_pad[1].len()),
        (0, 0),
        "channel 1 has a track of its own"
    );

    // Channel 0's extra output plays into channel 1's track 2.
    e.set_channel_outputs(0, vec![1]);
    track_peaks(&mut e);
    assert_eq!(
        e.pdc.chan_pad[1].len(),
        64,
        "channel 1 waits for channel 0's delay on track 2"
    );
    assert_eq!(
        e.pdc.out_pads[0][0].len(),
        0,
        "the extra output is the latest path into track 2"
    );
}

#[test]
fn mixer_volume_automation_changes_audio_and_reports_fader_value() {
    use model::target::{self, Target};

    #[derive(Default)]
    struct Held(bool);
    impl Instrument for Held {
        fn note_on(&mut self, _: u32, _: u8, _: f32) {
            self.0 = true;
        }
        fn note_off(&mut self, _: u32, _: u8) {
            self.0 = false;
        }
        fn process(&mut self, _: u32, l: &mut [f32], r: &mut [f32]) {
            l.fill(if self.0 { 0.25 } else { 0.0 });
            r.fill(if self.0 { 0.25 } else { 0.0 });
        }
    }

    let render = |volume: f64| {
        let mut project = song(
            vec![long_note(0, 384 * 4, 0)],
            vec![model::Clip::new(
                0,
                384 * 4,
                0,
                model::ClipSource::Pattern(1),
            )],
        );
        project.channels[0].mixer_track = 1;
        project.mixer = (0..2).map(model::MixerTrack::new).collect();
        add_auto(
            &mut project,
            target::mixer(1, target::MIXER_VOLUME),
            flat(volume),
            0,
            384 * 4,
        );
        let mut engine = Engine::new(
            &project,
            &mut SampleLibrary::new(None),
            48000,
            PlayMode::Song,
        );
        engine.set_instrument(0, Arc::new(Mutex::new(Held::default())));
        let mut audio = Vec::new();
        engine.render_ticks(500, &mut audio);
        let mut values = Vec::new();
        engine.volume_automation(&mut values);
        assert!(
            values
                .iter()
                .any(|&(target, value)| target == Target::MixerVolume(1)
                    && (f64::from(value) - volume).abs() < 1e-5)
        );
        peak(&audio, 0)
    };
    assert!(render(0.8) > 0.05);
    assert!(render(0.0) < 1e-6);
}

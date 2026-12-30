// Copyright (C) 2026 Haze contributors
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::*;

// Compare both the samples shown by the editor and the sound rendered by real voices.
#[test]
fn reverse_undo_redo_updates_each_instance_and_its_audio() {
    let dir = test_dir("reverse-history");
    let path = dir.join("asymmetric.wav");
    std::fs::write(&path, music(48_000, None)).unwrap();
    let mut changed = Rig::new(&path, false, |_| {});
    let mut other = Rig::new(&path, false, |_| {});
    let mut reverse_reference = Rig::new(&path, false, |p| set(&p.fx_reverse, 1.0));
    let mut forward_reference = Rig::new(&path, false, |_| {});

    let render = |r: &mut Rig| {
        r.engine = dsp::Engine::new(48000.0);
        take(
            &mut r.engine,
            r.shared.processed.lock().unwrap().as_ref().unwrap(),
        );
        r.play(&[(0, Ev::On(60, 1))], 4)
    };
    let forward = render(&mut forward_reference);
    let backward = render(&mut reverse_reference);
    assert_ne!(forward.0, backward.0, "the source is asymmetric");
    same("initial", &render(&mut changed), &forward);
    same("other initial", &render(&mut other), &forward);

    for (on, expected) in [(true, &backward), (false, &forward), (true, &backward)] {
        set(&changed.params.fx_reverse, if on { 1.0 } else { 0.0 });
        changed.shared.precompute_async(&changed.params);
        eventually("processed sample follows the latest edit", || {
            !changed.shared.stale(&changed.params) && !changed.shared.busy.load(Ordering::Acquire)
        });
        #[cfg(feature = "editor")]
        {
            let shown = editor::Shown::of(&changed.shared, &view::ViewState::default(), None);
            let editor::Shown::Ram(shown) = shown else {
                panic!("a memory waveform")
            };
            let reference = if on {
                &reverse_reference
            } else {
                &forward_reference
            };
            let processed = reference.shared.processed.lock().unwrap();
            let reference = processed.as_ref().unwrap().sample.as_ref().unwrap();
            assert_eq!(
                shown.left, reference.left,
                "editor waveform follows Reverse"
            );
        }
        same("changed instance", &render(&mut changed), expected);
        same("unmodified instance", &render(&mut other), &forward);
    }
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn replacing_a_sustained_source_ramps_without_a_step() {
    let constant = |value| {
        Arc::new(Sample {
            rate: 48000,
            left: vec![value; 48000],
            right: vec![value; 48000],
        })
    };
    let mut engine = dsp::Engine::new(48000.0);
    let block = dsp::Block::default();
    engine.set_samples(Some(constant(0.5)), None);
    engine.note_on(60, 100.0 / 128.0, &block);
    let (mut left, mut right) = ([0.0; 512], [0.0; 512]);
    engine.render(&mut left, &mut right, &block);
    let last = left[511];
    assert!(last > 0.1);
    engine.set_samples(Some(constant(-0.5)), None);
    left.fill(0.0);
    right.fill(0.0);
    engine.render(&mut left, &mut right, &block);
    assert!(
        (left[0] - last).abs() < 0.03,
        "the first frame remains continuous"
    );
    assert!(left[127] < -0.1, "the new source is audible after the ramp");
    engine.set_samples(Some(constant(0.5)), None);
    let last = left[511];
    left.fill(0.0);
    right.fill(0.0);
    engine.render(&mut left, &mut right, &block);
    assert!((left[0] - last).abs() < 0.03, "Undo is continuous too");
    assert!(left[127] > 0.1);
}

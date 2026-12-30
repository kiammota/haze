// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::hint::black_box;

use hazeum::effects::{Effects, Settings as EffectSettings};
use hazeum::oversample::{Factor, Renderer};
use hazeum::shapes::ShapeStore;
use hazeum::sources::sample::{SampleBank, SampleZone, SampleZoneSpec};
use hazeum::sources::spectral::Spectrum;
use hazeum::sources::{SourceMode, SourceStore};
use hazeum::synth::{factory_table, Note, RenderContext, Settings};
use hazeum::table::TableStore;

use crate::common::{context, NOTE, RATE};

thread_local! {
    // Only allocations made by the callback's own thread are relevant. Other
    // concurrently running tests are deliberately excluded.
    static COUNTS: Cell<Option<(usize, usize)>> = const { Cell::new(None) };
}

struct CountingAllocator;

fn count(allocation: bool) {
    let _ = COUNTS.try_with(|counts| {
        if let Some((allocs, frees)) = counts.get() {
            counts.set(Some(if allocation {
                (allocs.saturating_add(1), frees)
            } else {
                (allocs, frees.saturating_add(1))
            }));
        }
    });
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count(true);
        // SAFETY: the caller provides the layout required by GlobalAlloc.
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        count(true);
        // SAFETY: the caller provides the layout required by GlobalAlloc.
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        count(false);
        // SAFETY: the caller owns this System allocation and its original layout.
        unsafe { System.dealloc(pointer, layout) }
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        count(true);
        count(false);
        // SAFETY: the caller owns this System allocation and supplies a valid new size.
        unsafe { System.realloc(pointer, layout, size) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

struct TrackingGuard;

impl Drop for TrackingGuard {
    fn drop(&mut self) {
        COUNTS.with(|counts| counts.set(None));
    }
}

fn measure(callback: impl FnOnce()) -> (usize, usize) {
    COUNTS.with(|counts| {
        assert!(counts.get().is_none());
        counts.set(Some((0, 0)));
    });
    let guard = TrackingGuard;
    callback();
    let result = COUNTS.with(|counts| counts.get().expect("tracking active"));
    drop(guard);
    result
}

#[test]
fn callback_events_oversampling_fx_and_publication_do_not_allocate_or_destroy() {
    let table = factory_table();
    let store = TableStore::default();
    let mut current = store.snapshot_bank();
    let mut retired = None;
    // Publishing and building resources happen on the producer thread.
    store
        .publish_slot_if_revision(1, table.clone(), None)
        .unwrap();
    let shape_store = ShapeStore::default();
    let mut shape = shape_store.snapshot();
    let mut next_shape = shape;
    next_shape.lfos[0].points[1].y = 0.5;
    shape_store.publish(next_shape).unwrap();

    let mut settings = Settings::default();
    settings.osc_b.enabled = true;
    settings.osc_b.unison = 4;
    settings.osc_c.enabled = true;
    settings.osc_c.unison = 4;
    settings.unison = 4;
    settings.matrix.envelopes[0].attack = 0.001;
    settings.matrix.envelopes[0].release = 0.001;
    let mut renderer = Renderer::new(Factor::X1);
    let fx_settings = EffectSettings {
        delay_mix: 0.3,
        reverb_mix: 0.4,
        ..Default::default()
    };
    let mut effects = Effects::new(RATE, fx_settings);
    let (mut left, mut right) = ([0.0; 256], [0.0; 256]);
    let mut ended = 0;

    let counts = measure(|| {
        store.take_bank(&mut current, &mut retired);
        shape_store.take(&mut shape);
        for key in 69..73 {
            renderer.note_on(
                Note {
                    key,
                    id: Some(i32::from(key)),
                    ..NOTE
                },
                0.8,
                &settings,
                |_| {},
            );
        }
        for factor in [Factor::X1, Factor::X2, Factor::X4] {
            renderer.set_factor(factor);
            for _ in 0..3 {
                renderer.render(
                    context(&settings, [&table; 3], RATE),
                    (&mut left, &mut right),
                    |n| {
                        black_box(n);
                        ended += 1;
                    },
                );
                effects.set(fx_settings);
                for (l, r) in left.iter_mut().zip(&mut right) {
                    [*l, *r] = effects.process([*l, *r]);
                }
                black_box((&left, &right));
            }
        }
        renderer.all_off(0, false, &settings, |n| {
            black_box(n);
            ended += 1;
        });
        for _ in 0..3 {
            renderer.render(
                context(&settings, [&table; 3], RATE),
                (&mut left, &mut right),
                |n| {
                    black_box(n);
                    ended += 1;
                },
            );
        }
    });
    assert_eq!(
        counts,
        (0, 0),
        "callback allocated or destroyed heap storage"
    );
    assert_eq!(shape, next_shape);
    assert_eq!(ended, 4);
}

#[test]
fn alternate_sources_and_bank_publication_do_not_allocate_in_the_callback() {
    let table = factory_table();
    let spectrum = Spectrum::from_table(&table);
    let store = SourceStore::default();
    let mut current = store.snapshot();
    let mut retired = None;
    let samples = (0..4096).map(|i| (i as f32 * 0.1).sin()).collect();
    let zone = SampleZone::new(
        SampleZoneSpec {
            sample_rate: RATE,
            ..Default::default()
        },
        samples,
    )
    .unwrap();
    store
        .publish_slot(0, SampleBank::new(vec![zone]).unwrap(), None)
        .unwrap();
    let mut settings = Settings::default();
    settings.sources[0].looping = true;
    let mut renderer = Renderer::new(Factor::X1);
    let (mut left, mut right) = ([0.0; 256], [0.0; 256]);
    let counts = measure(|| {
        store.take(&mut current, &mut retired);
        for mode in [
            SourceMode::Sample,
            SourceMode::Multisample,
            SourceMode::Granular,
            SourceMode::Spectral,
        ] {
            settings.sources[0].mode = mode;
            renderer.note_on(NOTE, 0.8, &settings, |_| {});
            let context = RenderContext {
                sources: Some(&current),
                spectra: [Some(&spectrum); 3],
                ..context(&settings, [&table; 3], RATE)
            };
            renderer.render(context, (&mut left, &mut right), |_| {});
            black_box((&left, &right));
            renderer.all_off(0, true, &settings, |_| {});
        }
    });
    assert_eq!(
        counts,
        (0, 0),
        "alternate source callback allocated or destroyed heap storage"
    );
}

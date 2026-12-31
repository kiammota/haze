// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Haze's project data model. Positions use project ticks and levels use the
//! units documented on each field. File encodings belong to the HZ codec.

pub mod clip_lfo;
pub mod crossfade;
pub mod curve;

mod identity;
mod project;
mod channels;
mod patterns;
mod mixer;
mod plugins;
mod playlist;
mod automation;

pub use identity::*;
pub use project::*;
pub use channels::*;
pub use patterns::*;
pub use mixer::*;
pub use plugins::*;
pub use playlist::*;
pub use automation::*;

#[cfg(test)]
mod bar_tests {
    use super::Project;

    fn bar(ppq: u16, bar: Option<(u16, u16)>) -> Project {
        Project {
            ppq,
            bar,
            ..Project::default()
        }
    }

    #[test]
    fn the_beat_is_the_bars_steps() {
        assert_eq!(bar(96, None).beat_ticks(), 96);
        assert_eq!(bar(96, Some((3, 2))).beat_ticks(), 48, "an eighth in 3/8");
        assert_eq!(bar(96, Some((3, 8))).beat_ticks(), 192, "a half in 3/2");
        assert_eq!(
            bar(192, Some((5, 3))).beat_ticks(),
            144,
            "3 steps make no signature"
        );
        assert_eq!(bar(96, Some((3, 2))).bar_ticks(), 3 * 48);
    }

    #[test]
    fn the_ticks_run_at_the_tempo_times_the_steps_over_four() {
        assert_eq!(bar(96, None).tick_tempo(140.0), 140.0);
        assert_eq!(bar(96, Some((7, 4))).tick_tempo(140.0), 140.0);
        assert_eq!(bar(96, Some((3, 2))).tick_tempo(140.0), 70.0);
        assert_eq!(bar(96, Some((3, 8))).tick_tempo(140.0), 280.0);
        assert_eq!(bar(96, Some((5, 3))).tick_tempo(140.0), 105.0);
        // A beat lasts 60 / tempo seconds whatever the bar.
        for b in [None, Some((3, 2)), Some((3, 8)), Some((5, 3))] {
            let p = bar(96, b);
            let secs = f64::from(p.beat_ticks()) / 96.0 * 60.0 / p.tick_tempo(140.0);
            assert!((secs - 60.0 / 140.0).abs() < 1e-12, "{b:?}: {secs}");
        }
    }
}

#[cfg(test)]
mod fade_tests {
    use super::fade_curve;

    const TENSIONS: [f64; 13] = [
        -64.0, -32.0, -8.0, -4.736, -1.0, -0.5, 0.0, 0.5, 1.0, 2.289, 3.36, 8.0, 64.0,
    ];

    #[test]
    fn ends_and_rise() {
        for t in TENSIONS {
            assert_eq!(fade_curve(0.0, t), 0.0, "t {t}");
            assert!((fade_curve(1.0, t) - 1.0).abs() < 1e-15, "t {t}");
            // Rises for any tension (and stays put outside 0..1).
            let v: Vec<f64> = (0..=1000)
                .map(|k| fade_curve(f64::from(k) / 1000.0, t))
                .collect();
            assert!(v.windows(2).all(|w| w[1] > w[0]), "t {t}");
            assert_eq!(
                (fade_curve(-0.5, t), fade_curve(1.5, t)),
                (fade_curve(0.0, t), fade_curve(1.0, t))
            );
        }
    }

    #[test]
    fn tension_zero_is_the_raised_cosine() {
        for k in 0..=100 {
            let x = f64::from(k) / 100.0;
            let s = 0.5 - 0.5 * (std::f64::consts::PI * x).cos();
            assert_eq!(fade_curve(x, 0.0), s);
            // The formula's limit near 0, and below 1e-6 the cosine itself.
            assert!(
                (fade_curve(x, 1e-5) - s).abs() < 1e-5 && (fade_curve(x, -1e-5) - s).abs() < 1e-5
            );
            assert_eq!((fade_curve(x, 9e-7), fade_curve(x, -9e-7)), (s, s));
        }
    }

    #[test]
    fn the_middle() {
        for t in TENSIONS.into_iter().filter(|&t| t != 0.0) {
            let r = (1.0 + t.abs()).sqrt();
            let want = if t > 0.0 {
                r / (1.0 + r)
            } else {
                1.0 / (1.0 + r)
            };
            assert!((fade_curve(0.5, t) - want).abs() < 1e-12, "t {t}");
        }
        // The two values measured (spec): +3.36 gives 0.676, -4.83 gives 0.293.
        assert!((fade_curve(0.5, 3.36) - 0.676).abs() < 5e-4);
        assert!((fade_curve(0.5, -4.83) - 0.293).abs() < 5e-4);
    }

    #[test]
    fn negative_tension_is_the_positive_turned_half_a_turn() {
        for t in TENSIONS {
            for k in 0..=100 {
                let x = f64::from(k) / 100.0;
                assert!(
                    (fade_curve(x, -t) - (1.0 - fade_curve(1.0 - x, t))).abs() < 1e-12,
                    "t {t} x {x}"
                );
            }
        }
    }

    #[test]
    fn a_fade_in_at_t_and_a_fade_out_at_minus_t_add_up_to_one() {
        // Over one span: x into it is x for the fade-in and 1 - x (the time to the end) for the fade-out.
        for t in TENSIONS {
            for k in 0..=1000 {
                let x = f64::from(k) / 1000.0;
                let sum = fade_curve(x, t) + fade_curve(1.0 - x, -t);
                assert!((sum - 1.0).abs() < 1e-12, "t {t} x {x}: {sum}");
            }
        }
    }
}

#[cfg(test)]
mod scale_tests {
    use super::*;

    /// Bit `pc` for each named pitch class.
    fn keys(pcs: &[u8]) -> u16 {
        pcs.iter().fold(0, |k, &pc| k | 1 << pc)
    }

    /// The scales FL shaded (spec: ui/piano-scale-highlighting.md §2).
    #[test]
    fn scales_at_a_root_are_the_measured_rows() {
        assert_eq!(
            scale_keys(0, 0),
            keys(&[0, 2, 4, 5, 7, 9, 11]),
            "C Major: the piano's white keys"
        );
        assert_eq!(scale_keys(0, 3), keys(&[3, 5, 7, 8, 10, 0, 2]), "D# Major");
        assert_eq!(scale_keys(0, 2), keys(&[2, 4, 6, 7, 9, 11, 1]), "D Major");
        assert_eq!(
            scale_keys(9, 5),
            keys(&[5, 7, 8, 10, 0, 2, 4]),
            "F Minor Melodic"
        );
        assert_eq!(
            scale_keys(12, 9),
            keys(&[9, 0, 2, 4, 7]),
            "A Minor Pentatonic"
        );
    }

    #[test]
    fn modes_and_their_rows_and_labels() {
        let h = |mode, root| ScaleHighlight { mode, root };
        assert_eq!(
            ScaleHighlight::default(),
            h(ScaleHighlight::BLACK_NOTES, 0),
            "a project without event 243"
        );
        assert_eq!(
            h(-1, 0).light_keys(),
            Some(0xFFF),
            "Default: every row light"
        );
        assert_eq!(
            h(-2, 7).light_keys(),
            Some(scale_keys(0, 0)),
            "Black notes ignores the root"
        );
        assert_eq!(
            h(-3, 0).light_keys(),
            None,
            "Automatic depends on the notes"
        );
        assert_eq!(h(0, 2).light_keys(), Some(scale_keys(0, 2)));
        assert_eq!(
            h(99, 4).light_keys(),
            Some(scale_keys(0, 0)),
            "an unknown mode shades as Black notes"
        );
        assert_eq!(
            (
                h(0, 2).label_root(),
                h(-2, 5).label_root(),
                h(-3, 5).label_root()
            ),
            (2, 0, 0),
            "labels on a scale's root, else C"
        );
        let d = h(9, 5);
        assert_eq!(d.to_bytes(), [9, 0, 0, 0, 5, 0, 0, 0]);
        assert_eq!(
            ScaleHighlight::from_bytes(&[0xfd, 0xff, 0xff, 0xff, 0, 0, 0, 0]),
            Some(h(-3, 0))
        );
        assert_eq!(ScaleHighlight::from_bytes(&[1, 2, 3]), None);
    }

    /// FL's one measured case: D5, E5, F#5 and A5 gave D Major. The rule beyond it is Haze's own.
    #[test]
    fn automatic_finds_d_major_from_d_e_f_sharp_a() {
        assert_eq!(detect_scale(keys(&[2, 4, 6, 9]), 2), Some((0, 2)));
        assert_eq!(detect_scale(0, 0), None, "no notes, no scale");
        assert_eq!(
            detect_scale(keys(&[9, 0, 4]), 9),
            Some((10, 9)),
            "A C E from A: the minor on A beats C major"
        );
        assert_eq!(
            detect_scale(keys(&[0, 4, 7]), 0),
            Some((0, 0)),
            "C E G from C: C major"
        );
    }

    /// A key marker shades as its event 101 says; a Default marker shades nothing; other markers are not keys.
    #[test]
    fn key_markers_light_rows() {
        assert_eq!(
            TimeMarker::key(0, 9, 12).light_keys(),
            Some(scale_keys(12, 9))
        );
        assert_eq!(
            TimeMarker::key(0, 4, -2).light_keys(),
            Some(scale_keys(0, 0))
        );
        assert_eq!(TimeMarker::key(0, 4, -1).light_keys(), Some(0xFFF));
        assert_eq!(TimeMarker::new(0, "x").light_keys(), None);
    }

    #[test]
    fn mixer_track_dynamic_slots_and_targets() {
        let mut t = MixerTrack::new(2);
        assert_eq!(t.slot_count(), DEFAULT_MIXER_SLOTS);
        assert_eq!(DEFAULT_MIXER_SLOTS, 30);
        assert_eq!(t.add_slot(), Some(30));
        assert_eq!(t.slot_count(), 31);
        t.ensure_slots(70);
        assert_eq!(t.slot_count(), 70);
        assert!(t.slot_on(69));
        assert_eq!(t.slot_mix(69), 1.0);
        let link = ControllerLink::new(
            target::slot_place(2, 68),
            0,
            target::slot(2, 68, target::SLOT_MIX),
        );
        assert_eq!(link.source_slot(), Some((2, 68)));
        assert_eq!(
            target::decode(link.target()),
            target::Target::SlotMix(2, 68)
        );
    }
}

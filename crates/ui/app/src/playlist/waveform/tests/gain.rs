// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use super::super::{geometry, peaks::Peak};
use ui::Rect;

#[test]
fn gain_scales_each_endpoint_without_normalizing_other_peaks() {
    let body = Rect::new(0.0, 10.0, 100.0, 40.0);
    for db in [-36.0_f64, -12.0, 0.0, 12.0, 24.0, 36.0] {
        let k = 10.0_f64.powf(db / 20.0);
        let points = [
            Peak {
                x: 10.0,
                lo: -0.8,
                hi: 0.6,
            },
            Peak {
                x: 30.0,
                lo: -0.001,
                hi: 0.002,
            },
        ];
        geometry::with_polygon(
            &points,
            body,
            |_| k,
            |polygon| {
                let at = |x: f32, y: f64| {
                    polygon.iter().any(|&(px, py)| {
                        (px - x).abs() < 0.0001 && (f64::from(py) - y).abs() < 0.0001
                    })
                };
                assert!(at(10.0, (30.0 - 12.0 * k).clamp(10.0, 50.0)), "{db}");
                assert!(at(10.0, (30.0 + 16.0 * k).clamp(10.0, 50.0)), "{db}");
                assert!(at(30.0, 30.0 - 0.04 * k), "{db}");
                assert!(at(30.0, 30.0 + 0.02 * k), "{db}");
                assert!(polygon.iter().all(|&(_, y)| (10.0..=50.0).contains(&y)));
            },
        );
    }
}

#[test]
fn crossing_is_clipped_at_the_intersection() {
    let body = Rect::new(0.0, 0.0, 100.0, 20.0);
    let points = [
        Peak {
            x: 0.0,
            lo: -0.5,
            hi: 0.5,
        },
        Peak {
            x: 10.0,
            lo: -0.5,
            hi: 0.5,
        },
    ];
    geometry::with_polygon(
        &points,
        body,
        |x| 1.0 + x / 5.0,
        |polygon| {
            assert!(
                polygon
                    .iter()
                    .any(|&(x, y)| (x - 5.0).abs() < 0.001 && y == 0.0)
            );
            assert!(
                polygon
                    .iter()
                    .any(|&(x, y)| (x - 5.0).abs() < 0.001 && y == 20.0)
            );
        },
    );
}

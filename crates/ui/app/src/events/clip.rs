// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Convert event values to an automation clip.

use super::*;

/// The automation clip points that follow `points` (tick, value) in `range`, `ppq` ticks a beat: each event's level
/// holds until the next one, as the pattern plays it; the steps a ramp of events makes become straight lines, and
/// points the line through their neighbours already passes within `tol` of are left out. Before the first event the
/// clip holds `start` (the control's level), stepping to the event over its last tick; it ends on the last event,
/// as the original's does (spec §6).
pub fn clip_points(
    points: &[(u32, i32)],
    range: (f64, f64),
    ppq: u32,
    start: f64,
    tol: f64,
) -> Vec<AutoPoint> {
    let Some(first) = points.first() else {
        return Vec::new();
    };
    let beat = |t: u32| f64::from(t) / f64::from(ppq.max(1));
    // The held levels as a line: a vertex where each event takes over.
    let mut line: Vec<(f64, f64)> = Vec::new();
    if first.0 > 0 {
        line.push((0.0, start));
        line.push((beat(first.0 - 1), start));
    }
    for &(t, v) in points {
        line.push((beat(t), level(range, v)));
    }
    line.dedup_by(|b, a| {
        a.0 == b.0 && {
            a.1 = b.1;
            true
        }
    });
    let keep = simplify(&line, tol);
    let mut out: Vec<AutoPoint> = keep
        .iter()
        .map(|&i| AutoPoint::new(line[i].0, line[i].1))
        .collect();
    if let Some(p) = out.first_mut() {
        p.flag = 0;
        p.mode = AutoMode::Single;
    }
    out
}

/// Indices of the vertices of `line` to keep so that the rest lie within `tol` of the segments between them
/// (Ramer–Douglas–Peucker), the ends always kept.
fn simplify(line: &[(f64, f64)], tol: f64) -> Vec<usize> {
    let n = line.len();
    if n <= 2 {
        return (0..n).collect();
    }
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[n - 1] = true;
    let mut stack = vec![(0, n - 1)];
    while let Some((a, b)) = stack.pop() {
        let ((x0, y0), (x1, y1)) = (line[a], line[b]);
        let mut far = (0.0, 0);
        for (i, &(x, y)) in line.iter().enumerate().take(b).skip(a + 1) {
            let on = if x1 > x0 {
                y0 + (y1 - y0) * (x - x0) / (x1 - x0)
            } else {
                y0
            };
            let d = (y - on).abs();
            if d > far.0 {
                far = (d, i);
            }
        }
        if far.0 > tol {
            keep[far.1] = true;
            stack.push((a, far.1));
            stack.push((far.1, b));
        }
    }
    (0..n).filter(|&i| keep[i]).collect()
}

/// Edit ▸ Turn into automation clip (§5): an automation clip channel named after the control, linked to it, whose
/// points follow the events (`clip_points`); the events leave the pattern, the clip now drives the control, and the
/// editor closes, as in the original (§6).
pub fn turn_into_clip(s: &mut State) -> Option<String> {
    let points = points(s);
    if points.is_empty() {
        return None;
    }
    let ppq = u32::from(s.session.project.ppq.max(4));
    let clip = clip_points(&points, s.events.range, ppq, s.events.value, CLIP_TOLERANCE);
    let (target, name) = (s.events.target, s.events.name.clone());
    let row = crate::playlist::automation_channel(s, target, &name, clip);
    close(s);
    let name = s
        .session
        .project
        .channels
        .get(row)
        .and_then(|c| c.name.clone())
        .unwrap_or(name);
    Some(format!("Created automation clip \"{name}\""))
}

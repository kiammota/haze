// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Per-track mixer processing and the recording input tap.

use std::time::Instant;

use super::{input_channels, multicore, rec, MixTrack, RecordPoint, RecordTap};
use super::slots::run_slot;

/// One mixer track's own state for its turn in a tick (`mix_track`).
pub(super) struct Lane<'a> {
    pub(super) t: usize,
    pub(super) track: &'a mut MixTrack,
    /// What reached the track (its voices, channels and inputs); the track's output once it has run.
    pub(super) buf: &'a mut Vec<f32>,
    /// While capturing, the track's capture and the lateness still to skip at its start (`set_track_capture`).
    pub(super) capture: Option<&'a mut Vec<f32>>,
    pub(super) skip: Option<&'a mut u64>,
    /// What it adds to other tracks and to the device's pairs.
    pub(super) out: &'a mut multicore::Outbox,
    /// When the tick stops waiting for hosted plugins busy elsewhere, the ticks they missed, a slot's delay changed.
    pub(super) until: &'a mut Option<Instant>,
    pub(super) missed: &'a mut u64,
    pub(super) moved: &'a mut bool,
}

/// A mixer track's turn in a tick (`Engine::mix`): a monitored input joins, its slots, its equaliser, its fader matrix;
/// its output for the slots that listen to it, its meters, its capture; then what it sends to other tracks and plays on
/// a device pair goes to its outbox.
pub(super) fn mix_track(lane: Lane, cx: &multicore::MixCx, s: &mut multicore::MixScratch) {
    let Lane {
        t,
        track,
        buf,
        capture,
        skip,
        out,
        until,
        missed,
        moved,
    } = lane;
    let (frames, limit) = (cx.frames, cx.limit);
    out.clear();
    // A monitored input joins what reaches the track, before its slots (spec: audio/track-io.md §2.2).
    if let Some((inputs, ch, _)) = cx.io
        && let Some((l, r)) = input_channels(track.input, ch)
    {
        for (f, x) in buf
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip(inputs.chunks_exact(ch))
        {
            f[0] += x[l];
            f[1] += x[r];
        }
    }
    let is_bus = t != 0 && cx.is_bus.get(t).copied().unwrap_or(false);
    if is_bus && let Some(probe) = cx.signal_probe {
        probe.record_bus_in(t, buf);
    }
    // Disk recording, while the song plays (spec: audio/track-io.md §2.5).
    let tap = cx.record.and_then(|(r, at)| Some((r, at, track.rec?)));
    if let Some((r, _, _)) = tap {
        r.late(t, track.rec_late);
    }
    if let Some((r, at, arm)) =
        tap.filter(|(_, _, a)| matches!(a.point, RecordPoint::External | RecordPoint::WithMixer))
    {
        rec_input(r, t, at, arm, track.input, cx.io, buf, &mut s.rec);
    }
    // A slot runs when its own switch is on and the track's slots are enabled (spec: audio/mixer.md).
    if track.slots_enabled && if t == 0 { cx.master_fx } else { cx.insert_fx } {
        let (dry, l, r, key_buf, main_buf) =
            (&mut s.dry, &mut s.l, &mut s.r, &mut s.key, &mut s.main);
        for fx in &mut track.effects {
            if fx.on
                && let Some(probe) = cx.signal_probe
            {
                probe.record_effect_in(t, fx.slot, buf);
            }
            // SAFETY: the tracks a slot listens to do not run meanwhile (`multicore`).
            let feed = |s: Option<usize>| {
                s.and_then(|s| unsafe { cx.keys.get(s) })
                    .filter(|k| k.len() == buf.len())
            };
            let key = feed(fx.key).map(|k| (k, &mut *key_buf));
            let main = feed(fx.main).map(|k| (k, &mut *main_buf));
            let extra = (t, &track.routes[..], &mut *out);
            fx.skipped = run_slot(
                fx,
                buf,
                cx.rate,
                limit,
                (cx.song, cx.tick, cx.midi),
                dry,
                l,
                r,
                (&mut *until, cx.wait, cx.export, &mut *missed),
                &mut *moved,
                extra,
                (key, main),
                cx.auto_bypass,
                cx.buffered,
                cx.preparation,
            );
            if fx.on
                && let Some(probe) = cx.signal_probe
            {
                probe.record_effect_out(t, fx.slot, buf);
            }
        }
    }
    if let Some((
        r,
        at,
        rec::Arm {
            point: RecordPoint::PostFx,
            ..
        },
    )) = tap
    {
        r.push(t, at, buf);
    }
    if let Some(probe) = cx.signal_probe {
        probe.record_eq(t, buf, false);
    }
    track.eq.process(buf);
    if let Some(probe) = cx.signal_probe {
        probe.record_eq(t, buf, true);
    }
    if let Some((
        r,
        at,
        rec::Arm {
            point: RecordPoint::PostEq,
            ..
        },
    )) = tap
    {
        r.push(t, at, buf);
    }
    // The four gains glide to their targets: a per-sample step for this tick, at most `limit`, applied as a running
    // sum (spec: audio/mixer.md "Gains ramp").
    let to = track.matrix;
    let mut ramps = [
        [
            track.gains[0][0].block(to[0][0], frames, limit),
            track.gains[0][1].block(to[0][1], frames, limit),
        ],
        [
            track.gains[1][0].block(to[1][0], frames, limit),
            track.gains[1][1].block(to[1][1], frames, limit),
        ],
    ];
    if ramps.iter().flatten().all(|r| r.is_flat()) {
        let [[ll, lr], [rl, rr]] = ramps.map(|r| r.map(|g| g.first()));
        for f in buf.as_chunks_mut::<2>().0.iter_mut() {
            let (l, r) = (f[0], f[1]);
            f[0] = ll * l + lr * r;
            f[1] = rr * r + rl * l;
        }
    } else {
        for f in buf.as_chunks_mut::<2>().0.iter_mut() {
            let [[ll, lr], [rl, rr]] = [
                [ramps[0][0].next(), ramps[0][1].next()],
                [ramps[1][0].next(), ramps[1][1].next()],
            ];
            let (l, r) = (f[0], f[1]);
            f[0] = ll * l + lr * r;
            f[1] = rr * r + rl * l;
        }
    }
    // Meter insert/bus tracks post-fader even when muted. Master (track 0) is metered after mute_gain and main_gain
    // in `Engine::finalize_master_output` so its meter always reflects the final output signal.
    if t != 0 {
        let pk = &mut track.peak;
        for f in buf.as_chunks::<2>().0.iter() {
            pk[0] = pk[0].max(f[0].abs());
            pk[1] = pk[1].max(f[1].abs());
        }
    }
    // Muting gates all outgoing routes, including direct outputs and sidechains.
    let mut mute = track
        .mute_gain
        .block(if track.on { 1.0 } else { 0.0 }, frames, limit);
    if mute.is_flat() {
        let gain = mute.first();
        if gain == 0.0 {
            buf.fill(0.0);
        } else if gain != 1.0 {
            for sample in buf.iter_mut() {
                *sample *= gain;
            }
        }
    } else {
        for frame in buf.as_chunks_mut::<2>().0.iter_mut() {
            let gain = mute.next();
            frame[0] *= gain;
            frame[1] *= gain;
        }
    }
    if t != 0
        && let Some((frame, bin_frames)) = cx.wave_frame
    {
        track.wave.capture(frame, bin_frames, buf);
    }
    if let Some((
        r,
        at,
        rec::Arm {
            point: RecordPoint::PostLevel,
            ..
        },
    )) = tap
    {
        r.push(t, at, buf);
    }
    if let Some(probe) = cx.signal_probe {
        probe.record_track_out(t, is_bus, buf);
    }
    // What the track puts out, for the slots that listen to it (spec: audio/sidechain.md "Sidechain input").
    // SAFETY: no slot reads it meanwhile (`multicore`).
    if let Some(k) = unsafe { cx.keys.slot(t) } {
        k.clear();
        k.extend_from_slice(buf);
    }
    // The direct output, after the fader matrix, besides the sends (the master's goes out in `route_out`); with Delay
    // audio output on it waits in its pad to be as late as the master's.
    if let (Some((_, _, pairs)), true) = (cx.io, t != 0)
        && let Some(p) = usize::try_from(track.output).ok().filter(|&p| p < pairs)
    {
        let direct = out.put(multicore::Dest::Pair(p));
        direct.extend_from_slice(buf);
        track.direct_pad.run(direct);
    }
    if t != 0
        && let Some(c) = capture
    {
        // Each track's own lateness is skipped at the start (`take_track_audio`). Master capture happens in
        // `Engine::finalize_master_output` after `main_gain`.
        let skip = skip.map_or(0, |s| {
            let k = (*s).min(frames as u64);
            *s -= k;
            k as usize
        });
        c.extend_from_slice(&buf[skip * 2..frames * 2]);
    }
    // Sends glide like the matrix gains; a route at 0 passes nothing.
    for route in &mut track.routes {
        let mut ramp = route.glide.block(route.gain, frames, limit);
        if route.pad.len() > 0 {
            // Delay compensation: the send's level, then its pad, which runs every tick (also at level 0).
            let padded = out.put(multicore::Dest::Track(route.dest));
            if ramp.is_flat() {
                let g = ramp.first();
                padded.extend(buf.iter().map(|s| *s * g));
            } else {
                for s in buf.as_chunks::<2>().0.iter() {
                    let g = ramp.next();
                    padded.extend([s[0] * g, s[1] * g]);
                }
            }
            route.pad.run(padded);
        } else if !ramp.is_flat() {
            let into = out.put(multicore::Dest::Track(route.dest));
            for s in buf.as_chunks::<2>().0.iter() {
                let g = ramp.next();
                into.extend([s[0] * g, s[1] * g]);
            }
        } else if ramp.first() != 0.0 {
            let g = ramp.first();
            out.put(multicore::Dest::Track(route.dest))
                .extend(buf.iter().map(|s| *s * g));
        }
    }
}

/// Disk recording from the device input (External input only), or with what reaches the track before its slots
/// (External and mixer input; `buf` holds the input already when the track hears it: its `input` is set). A single
/// input is on both sides; a track with no input, or with one the device does not have, records silence or the mixer
/// alone. `take` is the lane's scratch.
#[allow(clippy::too_many_arguments)]
fn rec_input(
    tap: &dyn RecordTap,
    t: usize,
    at: u64,
    arm: rec::Arm,
    input: i32,
    io: Option<(&[f32], usize, usize)>,
    buf: &[f32],
    take: &mut Vec<f32>,
) {
    take.clear();
    if arm.point == RecordPoint::WithMixer {
        take.extend_from_slice(buf);
    } else {
        take.resize(buf.len(), 0.0);
    }
    let heard = input >= 0 && arm.point == RecordPoint::WithMixer;
    if let (Some((inputs, ch, _)), false) = (io, heard)
        && let Some((l, r)) = input_channels(arm.input, ch)
    {
        for (f, x) in take
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip(inputs.chunks_exact(ch))
        {
            f[0] += x[l];
            f[1] += x[r];
        }
    }
    tap.push(t, at, take);
}

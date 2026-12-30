// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Per-slot effect processing in a mixer track.

use std::time::{Duration, Instant};

use super::instruments::lock_busy;
use super::{auto_bypass, multicore, pdc, Fx, FxSlot, Route};
use super::routing::output;
use crate::instrument::{MixerMidi, TransportInfo};

type PaddedInput<'a> = Option<(&'a [f32], &'a mut Vec<f32>)>;

/// One tick of a mixer slot over interleaved `buf`: skipped when its switch is off, blended with the dry signal by its
/// dry level, which glides to its mix level by at most `limit` a sample (spec: audio/mixer.md "An effect slot", "A
/// slot's mix level while it moves"). A slot at mix 0 still runs its effect.
///
/// `(t, routes, out)`: the slot's track, its routes and its outbox, for an own effect's extra output, which is
/// added to the input of one of the track's outputs (spec: audio/sidechain.md "Extra output"). It is not padded for
/// delay compensation (audio/delay-compensation.md); it is connected from the first tick (the cleaner choice of
/// audio/quirks.md for FL's late connection).
///
/// `key`: the output of the track the slot listens to as its sidechain input, and a buffer for it after the slot's
/// pad, which runs also while the slot is off (spec: audio/sidechain.md "While the slot is off"). It is connected from
/// the first tick too.
#[allow(clippy::too_many_arguments)]
pub(super) fn run_slot(
    fx: &mut FxSlot,
    buf: &mut [f32],
    rate: u32,
    limit: f32,
    (song, tick, midi): (&TransportInfo, (u64, u16), &[MixerMidi]),
    dry: &mut Vec<f32>,
    l: &mut Vec<f32>,
    r: &mut Vec<f32>,
    (until, wait, export, missed): (&mut Option<Instant>, Duration, bool, &mut u64),
    moved: &mut bool,
    (t, routes, out): (usize, &[Route], &mut multicore::Outbox),
    (key, main): (PaddedInput<'_>, PaddedInput<'_>),
    auto: bool,
    buffered: bool,
    preparation: &super::PreparationRequest,
) -> bool {
    let n = buf.len() / 2;
    let ramp = fx.dry.block(dsp::mixer::dry_level(fx.mix), n, limit);
    let fill = |(src, padded): (&[f32], &mut Vec<f32>), pad: &mut pdc::Pad| {
        padded.clear();
        padded.extend_from_slice(src);
        pad.run(padded);
    };
    let key = key.map(|k| {
        fill((k.0, &mut *k.1), &mut fx.key_pad);
        &k.1[..]
    });
    let main = main.map(|m| {
        fill((m.0, &mut *m.1), &mut fx.main_pad);
        &m.1[..]
    });
    if !fx.on {
        fx.tail_frames = 0;
        return false;
    }
    // Stored audio may emerge after many silent ticks. Keep effects running for their reported tail,
    // including their latency, both during export and while smart bypass is active.
    let uncompensated = if fx.pdc_compensated { 0 } else { fx.delay };
    let smart = fx.smart && auto;
    let mut loud_extra = false;
    let blend = !(ramp.is_flat() && ramp.first() == 0.0);
    let (tail_gap, retrigger, quiet_in, delay) = match &mut fx.fx {
        Fx::Own(e) => {
            let (tail_gap, retrigger, tail_input) = if fx.mix != 0 || uncompensated > 0 {
                let (gap, retrigger) = if fx.mix != 0 {
                    e.tail_gap()
                } else {
                    (0, false)
                };
                (
                    gap.saturating_add(u64::from(uncompensated)),
                    retrigger,
                    !auto_bypass::silent(buf),
                )
            } else {
                (0, false, false)
            };
            if fx.fresh || tail_gap == 0 {
                fx.tail_frames = 0;
            } else {
                fx.tail_frames = fx.tail_frames.saturating_sub(n as u64);
            }
            if tail_gap > 0 && tail_input {
                fx.tail_frames = tail_gap.saturating_add(n as u64);
            }
            // Auto-bypass when silent (spec: audio/auto-bypass.md): a slot that has heard and put out silence for its
            // hold time passes its silent input on without running the effect, until sound reaches the effect again.
            let quiet_in = smart
                && auto_bypass::silent(main.unwrap_or(buf))
                && key.is_none_or(auto_bypass::silent)
                && main.is_none_or(auto_bypass::silent);
            if smart {
                let hold = e.quiet_hold();
                if fx.tail_frames == 0
                    && fx.quiet.skip(
                        quiet_in,
                        hold.map(|h| auto_bypass::hold_frames(h, rate, fx.delay)),
                    )
                {
                    return true;
                }
            }
            let fresh = std::mem::take(&mut fx.fresh);
            // The dry part waits for the effect's delay (spec: audio/delay-compensation.md "A slot's dry part"): every
            // tick, also at a mix of 100 %, and emptied with the effect when the slot is switched on.
            let padded = fx.dry_pad.len() > 0;
            if fresh {
                fx.dry_pad.clear();
            }
            if blend || padded {
                dry.clear();
                dry.extend_from_slice(buf);
                fx.dry_pad.run(dry);
            }
            if fresh {
                e.reset();
            }
            e.transport(song, tick);
            match key {
                Some(key) => e.process_keyed(buf, key),
                None => e.process(buf),
            }
            if let Some((k, signal)) = e.extra() {
                loud_extra = smart && !auto_bypass::silent(signal);
                // On a track routed nowhere the extra output joins the track's own audio behind the effect, or the dry
                // part when the slot's mix level is below 100 %.
                let dest = output(routes, t, k);
                if dest != t {
                    out.put(multicore::Dest::Track(dest))
                        .extend_from_slice(signal);
                } else {
                    let into: &mut [f32] = if blend { &mut dry[..] } else { &mut *buf };
                    for (d, s) in into.iter_mut().zip(signal) {
                        *d += *s;
                    }
                }
            }
            (tail_gap, retrigger, quiet_in, e.latency() as u32)
        }
        Fx::Hosted(h) => {
            // Lock once per tick and reuse the guard across tail-gap inspection and audio processing so a concurrent
            // UI poll cannot slip between two acquisitions and cause a dry-bypass splice.
            let mut guard = None;
            let (tail_gap, tail_input) = if fx.mix != 0 || uncompensated > 0 {
                let Some(g) = lock_busy(h, until, wait, export) else {
                    *missed += u64::from(!h.is_poisoned());
                    fx.quiet.note(false, n);
                    return false;
                };
                let (gap, _) = if fx.mix != 0 {
                    g.tail_gap_fx()
                } else {
                    (0, false)
                };
                let gap = hosted_hold(gap, uncompensated, rate);
                let input = !auto_bypass::silent(main.unwrap_or(buf))
                    || key.is_some_and(|k| !auto_bypass::silent(k))
                    || !midi.is_empty();
                guard = Some(g);
                (gap, input)
            } else {
                (0, false)
            };
            if fx.fresh || tail_gap == 0 {
                fx.tail_frames = 0;
            } else {
                fx.tail_frames = fx.tail_frames.saturating_sub(n as u64);
            }
            if tail_gap > 0 && tail_input {
                fx.tail_frames = tail_gap.saturating_add(n as u64);
            }
            let quiet_in = smart
                && midi.is_empty()
                && auto_bypass::silent(main.unwrap_or(buf))
                && key.is_none_or(auto_bypass::silent)
                && main.is_none_or(auto_bypass::silent);
            if smart {
                let hold = Some(auto_bypass::HOSTED_HOLD);
                if fx.tail_frames == 0
                    && fx.quiet.skip(
                        quiet_in,
                        hold.map(|h| auto_bypass::hold_frames(h, rate, fx.delay)),
                    )
                {
                    return true;
                }
            }
            let fresh = std::mem::take(&mut fx.fresh);
            let padded = fx.dry_pad.len() > 0;
            if fresh {
                fx.dry_pad.clear();
            }
            if blend || padded {
                dry.clear();
                dry.extend_from_slice(buf);
                fx.dry_pad.run(dry);
            }
            let mut h = match guard {
                Some(g) => g,
                None => {
                    let Some(g) = lock_busy(h, until, wait, export) else {
                        *missed += u64::from(!h.is_poisoned());
                        fx.fresh |= fresh;
                        fx.quiet.note(false, n);
                        return false;
                    };
                    g
                }
            };
            let delay = run_hosted_fx(
                &mut *h,
                fresh,
                rate,
                song,
                midi,
                buf,
                main,
                key,
                l,
                r,
                n,
                buffered,
                preparation,
            );
            (tail_gap, false, quiet_in, delay)
        }
    };
    if delay != fx.delay {
        fx.delay = delay;
        *moved = true;
    }
    if blend {
        dsp::mixer::slot_blend(buf, dry, ramp);
    }
    if retrigger && !auto_bypass::silent(buf) {
        fx.tail_frames = tail_gap.saturating_add(n as u64);
    }
    if smart {
        fx.quiet
            .note(quiet_in && !loud_extra && auto_bypass::silent(buf), n);
    }
    false
}

#[allow(clippy::too_many_arguments)]
fn run_hosted_fx(
    h: &mut (dyn crate::instrument::HostedEffect + 'static),
    fresh: bool,
    rate: u32,
    song: &TransportInfo,
    midi: &[MixerMidi],
    buf: &mut [f32],
    main: Option<&[f32]>,
    key: Option<&[f32]>,
    l: &mut Vec<f32>,
    r: &mut Vec<f32>,
    n: usize,
    buffered: bool,
    preparation: &super::PreparationRequest,
) -> u32 {
    if fresh {
        h.reset_fx();
    }
    // A main port takes another input instead of the track's own audio; an auxiliary port without an input hears
    // the track's own audio too (spec: audio/sidechain.md "Hosted plugins' input buses").
    let src: &[f32] = main.unwrap_or(buf);
    l.clear();
    r.clear();
    l.extend(src.as_chunks::<2>().0.iter().map(|f| f[0]));
    r.extend(src.as_chunks::<2>().0.iter().map(|f| f[1]));
    h.transport_fx(song);
    if !midi.is_empty() {
        h.mixer_midi_fx(midi);
    }
    // The key's two sides go behind the input's in `l` and `r`.
    match key {
        Some(k) => {
            l.extend(k.as_chunks::<2>().0.iter().map(|f| f[0]));
            r.extend(k.as_chunks::<2>().0.iter().map(|f| f[1]));
        }
        None => {
            l.extend_from_within(..n);
            r.extend_from_within(..n);
        }
    }
    let ((il, kl), (ir, kr)) = (l.split_at_mut(n), r.split_at_mut(n));
    let hosted = crate::play_trace::Span::new(crate::play_trace::Work::HostedPlugin);
    if buffered {
        h.process_fx_keyed_buffered(rate, il, ir, (kl, kr));
    } else {
        h.process_fx_keyed(rate, il, ir, (kl, kr));
    }
    drop(hosted);
    for (i, f) in buf.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        f[0] = l[i];
        f[1] = r[i];
    }
    let delay = if buffered {
        h.reported_delay_fx_buffered()
    } else {
        h.reported_delay_fx()
    };
    preparation.observe(h.needs_prepare_fx(), delay);
    delay
}

/// Bound a reported tail by the same safety limit used by the exporter. Latency alone is drained by PDC's
/// export flush and must not extend the song's tail.
fn hosted_hold(tail: u64, delay: u32, rate: u32) -> u64 {
    let limit = (super::TAIL_LIMIT_SECONDS * f64::from(rate)) as u64;
    tail.saturating_add(u64::from(delay)).min(limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct LongDelay {
        line: [[f32; 2]; 40],
        pos: usize,
    }

    impl crate::effects::Effect for LongDelay {
        fn process(&mut self, buf: &mut [f32]) {
            for frame in buf.as_chunks_mut::<2>().0 {
                std::mem::swap(frame, &mut self.line[self.pos]);
                self.pos = (self.pos + 1) % self.line.len();
            }
        }

        fn quiet_hold(&self) -> Option<f32> {
            Some(0.001)
        }

        fn tail_gap(&self) -> (u64, bool) {
            (40, false)
        }
    }

    #[test]
    fn live_smart_bypass_preserves_a_delayed_echo() {
        let mut fx = FxSlot::new(
            0,
            true,
            12800,
            true,
            Fx::Own(Box::new(LongDelay {
                line: [[0.0; 2]; 40],
                pos: 0,
            })),
        );
        let song = TransportInfo {
            playing: true,
            tempo: 120.0,
            frame: 0,
            beats: 0.0,
            bar_start: 0.0,
            bar: 0,
            numerator: 4,
            denominator: 4,
            looping: None,
        };
        let (mut dry, mut left, mut right) = (Vec::new(), Vec::new(), Vec::new());
        let (mut until, mut missed, mut moved, mut out) =
            (None, 0, false, multicore::Outbox::default());
        let mut echo = false;
        for block in 0..=5 {
            let mut buf = [0.0; 16];
            if block == 0 {
                buf[0] = 1.0;
            }
            assert!(!run_slot(
                &mut fx,
                &mut buf,
                1000,
                1.0,
                (&song, (0, 96), &[]),
                &mut dry,
                &mut left,
                &mut right,
                (&mut until, Duration::ZERO, false, &mut missed),
                &mut moved,
                (0, &[], &mut out),
                (None, None),
                true,
                false,
                &super::super::PreparationRequest::default(),
            ));
            echo |= buf[0] == 1.0;
        }
        assert!(echo, "the delayed impulse must survive the silent blocks");
    }

    #[test]
    fn hosted_tails_include_latency_and_have_a_safety_limit() {
        assert_eq!(hosted_hold(0, 0, 1000), 0);
        assert_eq!(hosted_hold(2500, 50, 1000), 2550);
        assert_eq!(hosted_hold(0, 50, 1000), 50);
        assert_eq!(hosted_hold(u64::MAX, u32::MAX, 1000), 600_000);
    }
}

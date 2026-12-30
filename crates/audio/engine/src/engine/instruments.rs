// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Instrument rendering and plugin synchronization on the audio thread.

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crossbeam_queue::ArrayQueue;

use super::{
    auto_bypass, multicore, notes, param_auto, pdc, ChannelState, InstClip, InstrumentRelease,
    InstTuning,
};
use crate::instrument::{Instrument, MixerMidi, TransportInfo};

/// What every generator channel's turn of a tick reads (`instrument_job`).
pub(super) struct InstCx<'a> {
    pub(super) n: usize,
    pub(super) rate: u32,
    pub(super) song: &'a TransportInfo,
    pub(super) export: bool,
    pub(super) buffered: bool,
    pub(super) wait: Duration,
    pub(super) channels: &'a [ChannelState],
    /// This tick's notes by channel, the notes instruments missed, controller messages waiting.
    pub(super) notes: &'a [(usize, u32, notes::Note)],
    pub(super) missed: &'a [(usize, notes::Note)],
    /// Releases made at pause, delivered before any new notes when the instrument can run.
    pub(super) releases: &'a [InstrumentRelease],
    pub(super) midi: &'a [(usize, [u8; 3])],
    pub(super) mixer_midi: &'a ArrayQueue<(usize, usize, MixerMidi)>,
    pub(super) params: &'a param_auto::ParamAuto,
    pub(super) shapes: multicore::Shapes<'a>,
    /// Per channel: a note held or due to end (`Engine::inst_held`); the program's Auto-bypass when silent setting.
    pub(super) held: &'a [bool],
    pub(super) auto_bypass: bool,
    pub(super) preparation: &'a super::PreparationRequest,
}

// SAFETY: `shapes` is shared under its own rule (each channel's turn touches its own clips); the rest is read only.
unsafe impl Sync for InstCx<'_> {}

/// A generator channel's own state for its turn.
pub(super) struct InstLane<'a> {
    pub(super) c: usize,
    pub(super) fines: &'a mut InstTuning,
    pub(super) owed: &'a mut usize,
    pub(super) pad: Option<&'a mut pdc::Pad>,
    pub(super) until: &'a mut Option<Instant>,
    pub(super) out: &'a mut multicore::InstOut,
}

/// A generator channel's turn in a tick: its instrument gets the tick's notes and renders; what the channel adds to its
/// insert (its volume and pan, its pad) goes to `out` (`Engine::instruments_out` adds it in). An instrument busy
/// elsewhere after the tick's wait misses the tick (`out.ran` stays false) and owes its frames.
pub(super) fn instrument_job(cx: &InstCx, lane: InstLane, sc: &mut multicore::MixScratch) {
    let InstLane {
        c,
        fines,
        owed,
        pad,
        until,
        out,
    } = lane;
    let n = cx.n;
    let ch = &cx.channels[c];
    (out.ran, out.active) = (false, false);
    out.buf.clear();
    for e in &mut out.extra {
        e.clear();
    }
    let Some(inst) = ch.instrument.0.as_ref() else {
        return;
    };
    let Some(mut inst) = lock_busy(inst, until, cx.wait, cx.export) else {
        *owed += n;
        out.quiet.note(false, n);
        return;
    };
    out.ran = true;
    if sc.l.len() < n {
        sc.l.resize(n, 0.0);
        sc.r.resize(n, 0.0);
    }
    let first = cx.notes.partition_point(|e| e.0 < c);
    // Auto-bypass when silent (spec: audio/auto-bypass.md "Instruments", Haze's design): an instrument that has
    // had nothing to play and put out silence for the hosted hold is not run, until a note, a controller message, a
    // parameter value, an audio clip or a pitch change reaches it, or it says it still sounds. It adds nothing to its
    // insert meanwhile.
    let quiet_in = ch.smart
        && cx.auto_bypass
        && *owed == 0
        && !cx.held.get(c).copied().unwrap_or(false)
        && cx.notes.get(first).is_none_or(|e| e.0 != c)
        && !cx.missed.iter().any(|m| m.0 == c)
        && !cx.releases.iter().any(|r| r.channel == c)
        && !cx.midi.iter().any(|m| m.0 == c)
        && cx.params.channel_ticks(c).next().is_none()
        && cx.params.channel_span(c, 0, n).next().is_none()
        && fines.shift == ch.hosted_shift()
        && !cx.shapes.has_channel(c)
        && !inst.active();
    if quiet_in
        && out.quiet.skip(
            true,
            Some(auto_bypass::hold_frames(
                auto_bypass::HOSTED_HOLD,
                cx.rate,
                out.delay,
            )),
        )
    {
        out.active = false;
        return;
    }
    let notes = cx.notes[first..].iter().take_while(|e| e.0 == c);
    for &release in cx.releases.iter().filter(|r| r.channel == c) {
        release.send(&mut *inst);
    }
    // The channel's pitch (knob, control points, automation, fine tune, root note, main pitch; a sampler channel's
    // instrument applies root and fine itself) reaches the instrument as each note's tuning, with the note's fine
    // pitch, on top of any glide; notes keep the pitch they started with. A plugin channel's instrument that ignores a
    // tuning hears its whole semitones as moved keys instead.
    let shift = ch.hosted_shift();
    let bends = !ch.own_tuning && !inst.takes_tuning() && inst.tunes_by_bend();
    fines.moves = !ch.own_tuning && !inst.takes_tuning() && !bends;
    fines.root_move = bends.then(|| 60 - i32::from(ch.root));
    // A changed channel pitch reaches the notes already sounding.
    if fines.shift != shift {
        fines.shift = shift;
        for key in (0..128u8).filter(|&k| fines.keys >> k & 1 == 1) {
            inst.tune(0, fines.sent(key), fines.tuning(key));
        }
    }
    // Ticks it missed are made up first: their notes at once, then their frames, unheard (at most a second; an
    // instance held longer than that loses that much of its place).
    let owed = std::mem::take(owed);
    let mut missed = cx.missed.iter().filter(|m| m.0 == c).peekable();
    if owed > 0 || missed.peek().is_some() {
        inst.transport(cx.song);
        for m in missed {
            send_note(&mut *inst, 0, m.1, fines);
        }
        let mut left = owed.min(cx.rate as usize);
        while left > 0 {
            let k = left.min(sc.l.len());
            if k == 0 {
                break;
            }
            if cx.buffered {
                inst.process_buffered(cx.rate, &mut sc.l[..k], &mut sc.r[..k]);
            } else {
                inst.process(cx.rate, &mut sc.l[..k], &mut sc.r[..k]);
            }
            left -= k;
        }
    }
    inst.transport(cx.song);
    // Controller messages before this tick's notes.
    for &(_, bytes) in cx.midi.iter().filter(|m| m.0 == c) {
        inst.midi(0, bytes);
    }
    // The layer whose notes it plays adds its levels to the channel's.
    let layer = ch
        .via
        .and_then(|w| cx.channels.get(w.layer).map(|l| (l.layer_adds(), w.gain)));
    let mut levels = ch.levels();
    if let Some((a, gain)) = layer {
        levels.volume = (f64::from(levels.volume) * a.volume * gain) as f32;
        levels.pan += a.pan as f32;
        levels.mod_x += a.mods.0;
        levels.mod_y += a.mods.1;
    }
    let own_levels = inst.channel_levels(levels);
    inst.channel_voicing(&ch.voicing);
    // Parameter values before the notes at the same frame (spec: plugins/plugin-parameters.md §2); one per tick at its
    // start for a plugin that takes them so (spec: plugins/fruity-abi.md "Parameters"), parameter by parameter (a
    // channel's container: each member as its plugin takes them).
    for (index, value) in cx.params.channel_ticks(c) {
        if inst.tick_params_at(index) {
            inst.param(0, index, value);
        }
    }
    for (off, index, value) in cx.params.channel_span(c, 0, n) {
        if !inst.tick_params_at(index) {
            inst.param(off, index, value);
        }
    }
    for &(_, off, note) in notes {
        send_note(&mut *inst, off.min(n.saturating_sub(1) as u32), note, fines);
    }
    // Audio clip fades and gain on this channel (spec: audio/audio-clips.md "Fades and clip gain"): on each clip's
    // voice when the instrument takes voice gains, so clips that overlap (a crossfade) each have their own. A voice
    // gets its gain now at its start, then every `VOICE_GAIN_FRAMES` frames the gain due that many frames on, which it
    // glides to; a gain that stays is not sent again.
    let mut order = 0;
    inst.mixer_midi(&mut |mut event| {
        event.offset = event.offset.min(n.saturating_sub(1) as u32);
        let _ = cx.mixer_midi.push((c, order, event));
        order += 1;
    });
    let voiced = inst.voice_gains();
    // SAFETY: only this channel's turn touches its clips.
    let shapes = || unsafe { cx.shapes.of_channel(c) };
    // A playlist clip's own level (the channel's clip level) goes on its voice with its shape, so the channel's
    // pattern notes play at the level of a sampler's notes (measured on FL 12.5.1, "It's TV Time!": the kick and snare
    // of two audio clip channels, played by pattern notes, null against FL at -85 dB without it).
    let cl = ch.clip_level;
    if voiced {
        let step = crate::instrument::VOICE_GAIN_FRAMES;
        for s in shapes() {
            if s.sent.is_none() {
                let g = s.shape.at(s.age) * cl;
                inst.voice_gain(0, s.voice, g);
                s.sent = Some(g);
            }
            for off in (0..n as u32).step_by(step as usize) {
                let g = s.shape.at(s.age + u64::from(off + step)) * cl;
                if s.sent != Some(g) {
                    inst.voice_gain(off, s.voice, g);
                    s.sent = Some(g);
                }
            }
        }
    }
    let (l, r) = (&mut sc.l[..n], &mut sc.r[..n]);
    // Extra outputs only for a channel that sends one somewhere (spec: audio/multi-output.md).
    let extras = ch.outputs.len();
    let hosted = crate::play_trace::Span::new(crate::play_trace::Work::HostedPlugin);
    if extras > 0 {
        out.planar.resize(2 * extras * n, 0.0);
        if cx.buffered {
            inst.process_extra_buffered(cx.rate, l, r, &mut out.planar[..2 * extras * n]);
        } else {
            inst.process_extra(cx.rate, l, r, &mut out.planar[..2 * extras * n]);
        }
    } else if cx.buffered {
        inst.process_buffered(cx.rate, l, r);
    } else {
        inst.process(cx.rate, l, r);
    }
    drop(hosted);
    out.delay = if cx.buffered {
        inst.reported_delay_buffered()
    } else {
        inst.reported_delay()
    };
    cx.preparation.observe(inst.needs_prepare(), out.delay);
    // An instrument without voice gains: the clips' shapes on its whole output. A clip that has ended keeps the channel
    // silent through its choke's tail only while no other clip of the channel plays; then the playing clips' gains
    // alone count. Clips that overlap still share one gain, so a crossfade between them dips.
    if !voiced && shapes().next().is_some() {
        for f in 0..n {
            let ended = |s: &InstClip| s.shape.since + s.age + f as u64 >= s.shape.total;
            let playing = shapes().any(|s| !ended(&*s));
            let g: f32 = shapes()
                .filter(|s| !(playing && ended(s)))
                .map(|s| s.shape.at(s.age + f as u64))
                .product();
            l[f] *= g;
            r[f] *= g;
        }
    }
    out.active = inst.active();
    // An instrument without voice gains has its playlist clips' own level on the channel's output (a hosted sampler
    // takes velocities only up to 128; spec: audio/audio-clips.md "Level"), its pattern notes with them.
    let cl = if voiced { 1.0 } else { cl };
    // A third-party plugin gets twice the channel's volume through the pan split, as FL's plugin wrapper gives it.
    let wrapper = if inst.wrapper_levels() { 2.0 } else { 1.0 };
    let (gl, gr) = if own_levels {
        (cl, cl)
    } else {
        ch.gain_after(n as u32, f64::from(cl) * wrapper, layer)
    };
    // A level that changed smooths over the tick, as a voice's does: it has arrived when the curve says so (spec:
    // audio/automation.md).
    let (sl, sr) = out.gain.replace((gl, gr)).unwrap_or((gl, gr));
    let levels = |l: &[f32], r: &[f32], into: &mut Vec<f32>| {
        if (sl, sr) == (gl, gr) {
            into.extend(l.iter().zip(r.iter()).flat_map(|(&a, &b)| [a * gl, b * gr]));
        } else {
            let (dl, dr) = ((gl - sl) / n as f32, (gr - sr) / n as f32);
            into.extend(
                l.iter()
                    .zip(r.iter())
                    .enumerate()
                    .flat_map(|(f, (&a, &b))| {
                        let x = (f + 1) as f32;
                        [a * (sl + dl * x), b * (sr + dr * x)]
                    }),
            );
        }
    };
    levels(l, r, &mut out.buf);
    // The extra outputs that go somewhere, with the channel's levels as its main output has them (a Haze
    // choice: spec audio/multi-output.md §3).
    out.extra.resize_with(out.extra.len().max(extras), Vec::new);
    let mut loud_extra = false;
    for (k, &port) in ch.outputs.iter().enumerate() {
        if port == 0 {
            continue;
        }
        let side = |s: usize| &out.planar[(2 * k + s) * n..(2 * k + s + 1) * n];
        levels(side(0), side(1), &mut out.extra[k]);
        loud_extra |= !auto_bypass::silent(&out.extra[k]);
    }
    out.quiet.note(
        quiet_in && !out.active && !loud_extra && auto_bypass::silent(&out.buf),
        n,
    );
    // Delay compensation: the channel waits for the latest path into its track.
    if let Some(pad) = pad.filter(|p| p.len() > 0) {
        pad.run(&mut out.buf);
    }
}

/// Hands one note event to an instrument at frame `off` of its next block. `fines`: the channel's pitch in semitones
/// and, per key, the fine pitch of the note last started there and the key it was given as (notes keep the pitch they
/// started with).
fn send_note(inst: &mut dyn Instrument, off: u32, note: notes::Note, fines: &mut InstTuning) {
    match note {
        notes::Note::Choke(key, None) => inst.choke(off, fines.sent(key)),
        notes::Note::Choke(key, Some(voice)) => inst.voice_choke(off, fines.sent(key), voice),
        notes::Note::Off(key) => inst.note_off(off, fines.sent(key)),
        notes::Note::OffVoice(key, voice) => inst.voice_off(off, fines.sent(key), voice),
        notes::Note::KillVoice(key, voice) => {
            inst.voice_gain(off, voice, 0.0);
            inst.voice_choke(off, fines.sent(key), voice);
        }
        notes::Note::TuneVoice(key, semitones, voice) => {
            let tuning = semitones + fines.tuning(key) - fines.glide[usize::from(key & 127)];
            inst.voice_tune(off, fines.sent(key), tuning, voice);
        }
        notes::Note::On {
            key,
            vel,
            start,
            end,
            fine,
            levels,
            voice,
        } => {
            // An instrument that ignores a tuning plays the note's pitch to the nearest semitone on a moved key.
            let sent = match (fines.moves, fines.root_move) {
                (true, _) => {
                    (i32::from(key) + (fines.shift + fine).round() as i32).clamp(0, 127) as u8
                }
                // A plugin that bends: the root note moves the key, the bend carries the rest.
                (false, Some(m)) => (i32::from(key) + m).clamp(0, 127) as u8,
                (false, None) => key,
            };
            let k = key & 127;
            (
                fines.fine[usize::from(k)],
                fines.glide[usize::from(k)],
                fines.sent[usize::from(k)],
            ) = (fine, 0.0, sent);
            fines.keys |= 1 << k;
            let tuning = fines.tuning(key);
            // A plugin that bends has the bend in place before the note starts, as FL's wrapper sends it (a plugin may
            // take a note's pitch when it starts).
            if fines.root_move.is_some() {
                inst.tune(off, sent, tuning);
            }
            // The note's own pan and mod X / Y go with it (spec: audio/voice-levels.md "The note's own levels").
            match voice {
                Some(v) => inst.voice_start(off, sent, vel, start, end, levels, v),
                None => inst.note_start(off, sent, vel, start, levels),
            }
            if fines.root_move.is_none() && tuning.abs() > 1e-3 {
                inst.tune(off, sent, tuning);
            }
        }
        notes::Note::Tune(key, semitones) => {
            fines.glide[usize::from(key & 127)] = semitones;
            inst.tune(off, fines.sent(key), fines.tuning(key));
        }
    }
}

/// Acquires a hosted plugin lock for an audio tick. Offline exports wait synchronously; live ticks
/// try immediately and absorb microsecond UI lock overlaps with a tiny bounded spin (~250 us) so
/// brief UI reads/polls never cause dry-bypass or silence clicks.
pub(super) fn lock_busy<'a, T: ?Sized>(
    m: &'a Mutex<T>,
    _until: &mut Option<Instant>,
    wait: Duration,
    export: bool,
) -> Option<MutexGuard<'a, T>> {
    if export {
        return m.lock().ok();
    }
    if let Ok(g) = m.try_lock() {
        return Some(g);
    }
    let _wait = crate::play_trace::Span::new(crate::play_trace::Work::LockWait);
    let cap = wait.min(Duration::from_micros(250));
    if cap.is_zero() {
        return None;
    }
    let deadline = Instant::now() + cap;
    let mut spins = 0u32;
    while Instant::now() < deadline {
        if let Ok(g) = m.try_lock() {
            return Some(g);
        }
        spins = spins.wrapping_add(1);
        if spins < 32 {
            std::hint::spin_loop();
        } else {
            std::thread::yield_now();
        }
    }
    None
}

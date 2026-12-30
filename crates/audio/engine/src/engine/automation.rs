// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Control points, automation clip evaluation, chasing, and global pitch/swing updates.

use super::*;

/// An automation clip placed on the tick line (spec: ui/playlist.md Â§8, flp/events/automation.md).
#[derive(Debug, Clone)]
pub(super) struct AutoClip {
    /// Ticks at which the clip starts and ends.
    pub(super) start: u64,
    pub(super) end: u64,
    /// Beats into the automation at the clip start (its window).
    pub(super) from_beat: f64,
    /// Index into `Engine::curves`.
    pub(super) curve: usize,
    /// Every target the clip drives (one link each, spec: audio/automation.md "The link"), unknown ones left out.
    pub(super) targets: Vec<model::target::Target>,
    /// The walk along the curve and the tick steps it has taken (spec: audio/automation.md "Walking the curve").
    pub(super) walk: Option<(model::curve::Walk, u64)>,
    /// The clip's range (its channel's two level knobs) and its LFO (spec: audio/automation.md "Range", "The LFO").
    pub(super) out: model::clip_lfo::ClipOut,
    /// The walk along the LFO's own envelope.
    pub(super) env: model::clip_lfo::EnvWalk,
}

impl Engine {
    /// Applies the control points due on the tick starting now, smoothing volume and pan; a mixer track's values ramp
    /// over the tick's `len` frames as a clip's do (spec: audio/automation.md "Pattern control points").
    pub(super) fn run_controls(&mut self, len: usize) {
        let len = if self.tick == self.auto_from {
            0
        } else {
            len.max(1) as u32
        };
        while let Some(&e) = self.controls.get(self.next_ctl) {
            if e.tick > self.tick {
                break;
            }
            self.next_ctl += 1;
            self.apply_point(e, len, self.rate);
        }
    }

    /// One control point: a channel's setting, any other target's value as an automation level (the waits for late
    /// audio included), a plugin's parameter for this tick's parameter events. `rate` 0 sets a channel in place.
    pub(super) fn apply_point(&mut self, e: CtlEvent, len: u32, rate: u32) {
        match e.to {
            CtlTo::Channel(c, param) => {
                if let Some(ch) = self.channels.get_mut(c) {
                    ch.apply(param, e.value, rate);
                }
            }
            // The tempo for the ticks after this one: the point's own tick keeps its length.
            CtlTo::Target(Target::Tempo) => {
                let bpm = f64::from(e.value) / 1000.0;
                self.change_tempo(bpm);
            }
            CtlTo::Target(t) => {
                if let Some(v) = point_level(t, e.value) {
                    self.set_auto_values(
                        std::iter::once((t, (v * 1_073_741_824.0).round() as i64)),
                        len,
                    );
                }
            }
            CtlTo::Param(t, Some(v)) => self.params.point(t, v),
            CtlTo::Param(_, None) => {}
        }
    }

    /// What the automation clips over before tick `tick` have left on their targets (spec: audio/automation.md "A new
    /// position"): the one that ends last decides, the latest of those that end together. A clip going on at `tick` hands
    /// on its own value on that tick.
    pub(super) fn chase_automation(&mut self, tick: u64) {
        let mut last = std::mem::take(&mut self.chase_last);
        last.clear();
        for (i, a) in self
            .autos
            .iter()
            .enumerate()
            .filter(|(_, a)| a.end <= tick && a.end > a.start)
        {
            for &t in &a.targets {
                match last.as_mut_slice().iter_mut().find(|l| l.0 == t) {
                    Some(l) if self.autos[l.1].end <= a.end => l.1 = i,
                    Some(_) => {}
                    None => {
                        let _ = last.try_push((t, i));
                    }
                }
            }
        }
        let beat = model::curve::tick_step(self.ppq);
        for &(t, i) in last.as_slice() {
            let a = &self.autos[i];
            let steps = a.end - a.start;
            let Some(level) = model::curve::value_at(
                &self.curves[a.curve].points,
                a.from_beat + steps as f64 * beat,
            ) else {
                continue;
            };
            let env = a.out.envelope(&mut None, steps, self.ppq);
            let n = model::clip_lfo::handed_on(a.out.out(level as f32, steps, env));
            if param_auto::is_param(t) {
                self.params.point(t, n as f64 / 1_073_741_824.0);
            } else {
                self.auto_value(t, n, 0);
            }
        }
        self.chase_last = last;
    }

    /// Channels as they are at tick `tick`: their own settings with every control point before it applied.
    pub(super) fn sync_controls(&mut self, tick: u64) {
        // A hosted instrument's channel that automation had moved goes back to its own track first.
        let moved = self
            .channels
            .iter()
            .any(|ch| ch.instrument.0.is_some() && ch.insert != ch.stored.1);
        for ch in &mut self.channels {
            ch.reset();
        }
        if moved {
            self.replan();
        }
        // Automation values are handed on again from here, in place.
        self.auto_last.clear();
        self.auto_from = tick;
        self.next_ctl = 0;
        self.params.points.clear();
        self.chase_automation(tick);
        while let Some(&e) = self.controls.get(self.next_ctl) {
            if e.tick >= tick {
                break;
            }
            self.next_ctl += 1;
            self.apply_point(e, 0, 0);
        }
        // The notes from here on take the swing in force.
        self.reswing();
    }

    /// Whether this engine uses the workers, as far as the load goes (`Multicore`): playback that restarts takes it on
    /// with `set_load_gate`, or each jump would start on one thread until the load shows again.
    pub fn load_gate(&self) -> LoadGate {
        self.multicore.gate()
    }

    pub fn set_load_gate(&mut self, gate: LoadGate) {
        self.multicore.set_gate(gate);
    }

    /// The tempo in force (BPM): the project's, or what tempo automation last set (spec: audio/timing.md "Tempo that
    /// changes").
    pub fn tempo(&self) -> f64 {
        self.tempo
    }

    /// Change the project tempo for subsequent ticks and for tempo-synced native effects.
    pub(super) fn change_tempo(&mut self, bpm: f64) {
        if bpm.is_finite() && bpm > 0.0 && bpm != self.tempo {
            self.tempo = bpm;
            self.clock
                .set_tempo(self.rate, self.ppq, self.clock_tempo());
            for track in &mut self.tracks {
                for slot in &mut track.effects {
                    if let Fx::Own(effect) = &mut slot.fx {
                        effect.set_tempo(bpm);
                    }
                }
            }
        }
    }

    /// The engine's own voices sounding (sampler voices, previews; hosted instruments count theirs: spec
    /// audio/voices.md §1).
    pub fn voice_count(&self) -> usize {
        self.voices.len()
    }

    /// Notes playing at the current position, as (channel index, key).
    pub fn sounding(&self) -> impl Iterator<Item = (usize, u16)> + '_ {
        self.sounding.iter().map(|&(c, k, _)| (c, k))
    }

    /// Applies every automation clip that covers the tick starting now to its target: the curve's value one tick ahead,
    /// passed on only when it differs from the one last passed on (spec: audio/automation.md "When a clip acts").
    /// Volumes and pans glide over the tick (set in place on playback's first tick), the mixer ramps its matrix.
    /// Outside its clips a target keeps its last value.
    pub(super) fn run_automation(&mut self, len: usize) {
        self.params.ticks.clear();
        self.params.point_ticks();
        let now = self.tick;
        // Values held back for late audio whose tick has come, before this tick's own (spec:
        // audio/delay-compensation.md "Automation waits for late audio").
        let mut i = 0;
        while i < self.pdc.waiting.len() {
            if self.pdc.waiting[i].0 <= now {
                let (_, target, n) = self.pdc.waiting.remove(i);
                self.auto_value(target, n, len.max(1) as u32);
            } else {
                i += 1;
            }
        }
        if self.autos.is_empty() {
            return;
        }
        let b = model::curve::tick_step(self.ppq);
        let mut values = std::mem::take(&mut self.auto_values);
        values.clear();
        for a in self.autos.iter_mut().rev() {
            // Where clips on one target overlap, the latest decides that target.
            if now < a.start
                || now >= a.end
                || a.targets.iter().all(|t| values.iter().any(|v| v.0 == *t))
            {
                continue;
            }
            let pts = &self.curves[a.curve].points;
            // The value for tick `now` is the walk's after `now + 1 - start` tick steps (and the window's step first).
            let steps = now + 1 - a.start;
            let (mut walk, mut taken) = match a.walk {
                Some(w) if w.1 <= steps => w,
                _ => {
                    let Some(mut w) = model::curve::Walk::new(pts) else {
                        continue;
                    };
                    if a.from_beat > 0.0 {
                        w.step(pts, a.from_beat);
                    }
                    (w, 0)
                }
            };
            while taken < steps {
                walk.step(pts, b);
                taken += 1;
            }
            a.walk = Some((walk, taken));
            // The level put into the clip's range and moved by its LFO, whose phase starts with the clip and whose
            // envelope is walked from the clip's start (spec: audio/automation.md "What a clip hands on", "The LFO's
            // value").
            let env = a.out.envelope(&mut a.env, steps, self.ppq);
            let n = model::clip_lfo::handed_on(a.out.out(walk.value(pts), steps, env));
            for &t in &a.targets {
                if !values.iter().any(|v| v.0 == t) {
                    values.push((t, n));
                }
            }
        }
        let len = if now == self.auto_from {
            0
        } else {
            len.max(1) as u32
        };
        self.set_auto_values(values.drain(..), len);
        self.auto_values = values;
    }

    /// Passes automation values (2^30 = 1) on to their targets, each only when it differs from the one last passed on;
    /// `len`: the ticks volumes and pans glide over (0 = set in place). A value for a mixer track or slot whose audio
    /// is late waits the whole ticks that fit into the lateness; nothing waits on playback's first tick (spec:
    /// audio/delay-compensation.md "Automation waits for late audio").
    pub(super) fn set_auto_values(
        &mut self,
        values: impl IntoIterator<Item = (model::target::Target, i64)>,
        len: u32,
    ) {
        for (target, n) in values {
            let wait = if len == 0 { 0 } else { self.wait_ticks(target) };
            if wait > 0 {
                self.pdc
                    .queue_value(self.tick.saturating_add(wait), target, n);
            } else {
                self.auto_value(target, n, len);
            }
        }
    }

    /// Passes automation value `n` on to `target` when it differs from the one last passed on (`set_auto_values`).
    pub(super) fn auto_value(&mut self, target: model::target::Target, n: i64, len: u32) {
        use model::target::Target;
        // Plugin parameters: per-tick plugins get this value, the others the curve sampled through the tick
        // (`run_param_automation`).
        if param_auto::is_param(target) {
            self.params.tick_value(target, n);
            return;
        }
        match self.auto_last.iter_mut().find(|l| l.0 == target) {
            Some(l) if l.1 == n => return,
            Some(l) => l.1 = n,
            None => self.auto_last.push((target, n)),
        }
        let v = n as f64 / 1_073_741_824.0;
        let r12800 = (12800.0 * v).round_ties_even() as i32;
        match target {
            // spec: audio/voice-levels.md "Values from automation"
            Target::ChannelVolume(c) => {
                if let Some(ch) = self.channels.get_mut(usize::from(c)) {
                    ch.glide(
                        Some(f64::from(dsp::level::knob(r12800, dsp::level::R12800))),
                        None,
                        len,
                    );
                }
            }
            Target::ChannelPan(c) => {
                if let Some(ch) = self.channels.get_mut(usize::from(c)) {
                    ch.glide(
                        None,
                        Some(f64::from(dsp::level::knob(
                            r12800 - 6400,
                            dsp::level::R6400,
                        ))),
                        len,
                    );
                }
            }
            Target::ChannelPitch(c) => {
                if let Some(ch) = self.channels.get_mut(usize::from(c)) {
                    ch.retune(f64::from(laws::auto_pitch_cents(v)));
                }
            }
            Target::ChannelLevel(c, id) => {
                if let Some(ch) = self.channels.get_mut(usize::from(c)) {
                    ch.automate_level(id, v);
                }
            }
            // Volume Round(16000 v), pan Round((2 v - 1) * 6400), separation Round((2 v - 1) * 64) (spec:
            // audio/mixer.md "Changes while the song plays"). At the start of playback the gains are at their
            // targets at once.
            Target::MixerVolume(t) | Target::MixerPan(t) | Target::MixerSeparation(t) => {
                if let Some(m) = self.tracks.get_mut(usize::from(t)) {
                    match target {
                        Target::MixerVolume(_) => m.vol = (16000.0 * v).round_ties_even() as i32,
                        Target::MixerPan(_) => {
                            m.pan = ((2.0 * v - 1.0) * 6400.0).round_ties_even() as i32
                        }
                        _ => m.sep = ((2.0 * v - 1.0) * 64.0).round_ties_even() as i32,
                    }
                    m.matrix = m.compute_matrix();
                    if len == 0 {
                        m.gains = m.matrix.map(|r| r.map(Glide::new));
                    }
                }
            }
            // Gain Round((2 v - 1) * 1800), frequency and width Round(65536 v), taken at the tick start.
            Target::MixerEq(t, band, field) => {
                if let Some(m) = self.tracks.get_mut(usize::from(t)) {
                    let value = if field == 0 {
                        ((2.0 * v - 1.0) * 1800.0).round_ties_even()
                    } else {
                        (65536.0 * v).round_ties_even()
                    };
                    m.eq.set(usize::from(band), usize::from(field), value as i32);
                }
            }
            // A send's gain curve(single(v * 1.25)), gliding like the fader's gains. Only routes the project has
            // carry sound, so a value for a send without a route does nothing.
            Target::MixerSend(t, d) => {
                if let Some(route) = self
                    .tracks
                    .get_mut(usize::from(t))
                    .and_then(|m| m.routes.iter_mut().find(|r| r.dest == usize::from(d)))
                {
                    route.gain = dsp::mixer::send_gain_auto(v);
                    if len == 0 {
                        route.glide = Glide::new(route.gain);
                    }
                }
            }
            // A slot's switch: on when Round(v) = 1 (half to even). An insert whose slots all go off, or one comes on
            // again, has its delay compensation worked out again with the next tick.
            Target::SlotOn(t, s) => {
                if let Some(m) = self.tracks.get_mut(usize::from(t)) {
                    m.set_slot_on(usize::from(s), v.round_ties_even() == 1.0);
                    self.pdc.switched = true;
                }
            }
            // A slot's mix level Round(12800 v); its dry level glides there.
            Target::SlotMix(t, s) => {
                if let Some(m) = self.tracks.get_mut(usize::from(t)) {
                    m.set_slot_mix(usize::from(s), r12800);
                    if len == 0 {
                        for fx in m.effects.iter_mut().filter(|f| f.slot == usize::from(s)) {
                            fx.dry = Glide::new(dsp::mixer::dry_level(fx.mix));
                        }
                    }
                }
            }
            // Plugin parameters: sampled through the tick by `run_param_automation`.
            // The tempo for the ticks after this one: BPM = (10000 + Round(single(v) * 512000)) / 1000 (spec:
            // audio/timing.md "Tempo that changes"; this tick's length was settled before).
            Target::Tempo => {
                let bpm = (10000.0 + (f64::from(v as f32) * 512000.0).round_ties_even()) / 1000.0;
                self.change_tempo(bpm);
            }
            // The channel rack's swing knob, mixer box and LED (spec: flp/events/automation.md "Targets"): the main
            // swing `v × 128` to the nearest step, the mixer track `v × 500` to the nearest track up to the last insert,
            // the switch on from 0.5.
            Target::MainSwing => self.set_swing(model::target::swing_of(v)),
            Target::MainPitch => self.set_main_pitch(model::target::main_pitch_of(v)),
            Target::ChannelMixerTrack(c) => {
                let last = self
                    .tracks
                    .len()
                    .saturating_sub(2)
                    .max(1)
                    .min(self.tracks.len() - 1);
                self.route_channel(
                    usize::from(c),
                    usize::from(model::target::mixer_track_of(v, last as u16)),
                );
            }
            Target::ChannelOn(c) => {
                self.switch_channel(usize::from(c), model::target::channel_on(v))
            }
            Target::ChannelParam(..) | Target::SlotParam(..) | Target::Other(_) => {}
        }
    }

    /// The project's main pitch (cents) from this tick on (spec: audio/voice-levels.md "The main pitch"): every channel
    /// that follows it has its pitch worked out again and its sounding voices follow, as for a change of the channel's
    /// own pitch; a channel that does not follow it is not touched.
    pub(super) fn set_main_pitch(&mut self, cents: i32) {
        for ch in self
            .channels
            .iter_mut()
            .filter(|c| c.main.is_some_and(|m| m != cents))
        {
            ch.main = Some(cents);
            ch.retune(ch.knob);
        }
    }

    /// The main swing in force from this tick on (spec: audio/swing.md, flp/events/automation.md "Targets"). How the
    /// original's notes follow a change in the middle of a pattern was not studied (audio/automation.md "Not covered");
    /// Haze's design: the notes not started yet are placed again with the new swing, each by its own position
    /// in its pattern as the song's layout places it, and one the change moves to before now starts now. Notes already
    /// started keep their place and length.
    pub(super) fn set_swing(&mut self, swing: u8) {
        if swing != self.swing {
            self.swing = swing;
            self.reswing();
        }
    }

    /// Places the notes not started yet that the swing can move ([`Swung`]) with the swing in force, keeping the list
    /// in tick order: after a change of the swing, and where playback goes on at a new place (a loop, a jump, a seek).
    pub(super) fn reswing(&mut self) {
        if !self.swung {
            return;
        }
        let (now, ppq, swing) = (self.tick, self.ppq, self.swing);
        let from = self.next_trigger.min(self.triggers.len());
        let mut moved = false;
        for t in &mut self.triggers[from..] {
            let Some(s) = t.swing.as_mut() else { continue };
            let delay = swing_delay(s.position, ppq, swing, s.share);
            let tick = (s.base + u64::from(delay)).max(now);
            if (delay, tick) != (s.delay, t.tick) {
                s.delay = delay;
                (t.tick, t.end) = (tick, s.end(tick));
                moved = true;
            }
        }
        if moved {
            // Stable: notes that start together keep their order.
            self.triggers[from..].sort_by_key(|t| t.tick);
        }
    }
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! In-place live project edits applied without rebuilding the audio engine.

use super::*;

/// A project edit a playing engine can take in place ([`Engine::apply_edit`]), so that moving a knob or a switch does
/// not build a new engine: the channels' volume, pan and pitch knobs and switch, and the mixer tracks' volume, pan,
/// separation, switch, effects switch, slot switches and mix levels and send levels, by index, as `Channel` and
/// `MixerTrack` hold them. Each holds when playback starts again elsewhere, as the project's own value would.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LiveEdit {
    ClipGain(usize, f32),
    ChannelVolume(usize, f64),
    ChannelPan(usize, f64),
    ChannelPitch(usize, i32),
    ChannelEnabled(usize, bool),
    /// Mixer destination of a channel, including its voices already playing.
    ChannelTrack(usize, u16),
    MixerVolume(usize, f64),
    MixerPan(usize, f64),
    MixerSeparation(usize, f64),
    /// Track, band, field (gain, frequency or width), stored EQ value.
    MixerEq(usize, usize, usize, i32),
    MixerPolarity(usize, bool),
    MixerSwap(usize, bool),
    /// Output and input latency in milliseconds.
    MixerLatency(usize, f32, f32),
    MixerDelayOutput(usize, bool),
    MixerEnabled(usize, bool),
    /// The track's "effect slots enabled" switch.
    MixerSlots(usize, bool),
    /// Track's effect slot list resized by adding/removing trailing empty default slots (no audio-thread rebuild).
    SlotCount(usize, usize),
    /// Track, slot, switch.
    SlotOn(usize, usize, bool),
    /// Track, slot, mix level 0..1.
    SlotMix(usize, usize, f64),
    /// Track, the track number it sends to (a route both projects have), level 0..1.
    Send(usize, u16, f64),
}

impl LiveEdit {
    /// `project` as this edit leaves it.
    pub fn apply_to(self, project: &mut Project) {
        let channel = |p: &mut Project, c: usize, f: &mut dyn FnMut(&mut model::Channel)| {
            if let Some(ch) = p.channels.get_mut(c) {
                f(ch);
            }
        };
        match self {
            LiveEdit::ClipGain(i, v) => {
                if let Some(c) = project.arrangement_mut().and_then(|a| a.clips.get_mut(i)) {
                    c.set_gain(v);
                }
            }
            LiveEdit::ChannelVolume(c, v) => channel(project, c, &mut |ch| ch.volume = v),
            LiveEdit::ChannelPan(c, p) => channel(project, c, &mut |ch| ch.pan = p),
            LiveEdit::ChannelPitch(c, cents) => {
                channel(project, c, &mut |ch| ch.pitch_cents = cents)
            }
            LiveEdit::ChannelEnabled(c, on) => channel(project, c, &mut |ch| ch.enabled = on),
            LiveEdit::ChannelTrack(c, t) => channel(project, c, &mut |ch| ch.mixer_track = t),
            LiveEdit::MixerEnabled(t, on) => {
                if let Some(m) = project.mixer.get_mut(t) {
                    m.enabled = on;
                }
            }
            LiveEdit::MixerSlots(t, on) => {
                if let Some(m) = project.mixer.get_mut(t) {
                    m.slots_enabled = on;
                }
            }
            LiveEdit::MixerPolarity(t, on) => {
                if let Some(m) = project.mixer.get_mut(t) {
                    m.polarity = on;
                }
            }
            LiveEdit::MixerSwap(t, on) => {
                if let Some(m) = project.mixer.get_mut(t) {
                    m.swap = on;
                }
            }
            LiveEdit::MixerLatency(t, output, input) => {
                if let Some(m) = project.mixer.get_mut(t) {
                    (m.latency_out, m.latency_in) = (output, input);
                }
            }
            LiveEdit::MixerDelayOutput(t, on) => {
                if let Some(m) = project.mixer.get_mut(t) {
                    m.delay_output = on;
                }
            }
            LiveEdit::SlotCount(t, count) => {
                if let Some(m) = project.mixer.get_mut(t) {
                    if count > m.slots.len() {
                        m.ensure_slots(count);
                    } else if count < m.slots.len() && m.slots[count..].iter().all(Option::is_none)
                    {
                        m.slots.truncate(count);
                        m.slot_on.truncate(count);
                        m.slot_mix.truncate(count);
                        m.slot_cpu.truncate(count);
                        m.slot_names.truncate(count);
                        m.slot_colors.truncate(count);
                        m.slot_icons.truncate(count);
                    }
                }
            }
            LiveEdit::SlotOn(t, k, on) => {
                if let Some(s) = project.mixer.get_mut(t).and_then(|m| m.slot_on.get_mut(k)) {
                    *s = on;
                }
            }
            LiveEdit::SlotMix(t, k, v) => {
                if let Some(s) = project.mixer.get_mut(t).and_then(|m| m.slot_mix.get_mut(k)) {
                    *s = v;
                }
            }
            LiveEdit::Send(t, d, v) => {
                if let Some(m) = project.mixer.get_mut(t) {
                    match m.send_levels.iter_mut().find(|(x, _)| *x == d) {
                        Some(l) => l.1 = v,
                        None => m.send_levels.push((d, v)),
                    }
                }
            }
            LiveEdit::MixerVolume(t, v) => {
                if let Some(m) = project.mixer.get_mut(t) {
                    m.volume = Some(v);
                }
            }
            LiveEdit::MixerPan(t, v) => {
                if let Some(m) = project.mixer.get_mut(t) {
                    m.pan = Some(v);
                }
            }
            LiveEdit::MixerSeparation(t, v) => {
                if let Some(m) = project.mixer.get_mut(t) {
                    m.stereo_separation = Some(v);
                }
            }
            LiveEdit::MixerEq(t, band, field, value) => {
                if let Some(v) = project
                    .mixer
                    .get_mut(t)
                    .and_then(|m| m.eq.get_mut(band))
                    .and_then(|b| b.get_mut(field))
                {
                    *v = value;
                }
            }
        }
    }
}

/// The edits that turn `sent` into `new`, when those are all that differ and there is one at least; `sent` is left with
/// them applied. `None`: something else differs, or nothing does, and a new engine is built as ever (it also reads the
/// program's settings). A track's level that goes unset is not such an edit.
pub fn live_edits(sent: &mut Project, new: &Project) -> Option<Vec<LiveEdit>> {
    if sent.channels.len() != new.channels.len() || sent.mixer.len() != new.mixer.len() {
        return None;
    }
    let mut edits = Vec::new();
    if sent.arrangement_index() != new.arrangement_index() {
        return None;
    }
    match (sent.arrangement(), new.arrangement()) {
        (Some(a), Some(b)) if a.clips.len() == b.clips.len() => {
            for (i, (a, b)) in a.clips.iter().zip(&b.clips).enumerate() {
                if a.gain() != b.gain() {
                    edits.push(LiveEdit::ClipGain(i, b.gain()));
                }
            }
        }
        (None, None) => {}
        _ => return None,
    }
    for (c, (a, b)) in sent.channels.iter().zip(&new.channels).enumerate() {
        if a.volume != b.volume {
            edits.push(LiveEdit::ChannelVolume(c, b.volume));
        }
        if a.pan != b.pan {
            edits.push(LiveEdit::ChannelPan(c, b.pan));
        }
        if a.pitch_cents != b.pitch_cents {
            edits.push(LiveEdit::ChannelPitch(c, b.pitch_cents));
        }
        if a.enabled != b.enabled {
            edits.push(LiveEdit::ChannelEnabled(c, b.enabled));
        }
        if a.mixer_track != b.mixer_track {
            edits.push(LiveEdit::ChannelTrack(c, b.mixer_track));
        }
    }
    for (t, (a, b)) in sent.mixer.iter().zip(&new.mixer).enumerate() {
        for band in 0..3 {
            for field in 0..3 {
                if a.eq[band][field] != b.eq[band][field] {
                    edits.push(LiveEdit::MixerEq(t, band, field, b.eq[band][field]));
                }
            }
        }
        if let (true, Some(v)) = (a.volume != b.volume, b.volume) {
            edits.push(LiveEdit::MixerVolume(t, v));
        }
        if let (true, Some(v)) = (a.pan != b.pan, b.pan) {
            edits.push(LiveEdit::MixerPan(t, v));
        }
        if let (true, Some(v)) = (
            a.stereo_separation != b.stereo_separation,
            b.stereo_separation,
        ) {
            edits.push(LiveEdit::MixerSeparation(t, v));
        }
        if a.enabled != b.enabled {
            edits.push(LiveEdit::MixerEnabled(t, b.enabled));
        }
        if a.polarity != b.polarity {
            edits.push(LiveEdit::MixerPolarity(t, b.polarity));
        }
        if a.swap != b.swap {
            edits.push(LiveEdit::MixerSwap(t, b.swap));
        }
        if (a.latency_out, a.latency_in) != (b.latency_out, b.latency_in) {
            edits.push(LiveEdit::MixerLatency(t, b.latency_out, b.latency_in));
        }
        if a.delay_output != b.delay_output {
            edits.push(LiveEdit::MixerDelayOutput(t, b.delay_output));
        }
        if a.slots_enabled != b.slots_enabled {
            edits.push(LiveEdit::MixerSlots(t, b.slots_enabled));
        }
        if a.slots.len() != b.slots.len() {
            let shared = a.slots.len().min(b.slots.len());
            let trailing_empty = |m: &model::MixerTrack| {
                (shared..m.slots.len()).all(|k| {
                    m.slots[k].is_none()
                        && m.slot_on(k)
                        && m.slot_mix(k) == 1.0
                        && m.slot_cpu(k) == model::PluginCpu::default()
                        && m.slot_names[k].is_none()
                        && m.slot_colors[k].is_none()
                        && m.slot_icons[k].is_none()
                })
            };
            if (b.slots.len() > a.slots.len() && trailing_empty(b))
                || (a.slots.len() > b.slots.len() && trailing_empty(a))
            {
                edits.push(LiveEdit::SlotCount(t, b.slots.len()));
            }
        }
        for k in 0..a.slot_on.len().min(b.slot_on.len()) {
            if a.slot_on[k] != b.slot_on[k] {
                edits.push(LiveEdit::SlotOn(t, k, b.slot_on[k]));
            }
        }
        for k in 0..a.slot_mix.len().min(b.slot_mix.len()) {
            if a.slot_mix[k] != b.slot_mix[k] {
                edits.push(LiveEdit::SlotMix(t, k, b.slot_mix[k]));
            }
        }
        // Levels of the routes both have; a route added or taken away is a new engine.
        if a.routes == b.routes {
            for &(d, v) in &b.send_levels {
                if a.send_levels.iter().find(|(x, _)| *x == d).map(|l| l.1) != Some(v)
                    && b.routes.contains(&d)
                {
                    edits.push(LiveEdit::Send(t, d, v));
                }
            }
        }
    }
    if edits.is_empty() {
        return None;
    }
    for e in &edits {
        e.apply_to(sent);
    }
    (*sent == *new).then_some(edits)
}

impl Engine {
    /// Takes a project edit in place (see [`LiveEdit`]), as a new engine for the edited project would have it.
    pub fn apply_edit(&mut self, edit: LiveEdit) {
        match edit {
            // What a new start of playback puts back (`ChannelState::reset`, `MixTrack::restore`) changes with each.
            LiveEdit::ClipGain(index, gain) => {
                // Future starts use the new level immediately. Sounding voices ramp independently.
                for t in self.triggers.iter_mut().chain(&mut self.late) {
                    if let Some(s) = t.shape.as_mut().filter(|s| s.clip == Some(index)) {
                        s.ramp_gain(0, gain, 0);
                    }
                }
                let frames = (f64::from(self.rate) * 0.005).round().max(1.0) as u64;
                for v in &mut self.voices {
                    if let Some(s) = v.shape.as_mut().filter(|s| s.clip == Some(index)) {
                        s.ramp_gain(v.age, gain, frames);
                    }
                }
                for v in &mut self.inst_shapes {
                    if v.shape.clip == Some(index) {
                        v.shape.ramp_gain(v.age, gain, frames);
                        v.sent = None;
                    }
                }
            }
            LiveEdit::ChannelVolume(c, v) => {
                if let Some(ch) = self.channels.get_mut(c) {
                    ch.glide(Some(v), None, 0);
                    ch.init_v = v;
                    ch.init.0 = ch.start_volume();
                }
            }
            LiveEdit::ChannelPan(c, p) => {
                if let Some(ch) = self.channels.get_mut(c) {
                    ch.glide(None, Some(p), 0);
                    ch.init.1 = p;
                }
            }
            LiveEdit::ChannelPitch(c, cents) => {
                if let Some(ch) = self.channels.get_mut(c) {
                    ch.init_knob = f64::from(cents);
                    ch.retune(f64::from(cents));
                    ch.init.2 = ch.base_rate;
                }
            }
            LiveEdit::ChannelEnabled(c, on) => {
                self.switch_channel(c, on);
                if let Some(ch) = self.channels.get_mut(c) {
                    ch.stored.0 = on;
                    ch.init.0 = ch.start_volume();
                }
            }
            LiveEdit::ChannelTrack(c, track) => {
                self.route_channel(c, usize::from(track));
                if let Some(ch) = self.channels.get_mut(c) {
                    ch.stored.1 = usize::from(track).min(self.tracks.len() - 1);
                }
            }
            LiveEdit::MixerVolume(t, v)
            | LiveEdit::MixerPan(t, v)
            | LiveEdit::MixerSeparation(t, v) => {
                if let Some(m) = self.tracks.get_mut(t) {
                    match edit {
                        LiveEdit::MixerVolume(..) => {
                            (m.vol, m.stored.vol) =
                                ((v * 16000.0).round() as i32, (v * 16000.0).round() as i32)
                        }
                        LiveEdit::MixerPan(..) => {
                            (m.pan, m.stored.pan) =
                                ((v * 6400.0).round() as i32, (v * 6400.0).round() as i32)
                        }
                        _ => {
                            (m.sep, m.stored.sep) =
                                ((v * 64.0).round() as i32, (v * 64.0).round() as i32)
                        }
                    }
                    m.matrix = m.compute_matrix();
                }
            }
            LiveEdit::MixerEnabled(t, on) => {
                if let Some(m) = self.tracks.get_mut(t) {
                    m.on = on;
                    m.matrix = m.compute_matrix();
                }
            }
            LiveEdit::MixerEq(t, band, field, value) => {
                if let Some(m) = self.tracks.get_mut(t)
                    && let Some(stored) = m.stored.eq.get_mut(band).and_then(|b| b.get_mut(field))
                {
                    *stored = value;
                    m.eq.set(band, field, value);
                }
            }
            LiveEdit::MixerPolarity(t, on) | LiveEdit::MixerSwap(t, on) => {
                if let Some(m) = self.tracks.get_mut(t) {
                    match edit {
                        LiveEdit::MixerPolarity(..) => m.polarity = on,
                        _ => m.swap = on,
                    }
                    m.matrix = m.compute_matrix();
                }
            }
            LiveEdit::MixerLatency(t, output, input) => {
                if let Some(m) = self.tracks.get_mut(t) {
                    let max = model::LATENCY_MAX_MS as f32;
                    let bounded = |v: f32| {
                        if v.is_finite() {
                            v.clamp(-max, max)
                        } else {
                            0.0
                        }
                    };
                    m.latency = (bounded(output), bounded(input));
                    self.pdc.due = true;
                }
            }
            LiveEdit::MixerDelayOutput(t, on) => {
                if let Some(m) = self.tracks.get_mut(t) {
                    m.delay_output = on;
                    self.pdc.due = true;
                }
            }
            LiveEdit::MixerSlots(t, on) => {
                if let Some(m) = self.tracks.get_mut(t) {
                    m.slots_enabled = on;
                    self.pdc.switched = true;
                }
            }
            LiveEdit::SlotCount(..) => {}
            LiveEdit::SlotOn(t, k, on) => {
                if let Some(m) = self
                    .tracks
                    .get_mut(t)
                    .filter(|_| k < model::MAX_MIXER_SLOTS)
                {
                    m.set_slot_on(k, on);
                    m.stored.slot_on[k] = on;
                    self.pdc.switched = true;
                }
            }
            LiveEdit::SlotMix(t, k, v) => {
                if let Some(m) = self
                    .tracks
                    .get_mut(t)
                    .filter(|_| k < model::MAX_MIXER_SLOTS)
                {
                    m.set_slot_mix(k, mix_level(v));
                    m.stored.slot_mix[k] = mix_level(v);
                }
            }
            LiveEdit::Send(t, d, v) => {
                if let Some(m) = self.tracks.get_mut(t) {
                    let gain = dsp::mixer::send_gain((v * 16000.0).round() as i32);
                    if let Some(i) = m.routes.iter().position(|r| r.dest == usize::from(d)) {
                        m.routes[i].gain = gain;
                        if let Some(s) = m.stored.sends.get_mut(i) {
                            *s = gain;
                        }
                    }
                }
            }
        }
    }
}

// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 thacer13
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Project-to-engine construction: samples, channels, mixer graph, and playback schedule.

use crossbeam_queue::ArrayQueue;
use dsp::glide::Glide;
use model::{ChannelKind, ClipSource, Project, Stretching};

use super::{
    click_bars, clip_audible, controllers, ctl_to, fallback_tone, keyed_copy, layers, marks,
    mix_level, multicore, notes, param_auto, pdc, phase_frame, processing_order, reversed_copy,
    schedule, schedule_controls, stretched_frames, rec, Adjust, AutoClip, BUSY_WAIT, ChannelState,
    ClipShape, CtlEvent, CtlTo, Engine, EngineReport, Fx, FxSlot, InstTuning, MixTrack, PlayMode,
    Route, Sched, SINC_W, TrackCapture, Trigger,
};
use crate::clock::Clock;
use crate::envelope;
use crate::instrument::{SharedInstrument, Slot, MIXER_MIDI_LIMIT};
use crate::laws;
use crate::sample::SampleLibrary;

impl Engine {
    pub fn new(project: &Project, library: &mut SampleLibrary, rate: u32, mode: PlayMode) -> Self {
        Self::build(project, library, rate, mode, &[])
    }

    /// `new` with hosted instruments on channels (rack rows) from the start, each attached as `set_instrument` does.
    /// The engine never plays the sample of a sampler or audio clip channel among them: of it, it keeps only the length
    /// and the rate (trims, stretching, how long a one-shot note rings) where the library reads them without decoding
    /// the file (`SampleLibrary::length`), not the decoded frames (spec: plugins/lemon-sampler.md "Keep on disk (Lemon
    /// Studio)"). A channel whose instrument comes later (`set_instrument`) keeps its decoded sample, as before.
    pub fn with_instruments(
        project: &Project,
        library: &mut SampleLibrary,
        rate: u32,
        mode: PlayMode,
        instruments: &[(usize, SharedInstrument)],
    ) -> Self {
        let hosted: Vec<usize> = instruments.iter().map(|(row, _)| *row).collect();
        let mut e = Self::build(project, library, rate, mode, &hosted);
        for (row, inst) in instruments {
            e.set_instrument(*row, inst.clone());
        }
        e
    }

    fn build(
        project: &Project,
        library: &mut SampleLibrary,
        rate: u32,
        mode: PlayMode,
        hosted: &[usize],
    ) -> Self {
        super::voices::prepare();
        let mut report = EngineReport::default();
        let tempo = project
            .tempo
            .filter(|t| t.is_finite() && *t > 0.0)
            .unwrap_or(140.0);
        let ppq = project.ppq.max(1);
        // The tempo the ticks run at (spec: audio/timing.md "The tempo counts the bar's beats").
        let tick_tempo = project.tick_tempo(tempo);
        let n_tracks = project.mixer.len().max(1);
        // The panning law of the channel and mixer track pans (event 23; spec: audio/gain-laws.md "Panning law:
        // Triangular"). Not of other pans: whether it moves them was not measured. An edit is heard from the next tick,
        // as any pan edit (`continue_from`).
        let pan_law = laws::PanLaw::from_event(project.panning_law);

        let mut channels: Vec<ChannelState> = project
            .channels
            .iter()
            .enumerate()
            .map(|(row, ch)| {
                let plays_sample = matches!(ch.kind, ChannelKind::Sampler | ChannelKind::AudioClip);
                if ch.kind == ChannelKind::Plugin {
                    report.plugin_channels_silent += 1;
                }
                // A channel its hosted instrument plays: the length and rate of its sample are all it needs.
                let length = ch
                    .sample_path
                    .as_deref()
                    .filter(|_| plays_sample && hosted.contains(&row))
                    .and_then(|p| library.length(p));
                // The hosted sampler loops the sample: "Use loop points" is on (a sampler's default; an audio clip's is
                // off) and there is a loop, the channel's own (one that is not the whole file) or the file's. Its voices
                // are not one-shot voices: they sound until their note ends (spec: audio/note-rules.md, audio/sampler.md
                // "The sample file"). The engine's own voices never loop.
                let use_loop = ch
                    .sound
                    .sampler_flags
                    .map_or(ch.kind == ChannelKind::Sampler, |f| {
                        f & model::ChannelSound::USE_LOOP != 0
                    });
                let own_loop = |n: usize| {
                    ch.sound
                        .loop_points
                        .is_some_and(|[a, b]| b > a && (a > 0 || b < n as i64))
                };
                let looped = length.is_some_and(|(n, _)| {
                    use_loop
                        && (own_loop(n)
                            || ch
                                .sample_path
                                .as_deref()
                                .is_some_and(|p| library.file_loops(p)))
                });
                let sample = if plays_sample && length.is_none() {
                    match ch.sample_path.as_deref() {
                        Some(p) => {
                            let s = library.get(p);
                            if s.is_none() {
                                report.missing_samples.push(p.to_string());
                            }
                            s
                        }
                        // Haze choice: an empty sampler channel plays a built-in tone so new
                        // projects make sound (FL's empty sampler is silent).
                        None if ch.kind == ChannelKind::Sampler => Some(
                            library
                                .tones
                                .entry(rate)
                                .or_insert_with(|| fallback_tone(rate))
                                .clone(),
                        ),
                        None => None,
                    }
                } else {
                    None
                };
                let env_on = ch.kind == ChannelKind::Sampler;
                let adjust = Adjust::of(ch);
                let volume = if ch.enabled {
                    laws::channel_gain(ch.volume) * f64::from(adjust.mult)
                } else {
                    0.0
                };
                // Stretching (spec: audio/time-stretch.md): resample plays the sample faster or slower; the other methods
                // play a stretched copy, made once per library (the realtime ones one copy per key, made below). A
                // library that leaves stretching to the host's sampler plugin plays them by resampling instead, at the
                // stretched length.
                let played = sample.as_ref().map(|s| (s.frames(), s.rate)).or(length);
                let mut how =
                    played
                        .filter(|_| plays_sample)
                        .map_or(Stretching::None, |(frames, r)| {
                            ch.sound
                                .stretching(frames as f64 / f64::from(r.max(1)), tick_tempo)
                        });
                let seek_pitch =
                    !matches!(how, Stretching::Realtime { .. }) && ch.sound.channel_pitch_applies();
                if library.resample_stretches
                    && let Stretching::Whole { factor, .. } | Stretching::Realtime { factor, .. } =
                        how
                {
                    how = Stretching::Resample {
                        speed: 1.0 / factor,
                    };
                }
                let (mut sample, mut length, mut speed, mut from_scale, mut realtime) =
                    (sample, length, 1.0, 1.0, None);
                match how {
                    Stretching::None => {}
                    Stretching::Resample { speed: s } => speed = s,
                    Stretching::Whole { factor, cents } => {
                        from_scale = factor;
                        sample = sample.map(|s| {
                            library.stretched(
                                &s,
                                stretched_frames(s.frames(), factor),
                                2f64.powf(cents / 1200.0),
                            )
                        });
                        // The instrument plays it: the stretched copy's length is all the trims need.
                        length = length.map(|(frames, r)| (stretched_frames(frames, factor), r));
                    }
                    Stretching::Realtime { factor, cents } => {
                        from_scale = factor;
                        realtime = Some((factor, cents));
                    }
                }
                let pitched = ch.sound.channel_pitch_applies() && realtime.is_none();
                let src_ratio = played.map_or(1.0, |(_, r)| f64::from(r) / f64::from(rate)) * speed;
                let insert = usize::from(ch.mixer_track).min(n_tracks - 1);
                let knob = f64::from(ch.pitch_cents);
                let main = ch
                    .misc
                    .main_pitch
                    .then(|| i32::from(project.main_pitch.unwrap_or(0)));
                let mut state = ChannelState {
                    sample,
                    length,
                    volume,
                    pan: ch.pan,
                    pan_law,
                    insert,
                    route_fade: None,
                    route_pending: None,
                    base_rate: src_ratio,
                    enabled: ch.enabled,
                    stored: (ch.enabled, insert),
                    src_ratio,
                    seek_pitch,
                    knob,
                    init_knob: knob,
                    bend: 0.0,
                    fine: ch.misc.fine,
                    root: ch.misc.root,
                    main,
                    init_main: main,
                    pitched,
                    init: (volume, ch.pan, src_ratio),
                    vol_v: ch.volume,
                    init_v: ch.volume,
                    serial: 0,
                    ramp: None,
                    vol_env: env_on
                        .then(|| envelope::Params::new(&ch.envelopes[model::Envelope::VOLUME]))
                        .flatten(),
                    pitch_env: env_on
                        .then(|| envelope::Params::new(&ch.envelopes[model::Envelope::PITCH]))
                        .flatten(),
                    frame_s: 1.0 / f64::from(rate),
                    plugin: ch.kind == ChannelKind::Plugin,
                    smart: ch.misc.cpu.smart_disable,
                    own_tuning: ch.kind.is_sampler(),
                    instrument: Slot::default(),
                    outputs: Vec::new(),
                    rules: notes::Rules::new(&ch.misc, ppq),
                    from_scale,
                    realtime,
                    keyed: Vec::new(),
                    reversed: Vec::new(),
                    clip_level: if ch.kind == ChannelKind::AudioClip {
                        dsp::level::audio_clip_level()
                    } else {
                        1.0
                    },
                    adjust,
                    init_adjust: adjust,
                    layer: (ch.kind == ChannelKind::Layer).then(|| layers::Layer::of(ch)),
                    voicing: crate::instrument::ChannelVoicing::of(ch, ppq),
                    via: None,
                };
                state.retune(knob);
                state.init.2 = state.base_rate;
                // What the note rules need to know of the channel's voices (spec: audio/note-rules.md).
                let played = state.played();
                let r = &mut state.rules;
                r.plugin = ch.kind == ChannelKind::Plugin;
                r.one_shot = ch.kind.is_sampler() && state.vol_env.is_none() && !looped;
                r.root = ch.misc.root;
                r.close = notes::closing_frames(ch.sound.declick, rate);
                r.ring = match (played, r.plugin) {
                    _ if looped => f64::INFINITY,
                    (Some((frames, _)), false) if frames > 0 => {
                        frames as f64 / state.src_ratio.max(1e-9)
                            * state.realtime.map_or(1.0, |t| t.0.max(1e-9))
                    }
                    _ => f64::INFINITY,
                };
                if looped {
                    let release = state
                        .vol_env
                        .as_ref()
                        .map_or(0.0, |e| e.release_seconds() * f64::from(rate));
                    r.tail = release + f64::from(r.close);
                }
                state
            })
            .collect();

        let tracks: Vec<MixTrack> = if project.mixer.is_empty() {
            vec![MixTrack {
                eq: dsp::mixer::TrackEq::new(dsp::mixer::EQ_DEFAULT, rate),
                law: pan_law,
                output: 0,
                ..MixTrack::unity()
            }]
        } else {
            project
                .mixer
                .iter()
                .map(|m| {
                    let mut effects = Vec::new();
                    for (k, slot) in m.slots.iter().enumerate().take(model::MAX_MIXER_SLOTS) {
                        let Some(slot) = slot else { continue };
                        match crate::effects::from_slot(&slot.name, &slot.state, rate) {
                            Some(mut fx) => {
                                fx.set_tempo(tempo);
                                effects.push(
                                    FxSlot::new(
                                        k,
                                        m.slot_on(k),
                                        mix_level(m.slot_mix(k)),
                                        m.slot_cpu(k).smart_disable,
                                        Fx::Own(fx),
                                    )
                                    .with_own_source(slot),
                                );
                                report.effects_active += 1;
                            }
                            None => report.effects_bypassed += 1,
                        }
                    }
                    let routes = if m.index == 0 {
                        vec![]
                    } else {
                        m.routes
                            .iter()
                            .filter(|&&r| usize::from(r) < n_tracks && r != m.index)
                            .map(|&r| {
                                // A route without a level record is at unity (spec: flp/engine-events.md "The mixer").
                                let level =
                                    m.send_levels.iter().find(|(d, _)| *d == r).map(|&(_, l)| l);
                                let gain = level.map_or(1.0, |l| {
                                    dsp::mixer::send_gain((l * 16000.0).round() as i32)
                                });
                                Route {
                                    dest: usize::from(r),
                                    gain,
                                    glide: Glide::new(gain),
                                    pad: pdc::Pad::default(),
                                }
                            })
                            .collect()
                    };
                    let mut slot_on = [true; model::MAX_MIXER_SLOTS];
                    let mut slot_mix = [12800; model::MAX_MIXER_SLOTS];
                    let mut slot_smart = [false; model::MAX_MIXER_SLOTS];
                    for (k, on) in m
                        .slot_on
                        .iter()
                        .copied()
                        .enumerate()
                        .take(model::MAX_MIXER_SLOTS)
                    {
                        slot_on[k] = on;
                    }
                    for (k, mix) in m
                        .slot_mix
                        .iter()
                        .copied()
                        .enumerate()
                        .take(model::MAX_MIXER_SLOTS)
                    {
                        slot_mix[k] = mix_level(mix);
                    }
                    for (k, cpu) in m
                        .slot_cpu
                        .iter()
                        .copied()
                        .enumerate()
                        .take(model::MAX_MIXER_SLOTS)
                    {
                        slot_smart[k] = cpu.smart_disable;
                    }
                    let mut t = MixTrack {
                        wave: Box::default(),
                        vol: (m.volume.unwrap_or(0.8) * 16000.0).round() as i32,
                        pan: (m.pan.unwrap_or(0.0) * 6400.0).round() as i32,
                        sep: (m.stereo_separation.unwrap_or(0.0) * 64.0).round() as i32,
                        on: m.enabled,
                        law: pan_law,
                        swap: m.swap,
                        polarity: m.polarity,
                        slots_enabled: m.slots_enabled,
                        threaded: m.threaded,
                        eq: dsp::mixer::TrackEq::new(m.eq, rate),
                        effects,
                        slot_on,
                        slot_mix,
                        slot_smart,
                        routes,
                        latency: m.latency(),
                        input: if m.monitored() { m.audio_in } else { -1 },
                        output: m.audio_out,
                        delay_output: m.delay_output,
                        rec: rec::Arm::of(m),
                        ..MixTrack::unity()
                    };
                    // At the start of the song every gain is at its target.
                    t.matrix = t.compute_matrix();
                    t.gains = t.matrix.map(|r| r.map(Glide::new));
                    t.mute_gain = Glide::new(if t.on { 1.0 } else { 0.0 });
                    t.store();
                    t
                })
                .collect()
        };
        let order = processing_order(&tracks);

        let mut controls: Vec<CtlEvent> = schedule_controls(project, mode)
            .into_iter()
            .map(|(tick, kind, value)| CtlEvent {
                tick,
                to: ctl_to(kind),
                value,
            })
            .filter(|e| !matches!(e.to, CtlTo::Channel(c, _) if c >= channels.len()))
            .collect();
        controls.sort_by_key(|c| c.tick); // stable: equal ticks keep their order
        // Imported tempo points can precede the UI's 10 BPM minimum.
        let lowest_tempo = controls
            .iter()
            .filter_map(|c| match c.to {
                CtlTo::Target(model::target::Target::Tempo) if c.value > 0 => {
                    Some(f64::from(c.value) / 1000.0)
                }
                _ => None,
            })
            .fold(tempo, f64::min);
        let max_frames = super::max_tick_frames(rate, ppq, project.bar().1, lowest_tempo);
        let (mut sched, end_tick) = schedule(project, mode, &mut report);
        sched.sort_by_key(|s| (s.tick, s.start_phase));
        let mut triggers: Vec<Trigger> = sched
            .into_iter()
            .filter_map(|n: Sched| {
                let state = channels.get(n.channel)?;
                if state.played().is_none() && !state.plugin && state.layer.is_none() {
                    return None;
                }
                let (from, start, stop) = match state.played() {
                    // Trims are source time: in a stretched copy they come `from_scale` times later (spec:
                    // audio/time-stretch.md "Trims").
                    Some((frames, r)) if frames > 0 => {
                        let at = |s: f64| s * f64::from(r) * state.from_scale;
                        let played = frames as f64
                            * if state.realtime.is_some() {
                                state.from_scale
                            } else {
                                1.0
                            };
                        let from = at(n.from_s).min(played);
                        if n.reverse {
                            // The window read from its end: places in the reversed sample.
                            let to = n.to_s.map_or(played, |s| at(s).min(played));
                            let rf = (played - to).max(0.0);
                            (
                                rf,
                                (rf / played) as f32,
                                if from > 0.0 {
                                    ((played - from) / played).max(1e-9) as f32
                                } else {
                                    0.0
                                },
                            )
                        } else {
                            (
                                from,
                                (from / played) as f32,
                                n.to_s
                                    .map_or(0.0, |s| (at(s).min(played) / played).max(1e-9) as f32),
                            )
                        }
                    }
                    _ => (0.0, 0.0, 0.0),
                };
                Some(Trigger {
                    playlist_track: n.playlist_track,
                    tick: n.tick,
                    start_phase: n.start_phase,
                    at: n.tick,
                    channel: n.channel,
                    // The note's fine pitch is the voice's pitch offset, kept apart from its key (spec: audio/voice-levels.md).
                    rate: laws::playback_rate(n.key, laws::fine_pitch_cents(n.fine) + n.cents),
                    fine: (laws::fine_pitch_cents(n.fine) + n.cents) as f32 / 100.0,
                    cut: n.cut,
                    cut_phase: n.cut_phase,
                    // A playlist audio clip's voice has its own volume in place of a velocity: unity through a channel at
                    // its default volume, centred (spec: audio/audio-clips.md "Level").
                    vel: if n.cut.is_some() {
                        f64::from(dsp::level::audio_clip_level())
                    } else {
                        laws::velocity_gain(n.velocity)
                    },
                    pan: laws::note_pan(n.pan),
                    key: n.key,
                    end: (n.len > 0).then_some(n.tick + n.len),
                    velocity: n.velocity,
                    levels: crate::NoteLevels {
                        reverse: n.reverse,
                        ..crate::NoteLevels::of_bytes(n.pan, n.mod_x, n.mod_y)
                    },
                    from,
                    start,
                    stop,
                    buf: 0,
                    reverse: n.reverse,
                    // Every playlist clip has a shape (a plain one without fades or gain), so an instrument that takes
                    // voice gains gets the channel's clip level on the clips' voices alone (`instrument_job`).
                    shape: n.cut.and(n.clip).map(|fx| {
                        let ms = |v: f32| {
                            (f64::from(v.max(0.0)) * f64::from(rate) / 1000.0).round() as u64
                        };
                        let frame = |tick| Clock::frame_of_tick(rate, ppq, tick_tempo, tick);
                        let phase = |tick, p| {
                            phase_frame(p, frame(tick + 1).saturating_sub(frame(tick)) as usize)
                                as u64
                        };
                        let total = (frame(n.tick + n.len) + phase(n.tick + n.len, n.cut_phase))
                            .saturating_sub(frame(n.tick) + phase(n.tick, n.start_phase));
                        ClipShape {
                            since: 0,
                            total,
                            fade_in: ms(fx.fade_in.0),
                            fade_out: ms(fx.fade_out.0),
                            tension_in: f64::from(fx.fade_in.1),
                            tension_out: f64::from(fx.fade_out.1),
                            gain: fx.gain,
                            clip: Some(fx.index),
                            gain_from: fx.gain,
                            gain_start: 0,
                            gain_frames: 0,
                            declick: 0,
                        }
                    }),
                    slide: n.slide,
                    colour: n.colour,
                    porta: n.porta,
                    via: None,
                    cuts: None,
                    swing: n.swing,
                })
            })
            .collect();

        // Realtime stretch methods: each key a channel's notes play gets the sample stretched at that pitch (the
        // channel's pitch with its fine tune, root and main pitch, and the stretch's own included), and its notes play
        // that copy as it is.
        for t in triggers.iter_mut() {
            if let Some(i) = keyed_copy(&mut channels[t.channel], library, t.key) {
                t.buf = (i + 1) as u16;
                t.rate = 1.0;
            }
            // A reversed audio clip plays the reversed copy of its buffer (a hosted sampler reverses it itself).
            if t.reverse
                && channels[t.channel].sample.is_some()
                && let Some(b) = reversed_copy(&mut channels[t.channel], library, t.buf)
            {
                t.buf = b;
            }
        }
        // A layer's notes play on its children: they get the copies for the keys the layer plays.
        let layered: Vec<(usize, u16)> = triggers
            .iter()
            .filter_map(|t| {
                channels[t.channel]
                    .layer
                    .as_ref()
                    .map(|l| (l.children.clone(), t.key))
            })
            .flat_map(|(children, key)| children.into_iter().map(move |c| (c, key)))
            .collect();
        for (c, key) in layered {
            if let Some(ch) = channels.get_mut(c) {
                keyed_copy(ch, library, key);
            }
        }

        // Automation clips (song mode only): each plays its curve onto its target from its start to its end.
        let mut curves = Vec::new();
        let mut autos = Vec::new();
        if mode == PlayMode::Song {
            for c in project
                .arrangement()
                .map(|a| a.clips.as_slice())
                .unwrap_or(&[])
            {
                let ClipSource::Channel(ch) = c.source else {
                    continue;
                };
                let Some(a) = project.automation(ch) else {
                    continue;
                };
                if a.targets.is_empty() || !clip_audible(project, c) {
                    continue;
                }
                // A clip drives every target it is linked to; unknown targets are left out, and a clip without a known
                // one is ignored (spec: flp/events/automation.md "Event 227").
                let targets: Vec<_> = a
                    .targets
                    .iter()
                    .map(|&t| model::target::decode(t))
                    .filter(|t| !matches!(t, model::target::Target::Other(_)))
                    .collect();
                if targets.is_empty() {
                    report.automation_clips_ignored += 1;
                    continue;
                }
                let curve = match curves
                    .iter()
                    .position(|x: &model::Automation| x.channel == ch)
                {
                    Some(i) => i,
                    None => {
                        curves.push(a.clone());
                        curves.len() - 1
                    }
                };
                // The range comes from the clip channel's pan and volume (spec: audio/automation.md "Range").
                let (pan, volume) = project
                    .channels
                    .iter()
                    .find(|x| x.index == ch)
                    .map_or((-1.0, 1.0), |x| (x.pan, x.volume));
                autos.push(AutoClip {
                    start: u64::from(c.position),
                    end: u64::from(c.end()),
                    from_beat: c.window.map_or(0.0, |w| w.0),
                    curve,
                    targets,
                    walk: None,
                    out: model::clip_lfo::ClipOut::new(&a.lfo, pan, volume, ppq),
                    env: None,
                });
            }
        }
        // Later clips win where clips on the same target overlap.
        autos.sort_by_key(|a| a.start);
        // The initial values, in song mode. Where playback starts the app has already set them in the project.
        let init = if mode == PlayMode::Song {
            project
                .init_controls
                .iter()
                .filter_map(|c| {
                    Some((
                        model::target::decode(c.target),
                        (c.unit()? * 1_073_741_824.0).round_ties_even() as i64,
                    ))
                })
                .collect()
        } else {
            Vec::new()
        };

        let main_volume = project
            .main_volume
            .unwrap_or(model::Project::MAIN_VOLUME_DEFAULT);
        let main_gain = dsp::level::curve(f32::from(main_volume) * dsp::level::R12800);
        // Song markers belong to the arrangement even when it has no clips.
        let marks = match project.arrangement().filter(|_| mode == PlayMode::Song) {
            Some(a) => marks::Marks::new(&a.markers),
            None => marks::Marks::default(),
        };
        let mut pdc = pdc::Pdc::new(channels.len(), tracks.iter().map(|t| t.slot_on));
        pdc.manual = project.pdc_off;
        pdc.prepare_tracks(&tracks);
        let bus = (0..tracks.len())
            .map(|_| Vec::with_capacity(max_frames.saturating_mul(2)))
            .collect();
        let auto_capacity =
            autos.iter().map(|a| a.targets.len()).sum::<usize>() + controls.len() + init.len();
        let param_curves = autos
            .iter()
            .flat_map(|a| &a.targets)
            .filter(|&&t| param_auto::is_param(t))
            .count();
        let slide_scratch = Vec::with_capacity(triggers.iter().filter(|t| t.slide).count());
        let mut multicore = multicore::Multicore::new(crate::parallel::global());
        multicore.prepare(channels.len(), &tracks, &order, max_frames);
        let late_cap = triggers.len().min(256);
        let mut engine = Engine {
            instrument_playlist_tracks: vec![None; project.channels.len()],
            wave_frame: None,
            playlist_peaks: vec![0.0; project.arrangement().map_or(0, |a| a.tracks.len())],
            channel_peaks: vec![0.0; project.channels.len()],
            main_gain,
            main_glide: dsp::glide::Glide::new(main_gain),
            exporting: false,
            buffered_render: false,
            plugins_offline: false,
            export_high_quality: true,
            max_frames,
            preparation: Default::default(),
            params: param_auto::ParamAuto::new(auto_capacity, param_curves, max_frames),
            // Seeded, one output taken, at every start of playback or of a render (spec: audio/channel-misc.md "FL's
            // random generator"; whether FL's live playback draws as its render does is not covered, Haze
            // does).
            rng: layers::Mt19937::for_playback(),
            autos,
            curves,
            auto_last: Vec::with_capacity(auto_capacity),
            auto_values: Vec::with_capacity(auto_capacity),
            auto_from: 0,
            ctl_links: controllers::links(project),
            init,
            rate,
            channels,
            bus,
            tracks,
            order,
            swing: project.swing.unwrap_or(0).min(128),
            swung: triggers.iter().any(|t| t.swing.is_some()),
            origins: triggers.iter().map(Trigger::origin).collect(),
            has_audio_clips: triggers.iter().any(|t| t.cut.is_some()),
            triggers,
            next_trigger: 0,
            late: Vec::with_capacity(late_cap),
            slide_scratch,
            relaunch_clips: false,
            truncated_on_transport: false,
            controls,
            next_ctl: 0,
            sounding: Vec::with_capacity(256),
            voices: Vec::with_capacity(1024),
            clock: Clock::new(rate, ppq, tick_tempo),
            tick: 0,
            frame: 0,
            end_tick,
            looping: false,
            loop_range: None,
            live_only: false,
            awake: false,
            tail_done: false,
            held: false,
            count_in: 0,
            count_in_len: 0,
            nudge: None,
            nudged: 0,
            half: None,
            halved: false,
            run_on: None,
            marks,
            landed: true,
            quantized_jump: None,
            punched: false,
            pause_at: None,
            marker_paused: None,
            spans: Vec::new(),
            span_index: 0,
            fade_out: 0,
            fade_in: 0,
            fade_len: 0,
            tempo,
            ppq,
            steps: project.bar().1,
            signature: project.signature().unwrap_or_else(|| {
                let (beats, steps) = project.bar();
                (beats.saturating_mul(steps), 16)
            }),
            out: Vec::with_capacity(max_frames.saturating_mul(2).max(8192)),
            out_pos: 0,
            out_tick: 0.0,
            out_frame: 0,
            out_held: false,
            out_len: 1,
            io: None,
            inst_offs: Vec::with_capacity(64),
            inst_shapes: Vec::with_capacity(64),
            inst_shape_channels: Vec::with_capacity(project.channels.len().max(16)),
            next_voice: 0,
            inst_live: Vec::with_capacity(64),
            keyboard_voices: Vec::with_capacity(16),
            keyboard_events: Vec::with_capacity(32),
            keyboard_rules: (0..project.channels.len())
                .map(|_| notes::Voices::default())
                .collect(),
            keyboard_notes: Vec::with_capacity(32),
            inst_later: Vec::with_capacity(64),
            inst_midi: Vec::with_capacity(64),
            mixer_midi: ArrayQueue::new(MIXER_MIDI_LIMIT),
            midi_order: Vec::with_capacity(MIXER_MIDI_LIMIT),
            midi_events: Vec::with_capacity(MIXER_MIDI_LIMIT),
            inst_events: Vec::with_capacity(64),
            inst_tuning: vec![InstTuning::default(); project.channels.len()],
            inst_notes: Vec::with_capacity(64),
            note_voices: (0..project.channels.len())
                .map(|_| notes::Voices::default())
                .collect(),
            note_rules: Vec::with_capacity(project.channels.len()),
            inst_owed: vec![0; project.channels.len()],
            inst_missed: Vec::with_capacity(64),
            deferred_releases: Vec::with_capacity(
                project.channels.len().saturating_mul(256).max(64),
            ),
            busy_until: None,
            busy_wait: BUSY_WAIT,
            missed: 0,
            key_out: (0..n_tracks).map(|_| None).collect(),
            inst_tail: 0,
            inst_active: false,
            extra_out: Vec::with_capacity(project.channels.len()),
            inst_held: vec![false; project.channels.len()],
            metronome: None,
            // Accent on every numerator-th beat (spec: ui/metronome.md §4): event 17, beats per bar.
            beats_per_accent: project.bar().0,
            click_bars: click_bars(project, mode),
            tap_clicks: crate::metronome::TapClicks::new(rate),
            sinc_w: SINC_W,
            insert_fx: true,
            master_fx: true,
            capture: TrackCapture::default(),
            record: None,
            pdc,
            main_unity: main_volume == model::Project::MAIN_VOLUME_DEFAULT,
            multicore,
            chase_last: crate::rt::FixedCopyVec::with_capacity(auto_capacity.max(16)),
            diagnostics: crate::diagnostics::AudioDiagnostics::new(),
            deferred_drops: crate::rt::DeferredDropQueue::default(),
            signal_probe: None,
            report,
        };
        engine.prepare_owned_effects();
        engine.prepare_pdc();
        engine
    }
}

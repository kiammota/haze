// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Adaptation layer from independent `openflp` semantic parsing to Haze's `model::Project`.
//!
//! External `.flp` imports are parsed once via `openflp`, then mapped
//! to Haze's project model while preserving opaque plugin/state blobs, unknown events in the
//! companion `FlpFile`, and clear user-facing compatibility warnings for unsupported features.

use std::collections::{BTreeSet, HashMap};

use model::clip_lfo::ClipLfo;
use model::{
    Arrangement, AutoMode, AutoPoint, Automation, CLIP_RECORD_LEN, Channel, ChannelKind,
    ChannelMisc, ChannelRack, ChannelSound, Clip, ClipProps, ClipSource, ControlPoint,
    ControllerLink, DataFolder, Echo, Envelope, EQ_DEFAULT, Id, InitControl, LayerSettings,
    MAX_MIXER_SLOTS, MONITOR_ARMED, MixerTrack, Note, Pattern, PerfSettings, PlaylistTrack,
    PlaylistView, PluginCpu, Project, ProjectInfo, REC_POST_EQ, Rgb, SampleFx, ScaleHighlight,
    SlotPlugin, TimeMarker, TrackLink, Tracking, WorkTime,
};
use openflp::{
    Arrangement as OpenArrangement, AutomationClip as OpenAutomation, Channel as OpenChannel,
    ChannelType, DiagnosticContext, EventPayload, LinkKind, MixerInsert as OpenMixerInsert,
    Note as OpenNote, ParseOptions, Pattern as OpenPattern, PlaylistClipKind, PlaylistItem,
    PlaylistTrack as OpenPlaylistTrack, PluginKind, Project as OpenProject, RawEvent, Severity,
    TimeMarker as OpenTimeMarker, TimeMarkerAction,
};

use crate::{Chunk, ChunkBody, FlpFile, Header, Tag, Value};

/// Result of importing an external `.flp` project through OpenFLP.
#[derive(Debug, Clone)]
pub struct ImportedFlp {
    /// Lossless/upgraded FLP container retained for future `.hz` saves.
    pub file: FlpFile,
    /// Converted Haze semantic project model.
    pub project: Project,
    /// Whether the container layout required conversion/normalization for `.hz` storage.
    pub converted: bool,
    /// User-facing compatibility, plugin, or version notices collected during conversion.
    pub warnings: Vec<String>,
}

/// Supported native FL generator plugin identifiers mapped inside Haze.
const KNOWN_NATIVE_GENERATORS: &[&str] = &[
    "3x osc",
    "sytrus",
    "ogun",
    "fruity slicer",
    "fpc",
    "fruity soundfont player",
    "soundfont player",
    "midi out",
    "patcher",
    "sampler",
    "haze sampler",
    "lemon trio",
    "citrus",
    "smith",
    "lemon slicer",
    "lemon drum sampler",
    "lemon soundfont player",
];

/// Supported native FL mixer effect identifiers mapped inside Haze.
const KNOWN_NATIVE_EFFECTS: &[&str] = &[
    "fruity limiter",
    "fruity reeverb 2",
    "fruity delay 3",
    "fruity soft clipper",
    "fruity filter",
    "fruity peak controller",
    "fruity parametric eq 2",
    "pitcher",
    "edison",
    "patcher",
    "hazeq",
    "hazecomp",
    "hazeclip",
    "hazefilter",
    "hazeverb",
    "hazelay",
    "hazepeak",
    "hazetune",
    "hazesaturate",
    "hazeq2",
    "hazewave",
    "hazeum",
];

/// Parses external `.flp` bytes once using `openflp` and adapts the result for Haze.
pub fn import_bytes(bytes: &[u8]) -> Result<ImportedFlp, String> {
    let options = ParseOptions::default();
    let open_project =
        OpenProject::parse_with_options(bytes, &options).map_err(|err| err.to_string())?;
    crate::compatibility::check_version(open_project.raw_version_string.as_deref())?;
    Ok(from_openflp(open_project))
}

/// Converts a parsed `openflp::Project` into a Haze `model::Project` and companion `FlpFile`.
pub fn from_openflp(parsed: OpenProject) -> ImportedFlp {
    let aux = scan_aux_events(&parsed.raw_events);
    let mut warnings = Vec::new();
    collect_openflp_diagnostics(&parsed, &mut warnings);

    let saved_by = parsed
        .raw_version_string
        .clone()
        .or_else(|| parsed.version.as_ref().map(|v| v.raw.clone()))
        .unwrap_or_default();

    let ppq = parsed.header.ppq.max(1);
    let tempo = (parsed.info.tempo_bpm > 0.0).then_some(parsed.info.tempo_bpm);

    let info = ProjectInfo {
        title: non_empty(&parsed.info.title),
        author: non_empty(&parsed.info.author),
        genre: non_empty(&parsed.info.genre),
        comments: non_empty(
            &parsed
                .info
                .comments
                .replace("\r\n", "\n")
                .replace('\r', "\n"),
        ),
        url: non_empty(&parsed.info.url),
    };

    let mut project = Project {
        saved_by,
        ppq,
        tempo,
        info,
        current_pattern: parsed.info.current_pattern,
        current_arrangement: parsed.info.current_arrangement,
        swing: aux.has_swing.then_some(parsed.info.shuffle),
        groups: parsed.info.groups.clone(),
        current_group: parsed.info.current_group,
        bar: (aux.has_bar_num || aux.has_bar_den).then_some((
            u16::from(parsed.info.time_signature.numerator.max(1)),
            u16::from(parsed.info.time_signature.denominator.max(1)),
        )),
        bar_as_signature: parsed.info.bar_as_signature,
        play_truncated: parsed.info.play_truncated_notes.unwrap_or(false),
        song_mode: aux.has_song_mode.then_some(parsed.info.loop_active),
        panning_law: parsed.info.panning_law,
        fast_declick: parsed.info.fast_declick,
        auto_crossfades: parsed.info.auto_crossfades,
        performance: parsed.info.performance_mode,
        playlist_view: parsed
            .info
            .playlist_view
            .as_ref()
            .and_then(|pv| PlaylistView::from_bytes(&pv.raw)),
        scale_highlight: parsed.info.scale_highlight.map(|s| ScaleHighlight {
            mode: s.mode,
            root: s.root,
        }),
        main_volume: parsed.info.master_volume_raw,
        main_pitch: parsed.info.main_pitch,
        work_time: parsed
            .info
            .raw_timestamp
            .as_deref()
            .and_then(parse_work_time),
        show_info: aux.has_show_info.then_some(parsed.info.show_info),
        data_folder: (parsed.info.data_folder_mode.is_some() || !parsed.info.data_path.is_empty())
            .then(|| DataFolder {
                choice: parsed.info.data_folder_mode.unwrap_or(0),
                folder: parsed.info.data_path.clone(),
            }),
        init_controls: parsed
            .init_controls
            .iter()
            .map(|ic| InitControl {
                head: ic.head,
                target: ic.control_id,
                value: ic.raw_value,
            })
            .collect(),
        controller_links: parsed
            .automation_links
            .iter()
            .filter(|link| link.kind == LinkKind::InternalController && link.raw.len() >= 20)
            .map(|link| {
                let mut bytes = [0u8; ControllerLink::LEN];
                bytes.copy_from_slice(&link.raw[..ControllerLink::LEN]);
                ControllerLink {
                    bytes,
                    formula: link.formula.clone(),
                }
            })
            .collect(),
        ..Default::default()
    };

    if !parsed.remote_links.is_empty() {
        warnings.push(format!(
            "{} external MIDI remote controller link(s) (event 226) are not mapped into Haze runtime links.",
            parsed.remote_links.len()
        ));
    }

    let mut unsupported_plugins = BTreeSet::new();
    let group_count = project.groups.len();
    let unsorted_group = project.unsorted_group();

    for (pos, ch) in parsed.channels.iter().enumerate() {
        let ch_aux = aux.channels.get(pos);
        let converted_ch = convert_channel(
            pos,
            ch,
            ch_aux,
            group_count,
            unsorted_group,
            &mut warnings,
            &mut unsupported_plugins,
        );
        project.channels.push(converted_ch);
    }

    // FL Studio can store a pattern's notes and metadata in separate blocks
    // with the same index. Haze keeps one pattern per index.
    let mut patterns = std::collections::BTreeMap::<u16, Pattern>::new();
    for block in &parsed.patterns {
        let converted = convert_pattern(block);
        let pattern = patterns.entry(block.index).or_insert_with(|| Pattern {
            id: Id::NONE,
            number: block.index,
            ..Default::default()
        });
        if converted.name.is_some() {
            pattern.name = converted.name;
        }
        if converted.color.is_some() {
            pattern.color = converted.color;
        }
        if converted.length.is_some() {
            pattern.length = converted.length;
        }
        if converted.loop_mode.is_some() {
            pattern.loop_mode = converted.loop_mode;
        }
        pattern.notes.extend(converted.notes);
        pattern.controls.extend(converted.controls);
        pattern.loops.extend(converted.loops);
        pattern.markers.extend(converted.markers);
    }
    project.patterns = patterns.into_values().collect();

    let default_pl_tracks = parsed.profile.default_playlist_tracks.max(1);
    for arr in &parsed.arrangements {
        project
            .arrangements
            .push(convert_arrangement(arr, default_pl_tracks, &aux));
    }

    for (idx, ins) in parsed.mixer.inserts.iter().enumerate() {
        let mx_aux = aux.mixer_inserts.get(idx);
        let last = idx > 0 && idx + 1 == parsed.mixer.inserts.len();
        project.mixer.push(convert_mixer_insert(
            ins,
            mx_aux,
            aux.mixer_is_pre_12_8,
            last,
            &mut unsupported_plugins,
        ));
    }

    for auto in &parsed.automations {
        project.automations.push(convert_automation(auto));
    }

    for msg in unsupported_plugins {
        warnings.push(msg);
    }

    let (file, converted) = build_companion_flp_file(&parsed, &project, &mut warnings);

    ImportedFlp {
        file,
        project,
        converted,
        warnings,
    }
}

fn non_empty(s: &str) -> Option<String> {
    (!s.is_empty()).then(|| s.to_string())
}

fn is_known_plugin(name: &str, allowed: &[&str]) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    allowed.iter().any(|&known| lower == known)
}

fn parse_work_time(b: &[u8]) -> Option<WorkTime> {
    if b.len() < 16 {
        return None;
    }
    Some(WorkTime {
        started: f64::from_le_bytes(b[0..8].try_into().ok()?),
        spent: f64::from_le_bytes(b[8..16].try_into().ok()?),
    })
}

fn collect_openflp_diagnostics(parsed: &OpenProject, warnings: &mut Vec<String>) {
    let mut extra_diag_count = 0usize;
    const MAX_DIAG_WARNINGS: usize = 6;
    for diag in &parsed.diagnostics {
        if diag.severity == Severity::Warning {
            if warnings.len() < MAX_DIAG_WARNINGS {
                warnings.push(diag.message.clone());
            } else {
                extra_diag_count += 1;
            }
        }
    }
    if extra_diag_count > 0 {
        warnings.push(format!(
            "{extra_diag_count} additional OpenFLP compatibility/structural diagnostic(s) omitted."
        ));
    }
    if !parsed.unknown_events.is_empty() {
        warnings.push(format!(
            "{} unknown FLP event(s) were preserved verbatim in raw event storage.",
            parsed.unknown_events.len()
        ));
    }
}

#[derive(Default)]
struct ChannelAux {
    plugin_cpu: Option<PluginCpu>,
    smp_flags: Option<u16>,
    smp_boost: Option<u16>,
    smp_fade_out: Option<u16>,
    smp_fade_in: Option<u16>,
    smp_stereo_delay: Option<u16>,
    smp_pogo: Option<u16>,
    smp_feedback: Option<u16>,
    smp_cutoff: Option<u16>,
    smp_resonance: Option<u16>,
    smp_ring: Option<u32>,
    smp_reverb: Option<u32>,
    smp_ping_pong: Option<bool>,
}

#[derive(Default)]
struct MixerInsertAux {
    slot_cpus: HashMap<usize, PluginCpu>,
}

#[derive(Default)]
struct AuxScan {
    has_swing: bool,
    has_bar_num: bool,
    has_bar_den: bool,
    has_song_mode: bool,
    has_show_info: bool,
    mixer_is_pre_12_8: bool,
    channels: Vec<ChannelAux>,
    mixer_inserts: Vec<MixerInsertAux>,
    pl_track_color_flags: HashMap<(u16, u32), bool>,
}

/// Scans `openflp`'s raw events once for per-entity UI flags/precomputed fields not copied directly onto summary structs.
fn scan_aux_events(events: &[RawEvent]) -> AuxScan {
    let mut scan = AuxScan::default();
    let mut cur_ch: Option<usize> = None;
    let mut cur_arr: u16 = 0;
    let mut last_pl_track: Option<u32> = None;
    let mut in_mixer = false;
    let mut cur_ins: usize = 0;
    let mut pending_slot_cpu: Option<PluginCpu> = None;
    let mut in_pattern = false;

    for ev in events {
        if let Some(version_bytes) = (ev.id == 199).then(|| ev.payload.as_bytes()).flatten() {
            let ver_str = String::from_utf8_lossy(version_bytes);
            let mut parts = ver_str
                .trim_end_matches('\0')
                .split('.')
                .filter_map(|p| p.parse::<u32>().ok());
            if let Some(maj) = parts.next() {
                let min = parts.next().unwrap_or(0);
                scan.mixer_is_pre_12_8 = (maj, min) < (12, 8);
            }
        }

        match ev.id {
            11 if cur_ch.is_none() && !in_pattern && !in_mixer => scan.has_swing = true,
            17 if cur_ch.is_none() && !in_pattern && !in_mixer => scan.has_bar_num = true,
            18 if cur_ch.is_none() && !in_pattern && !in_mixer => scan.has_bar_den = true,
            9 if cur_ch.is_none() && !in_pattern && !in_mixer => scan.has_song_mode = true,
            10 if cur_ch.is_none() && !in_pattern && !in_mixer => scan.has_show_info = true,
            64 => {
                in_pattern = false;
                in_mixer = false;
                scan.channels.push(ChannelAux::default());
                cur_ch = Some(scan.channels.len() - 1);
            }
            51 => {
                cur_ch = None;
            }
            65 => {
                cur_ch = None;
                in_pattern = true;
            }
            99 => {
                cur_ch = None;
                in_pattern = false;
                in_mixer = false;
                cur_arr = ev.payload.as_u32().unwrap_or(0) as u16;
                last_pl_track = None;
            }
            238 => {
                last_pl_track = ev
                    .payload
                    .as_bytes()
                    .and_then(|b| b.get(0..4))
                    .and_then(|s| s.try_into().ok())
                    .map(u32::from_le_bytes);
            }
            43 => {
                if let (Some(track_num), Some(v)) = (last_pl_track, ev.payload.as_u32()) {
                    scan.pl_track_color_flags
                        .insert((cur_arr, track_num), v != 0);
                }
            }
            236 => {
                cur_ch = None;
                in_pattern = false;
                if !in_mixer {
                    in_mixer = true;
                    cur_ins = 0;
                } else {
                    cur_ins += 1;
                }
                if scan.mixer_inserts.len() <= cur_ins {
                    scan.mixer_inserts
                        .resize_with(cur_ins + 1, Default::default);
                }
                pending_slot_cpu = None;
            }
            212 => {
                let cpu = ev.payload.as_bytes().and_then(decode_plugin_cpu);
                if let Some(ci) = cur_ch {
                    if let Some(ch) = scan.channels.get_mut(ci) {
                        ch.plugin_cpu = cpu;
                    }
                } else if in_mixer {
                    pending_slot_cpu = cpu;
                }
            }
            98 if in_mixer => {
                if let (Some(cpu), Some(slot), Some(ins)) = (
                    pending_slot_cpu.take(),
                    ev.payload.as_u32(),
                    scan.mixer_inserts.get_mut(cur_ins),
                ) {
                    ins.slot_cpus.insert(slot as usize, cpu);
                }
            }
            _ => {}
        }

        if let Some(ci) = cur_ch
            && let Some(ch) = scan.channels.get_mut(ci)
        {
            match ev.id {
                70 => ch.smp_flags = ev.payload.as_u32().map(|v| v as u16),
                74 => ch.smp_boost = ev.payload.as_u32().map(|v| v as u16),
                75 => ch.smp_fade_out = ev.payload.as_u32().map(|v| v as u16),
                76 => ch.smp_fade_in = ev.payload.as_u32().map(|v| v as u16),
                85 => ch.smp_stereo_delay = ev.payload.as_u32().map(|v| v as u16),
                86 => ch.smp_pogo = ev.payload.as_u32().map(|v| v as u16),
                69 => ch.smp_feedback = ev.payload.as_u32().map(|v| v as u16),
                71 => ch.smp_cutoff = ev.payload.as_u32().map(|v| v as u16),
                83 => ch.smp_resonance = ev.payload.as_u32().map(|v| v as u16),
                131 => ch.smp_ring = ev.payload.as_u32(),
                139 => ch.smp_reverb = ev.payload.as_u32(),
                20 => ch.smp_ping_pong = ev.payload.as_u32().map(|v| v != 0),
                _ => {}
            }
        }
    }

    scan
}

fn decode_plugin_cpu(b: &[u8]) -> Option<PluginCpu> {
    let flags = *b.get(16)?;
    Some(PluginCpu {
        threaded: (flags & 0x40) != 0,
        smart_disable: (flags & 0x20) != 0,
    })
}

fn convert_channel(
    pos: usize,
    ch: &OpenChannel,
    aux: Option<&ChannelAux>,
    group_count: usize,
    unsorted_group: u32,
    warnings: &mut Vec<String>,
    unsupported_plugins: &mut BTreeSet<String>,
) -> Channel {
    let kind = match ch.channel_type {
        ChannelType::Sampler => ChannelKind::Sampler,
        ChannelType::Generator => ChannelKind::Plugin,
        ChannelType::Layer => ChannelKind::Layer,
        ChannelType::AudioClip => ChannelKind::AudioClip,
        ChannelType::AutomationClip => ChannelKind::Automation,
        ChannelType::Ts404 => {
            warnings.push(format!(
                "Channel {} ({:?}) uses legacy TS404 synth, which is not playable in Haze.",
                ch.index, ch.name
            ));
            ChannelKind::Other(1)
        }
        ChannelType::Unknown(code) => {
            warnings.push(format!(
                "Channel {} ({:?}) has unrecognized channel type {}.",
                ch.index, ch.name, code
            ));
            ChannelKind::Other(code)
        }
    };

    if matches!(ch.plugin.kind, PluginKind::Native)
        && !is_known_plugin(&ch.plugin.name, KNOWN_NATIVE_GENERATORS)
    {
        unsupported_plugins.insert(format!(
            "Native FL instrument '{}' (channel {} '{}') is not natively supported by Haze; opaque state preserved.",
            ch.plugin.name,
            ch.index,
            ch.name()
        ));
    } else if matches!(ch.plugin.kind, PluginKind::FruityWrapper)
        && ch
            .plugin
            .wrapper
            .as_ref()
            .and_then(|w| w.wrapped_name.as_ref())
            .is_none()
    {
        warnings.push(format!(
            "Channel {} ('{}') wraps a third-party plugin whose wrapper metadata was incomplete; opaque state preserved.",
            ch.index,
            ch.name()
        ));
    }

    let color = ch.color.and_then(|c| {
        let custom = ch.custom_color.unwrap_or((c.raw >> 24) == 0xFF);
        custom.then_some(Rgb::new(c.r, c.g, c.b))
    });

    let mut envelopes = [Envelope::default(); 5];
    for (idx, env) in ch.envelopes.iter().take(5).enumerate() {
        envelopes[idx] = decode_envelope(&env.raw);
    }

    let group = ch
        .group_index
        .filter(|&g| (g as usize) < group_count && g != unsorted_group);

    let misc = build_channel_misc(ch, aux);
    let sound = build_channel_sound(ch, aux);

    Channel {
        id: Id::NONE,
        index: ch.index,
        kind,
        name: non_empty(&ch.name),
        plugin: non_empty(&ch.plugin.name),
        plugin_state: ch.plugin.state.as_deref().map(<[u8]>::to_vec),
        color,
        enabled: ch.enabled,
        volume: ch
            .raw_levels
            .as_deref()
            .and_then(|levels| {
                Some(f64::from(i32::from_le_bytes(levels.get(4..8)?.try_into().ok()?)) / 12800.0)
            })
            .or_else(|| ch.raw_volume.map(|value| f64::from(value) / 12800.0))
            .unwrap_or(0.78125),
        pan: ch
            .raw_levels
            .as_deref()
            .and_then(|levels| {
                Some(
                    f64::from(i32::from_le_bytes(levels.get(0..4)?.try_into().ok()?)) / 6400.0
                        - 1.0,
                )
            })
            .or_else(|| ch.raw_pan.map(|value| f64::from(value) / 6400.0 - 1.0))
            .unwrap_or(0.0),
        pitch_cents: ch.raw_pitch.map_or(0, i32::from),
        mixer_track: ch.mixer_track.unwrap_or(0),
        sample_path: ch.sample.as_ref().map(|s| s.raw_path.clone()),
        layer_children: ch.layer_children.clone(),
        envelopes,
        rack: ChannelRack {
            origin: Some(pos as u16),
            locked: ch.locked,
            zipped: ch.zipped,
            group,
            stored_color: ch.color.map(|c| Rgb::new(c.r, c.g, c.b)),
            icon: ch.icon.unwrap_or(0),
        },
        misc,
        sound,
        lemon_icon: None,
    }
}

fn decode_envelope(raw: &[u8]) -> Envelope {
    if raw.len() < 68 {
        return Envelope::default();
    }
    let i = |idx: usize| {
        let o = idx * 4;
        i32::from_le_bytes([raw[o], raw[o + 1], raw[o + 2], raw[o + 3]])
    };
    Envelope {
        flags: i(0),
        enabled: i(1) != 0,
        delay: i(2),
        attack: i(3),
        hold: i(4),
        decay: i(5),
        sustain: i(6),
        release: i(7),
        amount: i(8),
        lfo_delay: i(9),
        lfo_attack: i(10),
        lfo_amount: i(11),
        lfo_speed: i(12),
        lfo_shape: i(13),
        attack_tension: i(14),
        decay_tension: i(15),
        release_tension: i(16),
    }
}

fn gate_knob(raw: i32) -> f32 {
    ((raw as f32 - 450.0) / 997.0).clamp(0.0, 1.0)
}

fn build_channel_misc(ch: &OpenChannel, aux: Option<&ChannelAux>) -> ChannelMisc {
    let mut m = ChannelMisc::default();
    if let Some(cpu) = aux.and_then(|a| a.plugin_cpu) {
        m.cpu = cpu;
    }
    if let Some(adj) = ch.adjust {
        m.levels = [
            adj.pan_offset,
            adj.volume_offset,
            adj.mod_x_offset,
            adj.mod_y_offset,
        ];
    }
    if let Some(s) = ch.swing_share {
        m.swing = f32::from(s) / 128.0;
    }
    m.truncate_swing = ch.truncate_swing.unwrap_or(false);
    if let Some(root) = ch.root_note {
        m.root = root.min(127);
    }
    if let Some(fine) = ch.fine_tune_cents {
        m.fine = fine;
    }
    if let Some(shift) = ch.time_shift {
        m.shift = (f32::from(shift) / 1024.0).clamp(0.0, 1.0);
    }
    if let Some(echo) = &ch.echo {
        m.echo = Echo {
            feed: (echo.feed as f32 / 25600.0).clamp(0.0, 1.0),
            time: (echo.time as f32 / 384.0).clamp(0.0, 1.0),
            pan: ((echo.pan as f32 - 6400.0) / 12800.0).clamp(-1.0, 1.0),
            mod_x: echo.mod_x.map_or(0.0, |v| {
                ((i16::from_le_bytes(v.to_le_bytes()) as f32) - 128.0) / 128.0
            }),
            mod_y: echo.mod_y.map_or(0.0, |v| {
                ((i16::from_le_bytes(v.to_le_bytes()) as f32) - 128.0) / 128.0
            }),
            pitch: (echo.pitch as f32 / 1200.0).clamp(-1.0, 1.0),
            echoes: echo.count.max(0) as u32,
            ping_pong: false,
            fat: false,
        };
    }
    if let Some(poly) = ch.polyphony {
        m.max_poly = poly.max_voices;
        m.slide = (poly.slide_time as f32 / 1024.0).clamp(0.0, 1.0);
        m.mono = (poly.flags & 0x01) != 0;
        m.porta = (poly.flags & 0x02) != 0;
        m.cut = u32::from(poly.cut_group.unwrap_or(0));
        m.cut_by = u32::from(poly.cut_by.unwrap_or(0));
    }
    let to_trk = |t: &openflp::ChannelTracking| Tracking {
        mid: t.middle_value.clamp(0, 127) as u8,
        pan: (t.pan as f32 / 256.0).clamp(-1.0, 1.0),
        mod_x: (t.mod_x as f32 / 256.0).clamp(-1.0, 1.0),
        mod_y: (t.mod_y as f32 / 256.0).clamp(-1.0, 1.0),
    };
    if let Some(v) = &ch.tracking_volume {
        m.tracking[0] = to_trk(v);
    }
    if let Some(k) = &ch.tracking_key {
        m.tracking[1] = to_trk(k);
    }
    m.layer = LayerSettings {
        flags: ch.layer_flags.unwrap_or(0),
        crossfade: 0,
    };

    if let Some(params) = &ch.params {
        if let Some(value) = params.echo_ping_pong {
            m.echo.ping_pong = value;
        }
        if let Some(value) = params.echo_fat {
            m.echo.fat = value;
        }
        if let Some(value) = params.follow_main_pitch {
            m.main_pitch = value;
        }
        if let Some(value) = params.arp_direction {
            m.arp.direction = value.clamp(0, 255) as u8;
        }
        if let Some(value) = params.arp_range {
            m.arp.range = value.max(0) as u32;
        }
        if let Some(value) = params.arp_chord {
            m.arp.chord = value;
        }
        if let Some(value) = params.arp_time_raw {
            m.arp.time = gate_knob(value);
        }
        if let Some(value) = params.arp_gate_raw {
            m.arp.gate = (value as f32 / 48.0).clamp(0.0, 1.0);
        }
        if let Some(value) = params.arp_slide {
            m.arp.slide = value;
        }
        if let Some(value) = params.arp_repeat {
            m.arp.repeat = value.max(0) as u32;
        }
        if let Some(value) = params.add_to_key {
            m.add_key = value;
        }
        if let Some(value) = params.gate_raw {
            m.gate = gate_knob(value);
        }
        if let Some(value) = params.key_range {
            m.key_range = value;
        }
        if let Some(value) = params.layer_crossfade {
            m.layer.crossfade = value;
        }
    }
    m
}

fn build_channel_sound(ch: &OpenChannel, aux: Option<&ChannelAux>) -> ChannelSound {
    let mut s = ChannelSound {
        sampler_flags: ch.sampler_flags,
        loop_points: ch.loop_points_i64.map(|(start, end)| [start, end]),
        ..ChannelSound::default()
    };
    if let Some(levels) = ch.raw_levels.as_deref() {
        let lvl = |o: usize| -> Option<i32> {
            Some(i32::from_le_bytes(levels.get(o..o + 4)?.try_into().ok()?))
        };
        s.cutoff = lvl(12).unwrap_or(s.cutoff);
        s.resonance = lvl(16).unwrap_or(s.resonance);
        s.filter_type = lvl(20).unwrap_or(s.filter_type);
    }
    if let Some(a) = aux {
        let mut fx = SampleFx::default();
        if let Some(v) = a.smp_flags {
            fx.flags = v;
        }
        if let Some(v) = a.smp_boost {
            fx.boost = v;
        }
        if let Some(v) = a.smp_fade_out {
            fx.fade_out = v;
        }
        if let Some(v) = a.smp_fade_in {
            fx.fade_in = v;
        }
        if let Some(v) = a.smp_stereo_delay {
            fx.stereo_delay = v;
        }
        if let Some(v) = a.smp_pogo {
            fx.pogo = v;
        }
        if let Some(v) = a.smp_feedback {
            fx.feedback = v;
        }
        if let Some(v) = a.smp_cutoff {
            fx.cutoff = v;
        }
        if let Some(v) = a.smp_resonance {
            fx.resonance = v;
        }
        if let Some(v) = a.smp_ring {
            fx.ring_mix = v as u16;
            fx.ring_freq = (v >> 16) as u16;
        }
        if let Some(v) = a.smp_reverb {
            fx.reverb = v as u16;
            fx.reverb_type = (v >> 16) as u16;
        }
        if let Some(v) = a.smp_ping_pong {
            fx.ping_pong = v;
        }
        if let Some(params) = &ch.params {
            if let Some(value) = params.declick_mode {
                s.declick = value;
            }
            if let Some(value) = params.stretch_time_192 {
                s.stretch[0] = value.to_bits();
            }
            if let Some(value) = params.stretch_pitch_cents {
                s.stretch[1] = value as u32;
            }
            if let Some(value) = params.stretch_multiplier_raw {
                s.stretch[2] = value as u32;
            }
            if let Some(value) = params.stretch_mode {
                s.stretch[3] = value as u32;
            }
            if let Some(value) = params.sample_start_offset {
                s.start_offset_bits = value.to_bits();
            }
            if let Some(value) = params.remove_dc {
                fx.remove_dc = value;
            }
            if let Some(value) = params.normalize {
                fx.normalize = value;
            }
            if let Some(value) = params.reverse_polarity {
                fx.polarity = value;
            }
            if let Some(value) = params.loop_follows_reverse {
                fx.loop_follows_reverse = value;
            }
            fx.crossfade = params.crossfade.unwrap_or(fx.crossfade);
            fx.trim = params.trim_threshold.unwrap_or(fx.trim);
            if let Some(value) = params.sample_start {
                fx.start_bits = value.to_bits();
            }
            if let Some(value) = params.sample_length {
                fx.length_bits = value.to_bits();
            }
        }
        s.fx = fx;
    }
    if s.loop_points.is_none()
        && let Some((start, end)) = ch.loop_points
    {
        s.loop_points = Some([i64::from(start), i64::from(end)]);
    }
    s
}

fn convert_pattern(pat: &OpenPattern) -> Pattern {
    let length = pat.length.filter(|&v| v != 0);
    let mut markers: Vec<TimeMarker> = pat.markers.iter().map(convert_marker).collect();
    markers.retain(|m| !(u32::from(m.kind) == 3 && Some(m.position) == length));

    Pattern {
        id: Id::NONE,
        number: pat.index,
        name: non_empty(&pat.name),
        color: pat
            .color
            .filter(|c| (c.raw >> 24) == 0xFF)
            .map(|c| Rgb::new(c.r, c.g, c.b)),
        notes: pat.notes.iter().map(convert_note).collect(),
        controls: pat
            .controllers
            .iter()
            .map(|c| ControlPoint {
                position: c.position,
                kind: c.target_id,
                value: c.raw_value,
                id: Id::NONE,
            })
            .collect(),
        length,
        loops: pat.channel_loops.clone(),
        loop_mode: pat.loop_mode,
        markers,
    }
}

fn convert_note(n: &OpenNote) -> Note {
    let key_u32 = n.key as u32;
    Note {
        id: Id::NONE,
        position: n.position,
        length: n.duration,
        channel: n.channel_index,
        key: (key_u32 & 0xFFFF) as u16,
        fine_pitch: (n.fine_pitch & 0xFF) as u8,
        release: n.release,
        pan: n.pan,
        velocity: n.velocity,
        mod_x: n.mod_x,
        mod_y: n.mod_y,
        flags: n.flags,
        group: n.midi_channel,
        unk14: (key_u32 >> 16) as u16,
        repeat: ((n.fine_pitch >> 8) as u8).min(Note::MAX_REPEAT),
    }
}

fn marker_action_to_byte(action: TimeMarkerAction) -> u8 {
    match action {
        TimeMarkerAction::None => 0,
        TimeMarkerAction::Jump => 1,
        TimeMarkerAction::Loop => 2,
        TimeMarkerAction::Pause => 3,
        TimeMarkerAction::Skip => 4,
        TimeMarkerAction::Start => 5,
        TimeMarkerAction::PunchIn => 6,
        TimeMarkerAction::PunchOut => 7,
        TimeMarkerAction::TimeSignature => 8,
        TimeMarkerAction::SongStart => 9,
        TimeMarkerAction::KeySignature => 12,
        TimeMarkerAction::Unknown(v) => v,
    }
}

fn convert_marker(m: &OpenTimeMarker) -> TimeMarker {
    TimeMarker {
        position: m.position,
        kind: marker_action_to_byte(m.action),
        name: m.name.clone(),
        numerator: m.numerator.unwrap_or(0),
        denominator: m.denominator.unwrap_or(0),
        scale: m.scale_mask.unwrap_or(0),
        root: m.root_note.unwrap_or(0),
        flag: m.marker_flag.unwrap_or(0),
        scale_index: m.scale_index.unwrap_or(-1),
        id: Id::NONE,
    }
}

fn convert_arrangement(
    arr: &OpenArrangement,
    default_pl_tracks: usize,
    aux: &AuxScan,
) -> Arrangement {
    Arrangement {
        id: Id::NONE,
        number: arr.index,
        name: non_empty(&arr.name),
        clips: arr
            .items
            .iter()
            .map(|item| convert_clip(item, default_pl_tracks))
            .collect(),
        tracks: arr
            .tracks
            .iter()
            .map(|tr| convert_pl_track(arr.index, tr, aux))
            .collect(),
        markers: arr.markers.iter().map(convert_marker).collect(),
    }
}

fn convert_clip(item: &PlaylistItem, default_pl_tracks: usize) -> Clip {
    let source = match item.kind {
        PlaylistClipKind::Pattern(pat_idx) => ClipSource::Pattern(pat_idx),
        PlaylistClipKind::Channel(ch_idx) => ClipSource::Channel(ch_idx),
    };
    let track = item
        .track_index
        .map(|t| t.saturating_sub(1) as u16)
        .unwrap_or_else(|| {
            (default_pl_tracks.saturating_sub(1) as u16)
                .saturating_sub(item.raw_track_index.max(0) as u16)
        });

    let window = match item.kind {
        PlaylistClipKind::Pattern(_) => {
            let s = item.start_offset.to_bits();
            let e = item.end_offset.to_bits();
            let none = |v: u32| v == u32::MAX || v == (-1.0f32).to_bits();
            (!none(s) && !none(e)).then(|| (f64::from(s), f64::from(e)))
        }
        PlaylistClipKind::Channel(_) => {
            let (a, b) = (item.start_offset, item.end_offset);
            (a != -1.0 && a.is_finite() && b.is_finite()).then(|| (f64::from(a), f64::from(b)))
        }
    };

    let mut raw = Clip::TEMPLATE;
    let pos_u32 = item.position.max(0) as u32;
    raw[0..4].copy_from_slice(&pos_u32.to_le_bytes());
    let base = if item.pattern_base == 0 {
        0x5000u16
    } else {
        item.pattern_base
    };
    raw[4..6].copy_from_slice(&base.to_le_bytes());
    raw[6..8].copy_from_slice(&item.raw_item_id.to_le_bytes());
    raw[8..12].copy_from_slice(&item.length.to_le_bytes());
    raw[12..16].copy_from_slice(&item.raw_track_index.to_le_bytes());
    raw[16..18].copy_from_slice(&item.group.to_le_bytes());
    raw[18..20].copy_from_slice(&item.flags.to_le_bytes());
    raw[20..24].copy_from_slice(&item.reserved);
    raw[24..28].copy_from_slice(&item.start_offset.to_le_bytes());
    raw[28..32].copy_from_slice(&item.end_offset.to_le_bytes());
    let ext_len = item.raw_extended.len().min(CLIP_RECORD_LEN - 32);
    raw[32..32 + ext_len].copy_from_slice(&item.raw_extended[..ext_len]);

    Clip {
        id: Id::NONE,
        position: pos_u32,
        length: item.length,
        subticks: [0; 2],
        track,
        source,
        muted: item.is_muted(),
        window,
        raw,
        props: ClipProps::default(),
    }
}

fn convert_pl_track(arr_idx: u16, tr: &OpenPlaylistTrack, aux: &AuxScan) -> PlaylistTrack {
    let r = tr.raw_info.as_ref();
    let custom_color = aux
        .pl_track_color_flags
        .get(&(arr_idx, tr.index))
        .copied()
        .unwrap_or_else(|| tr.color.is_some_and(|c| (c.raw >> 24) == 0xFF));

    let at_i32 =
        |o: usize| -> Option<i32> { Some(i32::from_le_bytes(r.get(o..o + 4)?.try_into().ok()?)) };

    let perf = if r.len() >= 46 {
        PerfSettings {
            motion: at_i32(22).unwrap_or(0).clamp(0, 6) as u8,
            press: at_i32(26).unwrap_or(0).clamp(0, 3) as u8,
            trigger_sync: at_i32(30).unwrap_or(5).clamp(0, 6) as u8,
            queue: at_i32(34).unwrap_or(0) != 0,
            tolerant: at_i32(38).unwrap_or(1) != 0,
            position_sync: at_i32(42).unwrap_or(0).clamp(0, 6) as u8,
        }
    } else {
        PerfSettings::default()
    };

    let link = if r.len() >= 61 {
        let kind = at_i32(49).unwrap_or(0) as u32;
        let mixer = at_i32(53).filter(|&v| v >= 0).map(|v| v as u16);
        let channel = at_i32(57).filter(|&v| v >= 0).map(|v| v as u16);
        TrackLink {
            kind,
            mixer,
            channel,
        }
    } else {
        TrackLink::NONE
    };

    PlaylistTrack {
        id: Id::NONE,
        number: tr.index,
        name: tr.name.clone(),
        color: tr
            .color
            .filter(|_| custom_color)
            .map(|c| Rgb::new(c.r, c.g, c.b)),
        opacity: 100,
        enabled: tr.enabled.unwrap_or(true),
        grouped: r.get(46).is_some_and(|&b| b != 0),
        collapsed: r.get(61).is_some_and(|&b| b == 0),
        locked: r.get(47).is_some_and(|&b| b != 0),
        perf,
        clip_lock: None,
        link,
    }
}

fn convert_mixer_insert(
    ins: &OpenMixerInsert,
    aux: Option<&MixerInsertAux>,
    pre_12_8: bool,
    last: bool,
    unsupported_plugins: &mut BTreeSet<String>,
) -> MixerTrack {
    let index = ins.index as u16;
    let max_slot = ins
        .slots
        .iter()
        .map(|s| usize::from(s.index) + 1)
        .max()
        .unwrap_or(0);
    let slot_count = max_slot.clamp(10, MAX_MIXER_SLOTS);

    let mut slots: Vec<Option<SlotPlugin>> = vec![None; slot_count];
    let mut slot_on = vec![true; slot_count];
    let mut slot_mix = vec![1.0; slot_count];
    let mut slot_cpu = vec![PluginCpu::default(); slot_count];

    for slot in &ins.slots {
        let k = usize::from(slot.index);
        if k >= slot_count {
            continue;
        }
        if slot.is_populated() {
            if matches!(slot.plugin.kind, PluginKind::Native)
                && !is_known_plugin(&slot.plugin.name, KNOWN_NATIVE_EFFECTS)
            {
                let ins_label = ins
                    .name
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Insert");
                unsupported_plugins.insert(format!(
                    "Native FL effect '{}' (mixer {} slot {}) is not natively supported by Haze; opaque state preserved.",
                    slot.plugin.name,
                    ins_label,
                    k + 1
                ));
            }
            slots[k] = Some(SlotPlugin {
                id: Id::NONE,
                name: slot.plugin.name.clone(),
                state: slot
                    .plugin
                    .state
                    .as_deref()
                    .map(<[u8]>::to_vec)
                    .unwrap_or_default(),
            });
            if let Some(cpu) = aux.and_then(|a| a.slot_cpus.get(&k)).copied() {
                slot_cpu[k] = cpu;
            }
        }
        if let Some(on) = slot.enabled {
            slot_on[k] = on;
        }
        if let Some(mix_raw) = slot.mix_raw {
            slot_mix[k] = (f64::from(mix_raw) / 12800.0).clamp(0.0, 1.0);
        }
    }

    let mut eq = EQ_DEFAULT;
    for (b, band) in eq.iter_mut().enumerate() {
        if let Some(g) = ins.eq_gains_raw[b] {
            band[0] = g;
        }
        if let Some(f) = ins.eq_freqs_raw[b] {
            band[1] = f;
        }
        if let Some(w) = ins.eq_bandwidths_raw[b] {
            band[2] = w;
        }
    }

    let raw_p = ins.raw_params.as_deref().unwrap_or(&[]);
    let flags4 = (raw_p.len() >= 8).then(|| raw_p[4]);
    let flags5 = (raw_p.len() >= 8).then(|| raw_p[5]);
    let flag = |bit: u8, default: bool| flags4.map_or(default, |b| (b & bit) != 0);
    let fresh = MixerTrack::new(index);
    let dock = flags4
        .filter(|_| !last)
        .map_or(fresh.dock, |b| ((b & 0xC0) >> 6).min(model::DOCK_RIGHT));
    let (latency_out, latency_in) = decode_track_latency(raw_p, pre_12_8);

    let custom_color = ins
        .flags_byte
        .map(|f| f != 0)
        .unwrap_or_else(|| ins.color.is_some_and(|c| (c.raw >> 24) == 0xFF));

    MixerTrack {
        id: Id::NONE,
        index,
        name: ins.name.clone().filter(|s| !s.is_empty()),
        color: ins
            .color
            .filter(|_| custom_color)
            .map(|c| Rgb::new(c.r, c.g, c.b)),
        enabled: flag(0x08, true),
        slots,
        routes: ins.routed_to.iter().map(|&r| r as u16).collect(),
        send_levels: ins
            .sends
            .iter()
            .map(|s| (s.target as u16, f64::from(s.level_raw) / 16000.0))
            .collect(),
        volume: ins.volume_raw.map(|v| f64::from(v) / 16000.0),
        pan: ins.pan_raw.map(|v| f64::from(v) / 6400.0),
        stereo_separation: ins.stereo_separation_raw.map(|v| f64::from(v) / 64.0),
        polarity: flag(0x01, false),
        swap: flag(0x02, false),
        slots_enabled: flag(0x04, true),
        separator: flags5.is_some_and(|b| (b & 0x04) != 0),
        dock,
        threaded: !flag(0x10, false),
        mute_lock: flags5.is_some_and(|b| (b & 0x08) != 0),
        slot_on,
        slot_mix,
        eq,
        latency_out,
        latency_in,
        delay_output: flags5.is_none_or(|b| (b & 0x40) == 0),
        adjust_recorded: flags5.is_none_or(|b| (b & 0x80) == 0),
        icon: ins.icon.map(|v| v as u16),
        audio_in: ins.input.unwrap_or(-1),
        audio_out: ins.output.unwrap_or(-1),
        rec_source: ins.rec_source.map_or(REC_POST_EQ, |v| v as u8),
        monitor: ins.monitor_mode.map_or(MONITOR_ARMED, |v| v as u8),
        slot_cpu,
        slot_names: vec![None; slot_count],
        slot_colors: vec![None; slot_count],
        slot_icons: vec![None; slot_count],
        lemon_icon: None,
        armed: false,
        origin: Some(index),
    }
}

fn decode_track_latency(d: &[u8], pre_12_8: bool) -> (f32, f32) {
    let f = |at: usize| -> f32 {
        d.get(at..at + 4)
            .and_then(|s| s.try_into().ok())
            .map_or(0.0, f32::from_le_bytes)
    };
    if d.len() >= 12 {
        (f(0), f(8))
    } else if d.len() >= 8 && !pre_12_8 {
        (f(0), 0.0)
    } else if d.len() >= 5 {
        let v = -f(0);
        let is_out = if d.len() >= 8 {
            (d[4] & 0x20) != 0
        } else {
            d[4] != 0
        };
        if is_out { (v, 0.0) } else { (0.0, v) }
    } else {
        (0.0, 0.0)
    }
}

fn convert_automation(clip: &OpenAutomation) -> Automation {
    let raw = clip.raw_data.as_ref();
    let header_len = 21usize;
    let point_len = 24usize;
    let declared = if raw.len() >= header_len {
        u32::from_le_bytes([raw[17], raw[18], raw[19], raw[20]]) as usize
    } else {
        clip.points.len()
    };
    let end = header_len.saturating_add(declared.saturating_mul(point_len));

    let mut beat = 0.0;
    let points = if raw.len() >= end && raw.len() >= header_len {
        raw[header_len..end]
            .chunks_exact(point_len)
            .map(|r| {
                beat += f64::from_le_bytes(r[0..8].try_into().unwrap());
                AutoPoint {
                    id: Id::NONE,
                    beat,
                    value: f64::from_le_bytes(r[8..16].try_into().unwrap()),
                    tension: f32::from_le_bytes(r[16..20].try_into().unwrap()),
                    mode: AutoMode::from_byte(r[20]),
                    flag: r[23],
                }
            })
            .collect()
    } else {
        clip.points
            .iter()
            .map(|p| {
                beat += p.position_delta;
                AutoPoint {
                    id: Id::NONE,
                    beat,
                    value: p.value,
                    tension: p.tension,
                    mode: AutoMode::from_byte(match p.mode {
                        openflp::AutomationCurveMode::SingleCurve => 0,
                        openflp::AutomationCurveMode::DoubleCurve => 1,
                        openflp::AutomationCurveMode::Hold => 2,
                        openflp::AutomationCurveMode::Stairs => 3,
                        openflp::AutomationCurveMode::SmoothStairs => 4,
                        openflp::AutomationCurveMode::Pulse => 5,
                        openflp::AutomationCurveMode::Wave => 6,
                        openflp::AutomationCurveMode::HalfSine => 9,
                        openflp::AutomationCurveMode::Smooth => 10,
                        openflp::AutomationCurveMode::Unknown(u) => u as u8,
                    }),
                    flag: 2,
                }
            })
            .collect()
    };

    let (header, tail, lfo) = if raw.len() >= end && raw.len() >= header_len {
        let mut hdr = raw[..header_len].to_vec();
        hdr[17..21].fill(0);
        split_automation_lfo(&mut hdr, &raw[end..])
    } else {
        (vec![0; header_len], Vec::new(), ClipLfo::default())
    };

    Automation {
        channel: clip.channel_index,
        targets: clip.raw_targets.clone(),
        points,
        header,
        tail,
        lfo,
    }
}

fn split_automation_lfo(header: &mut [u8], tail: &[u8]) -> (Vec<u8>, Vec<u8>, ClipLfo) {
    let i32_at = |s: &[u8], o: usize| i32::from_le_bytes(s[o..o + 4].try_into().unwrap());
    let mut lfo = ClipLfo {
        amount: i32_at(header, 4),
        mode: header[8],
        ..ClipLfo::default()
    };
    header[4..9].fill(0);

    const LFO_ENV_COUNT: usize = 44;
    const LFO_ENV_POINTS: usize = 48;
    const LFO_VALUES_LEN: usize = 40;
    if tail.len() < LFO_ENV_POINTS {
        return (header.to_vec(), tail.to_vec(), lfo);
    }
    let m = u32::from_le_bytes(tail[LFO_ENV_COUNT..LFO_ENV_POINTS].try_into().unwrap()) as usize;
    let Some(o) = LFO_ENV_POINTS.checked_add(m.saturating_mul(24)) else {
        return (header.to_vec(), tail.to_vec(), lfo);
    };
    if tail.len() < o + LFO_VALUES_LEN {
        return (header.to_vec(), tail.to_vec(), lfo);
    }

    let mut env_beat = 0.0;
    lfo.envelope = tail[LFO_ENV_POINTS..o]
        .as_chunks::<24>()
        .0
        .iter()
        .map(|r| {
            env_beat += f64::from_le_bytes(r[0..8].try_into().unwrap());
            AutoPoint {
                id: Id::NONE,
                beat: env_beat,
                value: f64::from_le_bytes(r[8..16].try_into().unwrap()),
                tension: f32::from_le_bytes(r[16..20].try_into().unwrap()),
                mode: AutoMode::from_byte(r[20]),
                flag: r[23],
            }
        })
        .collect();

    let v = &tail[o..o + LFO_VALUES_LEN];
    lfo.flags = v[0];
    lfo.switch = i32_at(v, 4);
    lfo.speed = i32_at(v, 20);
    lfo.tension = i32_at(v, 24);
    lfo.skew = i32_at(v, 28);
    lfo.pulse_width = i32_at(v, 32);
    lfo.phase = i32_at(v, 36);

    let mut rest = tail[..LFO_ENV_COUNT].to_vec();
    rest.extend([0; 4]);
    let mut v_zeroed = v.to_vec();
    v_zeroed[0] = 0;
    for off in [4, 20, 24, 28, 32, 36] {
        v_zeroed[off..off + 4].fill(0);
    }
    rest.extend(v_zeroed);
    rest.extend_from_slice(&tail[o + LFO_VALUES_LEN..]);

    (header.to_vec(), rest, lfo)
}

fn raw_event_to_haze(ev: &RawEvent) -> crate::Event {
    let value = match &ev.payload {
        EventPayload::Byte(v) => Value::U8(*v),
        EventPayload::Word(v) => Value::U16(*v),
        EventPayload::DWord(v) => Value::U32(*v),
        EventPayload::ThreeBytes(b) => {
            // Haze's `SIZE_EXCEPTIONS` encodes event 172 (`0xAC`) as U8 when saving `.hz`.
            if ev.id == 172 {
                Value::U8(b[0])
            } else {
                Value::var(b.to_vec())
            }
        }
        EventPayload::Bytes(arc) => Value::var(arc.to_vec()),
    };
    crate::Event::new(ev.id, value)
}

fn build_companion_flp_file(
    parsed: &OpenProject,
    project: &Project,
    warnings: &mut Vec<String>,
) -> (FlpFile, bool) {
    let mut raw_header = Vec::with_capacity(6);
    raw_header.extend_from_slice(&parsed.header.format.to_le_bytes());
    raw_header.extend_from_slice(&parsed.header.channel_count.to_le_bytes());
    raw_header.extend_from_slice(&parsed.header.ppq.to_le_bytes());

    let raw_events: Vec<crate::Event> = parsed.raw_events.iter().map(raw_event_to_haze).collect();
    let mut candidate = FlpFile {
        chunks: vec![
            Chunk {
                tag: Tag::HEADER,
                body: ChunkBody::Header(Header { raw: raw_header }),
            },
            Chunk {
                tag: Tag::DATA,
                body: ChunkBody::Events(raw_events),
            },
        ],
        trailing: Vec::new(),
    };

    match crate::project::upgrade(&mut candidate) {
        Ok(converted) => (candidate, converted),
        Err(err) => {
            // Older FLP eras (e.g., FL 10-12) that OpenFLP parsed cleanly can still be
            // edited and saved as `.hz` by generating a clean FL26-layout container and
            // retaining global unknown events at the stream end.
            warnings.push(format!(
                "Normalized legacy FLP container layout for .hz compatibility ({err})."
            ));
            let mut normalized = crate::project::create(project).unwrap_or_default();
            if !parsed.unknown_events.is_empty()
                && let Some(events) = normalized
                    .chunks
                    .iter_mut()
                    .find_map(|c| match &mut c.body {
                        ChunkBody::Events(ev) => Some(ev),
                        _ => None,
                    })
            {
                let insert_at = events
                    .iter()
                    .position(|e| e.id == crate::project::id::FILE_END)
                    .unwrap_or(events.len());
                let extras: Vec<crate::Event> = parsed
                    .unknown_events
                    .iter()
                    .filter(|u| matches!(u.context, DiagnosticContext::Project))
                    .map(|u| raw_event_to_haze(&u.event))
                    .collect();
                events.splice(insert_at..insert_at, extras);
            }
            (normalized, true)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_text_utf16(out: &mut Vec<u8>, id: u8, s: &str) {
        out.push(id);
        let mut bytes = Vec::with_capacity((s.len() + 1) * 2);
        for u in s.encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        bytes.extend_from_slice(&0u16.to_le_bytes());
        let mut len = bytes.len();
        loop {
            let mut b = (len & 0x7f) as u8;
            len >>= 7;
            if len > 0 {
                b |= 0x80;
            }
            out.push(b);
            if len == 0 {
                break;
            }
        }
        out.extend_from_slice(&bytes);
    }

    fn push_text_ansi(out: &mut Vec<u8>, id: u8, s: &str) {
        out.push(id);
        let mut bytes = s.as_bytes().to_vec();
        bytes.push(0);
        out.push(bytes.len() as u8);
        out.extend_from_slice(&bytes);
    }

    fn push_var(out: &mut Vec<u8>, id: u8, data: &[u8]) {
        out.push(id);
        let mut len = data.len();
        loop {
            let mut b = (len & 0x7f) as u8;
            len >>= 7;
            if len > 0 {
                b |= 0x80;
            }
            out.push(b);
            if len == 0 {
                break;
            }
        }
        out.extend_from_slice(data);
    }

    #[test]
    fn converts_modern_flp_and_warns_on_unsupported_native_plugin() {
        let mut ev = Vec::new();
        push_text_ansi(&mut ev, 199, "26.1.7.5654");
        ev.extend_from_slice(&[156]);
        ev.extend_from_slice(&140_000u32.to_le_bytes());
        ev.extend_from_slice(&[17, 5, 18, 4]);
        push_text_utf16(&mut ev, 194, "Adapter Smoke");

        // Channel 0: FLEX (unsupported native generator)
        ev.extend_from_slice(&[64, 0, 0, 21, 2]);
        push_text_utf16(&mut ev, 203, "Pad");
        push_text_utf16(&mut ev, 201, "FLEX");
        push_var(&mut ev, 213, &[1, 2, 3, 4]);
        ev.extend_from_slice(&[104, 1, 0, 51, 0]);

        // Pattern 1
        ev.extend_from_slice(&[65, 1, 0]);
        push_text_utf16(&mut ev, 193, "Verse");
        let mut note = [0u8; 24];
        note[0..4].copy_from_slice(&96u32.to_le_bytes());
        note[4..6].copy_from_slice(&0x4008u16.to_le_bytes());
        note[8..12].copy_from_slice(&48u32.to_le_bytes());
        note[12..14].copy_from_slice(&64u16.to_le_bytes());
        note[16] = 120;
        note[20] = 64;
        note[21] = 108;
        push_var(&mut ev, 224, &note);

        // Mixer insert 0 + 1
        ev.extend_from_slice(&[103, 2, 0]);
        push_var(&mut ev, 236, &[0, 0, 0, 0, 0x0C, 0, 0, 0, 0, 0, 0, 0]);
        push_var(&mut ev, 235, &[0]);
        push_var(&mut ev, 236, &[0, 0, 0, 0, 0x0C, 0, 0, 0, 0, 0, 0, 0]);
        push_text_utf16(&mut ev, 204, "Pad Bus");
        push_var(&mut ev, 235, &[1]);
        ev.extend_from_slice(&[47, 0]);

        let mut raw = Vec::new();
        raw.extend_from_slice(b"FLhd");
        raw.extend_from_slice(&6u32.to_le_bytes());
        raw.extend_from_slice(&0u16.to_le_bytes());
        raw.extend_from_slice(&1u16.to_le_bytes());
        raw.extend_from_slice(&192u16.to_le_bytes());
        raw.extend_from_slice(b"FLdt");
        raw.extend_from_slice(&(ev.len() as u32).to_le_bytes());
        raw.extend_from_slice(&ev);

        let imported = from_openflp(OpenProject::from_bytes(&raw).expect("parse FLP"));
        assert_eq!(imported.project.ppq, 192);
        assert_eq!(imported.project.tempo, Some(140.0));
        assert_eq!(imported.project.bar, Some((5, 4)));
        assert_eq!(
            imported.project.info.title.as_deref(),
            Some("Adapter Smoke")
        );
        assert_eq!(imported.project.channels.len(), 1);
        assert_eq!(imported.project.channels[0].plugin.as_deref(), Some("FLEX"));
        assert_eq!(
            imported.project.channels[0].plugin_state.as_deref(),
            Some(&[1, 2, 3, 4][..])
        );
        assert_eq!(imported.project.channels[0].mixer_track, 1);
        assert_eq!(imported.project.patterns.len(), 1);
        assert_eq!(imported.project.patterns[0].notes.len(), 1);
        assert!(imported.project.patterns[0].notes[0].slide());
        assert_eq!(imported.project.mixer.len(), 2);
        assert_eq!(imported.project.mixer[1].name.as_deref(), Some("Pad Bus"));
        assert!(imported.warnings.iter().any(|w| w.contains("FLEX")));
    }

    fn wrap_events(events: &[u8]) -> Vec<u8> {
        let mut raw = Vec::new();
        raw.extend_from_slice(b"FLhd");
        raw.extend_from_slice(&6u32.to_le_bytes());
        raw.extend_from_slice(&0u16.to_le_bytes());
        raw.extend_from_slice(&1u16.to_le_bytes());
        raw.extend_from_slice(&192u16.to_le_bytes());
        raw.extend_from_slice(b"FLdt");
        raw.extend_from_slice(&(events.len() as u32).to_le_bytes());
        raw.extend_from_slice(events);
        raw
    }

    #[test]
    fn imports_supported_version_and_merges_pattern_blocks() {
        let mut events = Vec::new();
        push_text_ansi(&mut events, 199, "26.2.0.0");
        events.push(156);
        events.extend_from_slice(&140_000u32.to_le_bytes());
        events.extend_from_slice(&[64, 0, 0, 21, 0, 51, 0]);
        events.extend_from_slice(&[65, 1, 0]);
        push_text_utf16(&mut events, 193, "Verse");
        events.extend_from_slice(&[65, 1, 0]);
        let mut note = [0u8; 24];
        note[8..12].copy_from_slice(&48u32.to_le_bytes());
        note[12..14].copy_from_slice(&60u16.to_le_bytes());
        note[21] = 100;
        push_var(&mut events, 224, &note);
        events.extend_from_slice(&[47, 0]);

        let imported = import_bytes(&wrap_events(&events)).expect("import supported FLP");
        assert_eq!(imported.project.patterns.len(), 1);
        assert_eq!(imported.project.patterns[0].name.as_deref(), Some("Verse"));
        assert_eq!(imported.project.patterns[0].notes.len(), 1);
        assert_eq!(imported.project.patterns[0].notes[0].length, 48);

        let mut native = imported.file;
        crate::project::apply_native(&imported.project, &mut native).expect("save native project");
        let reopened = FlpFile::parse(&native.to_bytes().expect("serialize")).expect("read");
        assert_eq!(
            crate::project::load(&reopened).expect("load"),
            imported.project
        );
    }

    #[test]
    fn rejects_unsupported_external_versions() {
        let mut events = Vec::new();
        push_text_ansi(&mut events, 199, "26.1.7.5654");
        events.extend_from_slice(&[47, 0]);
        let error = import_bytes(&wrap_events(&events)).unwrap_err();
        assert!(error.contains("unsupported older version"));
    }

    #[test]
    fn converts_legacy_fl11_project_and_preserves_notes_and_channels() {
        let mut ev = Vec::new();
        push_text_ansi(&mut ev, 199, "11.1.0");
        ev.extend_from_slice(&[66, 130, 0]); // legacy 130 BPM
        ev.extend_from_slice(&[64, 0, 0, 21, 0]);
        push_text_ansi(&mut ev, 192, "OldKick");
        ev.extend_from_slice(&[22, 3]); // legacy mixer track
        ev.extend_from_slice(&[65, 1, 0]);
        push_text_ansi(&mut ev, 193, "OldPat");
        let mut note = [0u8; 24];
        note[8..12].copy_from_slice(&24u32.to_le_bytes());
        note[12..14].copy_from_slice(&60u16.to_le_bytes());
        note[21] = 100;
        push_var(&mut ev, 224, &note);
        ev.extend_from_slice(&[47, 0]);

        let mut raw = Vec::new();
        raw.extend_from_slice(b"FLhd");
        raw.extend_from_slice(&6u32.to_le_bytes());
        raw.extend_from_slice(&0u16.to_le_bytes());
        raw.extend_from_slice(&1u16.to_le_bytes());
        raw.extend_from_slice(&96u16.to_le_bytes());
        raw.extend_from_slice(b"FLdt");
        raw.extend_from_slice(&(ev.len() as u32).to_le_bytes());
        raw.extend_from_slice(&ev);

        let imported = from_openflp(OpenProject::from_bytes(&raw).expect("parse FL 11"));
        assert_eq!(imported.project.saved_by, "11.1.0");
        assert_eq!(imported.project.ppq, 96);
        assert_eq!(imported.project.tempo, Some(130.0));
        assert_eq!(
            imported.project.channels[0].name.as_deref(),
            Some("OldKick")
        );
        assert_eq!(imported.project.channels[0].mixer_track, 3);
        assert_eq!(imported.project.patterns[0].notes.len(), 1);
    }
}

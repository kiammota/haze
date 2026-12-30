// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Haze's own state saved in a `.lemon` file's `LMex` chunk, where an FLP has no place for it (Haze's
//! design, spec: flp/lemon-format.md "LMex"): the icons chosen with Change icon..., the effect slots' names and colours,
//! Performance mode's settings, the mixer's Plugin delay compensation ▸ Automatic and View ▸ checks, the plugin windows'
//! Scaling ▸, the channels' Show waveform preview and MIDI channel through checks, Set keyboard focus of all plugins
//! to ▸, the playlist tracks' locks to their clips, the Receive notes from ▸ locks, and the features the project uses
//! Playlist track opacity is stored too; `FEATURES` names project features a Haze version does not know how to play.
//! Each kind is one event; its
//!
//! payload starts with a layout version (1), and numbers are little-endian. Save writes them all (empty ones too, so a
//! file saved again holds no stale state); an FLP target drops them with the rest of `LMex`. Open reads them back from
//! a `.lemon` file only; an FLP's icons come from its icon numbers instead.

use std::collections::BTreeSet;

use crate::plugins::Plugins;
use crate::icon::ICONS;
use flp::{Event, FlpFile, Value, lemon};

/// The payload layout written (the first byte of each event). A reader ignores an event with a layout it does not know.
pub const LAYOUT: u8 = 1;

/// Icon owner kinds in [`lemon::ICONS`].
const CHANNEL: u8 = 0;
const TRACK: u8 = 1;
const SLOT: u8 = 2;

/// Performance flags in [`lemon::PERFORMANCE`].
pub const CLIP_PROGRESS: u8 = 1;
pub const TRACK_PROGRESS: u8 = 2;
pub const PLUS_SCENE: u8 = 4;
pub const VELOCITY_SUBCLIPS: u8 = 8;

/// Mixer flags in [`lemon::MIXER`].
const PDC_AUTO: u8 = 1;
pub const WAVEFORMS: u8 = 2;
pub const EXTRA_PROPS: u8 = 4;

/// Channel flags in [`lemon::CHANNEL_CHECKS`].
pub const WAVE_PREVIEW: u8 = 1;
pub const MIDI_THROUGH: u8 = 2;

/// Clip sources in [`lemon::TRACK_LOCKS`].
const PATTERN: u8 = 0;
const CLIP_CHANNEL: u8 = 1;

/// The features a project can use that a Haze without them cannot play: one is named here when it is added,
/// and [`used`] names it for a project that uses it. A build that opens a file naming one it does not know says so
/// (`unknown_features`).
pub const FEATURES: &[&str] = &[crate::clip_reverse::FEATURE, crate::clip_precision::FEATURE];

/// The features of [`FEATURES`] that `s` uses.
fn used(s: &crate::session::Session) -> Vec<&'static str> {
    let mut v = Vec::new();
    if crate::clip_reverse::used(&s.project) {
        v.push(crate::clip_reverse::FEATURE);
    }
    if crate::clip_precision::used(&s.project) {
        v.push(crate::clip_precision::FEATURE);
    }
    v
}

/// The features `file` names that this version does not know: the parts of the project it does not play.
pub fn unknown_features(file: &flp::FlpFile) -> Vec<String> {
    let Some(d) = lemon::data(file, lemon::FEATURES).filter(|d| d.first() == Some(&LAYOUT)) else {
        return Vec::new();
    };
    let mut r = Reader(&d[1..]);
    let mut out = Vec::new();
    for _ in 0..r.u32().unwrap_or(0) {
        let Some(len) = r.u16() else { break };
        let Some(name) = r.take(usize::from(len)) else {
            break;
        };
        let name = String::from_utf8_lossy(name).into_owned();
        if !FEATURES.contains(&name.as_str()) && !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// [`lemon::FEATURES`]: a u32 count, then each name (u16 length, UTF-8). The features `s` uses, and those its file
/// names that this version does not know: their parts are kept through a save, so the names stay too.
fn features(s: &crate::session::Session) -> Event {
    let mut names: Vec<String> = used(s).into_iter().map(String::from).collect();
    if let Some(f) = &s.file {
        names.extend(unknown_features(f));
    }
    let mut b = start(names.len());
    for name in &names {
        let name = &name.as_bytes()[..name.len().min(usize::from(u16::MAX))];
        b.extend_from_slice(&(name.len() as u16).to_le_bytes());
        b.extend_from_slice(name);
    }
    Event::new(lemon::FEATURES, Value::var(b))
}

/// What of a `.lemon` file's own state is the interface's (`events_in`): its views' choices.
pub struct Looks<'a> {
    /// The mixer's View ▸ Waveforms and Extra properties.
    pub waveforms: bool,
    pub extra: bool,
    /// The channels (by id) that show a waveform preview, and those with MIDI channel through off.
    pub wave_preview: &'a BTreeSet<u32>,
    pub through_off: &'a BTreeSet<u32>,
    /// The playlist's Performance flags ([`lemon::PERFORMANCE`]).
    pub performance: u8,
    /// Song-jump quantization unit (0 = off).
    pub jump_quantize: u8,
    /// The rack's note locks (`rack::NoteSrc` order).
    pub note_lock: [Option<usize>; 2],
    /// TOOLS > Set keyboard focus of all plugins to ▸ (saved on Windows and macOS, where it applies).
    pub editor_keys: bool,
}

static NO_CHANNELS: BTreeSet<u32> = BTreeSet::new();

impl Looks<'static> {
    /// Without an interface (`--serve`): the choices an interface starts with.
    pub fn none() -> Looks<'static> {
        Looks {
            waveforms: false,
            extra: true,
            wave_preview: &NO_CHANNELS,
            through_off: &NO_CHANNELS,
            performance: CLIP_PROGRESS | VELOCITY_SUBCLIPS,
            jump_quantize: 0,
            note_lock: [None; 2],
            editor_keys: true,
        }
    }
}

/// `events` on the session, with the interface's choices `looks`.
pub fn events_in(s: &crate::session::Session, plugins: &Plugins, looks: &Looks) -> Vec<Event> {
    let mut v = vec![
        icons(s),
        slot_names(s),
        slot_colors(s),
        performance(looks),
        mixer(s, looks),
        scaling(s, plugins),
        channel_checks(s, looks),
    ];
    #[cfg(any(windows, target_os = "macos"))]
    v.push(Event::new(
        lemon::KEY_FOCUS,
        Value::var([LAYOUT, u8::from(looks.editor_keys)]),
    ));
    v.push(track_locks(s));
    v.push(track_opacities(s));
    v.push(crate::clip_reverse::event(&s.project));
    v.push(crate::clip_precision::event(&s.project));
    v.push(note_locks(looks));
    v.push(features(s));
    v.push(mixer_slots(s));
    v.push(object_ids(s));
    v
}

/// `saved_form` on the session, with the interface's choices `looks`.
pub fn saved_form_in(s: &crate::session::Session, plugins: &Plugins, looks: &Looks) -> Vec<u8> {
    let mut b = Vec::new();
    for e in events_in(s, plugins, looks)
        .into_iter()
        .filter(|e| e.id != lemon::KEY_FOCUS && e.id != lemon::OBJECT_IDS)
    {
        b.push(e.id);
        b.extend_from_slice(e.data().unwrap_or_default());
    }
    b
}

/// Authority to restore Haze metadata while opening a project. Only the loader creates it.
pub(crate) struct HazeLoad(());

/// `apply`, the session's half: what of a `.lemon` file's own state belongs to the project and its plugins (plugin
/// delay compensation, the editors' scaling, the playlist tracks' locks, icons, slot names and colours), or for an FLP
/// the icons its numbers stand for.
pub fn apply_session(s: &mut crate::session::Session, file: &FlpFile) {
    let load = &HazeLoad(());
    if !lemon::is_lemon(file) {
        from_flp(s, load);
        s.project
            .for_haze_load(load)
            .ensure_mixer_slots(model::DEFAULT_MIXER_SLOTS);
        return;
    }
    let read = |id| lemon::data(file, id).filter(|d| d.first() == Some(&LAYOUT));
    // Restore track slot capacities first so subsequent slot metadata/object ids address every extended slot.
    if let Some(d) = read(lemon::MIXER_SLOTS) {
        read_mixer_slots(s.project.for_haze_load(load), &d[1..]);
    }
    // Restore stable object ids first so downstream UI state and control-plane clients keep their references.
    if let Some(d) = read(lemon::OBJECT_IDS) {
        read_object_ids(s, &d[1..], load);
    }
    if let Some(&flags) = read(lemon::MIXER).as_deref().and_then(|d| d.get(1)) {
        s.project.for_haze_load(load).pdc_off = flags & PDC_AUTO == 0;
    }
    if let Some(d) = read(lemon::SCALING) {
        let mut r = Reader(&d[1..]);
        for _ in 0..r.u32().unwrap_or(0) {
            let (Some(kind), Some(n), Some(k), Some(pct)) = (r.u8(), r.u16(), r.u8(), r.u16())
            else {
                break;
            };
            let key = match kind {
                CHANNEL => usize::from(n),
                SLOT => crate::plugins::fx_key(n, k),
                _ => continue,
            };
            if pct > 0 {
                s.plugins.editor_scales.insert(key, f32::from(pct) / 100.0);
            }
        }
    }
    if let Some(d) = read(lemon::TRACK_LOCKS) {
        let mut r = Reader(&d[1..]);
        for _ in 0..r.u32().unwrap_or(0) {
            let (Some(a), Some(t), Some(kind), Some(v)) = (r.u16(), r.u16(), r.u8(), r.u16())
            else {
                break;
            };
            let src = match kind {
                PATTERN => model::ClipSource::Pattern(v),
                CLIP_CHANNEL => model::ClipSource::Channel(v),
                _ => continue,
            };
            if let Some(tr) = s
                .project
                .for_haze_load(load)
                .arrangements
                .get_mut(usize::from(a))
                .and_then(|a| a.tracks.get_mut(usize::from(t)))
            {
                tr.clip_lock = Some(src);
            }
        }
    }
    if let Some(d) = read(lemon::TRACK_OPACITY) {
        let mut r = Reader(&d[1..]);
        for _ in 0..r.u32().unwrap_or(0) {
            let (Some(a), Some(t), Some(opacity)) = (r.u16(), r.u16(), r.u8()) else {
                break;
            };
            if opacity <= 100
                && let Some(track) = s
                    .project
                    .for_haze_load(load)
                    .arrangements
                    .get_mut(usize::from(a))
                    .and_then(|a| a.tracks.get_mut(usize::from(t)))
            {
                track.opacity = opacity;
            }
        }
    }
    if let Some(d) = read(lemon::CLIP_PROPS) {
        crate::clip_reverse::read(s.project.for_haze_load(load), &d[1..]);
    }
    if let Some(d) = read(lemon::CLIP_SUBTICKS) {
        crate::clip_precision::read(s.project.for_haze_load(load), &d[1..]);
    }
    if let Some(d) = read(lemon::ICONS) {
        read_icons(s, &d[1..], load);
    }
    if let Some(d) = read(lemon::SLOT_NAMES) {
        let mut r = Reader(&d[1..]);
        for _ in 0..r.u32().unwrap_or(0) {
            let (Some(t), Some(k), Some(len)) = (r.u16(), r.u8(), r.u16()) else {
                break;
            };
            let Some(text) = r.take(usize::from(len)) else {
                break;
            };
            if usize::from(k) < model::MAX_MIXER_SLOTS
                && let Some(m) = s
                    .project
                    .for_haze_load(load)
                    .mixer
                    .iter_mut()
                    .find(|m| m.index == t)
            {
                m.ensure_slots(usize::from(k) + 1);
                m.slot_names[usize::from(k)] = Some(String::from_utf8_lossy(text).into_owned());
            }
        }
    }
    if let Some(d) = read(lemon::SLOT_COLORS) {
        let mut r = Reader(&d[1..]);
        for _ in 0..r.u32().unwrap_or(0) {
            let (Some(t), Some(k), Some(c)) = (r.u16(), r.u8(), r.take(3)) else {
                break;
            };
            if usize::from(k) < model::MAX_MIXER_SLOTS
                && let Some(m) = s
                    .project
                    .for_haze_load(load)
                    .mixer
                    .iter_mut()
                    .find(|m| m.index == t)
            {
                m.ensure_slots(usize::from(k) + 1);
                m.slot_colors[usize::from(k)] = Some(model::Rgb::new(c[0], c[1], c[2]));
            }
        }
    }
    s.project
        .for_haze_load(load)
        .ensure_mixer_slots(model::DEFAULT_MIXER_SLOTS);
}

/// The icons of an opened FLP: each channel's and mixer track's icon number (events 155 and 95) that has a picture in
/// the Change icon... list ([`crate::edit::playlist::FLP_ICONS`]). A `.lemon` file's icons are its own (event 193), so a
/// choice made in Haze, None too, wins over the numbers its FLP events keep.
fn from_flp(s: &mut crate::session::Session, load: &HazeLoad) {
    let name = |i: crate::icon::Icon| {
        ICONS
            .iter()
            .find(|(_, x)| *x == i)
            .map(|&(n, _)| n.to_string())
    };
    s.project.write_for_haze_load(load, |p| {
        let mut changed = false;
        for c in &mut p.channels {
            if let Some(n) = crate::edit::playlist::flp_icon(c.rack.icon).and_then(name) {
                c.lemon_icon = Some(n);
                changed = true;
            }
        }
        for m in &mut p.mixer {
            if let Some(n) = m
                .icon
                .and_then(|i| crate::edit::playlist::flp_icon(u32::from(i)))
                .and_then(name)
            {
                m.lemon_icon = Some(n);
                changed = true;
            }
        }
        changed
    });
}

/// [`lemon::ICONS`]: a u32 count, then per icon its owner's kind (u8: 0 a channel, 1 a mixer track, 2 an effect slot),
/// number (u16: the channel's position in the rack, or the mixer track) and slot (u8, 0 unless an effect slot), and the
/// icon's name (u8 length, UTF-8; the names of the Change icon... menu). A channel is kept by its position, since the
/// file holds the channels in rack order and ids are not saved.
fn icons(s: &crate::session::Session) -> Event {
    let p = &s.project;
    // Only names this version knows (as the menu offers them).
    fn known(n: &Option<String>) -> Option<&str> {
        n.as_deref().filter(|n| ICONS.iter().any(|(x, _)| x == n))
    }
    let mut v: Vec<(u8, u16, u8, &str)> = Vec::new();
    for (i, c) in p.channels.iter().enumerate() {
        v.extend(known(&c.lemon_icon).map(|n| (CHANNEL, i as u16, 0, n)));
    }
    for m in &p.mixer {
        v.extend(known(&m.lemon_icon).map(|n| (TRACK, m.index, 0, n)));
        for (k, icon) in m.slot_icons.iter().enumerate() {
            v.extend(known(icon).map(|n| (SLOT, m.index, k as u8, n)));
        }
    }
    v.sort();
    let mut b = start(v.len());
    for (kind, n, k, name) in v {
        b.push(kind);
        b.extend_from_slice(&n.to_le_bytes());
        b.push(k);
        b.push(name.len() as u8);
        b.extend_from_slice(name.as_bytes());
    }
    Event::new(lemon::ICONS, Value::var(b))
}

fn read_icons(s: &mut crate::session::Session, d: &[u8], load: &HazeLoad) {
    let mut r = Reader(d);
    for _ in 0..r.u32().unwrap_or(0) {
        let (Some(kind), Some(n), Some(k), Some(len)) = (r.u8(), r.u16(), r.u8(), r.u8()) else {
            break;
        };
        let Some(name) = r.take(usize::from(len)) else {
            break;
        };
        // A name this version does not know (one added later) is left out.
        let Some(&(name, _)) = ICONS.iter().find(|(nm, _)| nm.as_bytes() == name) else {
            continue;
        };
        let p = s.project.for_haze_load(load);
        let to = match kind {
            CHANNEL => p
                .channels
                .get_mut(usize::from(n))
                .map(|c| &mut c.lemon_icon),
            TRACK => p
                .mixer
                .iter_mut()
                .find(|m| m.index == n)
                .map(|m| &mut m.lemon_icon),
            SLOT => (usize::from(k) < model::MAX_MIXER_SLOTS)
                .then(|| {
                    p.mixer.iter_mut().find(|m| m.index == n).map(|m| {
                        m.ensure_slots(usize::from(k) + 1);
                        &mut m.slot_icons[usize::from(k)]
                    })
                })
                .flatten(),
            _ => continue,
        };
        if let Some(to) = to {
            *to = Some(name.to_string());
        }
    }
}

/// [`lemon::SLOT_NAMES`]: a u32 count, then per slot its mixer track (u16), slot (u8) and name (u16 length, UTF-8).
fn slot_names(s: &crate::session::Session) -> Event {
    let mut v: Vec<((u16, u8), &String)> = Vec::new();
    for m in &s.project.mixer {
        v.extend(
            m.slot_names
                .iter()
                .enumerate()
                .filter_map(|(k, n)| Some(((m.index, k as u8), n.as_ref()?))),
        );
    }
    v.sort();
    let mut b = start(v.len());
    for ((t, k), name) in v {
        let name = &name.as_bytes()[..name.len().min(usize::from(u16::MAX))];
        b.extend_from_slice(&t.to_le_bytes());
        b.push(k);
        b.extend_from_slice(&(name.len() as u16).to_le_bytes());
        b.extend_from_slice(name);
    }
    Event::new(lemon::SLOT_NAMES, Value::var(b))
}

/// [`lemon::SLOT_COLORS`]: a u32 count, then per slot its mixer track (u16), slot (u8) and colour (u8 red, green, blue).
pub fn slot_colors(s: &crate::session::Session) -> Event {
    let mut v: Vec<((u16, u8), &model::Rgb)> = Vec::new();
    for m in &s.project.mixer {
        v.extend(
            m.slot_colors
                .iter()
                .enumerate()
                .filter_map(|(k, c)| Some(((m.index, k as u8), c.as_ref()?))),
        );
    }
    v.sort_by_key(|(k, _)| *k);
    let mut b = start(v.len());
    for ((t, k), c) in v {
        b.extend_from_slice(&t.to_le_bytes());
        b.extend_from_slice(&[k, c.r, c.g, c.b]);
    }
    Event::new(lemon::SLOT_COLORS, Value::var(b))
}

/// [`lemon::PERFORMANCE`]: one u8 of flags: 1 Performance clip progress, 2 Performance track progress, 4 Ctrl+click
/// triggers +Scene, 8 Velocity picks sub-clips. The next byte holds the song-jump quantization unit.
pub fn performance(looks: &Looks) -> Event {
    Event::new(
        lemon::PERFORMANCE,
        Value::var([LAYOUT, looks.performance, looks.jump_quantize]),
    )
}

/// [`lemon::MIXER`]: one u8 of flags: 1 Plugin delay compensation ▸ Automatic, 2 View ▸ Waveforms, 4 View ▸ Extra
/// properties.
pub fn mixer(s: &crate::session::Session, looks: &Looks) -> Event {
    let flags = [
        (!s.project.pdc_off, PDC_AUTO),
        (looks.waveforms, WAVEFORMS),
        (looks.extra, EXTRA_PROPS),
    ];
    Event::new(
        lemon::MIXER,
        Value::var([
            LAYOUT,
            flags
                .iter()
                .filter(|(on, _)| *on)
                .fold(0, |f, (_, bit)| f | bit),
        ]),
    )
}

/// [`lemon::SCALING`]: a u32 count, then per plugin window its owner's kind (u8: 0 a channel, 2 an effect slot, as in
/// [`lemon::ICONS`]), number (u16: the channel's rack position, or the mixer track), slot (u8, 0 for a channel) and
/// scale (u16 percent). Windows at Main are not listed; a container's members are not kept.
fn scaling(s: &crate::session::Session, plugins: &Plugins) -> Event {
    let mut v = Vec::new();
    for (&key, &k) in &plugins.editor_scales {
        let pct = (k * 100.0).round() as u16;
        match crate::plugins::fx_of(key) {
            Some((t, slot)) => v.push((SLOT, t, slot, pct)),
            None if key < s.project.channels.len() => v.push((CHANNEL, key as u16, 0, pct)),
            None => {}
        }
    }
    v.sort();
    let mut b = start(v.len());
    for (kind, n, slot, pct) in v {
        b.push(kind);
        b.extend_from_slice(&n.to_le_bytes());
        b.push(slot);
        b.extend_from_slice(&pct.to_le_bytes());
    }
    Event::new(lemon::SCALING, Value::var(b))
}

/// [`lemon::CHANNEL_CHECKS`]: a u32 count, then per channel in rack order its position (u16) and flags (u8: 1 Show
/// waveform preview, 2 MIDI channel through).
fn channel_checks(s: &crate::session::Session, looks: &Looks) -> Event {
    let mut b = start(s.project.channels.len());
    for (i, c) in s.project.channels.iter().enumerate() {
        let mut flags = 0;
        if looks.wave_preview.contains(&c.id.0) {
            flags |= WAVE_PREVIEW;
        }
        if !looks.through_off.contains(&c.id.0) {
            flags |= MIDI_THROUGH;
        }
        b.extend_from_slice(&(i as u16).to_le_bytes());
        b.push(flags);
    }
    Event::new(lemon::CHANNEL_CHECKS, Value::var(b))
}

/// [`lemon::TRACK_LOCKS`]: a u32 count, then per locked playlist track its arrangement (u16, 0-based), track (u16,
/// 0-based) and source (u8: 0 a pattern, 1 an audio or automation channel; u16: the 1-based pattern number or the
/// channel's rack position).
fn track_locks(s: &crate::session::Session) -> Event {
    let mut v = Vec::new();
    for (a, arr) in s.project.arrangements.iter().enumerate() {
        for (t, tr) in arr.tracks.iter().enumerate() {
            match tr.clip_lock {
                Some(model::ClipSource::Pattern(p)) => v.push((a as u16, t as u16, PATTERN, p)),
                Some(model::ClipSource::Channel(c)) => {
                    v.push((a as u16, t as u16, CLIP_CHANNEL, c))
                }
                None => {}
            }
        }
    }
    let mut b = start(v.len());
    for (a, t, kind, n) in v {
        b.extend_from_slice(&a.to_le_bytes());
        b.extend_from_slice(&t.to_le_bytes());
        b.push(kind);
        b.extend_from_slice(&n.to_le_bytes());
    }
    Event::new(lemon::TRACK_LOCKS, Value::var(b))
}

/// [`lemon::TRACK_OPACITY`]: a u32 count, then per non-solid playlist track its arrangement (u16), track (u16), and
/// opacity (u8, 0..=100).
fn track_opacities(s: &crate::session::Session) -> Event {
    let tracks: Vec<_> = s
        .project
        .arrangements
        .iter()
        .enumerate()
        .flat_map(|(a, arr)| {
            arr.tracks
                .iter()
                .enumerate()
                .filter(|(_, track)| track.opacity < 100)
                .map(move |(t, track)| (a as u16, t as u16, track.opacity))
        })
        .collect();
    let mut b = start(tracks.len());
    for (a, t, opacity) in tracks {
        b.extend_from_slice(&a.to_le_bytes());
        b.extend_from_slice(&t.to_le_bytes());
        b.push(opacity);
    }
    Event::new(lemon::TRACK_OPACITY, Value::var(b))
}

/// [`lemon::NOTE_LOCKS`]: a u32 count, then per locked note source its kind (u8: 0 the computer keyboard, 1 the Touch
/// controller, as `rack::NoteSrc` orders them) and the channel's rack position (u16).
fn note_locks(looks: &Looks) -> Event {
    let locks: Vec<(u8, u16)> = looks
        .note_lock
        .iter()
        .enumerate()
        .filter_map(|(src, row)| Some((src as u8, (*row)? as u16)))
        .collect();
    let mut b = start(locks.len());
    for (src, row) in locks {
        b.push(src);
        b.extend_from_slice(&row.to_le_bytes());
    }
    Event::new(lemon::NOTE_LOCKS, Value::var(b))
}

/// [`lemon::MIXER_SLOTS`]: per-mixer-track slot count (`u16`), plus switch and mix overrides for slots `>= 64`
/// (which cannot fit in FLP's `track * 64 + slot` parameter location).
fn mixer_slots(s: &crate::session::Session) -> Event {
    let p = &s.project;
    let mut b = start(p.mixer.len());
    for m in &p.mixer {
        b.extend_from_slice(&m.index.to_le_bytes());
        b.extend_from_slice(&(m.slots.len() as u16).to_le_bytes());
    }
    let mut extra = Vec::new();
    for m in &p.mixer {
        for k in 64..m.slots.len().min(model::MAX_MIXER_SLOTS) {
            let on = m.slot_on(k);
            let mix = m.slot_mix(k);
            if !on || (mix - 1.0).abs() > f64::EPSILON {
                extra.push((
                    m.index,
                    k as u8,
                    u8::from(on),
                    (mix.clamp(0.0, 1.0) * 12800.0).round() as i32,
                ));
            }
        }
    }
    b.extend_from_slice(&(extra.len() as u32).to_le_bytes());
    for (t, k, on, mix) in extra {
        b.extend_from_slice(&t.to_le_bytes());
        b.push(k);
        b.push(on);
        b.extend_from_slice(&mix.to_le_bytes());
    }
    Event::new(lemon::MIXER_SLOTS, Value::var(b))
}

fn read_mixer_slots(p: &mut model::Project, d: &[u8]) {
    let mut r = Reader(d);
    for _ in 0..r.u32().unwrap_or(0) {
        let (Some(idx), Some(count)) = (r.u16(), r.u16()) else {
            return;
        };
        if let Some(m) = p.mixer.iter_mut().find(|m| m.index == idx) {
            m.ensure_slots(usize::from(count).max(model::DEFAULT_MIXER_SLOTS));
        }
    }
    for _ in 0..r.u32().unwrap_or(0) {
        let (Some(idx), Some(k), Some(on), Some(mix)) = (r.u16(), r.u8(), r.u8(), r.u32()) else {
            return;
        };
        if let Some(m) = p.mixer.iter_mut().find(|m| m.index == idx) {
            m.ensure_slots(usize::from(k) + 1);
            let s = usize::from(k);
            m.slot_on[s] = on != 0;
            m.slot_mix[s] = (f64::from(mix as i32) / 12800.0).clamp(0.0, 1.0);
        }
    }
}

/// [`lemon::OBJECT_IDS`]: stable `model::Id` values for every channel, pattern (+ notes/controls), mixer track (+
/// effect slots), arrangement (+ clips/markers/playlist tracks), and automation (+ points).
fn object_ids(s: &crate::session::Session) -> Event {
    let p = &s.project;
    let mut b = vec![LAYOUT];
    let push_u32 = |b: &mut Vec<u8>, v: u32| b.extend_from_slice(&v.to_le_bytes());
    let push_u16 = |b: &mut Vec<u8>, v: u16| b.extend_from_slice(&v.to_le_bytes());

    // Channels (rack order).
    push_u32(&mut b, p.channels.len() as u32);
    for c in &p.channels {
        push_u32(&mut b, c.id.0);
    }
    // Patterns (matched by pattern number on read) + notes & controls in encoded position order.
    push_u32(&mut b, p.patterns.len() as u32);
    for q in &p.patterns {
        push_u16(&mut b, q.number);
        push_u32(&mut b, q.id.0);
        let mut note_idx: Vec<usize> = (0..q.notes.len()).collect();
        note_idx.sort_by_key(|&i| q.notes[i].position);
        push_u32(&mut b, note_idx.len() as u32);
        for i in note_idx {
            push_u32(&mut b, q.notes[i].id.0);
        }
        let mut ctrl_idx: Vec<usize> = (0..q.controls.len()).collect();
        ctrl_idx.sort_by_key(|&i| q.controls[i].position);
        push_u32(&mut b, ctrl_idx.len() as u32);
        for i in ctrl_idx {
            push_u32(&mut b, q.controls[i].id.0);
        }
    }
    // Mixer tracks (matched by mixer track index) + occupied effect slots.
    push_u32(&mut b, p.mixer.len() as u32);
    for m in &p.mixer {
        push_u16(&mut b, m.index);
        push_u32(&mut b, m.id.0);
        let occupied: Vec<(u8, u32)> = m
            .slots
            .iter()
            .enumerate()
            .filter_map(|(k, sl)| Some((k as u8, sl.as_ref()?.id.0)))
            .collect();
        b.push(occupied.len() as u8);
        for (k, id) in occupied {
            b.push(k);
            push_u32(&mut b, id);
        }
    }
    // Arrangements (in order) + clips in encoded file order, markers, playlist tracks.
    push_u32(&mut b, p.arrangements.len() as u32);
    for a in &p.arrangements {
        push_u32(&mut b, a.id.0);
        let clip_order = flp::project::clip_file_order(&a.clips);
        push_u32(&mut b, clip_order.len() as u32);
        for (i, _) in clip_order {
            push_u32(&mut b, a.clips[i].id.0);
        }
        push_u32(&mut b, a.markers.len() as u32);
        for mk in &a.markers {
            push_u32(&mut b, mk.id.0);
        }
        push_u32(&mut b, a.tracks.len() as u32);
        for tr in &a.tracks {
            push_u32(&mut b, tr.id.0);
        }
    }
    // Automations (sorted by channel index, matching FLP channel-block load order) + points.
    let mut auto_idx: Vec<usize> = (0..p.automations.len()).collect();
    auto_idx.sort_by_key(|&i| p.automations[i].channel);
    push_u32(&mut b, auto_idx.len() as u32);
    for i in auto_idx {
        let au = &p.automations[i];
        push_u32(&mut b, au.points.len() as u32);
        for pt in &au.points {
            push_u32(&mut b, pt.id.0);
        }
    }
    Event::new(lemon::OBJECT_IDS, Value::var(b))
}

fn read_object_ids(s: &mut crate::session::Session, d: &[u8], load: &HazeLoad) {
    let mut r = Reader(d);
    let set = |dst: &mut model::Id, v: u32| {
        if v != 0 {
            *dst = model::Id(v);
        }
    };
    {
        let p = s.project.for_haze_load(load);
        // Channels.
        let Some(n_ch) = r.u32() else { return };
        for i in 0..n_ch as usize {
            let Some(id) = r.u32() else { return };
            if let Some(c) = p.channels.get_mut(i) {
                set(&mut c.id, id);
            }
        }
        // Patterns + notes & controls.
        let Some(n_pat) = r.u32() else { return };
        for _ in 0..n_pat {
            let (Some(num), Some(pid), Some(n_notes)) = (r.u16(), r.u32(), r.u32()) else {
                return;
            };
            let mut note_ids = Vec::with_capacity((n_notes as usize).min(1024));
            for _ in 0..n_notes {
                let Some(id) = r.u32() else { return };
                note_ids.push(id);
            }
            let Some(n_ctrl) = r.u32() else { return };
            let mut ctrl_ids = Vec::with_capacity((n_ctrl as usize).min(1024));
            for _ in 0..n_ctrl {
                let Some(id) = r.u32() else { return };
                ctrl_ids.push(id);
            }
            if let Some(q) = p.patterns.iter_mut().find(|q| q.number == num) {
                set(&mut q.id, pid);
                for (n, id) in q.notes.iter_mut().zip(note_ids) {
                    set(&mut n.id, id);
                }
                for (c, id) in q.controls.iter_mut().zip(ctrl_ids) {
                    set(&mut c.id, id);
                }
            }
        }
        // Mixer tracks + slots.
        let Some(n_mix) = r.u32() else { return };
        for _ in 0..n_mix {
            let (Some(idx), Some(mid), Some(n_slots)) = (r.u16(), r.u32(), r.u8()) else {
                return;
            };
            let mut slot_ids = Vec::with_capacity(usize::from(n_slots));
            for _ in 0..n_slots {
                let (Some(k), Some(sid)) = (r.u8(), r.u32()) else {
                    return;
                };
                slot_ids.push((k, sid));
            }
            if let Some(m) = p.mixer.iter_mut().find(|m| m.index == idx) {
                set(&mut m.id, mid);
                for (k, sid) in slot_ids {
                    if let Some(Some(sl)) = m.slots.get_mut(usize::from(k)) {
                        set(&mut sl.id, sid);
                    }
                }
            }
        }
        // Arrangements + clips, markers, tracks.
        let Some(n_arr) = r.u32() else { return };
        for a_idx in 0..n_arr as usize {
            let (Some(aid), Some(n_clips)) = (r.u32(), r.u32()) else {
                return;
            };
            let mut clip_ids = Vec::with_capacity((n_clips as usize).min(1024));
            for _ in 0..n_clips {
                let Some(id) = r.u32() else { return };
                clip_ids.push(id);
            }
            let Some(n_markers) = r.u32() else { return };
            let mut marker_ids = Vec::with_capacity((n_markers as usize).min(256));
            for _ in 0..n_markers {
                let Some(id) = r.u32() else { return };
                marker_ids.push(id);
            }
            let Some(n_tracks) = r.u32() else { return };
            let mut track_ids = Vec::with_capacity((n_tracks as usize).min(512));
            for _ in 0..n_tracks {
                let Some(id) = r.u32() else { return };
                track_ids.push(id);
            }
            if let Some(a) = p.arrangements.get_mut(a_idx) {
                set(&mut a.id, aid);
                for (c, id) in a.clips.iter_mut().zip(clip_ids) {
                    set(&mut c.id, id);
                }
                for (mk, id) in a.markers.iter_mut().zip(marker_ids) {
                    set(&mut mk.id, id);
                }
                for (tr, id) in a.tracks.iter_mut().zip(track_ids) {
                    set(&mut tr.id, id);
                }
            }
        }
        // Automations + points.
        let Some(n_auto) = r.u32() else { return };
        for au_idx in 0..n_auto as usize {
            let Some(n_pts) = r.u32() else { return };
            let mut pt_ids = Vec::with_capacity((n_pts as usize).min(1024));
            for _ in 0..n_pts {
                let Some(id) = r.u32() else { return };
                pt_ids.push(id);
            }
            if let Some(au) = p.automations.get_mut(au_idx) {
                for (pt, id) in au.points.iter_mut().zip(pt_ids) {
                    set(&mut pt.id, id);
                }
            }
        }
    }
    crate::control::ids::forget(&mut s.control.ids);
    s.control.ids.advance_past(&s.project);
    s.control.settle(s.project.for_haze_load(load));
}

/// A payload's layout version and entry count.
pub fn start(count: usize) -> Vec<u8> {
    let mut b = vec![LAYOUT];
    b.extend_from_slice(&(count as u32).to_le_bytes());
    b
}

/// Reads a payload front to back; `None` once it runs out (a cut entry and the ones after it are left out).
pub struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head)
    }

    pub fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }

    pub fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    }

    pub fn u32(&mut self) -> Option<u32> {
        self.take(4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
}

#[cfg(test)]
mod tests {

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("os_haze_state_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn object_ids_survive_haze_save_and_reopen() {
        let d = dir("object_ids");
        let path = d.join("song.lemon");
        let st = crate::settings_file::SettingsStore::memory();
        let mut s = crate::session::Session::new(
            crate::projects::default_project(&st),
            crate::transport::Transport::new(None),
            st,
        );
        {
            let tpl = crate::projects::test_project().channels[0].clone();
            let p = s.project.project_mut_for_test();
            p.channels.push(tpl.clone());
            p.channels.push(tpl);
            p.patterns[0].notes.push(model::Note::step(0, 0));
            p.patterns[0].notes.push(model::Note::step(1, 96));
        }
        // Assign non-default high ids to prove restored ids come from the file, not fresh numbering.
        s.control.settle(s.project.project_mut_for_test());
        {
            let p = s.project.project_mut_for_test();
            p.channels[0].id = model::Id(77);
            p.channels[1].id = model::Id(88);
            p.patterns[0].id = model::Id(123);
            p.mixer[0].id = model::Id(456);
            p.patterns[0].notes[0].id = model::Id(crate::control::ids::PARTS + 42);
            p.patterns[0].notes[1].id = model::Id(crate::control::ids::PARTS + 99);
        }
        let (res, msg) = crate::project_io::save(&mut s, &path);
        assert!(res.is_ok(), "{msg}");

        let st2 = crate::settings_file::SettingsStore::memory();
        let mut reopened = crate::session::Session::new(
            crate::projects::default_project(&st2),
            crate::transport::Transport::new(None),
            st2,
        );
        let (file, proj, _) = crate::project_io::read(&path).unwrap();
        crate::project_io::open_in(&mut reopened, file.clone(), proj, path.clone());
        super::apply_session(&mut reopened, &file);

        assert_eq!(reopened.project.channels[0].id.0, 77);
        assert_eq!(reopened.project.channels[1].id.0, 88);
        assert_eq!(reopened.project.patterns[0].id.0, 123);
        assert_eq!(reopened.project.mixer[0].id.0, 456);
        assert_eq!(
            reopened.project.patterns[0].notes[0].id.0,
            crate::control::ids::PARTS + 42
        );
        assert_eq!(
            reopened.project.patterns[0].notes[1].id.0,
            crate::control::ids::PARTS + 99
        );
        // Newly allocated ids after reopen must sit strictly above all restored ids.
        assert!(reopened.control.ids.fresh().0 > 456);
        assert!(reopened.control.ids.part().0 > crate::control::ids::PARTS + 99);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn out_of_order_notes_controls_clips_and_automations_preserve_ids_on_save() {
        let d = dir("unordered_ids");
        let path = d.join("song.hz");
        let st = crate::settings_file::SettingsStore::memory();
        let mut s = crate::session::Session::new(
            crate::projects::default_project(&st),
            crate::transport::Transport::new(None),
            st,
        );
        let base_part = crate::control::ids::PARTS;
        {
            let tpl = crate::projects::test_project().channels[0].clone();
            let p = s.project.project_mut_for_test();
            p.channels.push(model::Channel {
                index: 1,
                kind: model::ChannelKind::Automation,
                ..tpl.clone()
            });
            p.channels.push(model::Channel {
                index: 2,
                kind: model::ChannelKind::Automation,
                ..tpl
            });
            // Insert notes & controls out of chronological order.
            let mut late_note = model::Note::step(0, 192);
            late_note.id = model::Id(base_part + 200);
            let mut early_note = model::Note::step(0, 24);
            early_note.id = model::Id(base_part + 100);
            p.patterns[0].notes.extend([late_note, early_note]);

            let mut late_ctrl = model::ControlPoint::new(192, 0, 0, 100);
            late_ctrl.id = model::Id(base_part + 400);
            let mut early_ctrl = model::ControlPoint::new(24, 0, 0, 200);
            early_ctrl.id = model::Id(base_part + 300);
            p.patterns[0].controls.extend([late_ctrl, early_ctrl]);

            // Insert clips out of chronological order with distinct ClipProps & subticks.
            let mut late_clip = model::Clip::new(768, 96, 0, model::ClipSource::Channel(0));
            late_clip.id = model::Id(base_part + 600);
            late_clip.props.semitones = 3;
            let mut early_clip = model::Clip::new(96, 96, 0, model::ClipSource::Channel(0));
            early_clip.id = model::Id(base_part + 500);
            early_clip.props.reverse = true;
            early_clip.subticks = [1234, 5678];
            if p.arrangements.is_empty() {
                p.arrangements.push(flp::project::default_arrangement());
            }
            p.arrangements[0].clips.extend([late_clip, early_clip]);

            // Two automations pushed in reverse channel order (simulating channel move).
            let mut a2 = flp::project::new_automation(2, model::target::TEMPO, 0.4, 4.0);
            a2.points[0].id = model::Id(base_part + 801);
            a2.points[1].id = model::Id(base_part + 802);
            let mut a1 = flp::project::new_automation(
                1,
                model::target::mixer(0, model::target::MIXER_VOLUME),
                0.7,
                4.0,
            );
            a1.points[0].id = model::Id(base_part + 701);
            a1.points[1].id = model::Id(base_part + 702);
            p.automations.extend([a2, a1]);
        }
        let (res, msg) = crate::project_io::save(&mut s, &path);
        assert!(res.is_ok(), "{msg}");

        let st2 = crate::settings_file::SettingsStore::memory();
        let mut reopened = crate::session::Session::new(
            crate::projects::default_project(&st2),
            crate::transport::Transport::new(None),
            st2,
        );
        crate::project_io::open_headless(&mut reopened, &path).unwrap();

        let p = &reopened.project;
        assert_eq!(
            p.patterns[0]
                .notes
                .iter()
                .map(|n| (n.position, n.id.0))
                .collect::<Vec<_>>(),
            [(24, base_part + 100), (192, base_part + 200),]
        );
        assert_eq!(
            p.patterns[0]
                .controls
                .iter()
                .map(|c| (c.position, c.id.0))
                .collect::<Vec<_>>(),
            [(24, base_part + 300), (192, base_part + 400),]
        );
        assert_eq!(
            p.arrangements[0]
                .clips
                .iter()
                .map(|c| (
                    c.position,
                    c.id.0,
                    c.props.reverse,
                    c.props.semitones,
                    c.subticks
                ))
                .collect::<Vec<_>>(),
            [
                (96, base_part + 500, true, 0, [1234, 5678]),
                (768, base_part + 600, false, 3, [0, 0]),
            ]
        );
        assert_eq!(
            p.automation(1)
                .unwrap()
                .points
                .iter()
                .map(|pt| pt.id.0)
                .collect::<Vec<_>>(),
            [base_part + 701, base_part + 702]
        );
        assert_eq!(
            p.automation(2)
                .unwrap()
                .points
                .iter()
                .map(|pt| pt.id.0)
                .collect::<Vec<_>>(),
            [base_part + 801, base_part + 802]
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn extended_mixer_slots_and_commands_persist_across_hz_and_undo() {
        let d = dir("ext_slots");
        let path = d.join("ExtendedSlots.hz");
        let st = crate::settings_file::SettingsStore::memory();
        let mut s = crate::session::Session::new(
            crate::projects::test_project(),
            crate::transport::Transport::new(None),
            st,
        );
        crate::control::settle_in(&mut s);
        let t1 = s.project.mixer[1].id.0;
        let t2 = s.project.mixer[2].id.0;

        // Track 1 gets 34 slots via control command, track 2 gets 70 slots with slot 68 customized.
        for _ in 0..4 {
            crate::control::run_in(
                &mut s,
                vec![crate::control::command::Command::AddEffectSlot { track: t1 }],
            )
            .expect("add slot");
        }
        assert_eq!(s.project.mixer[1].slots.len(), 34);
        assert_eq!(s.project.mixer[2].slots.len(), 30);

        crate::control::run_in(
            &mut s,
            vec![
                crate::control::command::Command::AddEffect {
                    track: t1,
                    slot: Some(32),
                    plugin: crate::plugins::EQ_FILE_NAME.into(),
                },
                crate::control::command::Command::SetSlot {
                    track: t1,
                    slot: 32,
                    enabled: Some(false),
                    mix: Some(0.35),
                    name: Some("Extended EQ".into()),
                    color: Some("#112233".into()),
                    sidechain: None,
                    auto_bypass: Some(true),
                    threaded: Some(false),
                },
            ],
        )
        .expect("add and configure slot 32");
        s.project.project_mut_for_test().mixer[2].ensure_slots(70);
        crate::control::run_in(
            &mut s,
            vec![crate::control::command::Command::SetSlot {
                track: t2,
                slot: 68,
                enabled: Some(false),
                mix: Some(0.25),
                name: Some("Deep Slot".into()),
                color: Some("#445566".into()),
                sidechain: None,
                auto_bypass: None,
                threaded: None,
            }],
        )
        .expect("set slot 68");

        let (res, msg) = crate::project_io::save(&mut s, &path);
        assert!(res.is_ok(), "{msg}");

        let st2 = crate::settings_file::SettingsStore::memory();
        let mut reopened = crate::session::Session::new(
            crate::projects::default_project(&st2),
            crate::transport::Transport::new(None),
            st2,
        );
        crate::project_io::open_headless(&mut reopened, &path).unwrap();
        let m1 = &reopened.project.mixer[1];
        let m2 = &reopened.project.mixer[2];
        assert_eq!(m1.slots.len(), 34);
        assert!(m1.slots[32].is_some());
        assert!(!m1.slot_on(32));
        assert!((m1.slot_mix(32) - 0.35).abs() < 0.005);
        assert_eq!(m1.slot_names[32].as_deref(), Some("Extended EQ"));
        assert_eq!(m1.slot_colors[32], Some(model::Rgb::new(0x11, 0x22, 0x33)));
        assert_eq!(
            m1.slot_cpu(32),
            model::PluginCpu {
                threaded: false,
                smart_disable: true
            }
        );
        assert_eq!(m2.slots.len(), 70);
        assert!(!m2.slot_on(68));
        assert!((m2.slot_mix(68) - 0.25).abs() < 0.005);
        assert_eq!(m2.slot_names[68].as_deref(), Some("Deep Slot"));
        assert_eq!(m2.slot_colors[68], Some(model::Rgb::new(0x44, 0x55, 0x66)));
        let _ = std::fs::remove_dir_all(&d);
    }
}

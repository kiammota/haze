// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

use crate::*;

/// Playlist viewport values in project ticks and pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct PlaylistView {
    pub left_ticks: f64,
    pub ticks_per_pixel: f64,
    pub scroll_pixels: u32,
    pub track_height: u32,
    /// Haze timeline grid and snapping; absent in older projects and imported views.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tempo_grid: Option<bool>,
}

impl PlaylistView {
    pub const HEIGHT_MAX: u32 = 132;
    pub const HEIGHT_DEFAULT: u32 = 16;

    pub fn new(ppq: u16) -> Self {
        Self {
            ticks_per_pixel: f64::from(ppq) * 4.0 / 60.0,
            track_height: Self::HEIGHT_DEFAULT,
            ..Self::default()
        }
    }

    pub fn left(&self) -> f64 {
        self.left_ticks
    }
    pub fn set_left(&mut self, ticks: f64) {
        self.left_ticks = ticks;
    }
    pub fn ticks_per_px(&self) -> f64 {
        self.ticks_per_pixel
    }
    pub fn set_ticks_per_px(&mut self, value: f64) {
        self.ticks_per_pixel = value;
    }
    pub fn scroll_y(&self) -> u32 {
        self.scroll_pixels
    }
    pub fn set_scroll_y(&mut self, pixels: u32) {
        self.scroll_pixels = pixels;
    }
    pub fn height(&self) -> u32 {
        self.track_height
    }
    pub fn set_height(&mut self, height: u32) {
        self.track_height = height.min(Self::HEIGHT_MAX);
    }
    pub fn row_px(&self) -> u32 {
        16 + 2 * self.height().min(Self::HEIGHT_MAX)
    }
}

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Arrangement {
    /// The arrangement's stable identity ([`Id`]).
    pub id: Id,
    pub number: u16,
    pub name: Option<String>,
    /// Sorted by position.
    pub clips: Vec<Clip>,
    pub tracks: Vec<PlaylistTrack>,
    /// Time markers in file order (spec: flp/events/playlist.md "Time markers").
    pub markers: Vec<TimeMarker>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ClipSource {
    /// 1-based pattern number.
    Pattern(u16),
    /// Channel index of an audio or automation clip.
    Channel(u16),
}

/// A playlist clip. `start` / `end` are the clip's window into its source in the source's unit: pattern ticks,
/// audio milliseconds, automation beats (spec: flp/events/playlist.md "Clip offsets"); `None` = from the
/// source's start for the clip's length.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Clip {
    pub id: Id,
    pub position: u32,
    pub length: u32,
    /// Fractions of a tick in units of 1/65536.
    pub subticks: [u16; 2],
    /// Zero-based playlist track.
    pub track: u16,
    pub source: ClipSource,
    pub muted: bool,
    /// Source window in pattern ticks, audio milliseconds or automation beats.
    pub window: Option<(f64, f64)>,
    pub playback: ClipPlayback,
    pub props: ClipProps,
}

/// A fade's duration, curve and whether the user set it explicitly.
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct ClipFade {
    pub milliseconds: f32,
    pub tension: f32,
    pub manual: bool,
}

/// Properties shared by playlist clips and the audio renderer.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ClipPlayback {
    pub record_id: u32,
    pub group: u16,
    pub selected: bool,
    pub gain: f32,
    pub fade_in: ClipFade,
    pub fade_out: ClipFade,
}

impl Default for ClipPlayback {
    fn default() -> Self {
        Self {
            record_id: 0,
            group: 0,
            selected: false,
            gain: 1.0,
            fade_in: ClipFade::default(),
            fade_out: ClipFade::default(),
        }
    }
}

/// An audio clip's own pitch, pan and reverse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct ClipProps {
    /// Semitones from the channel's pitch (`Clip::PITCH_RANGE` either way).
    pub semitones: i8,
    /// Cents, −100..100 (Fine).
    pub cents: i8,
    /// −100 (left) .. 100 (right).
    pub pan: i8,
    pub reverse: bool,
}

impl Clip {
    /// Creates a clip showing its source from the beginning.
    pub fn new(position: u32, length: u32, track: u16, source: ClipSource) -> Self {
        Self {
            id: Id::NONE,
            position,
            length,
            subticks: [0; 2],
            track,
            source,
            muted: false,
            window: None,
            playback: ClipPlayback::default(),
            props: ClipProps::default(),
        }
    }

    pub fn end(&self) -> u32 {
        self.position.saturating_add(self.length)
    }

    /// Start and end on the project timeline, including the audio clip's fractional ticks.
    pub fn precise_range(&self) -> (f64, f64) {
        let fraction = |v| f64::from(v) / 65536.0;
        (
            f64::from(self.position) + fraction(self.subticks[0]),
            f64::from(self.end()) + fraction(self.subticks[1]),
        )
    }

    /// Set an audio clip's range on the 1/65536-tick timeline. Clips remain at least one tick long.
    pub fn set_precise_range(&mut self, start: f64, end: f64) {
        if !start.is_finite() || !end.is_finite() {
            return;
        }
        let fixed = |v: f64| {
            (v.max(0.0) * 65536.0)
                .round()
                .min(f64::from(u32::MAX) * 65536.0) as u64
        };
        let start = fixed(start).min(u64::from(u32::MAX - 1) << 16);
        let end = fixed(end).max(start + 65536).min(u64::from(u32::MAX) << 16);
        self.position = (start >> 16) as u32;
        self.length = ((end >> 16) - u64::from(self.position)) as u32;
        self.subticks = [start as u16, end as u16];
    }

    /// The clip at timebase `to` instead of `from` ([`Project::set_ppq`]): position, length and, for a pattern clip,
    /// its window (pattern ticks; an audio clip's is in milliseconds, an automation clip's in beats).
    pub fn rescale(&mut self, from: u16, to: u16) {
        if self.subticks == [0; 2] {
            self.position = rescale_tick(self.position, from, to);
            self.length = rescale_length(self.length, from, to);
        } else {
            let (a, b) = self.precise_range();
            let scale = f64::from(to.max(1)) / f64::from(from.max(1));
            self.set_precise_range(a * scale, b * scale);
        }
        if let (ClipSource::Pattern(_), Some((a, b))) = (self.source, self.window) {
            let k = f64::from(to.max(1)) / f64::from(from.max(1));
            self.window = Some(((a * k).round(), (b * k).round()));
        }
    }

    pub fn id(&self) -> u32 {
        self.playback.record_id
    }
    pub fn set_id(&mut self, id: u32) {
        self.playback.record_id = id;
    }
    pub fn group(&self) -> u16 {
        self.playback.group
    }
    pub fn set_group(&mut self, group: u16) {
        self.playback.group = group;
    }

    pub fn fade_in(&self) -> Option<(f32, f32)> {
        self.fade_in_set().then(|| self.stored_fade_in()).flatten()
    }

    pub fn fade_out(&self) -> Option<(f32, f32)> {
        self.fade_out_set()
            .then(|| self.stored_fade_out())
            .flatten()
    }

    pub fn set_fade_in(&mut self, fade: Option<(f32, f32)>) {
        let (milliseconds, tension) = fade
            .filter(|f| f.0 > 0.0)
            .unwrap_or((0.0, self.playback.fade_in.tension));
        self.playback.fade_in = ClipFade {
            milliseconds,
            tension,
            manual: milliseconds > 0.0,
        };
    }

    pub fn set_fade_out(&mut self, fade: Option<(f32, f32)>) {
        let (milliseconds, tension) = fade
            .filter(|f| f.0 > 0.0)
            .unwrap_or((0.0, self.playback.fade_out.tension));
        self.playback.fade_out = ClipFade {
            milliseconds,
            tension,
            manual: milliseconds > 0.0,
        };
    }

    pub fn fade_in_set(&self) -> bool {
        self.playback.fade_in.manual
    }
    pub fn fade_out_set(&self) -> bool {
        self.playback.fade_out.manual
    }

    pub fn stored_fade_in(&self) -> Option<(f32, f32)> {
        let fade = self.playback.fade_in;
        (fade.milliseconds.is_finite() && fade.milliseconds > 0.0)
            .then_some((fade.milliseconds, fade.tension))
    }

    pub fn stored_fade_out(&self) -> Option<(f32, f32)> {
        let fade = self.playback.fade_out;
        (fade.milliseconds.is_finite() && fade.milliseconds > 0.0)
            .then_some((fade.milliseconds, fade.tension))
    }

    pub fn fade_in_tension(&self) -> f32 {
        self.playback.fade_in.tension
    }
    pub fn fade_out_tension(&self) -> f32 {
        self.playback.fade_out.tension
    }
    pub fn set_fade_in_tension(&mut self, tension: f32) {
        self.playback.fade_in.tension = tension;
    }
    pub fn set_fade_out_tension(&mut self, tension: f32) {
        self.playback.fade_out.tension = tension;
    }
    pub fn set_fade_in_length(&mut self, ms: f32) {
        self.playback.fade_in.milliseconds = ms;
    }
    pub fn set_fade_out_length(&mut self, ms: f32) {
        self.playback.fade_out.milliseconds = ms;
    }

    pub fn gain(&self) -> f32 {
        let gain = self.playback.gain;
        if gain.is_finite() && gain > 0.0 {
            gain
        } else {
            1.0
        }
    }

    pub fn set_gain(&mut self, gain: f32) {
        self.playback.gain = gain;
    }

    /// The semitones either way an audio clip's own pitch reaches (spec: ui/audio-clip-pitch-reverse.md "What the
    /// owner sees": -48..+48).
    pub const PITCH_RANGE: i32 = 48;

    pub fn pitch_semitones(&self) -> i32 {
        i32::from(self.props.semitones)
    }

    pub fn set_pitch_semitones(&mut self, v: i32) {
        self.props.semitones = v.clamp(-Clip::PITCH_RANGE, Clip::PITCH_RANGE) as i8;
    }

    pub fn fine_cents(&self) -> i32 {
        i32::from(self.props.cents)
    }

    pub fn set_fine_cents(&mut self, v: i32) {
        self.props.cents = v.clamp(-100, 100) as i8;
    }

    /// The clip's pitch from its channel's, in cents (semitones and Fine).
    pub fn pitch_cents(&self) -> i32 {
        self.pitch_semitones() * 100 + self.fine_cents()
    }

    /// Sets the pitch in cents, within the range: whole semitones and the cents left over (with the same sign).
    pub fn set_pitch_cents(&mut self, cents: i32) {
        let c = cents.clamp(-Clip::PITCH_RANGE * 100, Clip::PITCH_RANGE * 100);
        self.set_pitch_semitones(c / 100);
        self.set_fine_cents(c % 100);
    }

    /// The clip's own pan, −1 (left) .. 1 (right).
    pub fn clip_pan(&self) -> f32 {
        f32::from(self.props.pan) / 100.0
    }

    pub fn set_clip_pan(&mut self, pan: f32) {
        self.props.pan = (pan.clamp(-1.0, 1.0) * 100.0).round() as i8;
    }

    /// The clip plays backwards (Reverse).
    pub fn reversed(&self) -> bool {
        self.props.reverse
    }

    pub fn set_reversed(&mut self, on: bool) {
        self.props.reverse = on;
    }
}

/// The gain at `x` (0..1) through an audio clip's fade with tension `tension`: for a fade-in `x` is the time since
/// the clip's start over the fade's length, for a fade-out the time to the clip's end over its length, each with its
/// own tension (spec: audio/audio-clips.md "Fades and clip gain"). A raised cosine `s` bent by the tension: with
/// `q = 1 + |t|`, `(q - q^(1 - s)) / (q - 1)` for t > 0, `(q^s - 1) / (q - 1)` for t < 0, `s` itself for |t| below
/// 1e-6. A fade-in at `t` and a fade-out at `-t` over the same span add up to 1.
pub fn fade_curve(x: f64, tension: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    let s = 0.5 - 0.5 * (std::f64::consts::PI * x).cos();
    if !tension.is_finite() || tension.abs() < 1e-6 {
        return s;
    }
    let q = 1.0 + tension.abs();
    if tension > 0.0 {
        (q - q.powf(1.0 - s)) / (q - 1.0)
    } else {
        (q.powf(s) - 1.0) / (q - 1.0)
    }
}

/// A time marker (spec: flp/events/playlist.md "Time markers").
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TimeMarker {
    pub position: u32,
    /// High byte of the stored position: the marker's action (the constants below; spec: flp/events/playlist.md
    /// "Marker kinds"). Kinds not listed there (6, 0xB) are kept as read.
    pub kind: u8,
    pub name: String,
    pub numerator: u8,
    pub denominator: u8,
    /// Event 101: a key marker's scale as the notes it leaves out, bit 11 − pitch class (C = bit 11); 0 for the
    /// other kinds (spec: flp/events/playlist.md "Key markers").
    pub scale: u16,
    /// Event 46: a key marker's root note, 0 = C … 11 = B.
    pub root: u8,
    /// Event 45: 1 on a "Default" key marker, else 0 (meaning not known; kept as read).
    pub flag: u8,
    /// Event 168: a key marker's place in [`SCALES`]; −1 Default, −2 Black notes.
    pub scale_index: i32,
    /// Who it is: given by the session (`session::control::ids`), not saved; `==` ignores it.
    pub id: Id,
}

/// The Add key marker list's scales in its order, each with the notes it leaves out at root C in event 101's bits
/// (bit 11 − pitch class; spec: flp/events/playlist.md "Key markers", read from the original's saves).
pub const SCALES: [(&str, u16); 37] = [
    ("Major (Ionian)", 0x52A),
    ("Major Bebop", 0x522),
    ("Major Bulgarian", 0x592),
    ("Major Hexatonic", 0x52B),
    ("Major Pentatonic", 0x56B),
    ("Major Persian", 0x316),
    ("Major Polymode", 0x494),
    ("Minor Harmonic", 0x4A6),
    ("Minor Hungarian", 0x4C6),
    ("Minor Melodic", 0x4AA),
    ("Minor Natural (Aeolian)", 0x4A5),
    ("Minor Neapolitan", 0x2A6),
    ("Minor Pentatonic", 0x6AD),
    ("Minor Polymode", 0x125),
    ("Minor Romanian", 0x4C9),
    ("Other Arabic", 0x326),
    ("Other Bebop Dominant", 0x528),
    ("Other Blues", 0x68D),
    ("Other Blues Nonatonic", 0x409),
    ("Other Diminished", 0x492),
    ("Other Dorian", 0x4A9),
    ("Other Eastern", 0x4A4),
    ("Other Egyptian", 0x5AD),
    ("Other Enigmatic", 0x354),
    ("Other Hirajoshi", 0x4E7),
    ("Other Iwato", 0x39D),
    ("Other Japanese Insen", 0x3AD),
    ("Other Locrian", 0x295),
    ("Other Locrian Super", 0x255),
    ("Other Lydian", 0x54A),
    ("Other Mixolydian", 0x529),
    ("Other Neapolitan", 0x2AA),
    ("Other Phrygian", 0x2A5),
    ("Other Phrygian Dominant", 0x325),
    ("Other Piongio", 0x5A9),
    ("Other Prometheus", 0x559),
    ("Other Whole Tone", 0x555),
];

/// The piano roll's scale highlighting as event 243 holds it (spec: ui/piano-scale-highlighting.md §5): `mode` is a
/// place in [`SCALES`] or one of the constants below, `root` a pitch class 0 = C … 11 = B. Both are kept as read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct ScaleHighlight {
    pub mode: i32,
    pub root: i32,
}

impl Default for ScaleHighlight {
    fn default() -> Self {
        ScaleHighlight {
            mode: Self::BLACK_NOTES,
            root: 0,
        }
    }
}

impl ScaleHighlight {
    /// Every row light.
    pub const DEFAULT: i32 = -1;
    /// Rows of C major's notes light: the piano look.
    pub const BLACK_NOTES: i32 = -2;
    /// The scale found from the pattern's notes.
    pub const AUTOMATIC: i32 = -3;

    /// A scale from [`SCALES`] (`mode` 0..=36).
    pub fn is_scale(self) -> bool {
        (0..SCALES.len() as i32).contains(&self.mode)
    }

    /// The root the keyboard labels sit on: the scale's root, else C (spec: ui/piano-scale-highlighting.md §4).
    pub fn label_root(self) -> u8 {
        if self.is_scale() {
            self.root.rem_euclid(12) as u8
        } else {
            0
        }
    }

    /// The light rows' pitch classes, bit `pc` (C = bit 0); `None` for Automatic, which depends on the notes. A mode
    /// not in the list shades as Black notes.
    pub fn light_keys(self) -> Option<u16> {
        match self.mode {
            Self::DEFAULT => Some(0xFFF),
            Self::AUTOMATIC => None,
            m if self.is_scale() => Some(scale_keys(m as usize, self.root.rem_euclid(12) as u8)),
            _ => Some(scale_keys(0, 0)),
        }
    }
}

/// The notes of `SCALES[index]` at `root`, bit `pc` (C = bit 0).
pub fn scale_keys(index: usize, root: u8) -> u16 {
    keys_of_left_out(rotate_left_out(SCALES[index.min(SCALES.len() - 1)].1, root))
}

/// A left-out mask (bit 11 − pitch class) turned up by `root` semitones.
fn rotate_left_out(m: u16, root: u8) -> u16 {
    let m = u32::from(m);
    let r = u32::from(root % 12);
    ((m >> r | m << (12 - r)) & 0xFFF) as u16
}

/// The kept notes of a left-out mask (bit 11 − pitch class), as bit `pc`.
fn keys_of_left_out(m: u16) -> u16 {
    (0..12)
        .filter(|&pc| m & (1 << (11 - pc)) == 0)
        .fold(0, |k, pc| k | 1 << pc)
}

/// The scale [`ScaleHighlight::AUTOMATIC`] shades for notes of the pitch classes in `used` (bit `pc`), as a place in
/// [`SCALES`] and a root; `None` when there are none. Haze's own rule (FL's is not known beyond one case, spec:
/// ui/piano-scale-highlighting.md §2): the major or natural minor scale holding the most of the notes, ties to the
/// one whose root is the lowest used pitch class counted up from the first note's, then major before minor.
pub fn detect_scale(used: u16, first: u8) -> Option<(usize, u8)> {
    let used = used & 0xFFF;
    if used == 0 {
        return None;
    }
    let mut best: Option<(u32, u32, usize, u8)> = None;
    for root in 0..12u8 {
        for index in [0usize, 10] {
            let hits = (scale_keys(index, root) & used).count_ones();
            // Prefer a root that is one of the notes, nearest above the first note.
            let dist = if used & 1 << root != 0 {
                u32::from((root + 12 - first % 12) % 12)
            } else {
                12
            };
            let key = (hits, 12 - dist, usize::from(index != 0), root);
            let better = match best {
                None => true,
                Some((h, d, i, _)) => {
                    (key.0, key.1, std::cmp::Reverse(key.2)) > (h, d, std::cmp::Reverse(i))
                }
            };
            if better {
                best = Some((key.0, key.1, key.2, root));
            }
        }
    }
    best.map(|(_, _, i, root)| (if i == 0 { 0 } else { 10 }, root))
}

/// Root note names as the key markers write them.
pub const NOTE_NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

impl TimeMarker {
    /// None: a plain marker.
    pub const PLAIN: u8 = 0;
    pub const MARKER_LOOP: u8 = 1;
    pub const SKIP: u8 = 2;
    pub const PAUSE: u8 = 3;
    pub const LOOP: u8 = 4;
    pub const START: u8 = 5;
    pub const SIGNATURE: u8 = 8;
    /// Start recording (punch in) and Stop recording (punch out).
    pub const PUNCH_IN: u8 = 9;
    pub const PUNCH_OUT: u8 = 10;
    pub const KEY: u8 = 12;

    pub fn new(position: u32, name: &str) -> Self {
        TimeMarker {
            id: Id::NONE,
            position,
            kind: Self::PLAIN,
            name: name.into(),
            numerator: 4,
            denominator: 4,
            scale: 0,
            root: 0,
            flag: 0,
            scale_index: 0,
        }
    }

    /// The key marker Add key marker ▸ adds (spec: ui/playlist.md §7a): `scale` is a place in [`SCALES`], −1 for
    /// Default, −2 for Black notes. The name and events are the original's: "D Major (Ionian)" with the scale's notes
    /// turned to D; Default keeps the root, leaves out every note and sets event 45; Black notes is always C's major.
    pub fn key(position: u32, root: u8, scale: i32) -> Self {
        let root = root % 12;
        let (name, root, mask, flag) = match scale {
            -1 => ("Default".to_string(), root, 0xFFF, 1),
            -2 => ("Black notes".to_string(), 0, SCALES[0].1, 0),
            i => {
                let (label, m) = SCALES[i.clamp(0, SCALES.len() as i32 - 1) as usize];
                // A note n semitones up is bit 11 − n: turning the scale up rotates the bits down.
                (
                    format!("{} {label}", NOTE_NAMES[usize::from(root)]),
                    root,
                    rotate_left_out(m, root),
                    0,
                )
            }
        };
        TimeMarker {
            kind: Self::KEY,
            scale: mask,
            root,
            flag,
            scale_index: scale,
            ..TimeMarker::new(position, &name)
        }
    }

    /// The rows a key marker shades light from its tick on, bit `pc` (C = bit 0; spec: ui/piano-scale-highlighting.md
    /// §6): a Default marker every row, else the notes its event 101 keeps. `None` for the other kinds.
    pub fn light_keys(&self) -> Option<u16> {
        (self.kind == Self::KEY).then(|| {
            if self.scale_index == -1 {
                0xFFF
            } else {
                keys_of_left_out(self.scale)
            }
        })
    }

    /// The marker at timebase `to` instead of `from` ([`Project::set_ppq`]).
    pub fn rescale(&mut self, from: u16, to: u16) {
        self.position = rescale_tick(self.position, from, to);
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PlaylistTrack {
    /// 1-based.
    pub number: u32,
    pub name: Option<String>,
    pub color: Option<Rgb>,
    /// Opacity of this track's playlist visuals, 0 (transparent) through 100 (solid).
    pub opacity: u8,
    pub enabled: bool,
    /// Grouped with the track above: a member of the group led by the nearest ungrouped track above it (event 238
    /// byte 46; spec: flp/events/playlist.md, ui/playlist.md §6a).
    pub grouped: bool,
    /// On a group track: its group is collapsed (byte 61 = 0).
    pub collapsed: bool,
    /// Byte 47: FL draws a lock on such a group (meaning not measured; kept and drawn).
    pub locked: bool,
    /// Performance settings (bytes 22..46; spec: ui/performance-mode.md §4).
    pub perf: PerfSettings,
    /// The source this track is locked to: Draw and Paint place it here whatever the picker's current source is
    /// (TOOLS ▸ Lock all tracks to their clips). Haze's design: no FLP field stores it, a `.lemon`
    /// file's own events do (app `haze_state`; spec: ui/playlist.md "Locking tracks to their clips").
    pub clip_lock: Option<ClipSource>,
    /// The track's link to a mixer track or a channel: the original's audio and instrument tracks (event 238 bytes 49 to
    /// 60; spec: flp/events/playlist.md, ui/playlist.md §6c).
    pub link: TrackLink,
    /// Who it is: given by the session (`session::control::ids`), not saved; `==` ignores it.
    pub id: Id,
}

impl PlaylistTrack {
    /// Track `number` as a new project has it: unnamed, default colour, on, not grouped, not linked.
    pub fn new(number: u32) -> Self {
        PlaylistTrack {
            id: Id::NONE,
            number,
            name: None,
            color: None,
            opacity: 100,
            enabled: true,
            grouped: false,
            collapsed: false,
            locked: false,
            perf: PerfSettings::default(),
            clip_lock: None,
            link: TrackLink::NONE,
        }
    }
}

/// What a playlist track is linked to (spec: flp/events/playlist.md "Event 238 layout", bytes 49 to 60): an **audio
/// track** names a mixer track, an **instrument track** a channel (and sometimes a mixer track too). Kinds other than
/// the two known ones are kept as read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct TrackLink {
    /// 0 unassigned, [`TrackLink::AUDIO`], [`TrackLink::INSTRUMENT`].
    pub kind: u32,
    /// The mixer track (an audio track's, 0 = master).
    pub mixer: Option<u16>,
    /// An instrument track's channel, by its index as clips name channels.
    pub channel: Option<u16>,
}

impl TrackLink {
    pub const AUDIO: u32 = 1;
    pub const INSTRUMENT: u32 = 3;
    pub const NONE: TrackLink = TrackLink {
        kind: 0,
        mixer: None,
        channel: None,
    };

    pub fn audio(mixer: u16) -> Self {
        TrackLink {
            kind: Self::AUDIO,
            mixer: Some(mixer),
            channel: None,
        }
    }

    pub fn instrument(channel: u16) -> Self {
        TrackLink {
            kind: Self::INSTRUMENT,
            mixer: None,
            channel: Some(channel),
        }
    }

    pub fn is_none(&self) -> bool {
        *self == Self::NONE
    }

    /// An audio track's mixer track.
    pub fn audio_mixer(&self) -> Option<u16> {
        self.mixer.filter(|_| self.kind == Self::AUDIO)
    }

    /// An instrument track's channel.
    pub fn instrument_channel(&self) -> Option<u16> {
        self.channel.filter(|_| self.kind == Self::INSTRUMENT)
    }
}

impl Project {
    /// Every track link's mixer track follows `m` (`None`: the track is gone, and a link to it goes with it), in every
    /// arrangement (mixer tracks deleted, moved or inserted).
    pub fn remap_link_mixers(&mut self, m: impl Fn(u16) -> Option<u16>) {
        for t in self
            .arrangements
            .iter_mut()
            .flat_map(|a| a.tracks.iter_mut())
        {
            if let Some(x) = t.link.mixer {
                t.link.mixer = m(x);
                if t.link.mixer.is_none() && t.link.kind == TrackLink::AUDIO {
                    t.link = TrackLink::NONE;
                }
            }
        }
    }

    /// The automation targets follow mixer places that moved ([`target::moved`]: `track` and `slot` give a place's new
    /// one, `None` for one that went): the automation clips', recorded pattern events', initial values' and controller
    /// links', and a controller's own place in a slot. A target whose place went goes (its clip stays), and so does a
    /// controller link whose controller went.
    pub fn follow_mixer_places(
        &mut self,
        track: &dyn Fn(u16) -> Option<u16>,
        slot: &dyn Fn(u16, u8) -> Option<(u16, u8)>,
    ) {
        let moved = |t: &mut u32| target::moved(*t, track, slot).map(|n| *t = n).is_some();
        for a in &mut self.automations {
            a.targets.retain_mut(moved);
        }
        for p in &mut self.patterns {
            p.controls.retain_mut(|c| moved(&mut c.kind));
        }
        self.init_controls.retain_mut(|c| moved(&mut c.target));
        self.controller_links.retain_mut(|l| {
            let mut t = l.target();
            if !moved(&mut t) {
                return false;
            }
            l.set_target(t);
            match l.source_slot() {
                Some((tr, k)) => slot(tr, k)
                    .map(|(tr, k)| l.set_source(target::slot_place(tr, k)))
                    .is_some(),
                None => true,
            }
        });
    }

    /// Ensures every mixer track has at least `min_slots` effect slots.
    pub fn ensure_mixer_slots(&mut self, min_slots: usize) {
        for m in &mut self.mixer {
            m.ensure_slots(min_slots);
        }
    }

    /// Every track link's channel follows `m` (`None`: the channel is gone, and an instrument track's link with it).
    pub fn remap_link_channels(&mut self, m: impl Fn(u16) -> Option<u16>) {
        for t in self
            .arrangements
            .iter_mut()
            .flat_map(|a| a.tracks.iter_mut())
        {
            if let Some(c) = t.link.channel {
                t.link.channel = m(c);
                if t.link.channel.is_none() && t.link.kind == TrackLink::INSTRUMENT {
                    t.link = TrackLink::NONE;
                }
            }
        }
    }
}

/// A playlist track's Performance settings (spec: ui/performance-mode.md §4, §5), as the track record stores them:
/// each an index into its list below.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PerfSettings {
    /// [`PerfSettings::MOTIONS`].
    pub motion: u8,
    /// [`PerfSettings::PRESSES`].
    pub press: u8,
    /// [`PerfSettings::SYNCS`].
    pub trigger_sync: u8,
    pub queue: bool,
    pub tolerant: bool,
    /// [`PerfSettings::SYNCS`].
    pub position_sync: u8,
}

impl Default for PerfSettings {
    /// A new project's tracks: Retrigger, Stay, Trigger sync 4 beats, Tolerant, Position sync Off.
    fn default() -> Self {
        PerfSettings {
            motion: 0,
            press: 0,
            trigger_sync: 5,
            queue: false,
            tolerant: true,
            position_sync: 0,
        }
    }
}

impl PerfSettings {
    pub const MOTIONS: [&str; 7] = [
        "Stay",
        "One shot",
        "March & wrap",
        "March & stay",
        "March & stop",
        "Random",
        "Exclusive random",
    ];
    pub const PRESSES: [&str; 4] = ["Retrigger", "Hold & stop", "Hold & motion", "Latch"];
    pub const SYNCS: [&str; 7] = [
        "Off", "1/4 beat", "1/2 beat", "1 beat", "2 beats", "4 beats", "Auto",
    ];
    pub const ONE_SHOT: u8 = 1;
    pub const AUTO: u8 = 6;

    /// A sync setting's length in ticks at `ppq`: `None` for Off, the clip's `len` capped at 4 beats for Auto (Trigger
    /// sync) or the clip's length (Position sync, `cap` false).
    pub fn sync_ticks(sync: u8, ppq: u32, len: u32, cap: bool) -> Option<u32> {
        match sync {
            1 => Some(ppq / 4),
            2 => Some(ppq / 2),
            3 => Some(ppq),
            4 => Some(2 * ppq),
            5 => Some(4 * ppq),
            Self::AUTO if cap => Some(len.clamp(1, 4 * ppq)),
            Self::AUTO => Some(len.max(1)),
            _ => None,
        }
    }
}

/// Stable clip order and unique IDs for settings that refer to playlist clips.
pub fn clip_order(clips: &[Clip]) -> Vec<(usize, u32)> {
    let mut order: Vec<usize> = (0..clips.len()).collect();
    order.sort_by_key(|&i| clips[i].position);
    let mut next = clips
        .iter()
        .map(Clip::id)
        .max()
        .unwrap_or(0)
        .saturating_add(1);
    let mut seen = std::collections::HashSet::new();
    order
        .into_iter()
        .map(|i| {
            let mut id = clips[i].id();
            if id == 0 || !seen.insert(id) {
                id = next;
                seen.insert(next);
                next = next.saturating_add(1);
            }
            (i, id)
        })
        .collect()
}

/// Creates an arrangement with the default playlist tracks.
pub fn default_arrangement() -> Arrangement {
    Arrangement {
        number: 0,
        name: Some("Arrangement".into()),
        tracks: (1..=500).map(PlaylistTrack::new).collect(),
        ..Default::default()
    }
}

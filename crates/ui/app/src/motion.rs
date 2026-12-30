// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! The interface's motions between frames, at the level General ▸ Display ▸ Animations sets (`crate::anim`): popup
//! menus appearing and their highlight gliding, the drag tag swinging, hover helpers fading, clips flashing.
//!
//! Painting reads and moves them (the state keeps them in a `RefCell`, as it does the cables) and notes where it drew
//! one that still moves (`Motion::live`), and in which window; every tick repaints there (`App::motion_tick`) and the
//! shell ticks at animation rate while there is any (`App::animating`). A paint of a window starts its list afresh
//! (`Motion::begin_frame`), so a motion that has ended stops asking for frames by itself.
// spec: ui/animations.md

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use model::Clip;
use ui::{Canvas, Layer, Rect, Sprite};

use crate::anim::{self, Level, Spring, Tween};
use crate::app::Win;
use crate::plugin_palette::Row;
use crate::views::drag_preview::{self, DragGhost};

/// What can be open at once and appears and goes the same way: a popup menu, its submenu, a menu bar dropdown and the
/// plugin palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Popup = 0,
    Sub = 1,
    Dropdown = 2,
    Palette = 3,
    CommandPalette = 4,
    Settings = 5,
    MenuBar = 6,
    /// Generic floating menu, combo dropdown, or popover (piano lane menu, dialog combos,
    /// rename suggestions/palette, theme colour picker).
    Floating = 7,
}

const SLOT_COUNT: usize = 8;

/// Descriptor for a live-tunable smooth / animation parameter (persisted under `[motion]` in `settings.toml`
/// and editable in real time from Settings ▸ Appearance without recompiling).
#[derive(Debug, Clone, Copy)]
pub struct TuningParam {
    pub key: &'static str,
    pub label: &'static str,
    pub unit: &'static str,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub default: f32,
    pub decimals: u8,
}

pub const TUNING_PARAMS: [TuningParam; 18] = [
    TuningParam {
        key: "motion.menu_open_ms",
        label: "Menu open",
        unit: "ms",
        min: 20.0,
        max: 500.0,
        step: 10.0,
        default: 120.0,
        decimals: 0,
    },
    TuningParam {
        key: "motion.sub_open_ms",
        label: "Submenu open",
        unit: "ms",
        min: 20.0,
        max: 500.0,
        step: 10.0,
        default: 100.0,
        decimals: 0,
    },
    TuningParam {
        key: "motion.menu_close_ms",
        label: "Menu close fade",
        unit: "ms",
        min: 10.0,
        max: 400.0,
        step: 10.0,
        default: 70.0,
        decimals: 0,
    },
    TuningParam {
        key: "motion.menu_slide_px",
        label: "Menu slide",
        unit: "px",
        min: 0.0,
        max: 32.0,
        step: 1.0,
        default: 6.0,
        decimals: 1,
    },
    TuningParam {
        key: "motion.sub_slide_px",
        label: "Submenu slide",
        unit: "px",
        min: 0.0,
        max: 32.0,
        step: 1.0,
        default: 8.0,
        decimals: 1,
    },
    TuningParam {
        key: "motion.menu_zoom",
        label: "Menu start scale",
        unit: "x",
        min: 0.80,
        max: 1.00,
        step: 0.005,
        default: 0.97,
        decimals: 3,
    },
    TuningParam {
        key: "motion.palette_open_ms",
        label: "Palette open",
        unit: "ms",
        min: 30.0,
        max: 600.0,
        step: 10.0,
        default: 180.0,
        decimals: 0,
    },
    TuningParam {
        key: "motion.cmd_palette_open_ms",
        label: "Cmd palette open",
        unit: "ms",
        min: 30.0,
        max: 600.0,
        step: 10.0,
        default: 150.0,
        decimals: 0,
    },
    TuningParam {
        key: "motion.settings_open_ms",
        label: "Settings open",
        unit: "ms",
        min: 30.0,
        max: 600.0,
        step: 10.0,
        default: 160.0,
        decimals: 0,
    },
    TuningParam {
        key: "motion.overlay_slide_px",
        label: "Overlay slide",
        unit: "px",
        min: 0.0,
        max: 40.0,
        step: 1.0,
        default: 12.0,
        decimals: 1,
    },
    TuningParam {
        key: "motion.hover_in_ms",
        label: "Hover fade in",
        unit: "ms",
        min: 10.0,
        max: 500.0,
        step: 10.0,
        default: 120.0,
        decimals: 0,
    },
    TuningParam {
        key: "motion.hover_out_ms",
        label: "Hover fade out",
        unit: "ms",
        min: 10.0,
        max: 600.0,
        step: 10.0,
        default: 200.0,
        decimals: 0,
    },
    TuningParam {
        key: "motion.btn_hover_in_ms",
        label: "Button hover in",
        unit: "ms",
        min: 10.0,
        max: 500.0,
        step: 10.0,
        default: 145.0,
        decimals: 0,
    },
    TuningParam {
        key: "motion.btn_hover_out_ms",
        label: "Button hover out",
        unit: "ms",
        min: 10.0,
        max: 800.0,
        step: 15.0,
        default: 340.0,
        decimals: 0,
    },
    TuningParam {
        key: "motion.glide_hz",
        label: "Highlight spring",
        unit: "Hz",
        min: 4.0,
        max: 40.0,
        step: 0.5,
        default: 15.5,
        decimals: 1,
    },
    TuningParam {
        key: "motion.snap_tau_ms",
        label: "Clip snap glide",
        unit: "ms",
        min: 2.0,
        max: 120.0,
        step: 2.0,
        default: 24.0,
        decimals: 0,
    },
    TuningParam {
        key: "motion.drag_tau_ms",
        label: "Drag follow tau",
        unit: "ms",
        min: 1.0,
        max: 80.0,
        step: 1.0,
        default: 15.0,
        decimals: 0,
    },
    TuningParam {
        key: "motion.smooth_ms_unit",
        label: "Smooth ms/unit",
        unit: "ms",
        min: 0.05,
        max: 1.50,
        step: 0.05,
        default: 0.25,
        decimals: 2,
    },
];

const TP_MENU_OPEN: usize = 0;
const TP_SUB_OPEN: usize = 1;
const TP_MENU_CLOSE: usize = 2;
const TP_MENU_SLIDE: usize = 3;
const TP_SUB_SLIDE: usize = 4;
const TP_MENU_ZOOM: usize = 5;
const TP_PALETTE_OPEN: usize = 6;
const TP_CMD_PALETTE_OPEN: usize = 7;
const TP_SETTINGS_OPEN: usize = 8;
const TP_OVERLAY_SLIDE: usize = 9;
const TP_HOVER_IN: usize = 10;
const TP_HOVER_OUT: usize = 11;
const TP_BTN_HOVER_IN: usize = 12;
const TP_BTN_HOVER_OUT: usize = 13;
const TP_GLIDE_HZ: usize = 14;
const TP_SNAP_TAU: usize = 15;
const TP_DRAG_TAU: usize = 16;
const TP_SMOOTH_MS_UNIT: usize = 17;

static TUNING_VALUES: OnceLock<[AtomicU32; 18]> = OnceLock::new();

fn tuning_store() -> &'static [AtomicU32; 18] {
    TUNING_VALUES.get_or_init(|| {
        std::array::from_fn(|i| {
            let p = TUNING_PARAMS[i];
            let v = if cfg!(test) {
                p.default
            } else {
                crate::settings_file::get(p.key)
                    .and_then(|s| s.parse::<f32>().ok())
                    .filter(|v| v.is_finite())
                    .map(|v| v.clamp(p.min, p.max))
                    .unwrap_or(p.default)
            };
            AtomicU32::new(v.to_bits())
        })
    })
}

/// Parses a user-typed value from the controlled smooth-tuning input box.
/// Accepts decimal `.` or `,`, optional surrounding whitespace, and optional trailing unit letters
/// (e.g. `"120"`, `"120ms"`, `"15,5 Hz"`, `"0.97x"`). Rejects non-finite or non-numeric strings.
pub fn parse_tuning_input(raw: &str) -> Option<f32> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let stripped = trimmed
        .trim_end_matches(|c: char| c.is_ascii_alphabetic() || c.is_ascii_whitespace())
        .trim();
    if stripped.is_empty() {
        return None;
    }
    let normalized = stripped.replace(',', ".");
    normalized.parse::<f32>().ok().filter(|v| v.is_finite())
}

/// Formats a tuning parameter's numeric value (without unit) for TOML storage or input boxes.
pub fn tuning_format_num(idx: usize, v: f32) -> String {
    let p = TUNING_PARAMS[idx];
    match p.decimals {
        0 => format!("{}", v.round() as i64),
        1 => format!("{v:.1}"),
        2 => format!("{v:.2}"),
        _ => format!("{v:.3}"),
    }
}

/// Formats a tuning parameter's value with its unit (e.g. `"120 ms"`, `"0.970 x"`).
pub fn tuning_format(idx: usize, v: f32) -> String {
    let p = TUNING_PARAMS[idx];
    format!("{} {}", tuning_format_num(idx, v), p.unit)
}

/// Live value of tuning parameter `idx` (lock-free atomic read).
#[inline]
pub fn tuning_get(idx: usize) -> f32 {
    f32::from_bits(tuning_store()[idx].load(Ordering::Relaxed))
}

/// Sets tuning parameter `idx` immediately (clamped to `[min, max]`) and persists it to `settings.toml`.
pub fn tuning_set(idx: usize, value: f32) -> f32 {
    let p = TUNING_PARAMS[idx];
    let clamped = if value.is_finite() {
        value.clamp(p.min, p.max)
    } else {
        p.default
    };
    let scale = 10f32.powi(i32::from(p.decimals));
    let rounded = (clamped * scale).round() / scale;
    tuning_store()[idx].store(rounded.to_bits(), Ordering::Relaxed);
    crate::settings_file::write(p.key, &tuning_format_num(idx, rounded));
    rounded
}

/// Steps tuning parameter `idx` by `delta` increments of `step`, applying and persisting immediately.
pub fn tuning_step(idx: usize, delta: i32) -> f32 {
    let p = TUNING_PARAMS[idx];
    tuning_set(idx, tuning_get(idx) + p.step * delta as f32)
}

/// Resets all live tuning parameters to their defaults and persists them to `settings.toml`.
pub fn tuning_reset_all() {
    let store = tuning_store();
    let mut pairs = Vec::with_capacity(TUNING_PARAMS.len());
    for (i, p) in TUNING_PARAMS.iter().enumerate() {
        store[i].store(p.default.to_bits(), Ordering::Relaxed);
        pairs.push((p.key.to_string(), tuning_format_num(i, p.default)));
    }
    crate::settings_file::write_all(&pairs);
}

/// Reloads all live tuning parameters from `settings.toml` (called right after importing a TOML file).
pub fn tuning_reload() {
    let store = tuning_store();
    for (i, p) in TUNING_PARAMS.iter().enumerate() {
        let v = crate::settings_file::get(p.key)
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(p.min, p.max))
            .unwrap_or(p.default);
        store[i].store(v.to_bits(), Ordering::Relaxed);
    }
}

/// Ensures all `[motion]` tuning parameters are materialized in `settings.toml` (e.g. before exporting).
pub fn tuning_ensure_saved() {
    let pairs: Vec<(String, String)> = TUNING_PARAMS
        .iter()
        .enumerate()
        .map(|(i, p)| (p.key.to_string(), tuning_format_num(i, tuning_get(i))))
        .collect();
    crate::settings_file::write_all(&pairs);
}

/// Live button hover fade-in / fade-out durations (seconds).
#[inline]
pub fn button_hover() -> (f64, f64) {
    (
        f64::from(tuning_get(TP_BTN_HOVER_IN)) * 0.001,
        f64::from(tuning_get(TP_BTN_HOVER_OUT)) * 0.001,
    )
}

/// Live smoothing time constant per unit (milliseconds, default `0.25`).
#[inline]
pub fn smooth_ms_per_unit() -> f64 {
    f64::from(tuning_get(TP_SMOOTH_MS_UNIT))
}

/// A popup menu opens in 120 ms, a submenu in 100 ms (spec: ui/animations.md §4.2).
#[allow(dead_code)]
const MENU_OPEN: Duration = Duration::from_millis(120);
#[allow(dead_code)]
const SUB_OPEN: Duration = Duration::from_millis(100);
/// How far a menu slides on opening (toward where it was opened from), a submenu sideways, and how small it starts.
#[allow(dead_code)]
const MENU_SLIDE: f32 = 6.0;
#[allow(dead_code)]
const SUB_SLIDE: f32 = 8.0;
#[allow(dead_code)]
const MENU_ZOOM: f32 = 0.97;
/// Command Palette and Settings overlays open smoothly with fade, vertical lift, and subtle zoom.
#[allow(dead_code)]
const CMD_PALETTE_OPEN: Duration = Duration::from_millis(150);
#[allow(dead_code)]
const SETTINGS_OPEN: Duration = Duration::from_millis(160);
#[allow(dead_code)]
const OVERLAY_SLIDE: f32 = 12.0;
const OVERLAY_ZOOM_POLISHED: f32 = 0.975;
const OVERLAY_ZOOM_PLAYFUL: f32 = 0.955;
/// A menu sent away (Esc, a click elsewhere) fades in 70 ms; one chosen from goes at once and leaves the chosen row
/// fading with FL's time constant (§4.2). Under 2 % it is gone.
#[allow(dead_code)]
const MENU_CLOSE: Duration = Duration::from_millis(70);
const ROW_TAU: Duration = Duration::from_millis(145);
const ROW_GONE: f64 = 0.02;
/// The plugin palette opens in 180 ms from 96 % and closes in 120 ms to 97 % (§4.3). At Playful its rows also fade in
/// one after another, 12 ms apart for the first ten, over 120 ms each.
#[allow(dead_code)]
const PALETTE_OPEN: Duration = Duration::from_millis(180);
const PALETTE_ZOOM: f32 = 0.96;
const PALETTE_CLOSE: Duration = Duration::from_millis(120);
const PALETTE_CLOSE_ZOOM: f32 = 0.97;
const ROW_STAGGER: f64 = 0.012;
const ROW_STAGGERED: usize = 10;
const ROW_FADE: f64 = 0.120;
/// When the palette's list rearranges, its rows go to their new places in this time (spec: ui/animations.md §4.3).
const LIST_MOVE: Duration = Duration::from_millis(160);
/// A control's drawn value follows its value with the time constant Smoothing gives (value x 0.25 ms, so
/// 32 ms at the default 128), at most 15 ms while something is dragged, and has arrived within 0.1 % of its travel
/// (§4.5). It sets off with one frame's move, so a jump shows on the frame it happens.
#[allow(dead_code)]
const DRAG_TAU: f64 = 0.015;
const FIRST_STEP: f64 = 0.016;
const ARRIVED: f32 = 0.001;
/// Controls' drawn values are forgotten past this many (they are few; this is only a bound).
const MAX_DRAWN: usize = 4096;
/// The highlight bar's spring: critically damped, settled in about 60 ms.
#[allow(dead_code)]
const GLIDE_HZ: f64 = 15.5;
/// Hover helpers fade in over 120 ms and out over 200 ms (§4.6).
#[allow(dead_code)]
const HOVER_IN: f64 = 0.120;
#[allow(dead_code)]
const HOVER_OUT: f64 = 0.200;
/// Drag drop-target highlights respond quickly so fast pointer movement never lags behind.
const DROP_GLOW_IN: f64 = 0.055;
const DROP_GLOW_OUT: f64 = 0.075;
/// A menu behind its open submenu shows at this opacity (General ▸ Display ▸ Transparent menus, spec: ui/animations.md
/// §4.2), going there and back in this time.
const MENU_BEHIND: f32 = 0.7;
const MENU_BEHIND_TIME: f64 = 0.120;
/// With General ▸ Display ▸ Transparent windows on, a window that isn't the active one shows at this opacity, going
/// there and back in this time (spec: ui/animations.md §4.9).
const WINDOW_SEE: f32 = 0.85;
const WINDOW_FADE: f64 = 0.150;
/// At Playful a menu's captions enter one after another: this much later per row, up to the last, each from this far
/// left, going half way in 80 ms (FL's at Entertain me, §2.2) and showing over 120 ms.
const CAPTION_STAGGER: f64 = 0.003;
const CAPTION_STAGGER_MAX: f64 = 0.090;
const CAPTION_SLIDE: f32 = 5.0;
const CAPTION_TAU: f64 = 0.115;
const CAPTION_SHOW: f64 = 0.120;
/// It is close enough to its place this long after it sets off (a quarter px).
const CAPTION_TIME: f64 = 0.350;
/// Toolbar buttons light in 145 ms and go out in 340 ms (FL's, §2.2).
pub const BUTTON_HOVER: (f64, f64) = (0.145, 0.340);
pub const SLOT_HOVER: (f64, f64) = (HOVER_IN, HOVER_OUT);
/// A filled slot's name shifts in and back in these times, FL's (§2.2).
pub const NAME_SHIFT: (f64, f64) = (0.150, 0.220);
/// Knobs' rings light and go out as time constants, as FL's do (§2.2).
const KNOB_HOVER: (f64, f64) = (0.060, 0.170);
/// A follow this close to its end is there.
const HOVER_ARRIVED: f64 = 0.01;
/// How long a hover that is on is kept unpainted (s), to fade out when the mouse leaves it, however long it rests there.
/// Past that, its control is taken to be gone.
const HOVER_REST: f64 = 3600.0;
/// A functional clip highlight lasts 420 ms with a discreet 22 % peak and smooth decay (§4.7).
pub const FLASH: Duration = Duration::from_millis(420);
const FLASH_PEAK: f32 = 0.22;
const FLASH_ATTACK: f64 = 0.12;
/// A loading sweep crosses a clip every 1.2 s (§4.8).
pub const SWEEP: Duration = Duration::from_millis(1200);
/// Drag card lift and release/cancel transitions (scaled by user animation level).
const DRAG_LIFT: Duration = Duration::from_millis(90);
const DRAG_DROP_SETTLE: Duration = Duration::from_millis(85);
const DRAG_CANCEL_SETTLE: Duration = Duration::from_millis(110);
/// Low-pass time constant (s) for cursor velocity driving subtle drag tilt.
const DRAG_VEL_TAU: f64 = 0.035;
/// Maximum horizontal cursor speed considered for tilt and tilt return spring frequency (Hz).
const DRAG_MAX_VEL: f64 = 2400.0;
const DRAG_TILT_HZ: f64 = 10.5;
/// Deleted clips and piano roll notes dissolve smoothly over 280 ms. The project no longer contains them.
const RIPPLE_TIME: f64 = 0.280;
/// Limit temporary drawing records when many clips are removed at once.
const RIPPLE_MAX: usize = 256;
/// A clip the magnet moved is drawn on its way there with this time constant: the step is felt rather than seen
/// (§4.10). Haze's own: FL's clip jumps. The one number to change if it should be more or less.
#[allow(dead_code)]
const SNAP_TAU: f64 = 0.024;
/// A clip this close to its place (px) is there.
const SNAP_ARRIVED: f32 = 0.25;
/// A clip's glide is forgotten after this long if no paint asked for it (the clip scrolled away or went).
const SNAP_REST: f64 = 0.5;

#[derive(Default)]
pub struct Motion {
    /// The window being painted: None for the main one, or a detached one.
    win: Option<Win>,
    /// Where motions that still move were drawn by the last paint of each window (logical px of that window), and
    /// when.
    live: Vec<Live>,
    menus: [Option<Opened>; SLOT_COUNT],
    glides: [Option<Glide>; SLOT_COUNT],
    /// Horizontal source X of a dropdown when switching directly across menu bar categories.
    dropdown_switch_x: Option<f32>,
    /// Keyed content/list transitions (Settings tabs, Command Palette result list, feedback banners).
    transitions: HashMap<u64, Transition>,
    /// The menu row just chosen: its menu and where it is (window px). It leaves a ghost if that closes the menu.
    chosen: Option<(Slot, Rect)>,
    /// What closed and has its picture taken from the last frame when its window next paints (`before_paint`).
    takes: Vec<Take>,
    /// Pictures of what closed, fading over the frame.
    ghosts: Vec<Ghost>,
    /// What controls last drew, by what they are. Kept while they rest, so that a jump after any time still glides.
    drawn: HashMap<u64, Drawn>,
    /// Something is being dragged with the mouse: controls follow closely.
    dragging: bool,
    /// Where a drag would drop, and where it just would have, glowing.
    glows: Vec<Glow>,
    /// The palette's list as last painted and its rows on their way.
    list: PaletteList,
    /// Critically-damped drag card follow and subtle velocity-driven tilt.
    drag: Option<DragMotion>,
    /// Natural release/cancel settle animation after pointer release or Escape.
    drag_release: Option<DragRelease>,
    hovers: Vec<Hover>,
    menu_arrows: Vec<MenuArrow>,
    flash: Option<Flash>,
    /// When loading sweeps started (they all go in step).
    sweeps: Option<Instant>,
    /// Deleted clips rippling away.
    ripples: Vec<Ripple>,
    /// Clips on their way to where the magnet put them, by what they are known by (a whole selection can be).
    clip_glides: HashMap<u64, ClipGlide>,
}

/// Unified deletion ripple payload (shared between Playlist clips and Piano Roll notes) so bounds follow scroll & zoom.
enum RippleKind {
    Clip {
        clip: Clip,
        arrangement: Option<u16>,
    },
    Note {
        note: model::Note,
        pattern: u16,
        channel: Option<u16>,
    },
}

/// A deleted clip or note dissolving smoothly away.
struct Ripple {
    kind: RippleKind,
    at: Instant,
}

/// A deleted clip's animation parameters for this frame.
pub struct RippleDraw {
    pub clip: Clip,
    pub arrangement: Option<u16>,
    pub progress: f32,
    pub alpha: f32,
}

/// A deleted piano roll note's animation parameters for this frame.
pub struct NoteRippleDraw {
    pub note: model::Note,
    pub pattern: u16,
    pub channel: Option<u16>,
    pub progress: f32,
    pub alpha: f32,
}

/// Shared normalized progress (0..1) and smooth fade alpha (1..0) for delete ripples.
fn ripple_progress(now: Instant, at: Instant) -> (f32, f32) {
    let t = (since(now, at) / RIPPLE_TIME).clamp(0.0, 1.0) as f32;
    let smooth = t * t * (3.0 - 2.0 * t);
    (t, 1.0 - smooth)
}

/// A clip on its way to where the magnet put it: how far from there its edges and its top were at `at` (px).
struct ClipGlide {
    left: f32,
    right: f32,
    down: f32,
    at: Instant,
}

/// The plugin palette's list as last painted, and how it goes to a new arrangement: what stays slides, what is new
/// fades in, what went fades out (spec: ui/animations.md §4.3).
#[derive(Default)]
struct PaletteList {
    rows: Vec<Row>,
    tops: Vec<f32>,
    scroll: f32,
    /// Last search query painted: typing or clearing search updates the list immediately without row-glide ghosts.
    query: String,
    /// Rows on their way: how far from their place they set off (px), or None for one fading in.
    moves: HashMap<u64, Option<f32>>,
    /// Rows fading out, and how far they are below the list's top (px).
    gone: Vec<(Row, f32)>,
    at: Option<(Instant, Duration)>,
}

impl PaletteList {
    /// How far the move is, 0 to 1 (eased), now: None when none is under way.
    fn progress(&self, now: Instant) -> Option<f32> {
        self.at
            .map(|(at, len)| Tween::new(at, len).eased(now) as f32)
    }

    /// How far row `key` is from its place now.
    fn off(&self, key: u64, u: f32) -> f32 {
        match self.moves.get(&key) {
            Some(Some(from)) => from * (1.0 - u),
            _ => 0.0,
        }
    }
}

/// What a row of the palette's list is known by as the list rearranges.
fn row_key(row: &Row) -> u64 {
    match row {
        Row::Head { label, major } => key(("head", label, major)),
        Row::Plugin { effect, at } => key(("plugin", effect, at)),
        Row::Note(text) => key(("note", text)),
    }
}

/// What the see-through of the menu in `slot` is known by among the hover fades.
fn behind_key(slot: Slot) -> u64 {
    key(("menu behind", slot as u32))
}

/// A drop target's glow, in window `win`: its opacity, 0 to 1, and which way it goes.
struct Glow {
    win: Win,
    r: Rect,
    val: f64,
    on: bool,
    last: Instant,
}

/// A control's picture: the value it shows, the value it goes to, and when it was last stepped.
struct Drawn {
    shown: f32,
    to: f32,
    last: Instant,
}

/// An open menu: what it is, when it opened, where it was last painted (window px) and in which window.
struct Opened {
    key: u64,
    at: Instant,
    rect: Rect,
    win: Option<Win>,
}

/// How a picture of something closed goes away.
#[derive(Debug, Clone, Copy)]
enum Fade {
    /// A chosen menu row: an exponential fade.
    Row,
    /// A menu or the palette: faded out over this long, shrinking to this much of its size.
    Close(Duration, f32),
}

/// A picture to take from window `win`'s last frame.
struct Take {
    r: Rect,
    win: Option<Win>,
    fade: Fade,
    noted: Instant,
}

/// A picture of something closed, over the frame of window `win`, since `at`.
struct Ghost {
    sprite: Sprite,
    r: Rect,
    win: Option<Win>,
    fade: Fade,
    at: Instant,
}

impl Ghost {
    /// How it shows at `now`: its opacity and size. None: it is gone.
    fn show(&self, now: Instant) -> Option<(f32, f32)> {
        if anim::instant() {
            return None;
        }
        let t = since(now, self.at);
        let level = anim::level();
        match self.fade {
            Fade::Row => {
                let a = (-t / ROW_TAU.as_secs_f64()).exp();
                (a > ROW_GONE).then_some((a as f32, 1.0))
            }
            Fade::Close(dur, zoom) => {
                let u = t / level.dur(dur).as_secs_f64();
                let e = anim::ease_out(u) as f32;
                (u < 1.0).then_some((1.0 - e, 1.0 + (zoom - 1.0) * e))
            }
        }
    }
}

/// A highlight bar: x, y, width, height, each on its spring; the row it goes to and when it was last stepped.
struct Glide {
    key: u64,
    rect: [Spring; 4],
    to: Rect,
    last: Instant,
}

/// Smooth, critically-damped visual state for the dragged preview card.
/// Logical drop and snapping coordinates remain locked strictly to the cursor (`App::mouse`).
#[derive(Debug, Clone)]
struct DragMotion {
    target: (f32, f32),
    last_target: (f32, f32),
    spring_x: Spring,
    spring_y: Spring,
    vx: f64,
    angle: Spring,
    has_waveform: bool,
    last: Instant,
    lift_at: Option<Instant>,
    prev_bounds: Option<Rect>,
}

/// Visual pose returned to `drag_preview::paint_cursor`.
#[derive(Debug, Clone, Copy)]
pub struct DragPose {
    pub x: f32,
    pub y: f32,
    pub angle: f32,
    pub zoom: f32,
    pub alpha: f32,
}

/// Natural release/cancel settle transition for a dropped or cancelled drag card.
struct DragRelease {
    ghost: DragGhost,
    vis: (f32, f32),
    angle: Spring,
    drift: (f32, f32),
    dur: Duration,
    zoom_end: f32,
    win: Option<Win>,
    at: Instant,
    last: Instant,
}

fn drag_follow_hz(level: Level) -> f64 {
    match level {
        Level::Off => 0.0,
        Level::Subtle => 16.0,
        Level::Polished => 12.0,
        Level::Playful => 9.8,
    }
}

fn drag_max_tilt(level: Level) -> f64 {
    match level {
        Level::Off => 0.0,
        Level::Subtle => 3.0_f64.to_radians(),
        Level::Polished => 5.5_f64.to_radians(),
        Level::Playful => 8.0_f64.to_radians(),
    }
}

fn drag_tilt_gain(level: Level) -> f64 {
    match level {
        Level::Off => 0.0,
        Level::Subtle => 0.000_045,
        Level::Polished => 0.000_070,
        Level::Playful => 0.000_095,
    }
}

impl DragMotion {
    fn new(x: f32, y: f32, has_waveform: bool, now: Instant) -> Self {
        Self {
            target: (x, y),
            last_target: (x, y),
            spring_x: Spring::at(f64::from(x)),
            spring_y: Spring::at(f64::from(y)),
            vx: 0.0,
            angle: Spring::at(0.0),
            has_waveform,
            last: now,
            lift_at: (!anim::instant()).then_some(now),
            prev_bounds: None,
        }
    }

    fn step_to(&mut self, now: Instant, level: Level) -> bool {
        if anim::instant() || level == Level::Off {
            self.spring_x = Spring::at(f64::from(self.target.0));
            self.spring_y = Spring::at(f64::from(self.target.1));
            self.last_target = self.target;
            self.vx = 0.0;
            self.angle = Spring::at(0.0);
            self.lift_at = None;
            self.last = now;
            return false;
        }
        let dt = since(now, self.last);
        let dt_step = dt.min(0.05);
        self.last = now;

        // Impulse-preserving velocity filter: decays smoothly over elapsed time and injects
        // displacement dx / tau directly so tick-vs-event phase alignment never attenuates velocity.
        if dt_step > 0.0 {
            self.vx *= (-dt_step / DRAG_VEL_TAU).exp();
        }
        let dx = f64::from(self.target.0 - self.last_target.0);
        if dx != 0.0 {
            self.last_target = self.target;
            self.vx = (self.vx + dx / DRAG_VEL_TAU).clamp(-DRAG_MAX_VEL, DRAG_MAX_VEL);
        }
        if dx == 0.0 && self.vx.abs() < 2.0 {
            self.vx = 0.0;
        }

        let max_tilt = drag_max_tilt(level);
        self.angle.target = (self.vx * drag_tilt_gain(level)).clamp(-max_tilt, max_tilt);
        let hz = drag_follow_hz(level);
        self.spring_x.target = f64::from(self.target.0);
        self.spring_y.target = f64::from(self.target.1);

        let (x_still, y_still, angle_still) = if dt_step > 0.0 {
            // Critically damped (zeta = 1.0): fluid follow and neutral return with zero overshoot.
            (
                self.spring_x.step(dt_step, hz, 1.0, 0.15),
                self.spring_y.step(dt_step, hz, 1.0, 0.15),
                self.angle.step(dt_step, DRAG_TILT_HZ, 1.0, 0.0005),
            )
        } else {
            (
                self.spring_x.x == self.spring_x.target && self.spring_x.v == 0.0,
                self.spring_y.x == self.spring_y.target && self.spring_y.v == 0.0,
                self.angle.x == self.angle.target && self.angle.v == 0.0,
            )
        };

        if self
            .lift_at
            .is_some_and(|at| since(now, at) >= level.dur(DRAG_LIFT).as_secs_f64())
        {
            self.lift_at = None;
        }
        !(x_still && y_still && angle_still) || self.vx != 0.0 || self.lift_at.is_some()
    }

    fn is_moving(&self, now: Instant, level: Level) -> bool {
        if anim::instant() || level == Level::Off {
            return false;
        }
        let lifting = self
            .lift_at
            .is_some_and(|at| since(now, at) < level.dur(DRAG_LIFT).as_secs_f64());
        lifting
            || self.vx != 0.0
            || self.spring_x.x != self.spring_x.target
            || self.spring_y.x != self.spring_y.target
            || self.angle.x != 0.0
            || self.angle.v != 0.0
    }

    fn pose(&self, now: Instant, level: Level) -> DragPose {
        let (lift_zoom, lift_y, lift_alpha) = match self.lift_at {
            Some(at) if !anim::instant() => {
                let dur = level.dur(DRAG_LIFT).as_secs_f64();
                if dur <= 0.0 {
                    (1.0, 0.0, 1.0)
                } else {
                    let u = (since(now, at) / dur).clamp(0.0, 1.0);
                    let e = anim::ease_out(u) as f32;
                    (0.92 + 0.08 * e, 5.0 * (1.0 - e), 0.40 + 0.60 * e)
                }
            }
            _ => (1.0, 0.0, 1.0),
        };
        DragPose {
            x: self.spring_x.x as f32,
            y: self.spring_y.x as f32 + lift_y,
            angle: self.angle.x as f32,
            zoom: lift_zoom,
            alpha: lift_alpha,
        }
    }
}

/// Something drawn in `r` of window `win` (None: the main one) at `at` still moves.
#[derive(Debug, Clone, Copy)]
pub struct Live {
    pub win: Option<Win>,
    pub r: Rect,
    at: Instant,
}

/// A hover helper's opacity, 0 to 1, and which way it goes.
struct Hover {
    /// What it is, and the window it is in: controls in two windows can be at the same place in each.
    win: Option<Win>,
    key: u64,
    val: f64,
    on: bool,
    last: Instant,
}

/// Remembers an open menu until the pointer leaves after closing it.
struct MenuArrow {
    win: Option<Win>,
    key: u64,
    open: bool,
    suppress_hover: bool,
}

/// Clips lit together: those playing `what`, since `at`.
struct Flash {
    what: u64,
    at: Instant,
}

/// Tokenized fade + settle transition for Settings categories, search result lists, and status banners.
struct Transition {
    token: u64,
    at: Instant,
    dir: f32,
}

/// Active transition frame returned by [`Motion::transition_begin`].
pub struct PaneDraw {
    layer: Option<Layer>,
    area: Rect,
    alpha: f32,
    dy: f32,
}

/// How a menu shows this frame (`Motion::menu_begin`, then `menu_end` once it is painted).
pub struct MenuDraw {
    layer: Option<Layer>,
    alpha: f32,
    zoom: f32,
    dx: f32,
    dy: f32,
    pivot: (f32, f32),
}

/// A key for what `v` is (a menu's entries and where it opened, a clip's source).
pub fn key(v: impl Hash) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

/// Whether menus' highlight bars glide (from Polished up), or jump.
pub fn glides() -> bool {
    !anim::instant() && anim::level() >= Level::Polished
}

fn since(now: Instant, then: Instant) -> f64 {
    now.saturating_duration_since(then).as_secs_f64()
}

impl Motion {
    /// Window `win` (None: the main one) paints: what moves there is noted again as it is drawn. Hover fades no paint
    /// has asked about for a second are forgotten (their clip scrolled away).
    pub fn begin_frame(&mut self, win: Option<Win>) {
        self.win = win;
        self.live.retain(|l| l.win != win);
        let now = anim::now();
        // One still on is kept while it rests unpainted, to fade out when the mouse leaves it.
        self.hovers
            .retain(|h| since(now, h.last) < if h.on { HOVER_REST } else { 1.0 });
        if self
            .flash
            .as_ref()
            .is_some_and(|f| since(now, f.at) > FLASH.as_secs_f64())
        {
            self.flash = None;
        }
        // Of a window that was closed meanwhile.
        self.takes.retain(|t| since(now, t.noted) < 1.0);
        self.ghosts.retain(|g| since(now, g.at) < 1.0);
        self.ripples.retain(|r| since(now, r.at) < RIPPLE_TIME);
        self.clip_glides.retain(|_, g| since(now, g.at) < SNAP_REST);
    }

    /// Something drawn in `r` (of the window being painted) still moves: the next frame paints it again.
    pub fn live(&mut self, r: Rect) {
        if r.w > 0.0 && r.h > 0.0 {
            self.live.push(Live {
                win: self.win,
                r,
                at: anim::now(),
            });
        }
    }

    /// Where to paint again on this tick. A window that has not painted what it noted for a second (closed, hidden)
    /// is no longer asked to.
    pub fn damage(&mut self) -> &[Live] {
        let now = anim::now();
        self.live.retain(|l| since(now, l.at) < 1.0);
        self.ripples.retain(|r| since(now, r.at) < RIPPLE_TIME);
        &self.live
    }

    /// Whether something fading or falling is drawn over window `win`'s frame. It is no part of what the frame's pixels
    /// show, so they can't simply be moved.
    pub fn over_frame(&self, win: Option<Win>) -> bool {
        self.takes.iter().any(|t| t.win == win)
            || self.ghosts.iter().any(|g| g.win == win)
            || self.drag_release.as_ref().is_some_and(|r| r.win == win)
            || (win.is_none() && !self.glows.is_empty())
            || !self.ripples.is_empty()
            || !self.clip_glides.is_empty()
    }

    /// Whether anything still moves: the shell keeps ticking at animation rate.
    pub fn moving(&self) -> bool {
        let now = anim::now();
        let level = anim::level();
        !self.live.is_empty()
            || !self.ripples.is_empty()
            || !self.takes.is_empty()
            || !self.ghosts.is_empty()
            || self.drag.as_ref().is_some_and(|d| d.is_moving(now, level))
            || self.drag_release.is_some()
    }

    // ------------------------------------------------------------------------------------------------ menus

    /// Row `r` (window px) of the menu in `slot` was chosen. If that closes the menu, the row stays a moment as a
    /// fading picture (FL's ghost, spec: ui/animations.md §4.2).
    pub fn chose(&mut self, slot: Slot, r: Rect) {
        self.chosen = Some((slot, r));
    }

    /// Which of the `Slot`s are closed now. What was open and painted closes: it opens afresh next time, and unless it
    /// was closed by choosing from it, its picture fades away. Choosing closes a menu and any others open at once, and
    /// only the chosen row fades. At Off everything just goes.
    pub fn menus_closed(&mut self, closed: [bool; SLOT_COUNT]) {
        let now = anim::now();
        let chosen = self.chosen.take();
        let was_open = |s: &Self, c: Slot| s.menus[c as usize].as_ref().map(|o| o.win);
        let picked = chosen
            .filter(|c| closed[c.0 as usize])
            .and_then(|c| was_open(self, c.0).map(|win| (c.1, win)));
        let quiet = picked.is_some() || anim::instant();
        for (i, shut) in closed.into_iter().enumerate() {
            if !shut {
                continue;
            }
            if i == Slot::Dropdown as usize {
                self.dropdown_switch_x = None;
            }
            self.glides[i] = None;
            let Some(o) = self.menus[i].take() else {
                continue;
            };
            if !quiet {
                let shrink = if anim::level() >= Level::Polished {
                    PALETTE_CLOSE_ZOOM
                } else {
                    1.0
                };
                let fade = if matches!(i, x if x == Slot::Palette as usize || x == Slot::CommandPalette as usize || x == Slot::Settings as usize)
                {
                    Fade::Close(PALETTE_CLOSE, shrink)
                } else {
                    Fade::Close(
                        Duration::from_secs_f32(tuning_get(TP_MENU_CLOSE) * 0.001),
                        1.0,
                    )
                };
                self.takes.push(Take {
                    r: o.rect,
                    win: o.win,
                    fade,
                    noted: now,
                });
            }
        }
        if let Some((r, win)) = picked
            && !anim::instant()
        {
            self.takes.push(Take {
                r,
                win,
                fade: Fade::Row,
                noted: now,
            });
        }
    }

    /// Normalized opening progress `(0.0..=1.0)` for `slot` (`1.0` when settled or `Off`).
    pub fn open_progress(&self, slot: Slot) -> f32 {
        if anim::instant() || anim::level() == Level::Off {
            return 1.0;
        }
        let Some(o) = &self.menus[slot as usize] else {
            return 0.0;
        };
        let full = match slot {
            Slot::Sub => Duration::from_secs_f32(tuning_get(TP_SUB_OPEN) * 0.001),
            Slot::Palette => Duration::from_secs_f32(tuning_get(TP_PALETTE_OPEN) * 0.001),
            Slot::CommandPalette => {
                Duration::from_secs_f32(tuning_get(TP_CMD_PALETTE_OPEN) * 0.001)
            }
            Slot::Settings => Duration::from_secs_f32(tuning_get(TP_SETTINGS_OPEN) * 0.001),
            Slot::Popup | Slot::Dropdown | Slot::MenuBar | Slot::Floating => {
                Duration::from_secs_f32(tuning_get(TP_MENU_OPEN) * 0.001)
            }
        };
        let tw = Tween::new(o.at, anim::level().dur(full));
        if tw.done(anim::now()) {
            1.0
        } else {
            tw.eased(anim::now()) as f32
        }
    }

    /// What a control that is `key` and whose value is `v` (0 to 1) draws this frame (spec: ui/animations.md §4.5): `v`
    /// when it first shows or rests; after a jump it follows `v` by the Smoothing slider, closer while something is
    /// being dragged. `area` (window px) is painted again until it has arrived. At Off or Smoothing 0, always `v`.
    pub fn value(&mut self, key: u64, v: f32, area: Rect) -> f32 {
        // Smoothing time constant per unit (default 0.25 ms, live-tunable in Settings ▸ Appearance).
        let mut tau = f64::from(crate::smooth::smoothing()) * (smooth_ms_per_unit() * 0.001);
        if self.dragging {
            tau = tau.min(f64::from(tuning_get(TP_DRAG_TAU)) * 0.001);
        }
        if anim::instant() || tau <= 0.0 {
            self.drawn.clear();
            return v;
        }
        if self.drawn.len() >= MAX_DRAWN {
            self.drawn.clear();
        }
        let now = anim::now();
        let d = self.drawn.entry(key).or_insert(Drawn {
            shown: v,
            to: v,
            last: now,
        });
        if d.shown == v {
            *d = Drawn {
                shown: v,
                to: v,
                last: now,
            };
            return v;
        }
        let dt = if d.shown == d.to {
            FIRST_STEP
        } else {
            since(now, d.last)
        };
        (d.to, d.last) = (v, now);
        let x = anim::follow(f64::from(d.shown), f64::from(v), dt, tau) as f32;
        d.shown = if (x - v).abs() < ARRIVED { v } else { x };
        let shown = d.shown;
        if shown != v {
            self.live(area);
        }
        shown
    }

    /// Window `win` is about to paint and its canvas still shows the last frame: the pictures noted for it are taken
    /// now. Their fades count from here, so a chosen item that takes long to run doesn't use them up. `dragging`: the
    /// mouse is dragging something.
    pub fn before_paint(&mut self, c: &mut Canvas, win: Option<Win>, dragging: bool) {
        self.dragging = dragging;
        if self.takes.iter().all(|t| t.win != win) {
            return;
        }
        let now = anim::now();
        let (here, rest): (Vec<Take>, Vec<Take>) = std::mem::take(&mut self.takes)
            .into_iter()
            .partition(|t| t.win == win);
        self.takes = rest;
        for t in here {
            let l = c.begin_layer(t.r, false);
            if let Some(sprite) = c.take_layer(l) {
                self.ghosts.push(Ghost {
                    sprite,
                    r: t.r,
                    win,
                    fade: t.fade,
                    at: now,
                });
            }
        }
    }

    /// Draws what is fading over the frame of the window being painted, last of all.
    pub fn paint_ghosts(&mut self, c: &mut Canvas) {
        let now = anim::now();
        let win = self.win;
        let live = &mut self.live;
        self.ghosts.retain(|g| {
            if g.win != win {
                return true;
            }
            let Some((alpha, zoom)) = g.show(now) else {
                return false;
            };
            c.sprite(&g.sprite, g.r.cx(), g.r.cy(), 0.0, zoom, 0.0, 0.0, alpha);
            live.push(Live {
                win,
                r: g.r.outset(1.0),
                at: now,
            });
            true
        });
    }

    /// How far row `i` of those showing in the plugin palette has faded in, 0 to 1: at Playful they come one after
    /// another as the palette opens (spec: ui/animations.md §4.3).
    pub fn palette_row(&self, i: usize) -> f32 {
        if anim::instant() || anim::level() != Level::Playful {
            return 1.0;
        }
        let Some(o) = &self.menus[Slot::Palette as usize] else {
            return 1.0;
        };
        let t = since(anim::now(), o.at) - i.min(ROW_STAGGERED) as f64 * ROW_STAGGER;
        anim::ease_out(t / ROW_FADE) as f32
    }

    /// The palette's list is about to be painted as `rows` at `tops`, scrolled by `scroll`, `view` px of it showing.
    /// A new arrangement (kind/view toggle with no search query) glides smoothly; typing or clearing `query` snaps
    /// immediately so search filtering stays crisp without per-keystroke motion or ghost layers.
    pub fn palette_list(
        &mut self,
        rows: &[Row],
        tops: &[f32],
        scroll: f32,
        view: f32,
        query: &str,
    ) {
        let now = anim::now();
        let opening = self.menus[Slot::Palette as usize]
            .as_ref()
            .is_none_or(|o| since(now, o.at) < anim::level().dur(PALETTE_OPEN).as_secs_f64());
        let list = &mut self.list;
        let searching = !query.is_empty() || list.query != query;
        if list.query != query {
            list.query.clear();
            list.query.push_str(query);
        }
        if list.at.is_some_and(|(at, len)| now >= at + len) {
            list.at = None;
            list.moves.clear();
            list.gone.clear();
        }
        if list.rows == rows {
            list.scroll = scroll;
            return;
        }
        if anim::instant() || opening || searching {
            list.at = None;
            list.moves.clear();
            list.gone.clear();
        } else {
            let u = list.progress(now).unwrap_or(0.0);
            let was: HashMap<u64, f32> = list
                .rows
                .iter()
                .zip(&list.tops)
                .map(|(r, top)| {
                    let k = row_key(r);
                    (k, top - list.scroll + list.off(k, u))
                })
                .collect();
            let mut moves = HashMap::new();
            for (r, top) in rows.iter().zip(tops) {
                let k = row_key(r);
                match was.get(&k) {
                    Some(y) if (y - (top - scroll)).abs() >= 0.5 => {
                        moves.insert(k, Some(y - (top - scroll)));
                    }
                    Some(_) => {}
                    None => {
                        moves.insert(k, None);
                    }
                }
            }
            let stays: std::collections::HashSet<u64> = rows.iter().map(row_key).collect();
            list.gone = list
                .rows
                .iter()
                .filter(|r| !stays.contains(&row_key(r)))
                .filter_map(|r| {
                    let y = was.get(&row_key(r)).copied()?;
                    (y + r.height() > 0.0 && y < view).then(|| (r.clone(), y))
                })
                .collect();
            list.moves = moves;
            list.at = Some((now, anim::level().dur(LIST_MOVE)));
        }
        list.rows = rows.to_vec();
        list.tops = tops.to_vec();
        list.scroll = scroll;
    }

    /// How far above or below its place `row` of the palette's list is drawn now, and its opacity.
    pub fn list_row(&self, row: &Row) -> (f32, f32) {
        let Some(u) = self.list.progress(anim::now()) else {
            return (0.0, 1.0);
        };
        match self.list.moves.get(&row_key(row)) {
            Some(Some(from)) => (from * (1.0 - u), 1.0),
            Some(None) => (0.0, u),
            None => (0.0, 1.0),
        }
    }

    /// The rows fading out of the palette's list: each, how far below the list's top it is, and its opacity.
    pub fn list_gone(&self) -> Vec<(Row, f32, f32)> {
        let Some(u) = self.list.progress(anim::now()) else {
            return Vec::new();
        };
        self.list
            .gone
            .iter()
            .map(|(r, y)| (r.clone(), *y, 1.0 - u))
            .collect()
    }

    /// How opaque window `win` shows this frame, going see-through while it is `inactive` and back when it isn't
    /// (spec: ui/animations.md §4.9). `area`, in surface `on` (None: the main window), is painted again while it moves.
    pub fn window_opacity(&mut self, win: Win, on: Option<Win>, inactive: bool, area: Rect) -> f32 {
        let surface = std::mem::replace(&mut self.win, on);
        let fade = self.hover_timed(
            key(("window", win)),
            inactive,
            area,
            (WINDOW_FADE, WINDOW_FADE),
        );
        self.win = surface;
        1.0 - fade * (1.0 - WINDOW_SEE)
    }

    /// Whether the palette's list is on its way to a new arrangement.
    pub fn list_moving(&self) -> bool {
        self.list.at.is_some()
    }

    /// Menu `slot`, which is `key` (its entries and where it opened), is about to be painted in `r` (the canvas's
    /// logical px, `k` times the window's), opened from `anchor`. While it appears, it is painted into a layer that
    /// `menu_end` draws faded, slid and scaled (spec: ui/animations.md §4.2): Subtle fades it in, Polished slides it
    /// from the anchor too, Playful also grows it from 97 %. A submenu slides out sideways from its row. The plugin
    /// palette (§4.3) fades in, and from Polished up grows from 96 %. At Off it is there at once.
    pub fn menu_begin(
        &mut self,
        c: &mut Canvas,
        slot: Slot,
        key: u64,
        r: Rect,
        anchor: (f32, f32),
        k: f32,
    ) -> MenuDraw {
        let now = anim::now();
        let i = slot as usize;
        let rect = {
            let o = r.outset(1.0);
            Rect::new(o.x * k, o.y * k, o.w * k, o.h * k)
        };
        let win = self.win;
        let at = match &mut self.menus[i] {
            Some(o) if o.key == key => {
                o.rect = rect;
                o.win = win;
                o.at
            }
            m => {
                if slot == Slot::Dropdown {
                    self.dropdown_switch_x = m.as_ref().map(|prev| prev.rect.x / k.max(0.1));
                }
                *m = Some(Opened {
                    key,
                    at: now,
                    rect,
                    win,
                });
                // A new menu starts opaque, whatever the last one in its place had open.
                let behind = behind_key(slot);
                self.hovers.retain(|h| h.key != behind);
                now
            }
        };
        let level = anim::level();
        let full = match slot {
            Slot::Sub => Duration::from_secs_f32(tuning_get(TP_SUB_OPEN) * 0.001),
            Slot::Palette => Duration::from_secs_f32(tuning_get(TP_PALETTE_OPEN) * 0.001),
            Slot::CommandPalette => {
                Duration::from_secs_f32(tuning_get(TP_CMD_PALETTE_OPEN) * 0.001)
            }
            Slot::Settings => Duration::from_secs_f32(tuning_get(TP_SETTINGS_OPEN) * 0.001),
            Slot::Popup | Slot::Dropdown | Slot::MenuBar | Slot::Floating => {
                Duration::from_secs_f32(tuning_get(TP_MENU_OPEN) * 0.001)
            }
        };
        let tw = Tween::new(at, level.dur(full));
        let pivot = (
            anchor.0.clamp(r.x, r.right()),
            anchor.1.clamp(r.y, r.bottom()),
        );
        let mut d = MenuDraw {
            layer: None,
            alpha: 1.0,
            zoom: 1.0,
            dx: 0.0,
            dy: 0.0,
            pivot,
        };
        if anim::instant() || tw.done(now) {
            if slot == Slot::Dropdown {
                self.dropdown_switch_x = None;
            }
            return d;
        }
        let u = tw.eased(now) as f32;
        d.alpha = u;
        let sub_slide = tuning_get(TP_SUB_SLIDE);
        let menu_slide = tuning_get(TP_MENU_SLIDE);
        let menu_zoom = tuning_get(TP_MENU_ZOOM);
        let overlay_slide = tuning_get(TP_OVERLAY_SLIDE);
        let mut pad = sub_slide.max(menu_slide) + 2.0;
        match slot {
            // Out of its row: from the left when it opens to the right of it.
            Slot::Sub if level >= Level::Polished => {
                let side = if r.cx() >= anchor.0 { 1.0 } else { -1.0 };
                d.dx = -sub_slide * (1.0 - u) * side;
            }
            Slot::Palette if level >= Level::Polished => {
                d.zoom = PALETTE_ZOOM + (1.0 - PALETTE_ZOOM) * u
            }
            Slot::CommandPalette | Slot::Settings => {
                pad = overlay_slide + 10.0;
                d.dy = match level {
                    Level::Off => 0.0,
                    Level::Subtle => -4.0 * (1.0 - u),
                    Level::Polished => -overlay_slide * 0.85 * (1.0 - u),
                    Level::Playful => -overlay_slide * (1.0 - u),
                };
                if level == Level::Polished {
                    d.zoom = OVERLAY_ZOOM_POLISHED + (1.0 - OVERLAY_ZOOM_POLISHED) * u;
                } else if level == Level::Playful {
                    d.zoom = OVERLAY_ZOOM_PLAYFUL + (1.0 - OVERLAY_ZOOM_PLAYFUL) * u;
                }
            }
            Slot::Dropdown if self.dropdown_switch_x.is_some() => {
                let prev_x = self.dropdown_switch_x.unwrap_or(r.x);
                d.alpha = 0.25 + 0.75 * u;
                if level >= Level::Polished {
                    let shift = (prev_x - r.x).clamp(-24.0, 24.0);
                    d.dx = shift * (1.0 - u);
                    pad = 26.0;
                }
            }
            Slot::Popup | Slot::Dropdown | Slot::Floating => {
                // Away from where it was opened: a menu below its anchor starts higher up.
                if level >= Level::Polished {
                    let side = if r.cy() >= anchor.1 { 1.0 } else { -1.0 };
                    d.dy = -menu_slide * (1.0 - u) * side;
                }
                if level == Level::Playful {
                    d.zoom = menu_zoom + (1.0 - menu_zoom) * u;
                }
            }
            _ => {}
        }
        let reach = r.outset(pad);
        self.live(Rect::new(
            reach.x * k,
            reach.y * k,
            reach.w * k,
            reach.h * k,
        ));
        d.layer = Some(c.begin_layer(
            r.outset(if matches!(slot, Slot::CommandPalette | Slot::Settings) {
                8.0
            } else {
                1.0
            }),
            true,
        ));
        d
    }

    /// While menu `slot` has a submenu open (`open`) it goes see-through behind it, and back when that closes, with
    /// General ▸ Display ▸ Transparent menus on, from Subtle up (spec: ui/animations.md §4.2). Call it right after
    /// `menu_begin`, before the menu paints.
    pub fn menu_behind(
        &mut self,
        c: &mut Canvas,
        d: &mut MenuDraw,
        slot: Slot,
        open: bool,
        r: Rect,
        k: f32,
    ) {
        if anim::instant() || !crate::prefs::check(&crate::prefs::TRANSPARENT_MENUS) {
            return;
        }
        let reach = r.outset(1.0);
        let area = Rect::new(reach.x * k, reach.y * k, reach.w * k, reach.h * k);
        let fade = self.hover_timed(
            behind_key(slot),
            open,
            area,
            (MENU_BEHIND_TIME, MENU_BEHIND_TIME),
        );
        if fade > 0.0 {
            d.alpha *= 1.0 - fade * (1.0 - MENU_BEHIND);
            if d.layer.is_none() {
                d.layer = Some(c.begin_layer(reach, true));
            }
        }
    }

    /// Where caption `row` of menu `slot` is this frame, entering at Playful (spec: ui/animations.md §4.2): how far
    /// left of its place, and its opacity. Rows from the first on come after one another, up to a limit.
    pub fn caption(&self, slot: Slot, row: usize) -> (f32, f32) {
        if anim::instant() || anim::level() != Level::Playful {
            return (0.0, 1.0);
        }
        let Some(o) = &self.menus[slot as usize] else {
            return (0.0, 1.0);
        };
        let t = since(anim::now(), o.at) - (row as f64 * CAPTION_STAGGER).min(CAPTION_STAGGER_MAX);
        if t >= CAPTION_TIME {
            return (0.0, 1.0);
        }
        let t = t.max(0.0);
        (
            CAPTION_SLIDE * (-t / CAPTION_TAU).exp() as f32,
            (t / CAPTION_SHOW).min(1.0) as f32,
        )
    }

    /// Paints menu `slot`, in canvas px `r` with `k` window px each, again while its captions enter.
    pub fn captions_live(&mut self, slot: Slot, r: Rect, k: f32) {
        if anim::instant() || anim::level() != Level::Playful {
            return;
        }
        let Some(o) = &self.menus[slot as usize] else {
            return;
        };
        if since(anim::now(), o.at) < CAPTION_TIME + CAPTION_STAGGER_MAX {
            self.live(Rect::new(r.x * k, r.y * k, r.w * k, r.h * k));
        }
    }

    /// Draws the menu painted since `menu_begin` as it shows this frame.
    pub fn menu_end(c: &mut Canvas, d: MenuDraw) {
        if let Some(l) = d.layer
            && let Some(s) = c.take_layer(l)
        {
            c.sprite(&s, d.pivot.0, d.pivot.1, 0.0, d.zoom, d.dx, d.dy, d.alpha);
        }
    }

    /// Starts a smooth fade + directional settle transition for `key` whenever `token` changes
    /// (e.g. switching Settings categories, updating Command Palette results, or showing a status banner).
    #[allow(clippy::too_many_arguments)]
    pub fn transition_begin(
        &mut self,
        c: &mut Canvas,
        key: u64,
        token: u64,
        dir: f32,
        area: Rect,
        dur: Duration,
        slide_px: f32,
    ) -> PaneDraw {
        let now = anim::now();
        let level = anim::level();
        let t = self.transitions.entry(key).or_insert_with(|| Transition {
            token,
            at: now.checked_sub(dur).unwrap_or(now),
            dir: 0.0,
        });
        if t.token != token {
            t.token = token;
            t.at = now;
            t.dir = dir;
        }
        let tw = Tween::new(t.at, level.dur(dur));
        if anim::instant() || level == Level::Off || tw.done(now) {
            return PaneDraw {
                layer: None,
                area,
                alpha: 1.0,
                dy: 0.0,
            };
        }
        let u = tw.eased(now) as f32;
        let alpha = match level {
            Level::Off => 1.0,
            Level::Subtle => 0.35 + 0.65 * u,
            Level::Polished => 0.25 + 0.75 * u,
            Level::Playful => 0.15 + 0.85 * u,
        };
        let dy = match level {
            Level::Off => 0.0,
            Level::Subtle => slide_px * 0.3 * (1.0 - u) * t.dir,
            Level::Polished => slide_px * (1.0 - u) * t.dir,
            Level::Playful => slide_px * 1.35 * (1.0 - u) * t.dir,
        };
        self.live(area.outset(slide_px.abs() * 1.5 + 2.0));
        PaneDraw {
            layer: Some(c.begin_layer(area, true)),
            area,
            alpha,
            dy,
        }
    }

    /// Composites a pane/list transition started by [`Motion::transition_begin`].
    pub fn transition_end(c: &mut Canvas, d: PaneDraw) {
        if let Some(l) = d.layer
            && let Some(s) = c.take_layer(l)
        {
            c.sprite(&s, d.area.cx(), d.area.cy(), 0.0, 1.0, 0.0, d.dy, d.alpha);
        }
    }

    /// Where the highlight bar of menu `slot` (which is `key`) is drawn this frame, on its way to `to`, the row under
    /// the mouse (spec: ui/animations.md §4.2): from Polished up it glides there on a critically damped spring;
    /// below, and when it first shows, it is there at once. `area` (the menu, window px) is painted again while it
    /// moves.
    pub fn glide(&mut self, slot: Slot, key: u64, to: Option<Rect>, area: Rect) -> Option<Rect> {
        let i = slot as usize;
        let Some(to) = to else {
            self.glides[i] = None;
            return None;
        };
        if !glides() {
            self.glides[i] = None;
            return Some(to);
        }
        let now = anim::now();
        let g = match &mut self.glides[i] {
            Some(g) if g.key == key => g,
            g => {
                *g = Some(Glide {
                    key,
                    rect: [to.x, to.y, to.w, to.h].map(|v| Spring::at(f64::from(v))),
                    to,
                    last: now,
                });
                return Some(to);
            }
        };
        if g.to != to {
            // A new row: it sets off from where it is now, from this frame.
            g.to = to;
            g.last = now;
            for (s, v) in g.rect.iter_mut().zip([to.x, to.y, to.w, to.h]) {
                s.target = f64::from(v);
            }
        }
        let dt = since(now, g.last).min(0.05);
        g.last = now;
        let mut still = true;
        for s in &mut g.rect {
            still &= s.step(dt, f64::from(tuning_get(TP_GLIDE_HZ)), 1.0, 0.2);
        }
        let [x, y, w, h] = g.rect.map(|s| s.x as f32);
        if !still {
            self.live(area);
        }
        Some(Rect::new(x, y, w, h))
    }

    // ------------------------------------------------------------------------------------------------ drag preview

    /// Updates the drag card's cursor target and returns the conservative bounds that changed visually.
    pub fn drag_move(
        &mut self,
        x: f32,
        y: f32,
        has_waveform: bool,
        screen: (f32, f32),
    ) -> Option<Rect> {
        let now = anim::now();
        let level = anim::level();
        self.drag_release = None;
        let d = match &mut self.drag {
            Some(d) => {
                d.target = (x, y);
                d.has_waveform = has_waveform;
                d
            }
            slot => slot.insert(DragMotion::new(x, y, has_waveform, now)),
        };
        let old = d.prev_bounds;
        d.step_to(now, level);
        let pose = d.pose(now, level);
        let curr = drag_preview::pose_bounds(
            pose.x,
            pose.y,
            d.has_waveform,
            pose.angle,
            pose.zoom,
            screen,
        );
        d.prev_bounds = Some(curr);
        Some(old.map_or(curr, |o| o.union(&curr)))
    }

    /// Advances smooth drag follow, tilt return, and lift on frame tick; returns the dirty rect if repaints are needed.
    pub fn drag_tick(&mut self, target: Option<(f32, f32)>, screen: (f32, f32)) -> Option<Rect> {
        let Some(target) = target else {
            self.drag = None;
            return None;
        };
        let now = anim::now();
        let level = anim::level();
        let Some(d) = &mut self.drag else { return None };
        d.target = target;
        let old = d.prev_bounds;
        let active = d.step_to(now, level);
        let pose = d.pose(now, level);
        let curr = drag_preview::pose_bounds(
            pose.x,
            pose.y,
            d.has_waveform,
            pose.angle,
            pose.zoom,
            screen,
        );
        let changed = old != Some(curr);
        d.prev_bounds = Some(curr);
        (active || changed).then(|| old.map_or(curr, |o| o.union(&curr)))
    }

    /// Current smoothed visual pose for the active drag card.
    pub fn drag_pose(&mut self, screen: (f32, f32)) -> DragPose {
        let now = anim::now();
        let level = anim::level();
        let Some(d) = &mut self.drag else {
            return DragPose {
                x: 0.0,
                y: 0.0,
                angle: 0.0,
                zoom: 1.0,
                alpha: 1.0,
            };
        };
        d.step_to(now, level);
        let pose = d.pose(now, level);
        let area = drag_preview::pose_bounds(
            pose.x,
            pose.y,
            d.has_waveform,
            pose.angle,
            pose.zoom,
            screen,
        );
        d.prev_bounds = Some(area);
        if d.is_moving(now, level) {
            self.live(area);
        }
        pose
    }

    /// Current subtle drag tilt in radians (clockwise on screen), 0 when settled or at Off.
    pub fn drag_angle(&self) -> f32 {
        self.drag.as_ref().map_or(0.0, |d| d.angle.x as f32)
    }

    /// Clears drag motion immediately without a release animation.
    pub fn end_drag(&mut self) {
        self.drag = None;
        self.drag_release = None;
    }

    /// Starts a natural settle-and-fade release after dropping onto a target (`cancel = false`) or cancelling
    /// (`cancel = true`). Smoothly relaxes any remaining tilt back toward 0 rad.
    pub fn begin_drag_release(
        &mut self,
        ghost: DragGhost,
        target: Option<(f32, f32)>,
        win: Option<Win>,
        cancel: bool,
    ) {
        let now = anim::now();
        let level = anim::level();
        let prev = self.drag.take();
        if anim::instant() || level == Level::Off {
            self.drag_release = None;
            return;
        }
        let vis = prev.as_ref().map_or((ghost.x, ghost.y), |d| {
            (d.spring_x.x as f32, d.spring_y.x as f32)
        });
        let mut angle = prev.as_ref().map_or_else(|| Spring::at(0.0), |d| d.angle);
        angle.target = 0.0;
        let drift = if cancel {
            (0.0, 5.0)
        } else if let Some((tx, ty)) = target {
            ((tx - vis.0).clamp(-8.0, 8.0), (ty - vis.1).clamp(-8.0, 8.0))
        } else {
            (0.0, -2.0)
        };
        let dur = if cancel {
            DRAG_CANCEL_SETTLE
        } else {
            DRAG_DROP_SETTLE
        };
        self.drag_release = Some(DragRelease {
            ghost,
            vis,
            angle,
            drift,
            dur,
            zoom_end: if cancel { 0.93 } else { 0.95 },
            win,
            at: now,
            last: now,
        });
    }

    /// Active release/cancel settle frame for window `win`, requesting partial damage until complete.
    pub fn drag_release_frame(
        &mut self,
        win: Option<Win>,
        screen: (f32, f32),
    ) -> Option<(DragGhost, DragPose)> {
        let rel = self.drag_release.as_mut().filter(|r| r.win == win)?;
        let now = anim::now();
        let level = anim::level();
        let dur = level.dur(rel.dur).as_secs_f64();
        let dt = since(now, rel.last).min(0.05);
        rel.last = now;
        if dt > 0.0 {
            rel.angle.step(dt, DRAG_TILT_HZ, 1.0, 0.0005);
        }
        let base_area = drag_preview::pose_bounds(
            rel.vis.0,
            rel.vis.1,
            rel.ghost.has_waveform,
            rel.angle.x as f32,
            1.0,
            screen,
        );
        if dur <= 0.0 || anim::instant() {
            self.drag_release = None;
            self.live(base_area);
            return None;
        }
        let u = since(now, rel.at) / dur;
        if u >= 1.0 {
            self.drag_release = None;
            return None;
        }
        let e = anim::ease_out(u) as f32;
        let pose = DragPose {
            x: rel.vis.0 + rel.drift.0 * e,
            y: rel.vis.1 + rel.drift.1 * e,
            angle: rel.angle.x as f32,
            zoom: 1.0 + (rel.zoom_end - 1.0) * e,
            alpha: 1.0 - e,
        };
        let curr_area = drag_preview::pose_bounds(
            pose.x,
            pose.y,
            rel.ghost.has_waveform,
            pose.angle,
            pose.zoom,
            screen,
        );
        let ghost = rel.ghost.clone();
        self.live(base_area.union(&curr_area));
        Some((ghost, pose))
    }

    // ------------------------------------------------------------------------------------------------ hover fades

    /// How much of hover helper `key` (a clip's handles, a slot's arrow) shows this frame, 0 to 1, as the mouse is
    /// over it (`on`) or not: 120 ms in, 200 ms out from Subtle up, at once at Off (spec: ui/animations.md §4.6).
    /// `area` (window px) is painted again while it fades.
    pub fn hover(&mut self, key: u64, on: bool, area: Rect) -> f32 {
        self.hover_timed(
            key,
            on,
            area,
            (
                f64::from(tuning_get(TP_HOVER_IN)) * 0.001,
                f64::from(tuning_get(TP_HOVER_OUT)) * 0.001,
            ),
        )
    }

    /// As `hover`, fading in over `times.0` s and out over `times.1` s.
    pub fn hover_timed(&mut self, key: u64, on: bool, area: Rect, times: (f64, f64)) -> f32 {
        anim::ease_out(f64::from(self.hover_linear(key, on, area, times))) as f32
    }

    /// Slot arrows turn at the button hover rate, with a linear quarter turn.
    /// Keep an open menu turned after the pointer leaves, and reverse on dismissal
    /// even if the pointer is still over its control.
    pub fn menu_arrow(&mut self, key: u64, hover: bool, open: bool, area: Rect) -> f32 {
        let pos = self
            .menu_arrows
            .iter()
            .position(|a| a.key == key && a.win == self.win);
        let suppress = if let Some(i) = pos {
            let a = &mut self.menu_arrows[i];
            if a.open && !open && hover {
                a.suppress_hover = true;
            }
            if !hover {
                a.suppress_hover = false;
            }
            a.open = open;
            let suppress = a.suppress_hover;
            if !open && !suppress {
                self.menu_arrows.swap_remove(i);
            }
            suppress
        } else {
            if open {
                self.menu_arrows.push(MenuArrow {
                    win: self.win,
                    key,
                    open,
                    suppress_hover: false,
                });
            }
            false
        };
        self.hover_linear(key, open || (hover && !suppress), area, button_hover())
    }

    /// As `hover_timed`, going at an even pace: for what is shaped by its own curve.
    pub fn hover_linear(&mut self, key: u64, on: bool, area: Rect, times: (f64, f64)) -> f32 {
        self.hover_step(key, on, area, |v, dt| {
            if on {
                (v + dt / times.0).min(1.0)
            } else {
                (v - dt / times.1).max(0.0)
            }
        }) as f32
    }

    /// A knob's ring, as `hover`: it goes most of the way at once and takes its time over the rest.
    pub fn hover_knob(&mut self, key: u64, on: bool, area: Rect) -> f32 {
        self.hover_step(key, on, area, |v, dt| {
            let (to, tau) = if on {
                (1.0, KNOB_HOVER.0)
            } else {
                (0.0, KNOB_HOVER.1)
            };
            let next = anim::follow(v, to, dt, tau);
            if (next - to).abs() < HOVER_ARRIVED {
                to
            } else {
                next
            }
        }) as f32
    }

    /// The fade `key` moves on by `step` (its value and the time since the last paint give the new value).
    fn hover_step(
        &mut self,
        key: u64,
        on: bool,
        area: Rect,
        step: impl Fn(f64, f64) -> f64,
    ) -> f64 {
        let now = anim::now();
        let win = self.win;
        let pos = self
            .hovers
            .iter()
            .position(|h| h.key == key && h.win == win);
        if anim::instant() {
            if let Some(i) = pos {
                self.hovers.swap_remove(i);
            }
            return if on { 1.0 } else { 0.0 };
        }
        let i = match pos {
            Some(i) => i,
            None if on => {
                self.hovers.push(Hover {
                    win,
                    key,
                    val: 0.0,
                    on,
                    last: now,
                });
                self.hovers.len() - 1
            }
            None => return 0.0,
        };
        let h = &mut self.hovers[i];
        if h.on != on {
            // It turns from this frame (it may have sat still, unpainted, for a while).
            h.on = on;
            h.last = now;
        }
        let dt = since(now, h.last);
        h.last = now;
        h.val = step(h.val, dt);
        let v = h.val;
        if (on && v < 1.0) || (!on && v > 0.0) {
            self.live(area);
        }
        if !on && v <= 0.0 {
            self.hovers.swap_remove(i);
        }
        v
    }

    /// The glows to draw over window `win`: the drop target `target` (a window and a part of it) fades in as a hover
    /// helper does, the one it was fades out (spec: ui/animations.md §4.6). At Off the target just shows.
    pub fn drop_glows(&mut self, target: Option<(Win, Rect)>, win: Win) -> Vec<(Rect, f32)> {
        let here = target.filter(|t| t.0 == win).map(|t| t.1);
        if anim::instant() {
            self.glows.clear();
            return here.map(|r| (r, 1.0)).into_iter().collect();
        }
        if here.is_none() && self.glows.is_empty() {
            return Vec::new();
        }
        let now = anim::now();
        // A moving Playlist placement keeps its current opacity. Starting a new fade for each snapped
        // position leaves a trail and can hide the actual destination during a fast drag.
        if win == Win::Playlist
            && let Some(r) = here
            && !self.glows.iter().any(|g| g.win == win && g.r == r)
            && let Some(g) = self.glows.iter_mut().find(|g| g.win == win && g.on)
        {
            g.r = r;
        }
        if let Some(r) = here
            && !self.glows.iter().any(|g| g.win == win && g.r == r)
        {
            self.glows.push(Glow {
                win,
                r,
                val: 0.0,
                on: true,
                last: now,
            });
        }
        let mut out = Vec::new();
        let live = &mut self.live;
        let surface = self.win;
        self.glows.retain_mut(|g| {
            if g.win != win {
                return true;
            }
            let on = here == Some(g.r);
            if g.on != on {
                (g.on, g.last) = (on, now);
            }
            let dt = since(now, g.last);
            g.last = now;
            g.val = if on {
                (g.val + dt / DROP_GLOW_IN).min(1.0)
            } else {
                (g.val - dt / DROP_GLOW_OUT).max(0.0)
            };
            if (on && g.val < 1.0) || (!on && g.val > 0.0) {
                live.push(Live {
                    win: surface,
                    r: g.r.outset(1.0),
                    at: now,
                });
            }
            if !on && g.val <= 0.0 {
                return false;
            }
            out.push((g.r, anim::ease_out(g.val) as f32));
            true
        });
        out
    }

    // ------------------------------------------------------------------------------------------------ flashes

    /// Lights everything that is `what` (for example the clip clicked in the playlist): a pulse
    /// up to 60 % and back over 250 ms; at Off a still tint for as long (feedback: it shows at every level, spec:
    /// ui/animations.md §4.7).
    pub fn flash(&mut self, what: u64) {
        if anim::still() {
            return;
        }
        self.flash = Some(Flash {
            what,
            at: anim::now(),
        });
    }

    /// How strongly something that is `what` is lit this frame, 0 to `FLASH_PEAK`; `area` (window px) is painted
    /// again until the flash is over.
    pub fn flash_of(&mut self, what: u64, area: Rect) -> f32 {
        let Some(f) = self.flash.as_ref().filter(|f| f.what == what) else {
            return 0.0;
        };
        let u = since(anim::now(), f.at) / FLASH.as_secs_f64();
        if u >= 1.0 {
            // One more frame clears it.
            return 0.0;
        }
        self.live(area);
        if anim::level() == Level::Off {
            return FLASH_PEAK;
        }
        // Rise softly over the brief attack phase, then glide down with a smooth quadratic decay (zero slope at end).
        let curve = if u < FLASH_ATTACK {
            anim::ease_out(u / FLASH_ATTACK)
        } else {
            let decay = 1.0 - (u - FLASH_ATTACK) / (1.0 - FLASH_ATTACK);
            decay * decay
        };
        FLASH_PEAK * curve as f32
    }

    // ------------------------------------------------------------------------------------------------ clips

    /// Keep the deleted clip's bounds while its unified dissolve & halo animates.
    /// Runs at every active animation level (`Subtle`, `Polished`, `Playful`), skipping only `Off` and clockless tests.
    pub fn ripple(&mut self, clip: Clip, _selected: bool, arrangement: Option<u16>) {
        if !anim::instant() && self.ripples.len() < RIPPLE_MAX {
            self.ripples.push(Ripple {
                kind: RippleKind::Clip { clip, arrangement },
                at: anim::now(),
            });
        }
    }

    /// Keep the deleted piano roll note's bounds while its unified dissolve & halo animates.
    pub fn ripple_note(&mut self, note: model::Note, pattern: u16, channel: Option<u16>) {
        if !anim::instant() && self.ripples.len() < RIPPLE_MAX {
            self.ripples.push(Ripple {
                kind: RippleKind::Note {
                    note,
                    pattern,
                    channel,
                },
                at: anim::now(),
            });
        }
    }

    /// Cancel pending delete visuals (both clips and notes) when history changes.
    pub fn ripples_over(&mut self) {
        self.ripples.clear();
    }

    pub fn ripples(&mut self) -> Vec<RippleDraw> {
        let now = anim::now();
        self.ripples.retain(|r| since(now, r.at) < RIPPLE_TIME);
        self.ripples
            .iter()
            .filter_map(|r| match r.kind {
                RippleKind::Clip { clip, arrangement } => {
                    let (progress, alpha) = ripple_progress(now, r.at);
                    Some(RippleDraw {
                        clip,
                        arrangement,
                        progress,
                        alpha,
                    })
                }
                RippleKind::Note { .. } => None,
            })
            .collect()
    }

    pub fn note_ripples(&mut self) -> Vec<NoteRippleDraw> {
        let now = anim::now();
        self.ripples.retain(|r| since(now, r.at) < RIPPLE_TIME);
        self.ripples
            .iter()
            .filter_map(|r| match r.kind {
                RippleKind::Note {
                    note,
                    pattern,
                    channel,
                } => {
                    let (progress, alpha) = ripple_progress(now, r.at);
                    Some(NoteRippleDraw {
                        note,
                        pattern,
                        channel,
                        progress,
                        alpha,
                    })
                }
                RippleKind::Clip { .. } => None,
            })
            .collect()
    }

    /// The magnet moved a dragged clip: its left and right edges and its top were `left`, `right` and `down` px from
    /// where they are now. It is drawn on its way there; the clip itself is already there, and sounds there (§4.10).
    /// Not at Off or at Smoothing 0. A jump during a glide sets off from where the clip is drawn. Returns how far the
    /// drawing now has to go, which is what to paint again; None if it just jumps.
    pub fn clip_jumped(
        &mut self,
        key: u64,
        left: f32,
        right: f32,
        down: f32,
    ) -> Option<(f32, f32, f32)> {
        if anim::instant() || crate::smooth::smoothing() <= 0.0 {
            return None;
        }
        let now = anim::now();
        // Counted from a frame ago: the jump already shows on the frame it happens.
        let at = now
            .checked_sub(Duration::from_secs_f64(FIRST_STEP))
            .unwrap_or(now);
        let Some(g) = self.clip_glides.get_mut(&key) else {
            self.clip_glides.insert(
                key,
                ClipGlide {
                    left,
                    right,
                    down,
                    at,
                },
            );
            return Some((left, right, down));
        };
        let k = (-since(now, g.at) / (f64::from(tuning_get(TP_SNAP_TAU)) * 0.001)).exp() as f32;
        (g.left, g.right, g.down, g.at) = (
            g.left * k + left,
            g.right * k + right,
            g.down * k + down,
            at,
        );
        Some((g.left, g.right, g.down))
    }

    /// Whether any clip is on its way, which spares asking for each.
    pub fn clips_gliding(&self) -> bool {
        !self.clip_glides.is_empty()
    }

    /// How far from its place the clip `key` is drawn this frame: its left edge, right edge and top (px). None once
    /// it is there.
    pub fn clip_glide(&mut self, key: u64) -> Option<(f32, f32, f32)> {
        let g = self.clip_glides.get(&key)?;
        let k =
            (-since(anim::now(), g.at) / (f64::from(tuning_get(TP_SNAP_TAU)) * 0.001)).exp() as f32;
        let at = (g.left * k, g.right * k, g.down * k);
        if at.0.abs().max(at.1.abs()).max(at.2.abs()) < SNAP_ARRIVED {
            self.clip_glides.remove(&key);
            return None;
        }
        Some(at)
    }

    // ------------------------------------------------------------------------------------------------ status motion

    /// Where a loading sweep is in its cycle (`SWEEP`), 0 to 1, or None where it is hidden: decoration goes at
    /// Animations Off (spec: ui/animations.md §4.8). `area` (window px) is painted again while it shows.
    pub fn sweep(&mut self, area: Rect) -> Option<f32> {
        if anim::instant() {
            self.sweeps = None;
            return None;
        }
        let now = anim::now();
        let start = *self.sweeps.get_or_insert(now);
        self.live(area);
        Some((since(now, start) / SWEEP.as_secs_f64()).fract() as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_arrows_follow_open_and_reverse_after_dismissal() {
        anim::set_clock(true);
        anim::set_level(anim::Level::Polished);
        let mut motion = Motion::default();
        let area = Rect::new(0.0, 0.0, 20.0, 20.0);
        let (enter, exit) = button_hover();
        assert_eq!(motion.menu_arrow(1, true, false, area), 0.0);
        anim::advance((enter * 500.0) as u64);
        let halfway = motion.menu_arrow(1, true, true, area);
        assert!((0.4..0.6).contains(&halfway));
        anim::advance((enter * 1000.0) as u64 + 1);
        assert_eq!(motion.menu_arrow(1, false, true, area), 1.0);
        assert_eq!(motion.menu_arrow(1, true, false, area), 1.0);
        anim::advance((exit * 1000.0) as u64 + 1);
        assert_eq!(motion.menu_arrow(1, true, false, area), 0.0);
        assert_eq!(motion.menu_arrow(1, false, false, area), 0.0);
        assert_eq!(motion.menu_arrow(1, true, false, area), 0.0);
        anim::advance((enter * 1000.0) as u64 + 1);
        assert_eq!(motion.menu_arrow(1, true, false, area), 1.0);
        anim::set_level(anim::Level::Off);
        assert_eq!(motion.menu_arrow(1, true, true, area), 1.0);
        anim::set_level(anim::Level::Playful);
        anim::set_clock(false);
    }

    #[test]
    fn menus_appear_by_time() {
        anim::set_clock(true);
        let mut c = Canvas::new(200, 200, 1.0).expect("create test canvas");
        let mut m = Motion::default();
        let r = Rect::new(20.0, 20.0, 100.0, 80.0);
        let d = m.menu_begin(&mut c, Slot::Popup, 1, r, (20.0, 20.0), 1.0);
        assert!(
            d.layer.is_some() && d.alpha == 0.0 && d.zoom == MENU_ZOOM && d.dy == -MENU_SLIDE,
            "it starts small, clear and higher up"
        );
        Motion::menu_end(&mut c, d);
        assert!(m.moving());
        anim::advance(60);
        m.begin_frame(None);
        let d = m.menu_begin(&mut c, Slot::Popup, 1, r, (20.0, 20.0), 1.0);
        assert!(
            d.alpha > 0.8 && d.alpha < 1.0 && d.dy < 0.0 && d.dy > -1.0,
            "eased: most of the way at half time ({}, {})",
            d.alpha,
            d.dy
        );
        Motion::menu_end(&mut c, d);
        anim::advance(61);
        m.begin_frame(None);
        let d = m.menu_begin(&mut c, Slot::Popup, 1, r, (20.0, 20.0), 1.0);
        assert!(d.layer.is_none() && !m.moving(), "open after 120 ms");
        // Another menu (other entries, or opened elsewhere) appears afresh; Subtle only fades, quicker.
        anim::set_level(Level::Subtle);
        let d = m.menu_begin(&mut c, Slot::Popup, 2, r, (20.0, 20.0), 1.0);
        assert!(d.layer.is_some() && d.dy == 0.0 && d.zoom == 1.0);
        Motion::menu_end(&mut c, d);
        anim::advance(75);
        m.begin_frame(None);
        assert!(
            m.menu_begin(&mut c, Slot::Popup, 2, r, (20.0, 20.0), 1.0)
                .layer
                .is_none(),
            "70 ms at Subtle"
        );
        // A submenu opening to the right of its row comes out of it from the left.
        anim::set_level(Level::Polished);
        let d = m.menu_begin(
            &mut c,
            Slot::Sub,
            3,
            Rect::new(120.0, 30.0, 60.0, 40.0),
            (120.0, 30.0),
            1.0,
        );
        assert!(d.dx == -SUB_SLIDE && d.dy == 0.0 && d.zoom == 1.0);
        Motion::menu_end(&mut c, d);
        anim::set_level(Level::Off);
        assert!(
            m.menu_begin(&mut c, Slot::Popup, 4, r, (20.0, 20.0), 1.0)
                .layer
                .is_none(),
            "at once at Off"
        );
        anim::set_level(Level::Playful);
        anim::set_clock(false);
    }

    #[test]
    fn highlight_glides_between_rows() {
        anim::set_clock(true);
        let mut m = Motion::default();
        let area = Rect::new(0.0, 0.0, 100.0, 200.0);
        let (a, b) = (
            Rect::new(2.0, 10.0, 96.0, 20.0),
            Rect::new(2.0, 70.0, 96.0, 20.0),
        );
        assert_eq!(
            m.glide(Slot::Popup, 1, Some(a), area),
            Some(a),
            "it shows where it is first"
        );
        anim::advance(16);
        let r = m.glide(Slot::Popup, 1, Some(b), area).unwrap();
        assert_eq!(r.y, 10.0, "sets off from the old row");
        let mut ys = vec![];
        for _ in 0..10 {
            anim::advance(16);
            m.begin_frame(None);
            ys.push(m.glide(Slot::Popup, 1, Some(b), area).unwrap().y);
        }
        assert!(
            ys[0] > 10.0
                && ys[0] < 70.0
                && ys.windows(2).all(|w| w[1] >= w[0])
                && ys.iter().all(|&y| y <= 70.0),
            "no overshoot: {ys:?}"
        );
        assert!(ys[3] > 66.0, "about there in 60 ms: {ys:?}");
        assert_eq!(*ys.last().unwrap(), 70.0);
        assert!(!m.moving());
        // Subtle: it jumps.
        anim::set_level(Level::Subtle);
        assert_eq!(m.glide(Slot::Popup, 1, Some(a), area), Some(a));
        anim::set_level(Level::Playful);
        anim::set_clock(false);
    }

    #[test]
    fn hover_fades_in_and_out() {
        anim::set_clock(true);
        let mut m = Motion::default();
        let area = Rect::new(0.0, 0.0, 10.0, 10.0);
        assert_eq!(m.hover(7, true, area), 0.0);
        anim::advance(60);
        let half = m.hover(7, true, area);
        assert!(half > 0.5 && half < 1.0, "{half}");
        anim::advance(70);
        assert_eq!(m.hover(7, true, area), 1.0);
        m.begin_frame(None);
        assert_eq!(m.hover(7, true, area), 1.0);
        assert!(!m.moving(), "still once in");
        anim::advance(100);
        let out = m.hover(7, false, area);
        assert_eq!(out, 1.0, "fading out starts from this frame");
        anim::advance(100);
        let out = m.hover(7, false, area);
        assert!(out > 0.0 && out < 1.0 && m.moving(), "{out}");
        anim::advance(120);
        assert_eq!(m.hover(7, false, area), 0.0);
        assert!(m.hovers.is_empty());
        // At Off: at once.
        anim::set_level(Level::Off);
        assert_eq!(m.hover(8, true, area), 1.0);
        anim::set_level(Level::Playful);
        anim::set_clock(false);
    }

    #[test]
    fn flashes_pulse_and_hold_at_off() {
        anim::set_clock(true);
        let mut m = Motion::default();
        let area = Rect::new(0.0, 0.0, 10.0, 10.0);
        m.flash(5);
        assert_eq!(m.flash_of(5, area), 0.0, "it rises");
        assert_eq!(m.flash_of(6, area), 0.0, "only what was asked for");
        anim::advance(50);
        assert!((m.flash_of(5, area) - FLASH_PEAK).abs() < 0.005);
        anim::advance(180);
        let mid = m.flash_of(5, area);
        assert!(mid > 0.0 && mid < FLASH_PEAK);
        anim::advance(120);
        let tail = m.flash_of(5, area);
        assert!(tail > 0.0 && tail < mid, "smoothly decays toward zero");
        anim::advance(75);
        m.begin_frame(None);
        assert_eq!(m.flash_of(5, area), 0.0);
        assert!(!m.moving());
        anim::set_level(Level::Off);
        m.flash(5);
        assert_eq!(m.flash_of(5, area), FLASH_PEAK, "a still tint at Off");
        anim::advance(419);
        assert_eq!(m.flash_of(5, area), FLASH_PEAK);
        anim::advance(2);
        assert_eq!(m.flash_of(5, area), 0.0);
        anim::set_level(Level::Playful);
        anim::set_clock(false);
    }

    #[test]
    fn drag_motion_is_critically_damped_tilts_subtly_and_is_framerate_independent() {
        use crate::views::drag_preview::{DragGhost, DragKind};
        anim::set_clock(true);
        let screen = (1920.0, 1080.0);

        // Compare 60 Hz vs 120 Hz over identical cursor trajectory: curves match cleanly with zero overshoot.
        let run = |step_ms: u64, steps: usize, level: Level| -> (f32, f32, f32, f32) {
            anim::set_level(level);
            let mut m = Motion::default();
            let _ = m.drag_move(100.0, 100.0, true, screen);
            let mut max_x = 100.0f32;
            let mut max_angle = 0.0f32;
            for s in 1..=steps {
                let target_x = 100.0 + (s as f32 / steps as f32) * 300.0;
                anim::advance(step_ms);
                let _ = m.drag_tick(Some((target_x, 100.0)), screen);
                let pose = m.drag_pose(screen);
                max_x = max_x.max(pose.x);
                max_angle = max_angle.max(pose.angle.abs());
            }
            let end_pose = m.drag_pose(screen);
            let mut min_after_stop = end_pose.angle;
            let mut settle_steps = 0;
            while m.drag_tick(Some((400.0, 100.0)), screen).is_some() {
                anim::advance(step_ms);
                let p = m.drag_pose(screen);
                max_x = max_x.max(p.x);
                min_after_stop = min_after_stop.min(p.angle);
                settle_steps += 1;
                assert!(settle_steps < 120, "settles promptly without oscillating");
            }
            assert!(
                min_after_stop >= -1e-4,
                "no negative pendulum swingback after moving right: {min_after_stop}"
            );
            assert!(max_x <= 400.0 + 1e-3, "no positional overshoot: {max_x}");
            (end_pose.x, end_pose.angle, max_angle, m.drag_pose(screen).x)
        };

        let (x60, a60, max_a60, final60) = run(16, 12, Level::Polished);
        let (x120, a120, _, final120) = run(8, 24, Level::Polished);
        assert!(
            (x60 - x120).abs() < 6.0,
            "60Hz ({x60}) vs 120Hz ({x120}) remain consistent"
        );
        assert!(
            (a60 - a120).abs() < 0.015,
            "tilt 60Hz ({a60}) vs 120Hz ({a120}) remain consistent"
        );
        assert!(max_a60 > 0.04 && max_a60 <= drag_max_tilt(Level::Polished) as f32 + 1e-4);
        assert_eq!((final60, final120), (400.0, 400.0));

        // Simulate realistic winit interleaving: tick() runs 0.2 ms before CursorMoved!
        anim::set_level(Level::Polished);
        let mut m = Motion::default();
        let _ = m.drag_move(100.0, 100.0, true, screen);
        for s in 1..=8 {
            anim::advance(15);
            let _ = m.drag_tick(Some((100.0 + (s - 1) as f32 * 25.0, 100.0)), screen);
            anim::advance(1);
            let _ = m.drag_move(100.0 + s as f32 * 25.0, 100.0, true, screen);
        }
        assert!(
            m.drag_angle() > 0.04,
            "interleaved winit ticks before CursorMoved must preserve velocity/tilt ({})",
            m.drag_angle()
        );

        // Distinct intensity hierarchy across Subtle < Polished < Playful.
        let (_, _, max_sub, _) = run(16, 12, Level::Subtle);
        let (_, _, max_pol, _) = run(16, 12, Level::Polished);
        let (_, _, max_play, _) = run(16, 12, Level::Playful);
        assert!(
            max_sub > 0.015 && max_sub < max_pol && max_pol < max_play,
            "{max_sub} < {max_pol} < {max_play}"
        );

        // Release transition relaxes cleanly to zero tilt.
        anim::set_level(Level::Polished);
        let mut m = Motion::default();
        let _ = m.drag_move(200.0, 300.0, true, screen);
        let ghost = DragGhost::new("Kick.wav".into(), 200.0, 300.0, DragKind::Sample, None);
        m.begin_drag_release(ghost, None, None, true);
        let (_, p0) = m.drag_release_frame(None, screen).expect("release active");
        assert!((p0.alpha - 1.0).abs() < 0.01);
        anim::advance(120);
        assert!(
            m.drag_release_frame(None, screen).is_none(),
            "release ends cleanly"
        );

        // At Off: immediate 1:1 follow, zero tilt, zero release delay.
        let (x_off, a_off, max_a_off, _) = run(16, 5, Level::Off);
        assert_eq!((x_off, a_off, max_a_off), (400.0, 0.0, 0.0));
        anim::set_level(Level::Playful);
        anim::set_clock(false);
    }
}

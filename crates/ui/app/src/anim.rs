// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! General ▸ Display ▸ Animations: the one level every animation of the interface reads, and the four motions they
//! are built from.
//!
//! - **The level** (`Level`): Off, Subtle, Polished, Playful, low to high. Each animation is either *feedback* (it
//!   tells the user what they just did: shown at every level, at once at Off) or *decoration* (hidden below its own
//!   lowest level). The level is global and applies at once: painting reads it every frame.
//! - **Time, not frames.** Every motion is a function of the time since it began (`Tween`) or is stepped by the real
//!   time since the last frame (`follow`, `Spring`), so Animation refresh rate changes only how many
//!   frames are seen, never how long anything takes (`smooth::frame_cap`).
//! - **Idle when still.** Each animation says whether it still moves; the shell ticks at animation rate only while
//!   one does (`App::animating`).
// spec: ui/animations.md

use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

/// General ▸ Display ▸ Animations, low to high (spec: ui/animations.md §3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// No decoration; feedback shows at once.
    Off = 0,
    /// Short fades.
    Subtle = 1,
    /// Every motion, critically damped: nothing overshoots.
    Polished = 2,
    /// Every motion with springs that overshoot and sway (the default).
    Playful = 3,
}

impl Level {
    /// The combo's order, as FL lists its levels: highest first.
    pub const MENU: [Level; 4] = [Level::Playful, Level::Polished, Level::Subtle, Level::Off];

    pub fn name(self) -> &'static str {
        match self {
            Level::Off => "Off",
            Level::Subtle => "Subtle",
            Level::Polished => "Polished",
            Level::Playful => "Playful",
        }
    }

    pub fn from_name(s: &str) -> Option<Level> {
        Level::MENU
            .into_iter()
            .find(|l| l.name().eq_ignore_ascii_case(s.trim()))
    }

    fn from_u8(v: u8) -> Level {
        match v {
            0 => Level::Off,
            1 => Level::Subtle,
            2 => Level::Polished,
            _ => Level::Playful,
        }
    }

    /// How long a timed animation lasts at this level, as a share of its full length: Off snaps to the end, Subtle
    /// takes 60 %.
    pub fn time_scale(self) -> f64 {
        match self {
            Level::Off => 0.0,
            Level::Subtle => 0.6,
            Level::Polished | Level::Playful => 1.0,
        }
    }

    /// A timed animation of `full` at this level.
    pub fn dur(self, full: Duration) -> Duration {
        full.mul_f64(self.time_scale())
    }
}

#[cfg(not(test))]
static LEVEL: AtomicU8 = AtomicU8::new(Level::Playful as u8);

// Tests run in parallel threads: each has its own level, as each has its own settings (`settings_file`).
#[cfg(test)]
thread_local! {
    static LEVEL: AtomicU8 = const { AtomicU8::new(Level::Playful as u8) };
}

/// The level now.
pub fn level() -> Level {
    #[cfg(not(test))]
    let v = LEVEL.load(Ordering::Relaxed);
    #[cfg(test)]
    let v = LEVEL.with(|l| l.load(Ordering::Relaxed));
    Level::from_u8(v)
}

/// Sets the level; every animation reads it from its next frame on.
pub fn set_level(l: Level) {
    #[cfg(not(test))]
    LEVEL.store(l as u8, Ordering::Relaxed);
    #[cfg(test)]
    LEVEL.with(|v| v.store(l as u8, Ordering::Relaxed));
}

/// The level kept in `animations.txt` in the user folder, Playful when there is none (FL's default is its highest
/// level). The file once held "Playful" or "Off" only; both still read. Tests always run at Playful unless they set
/// another level.
pub fn load() -> Level {
    if cfg!(test) {
        return Level::Playful;
    }
    if let Some(level) = crate::settings_file::get("animations").and_then(|t| Level::from_name(&t))
    {
        return level;
    }
    if let Some(level) = paths::user_file("animations.txt")
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| Level::from_name(&t))
    {
        crate::settings_file::write("animations", level.name());
        return level;
    }
    Level::Playful
}

/// Keeps the level for the next start (`settings.toml`).
pub fn save(l: Level) {
    if cfg!(test) {
        return;
    }
    crate::settings_file::write("animations", l.name());
}

/// Whether the mixer's cables swing at `l` (decoration, like the drag tag: from Polished up). Below, they hang still in
/// their resting shapes (`crate::cable`).
pub fn cables_swing(l: Level) -> bool {
    l >= Level::Polished
}

pub use crate::time::now;
pub use crate::time::still;
#[cfg(test)]
pub use crate::time::{advance, set_clock, set_clock_at};

/// Whether motions jump to their ends: at Off (feedback still shows, at once), and in tests that run no clock.
pub fn instant() -> bool {
    still() || level() == Level::Off
}

/// Ease-out cubic: fast at first, gentle at the end. `u` from 0 to 1.
pub fn ease_out(u: f64) -> f64 {
    let v = 1.0 - u.clamp(0.0, 1.0);
    1.0 - v * v * v
}

/// A timed move from 0 to 1: begun at `at`, `dur` long.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tween {
    pub at: Instant,
    pub dur: Duration,
}

impl Tween {
    pub fn new(at: Instant, dur: Duration) -> Tween {
        Tween { at, dur }
    }

    /// How far it is at `now`, 0 to 1 (1 at once when it has no length).
    pub fn progress(&self, now: Instant) -> f64 {
        if self.dur.is_zero() {
            return 1.0;
        }
        (now.saturating_duration_since(self.at).as_secs_f64() / self.dur.as_secs_f64())
            .clamp(0.0, 1.0)
    }

    /// `progress` through the ease-out curve.
    pub fn eased(&self, now: Instant) -> f64 {
        ease_out(self.progress(now))
    }

    pub fn done(&self, now: Instant) -> bool {
        self.progress(now) >= 1.0
    }
}

/// One step of an exponential follow: `x` moves toward `target` by `1 - e^(-dt / tau)` of the way. At `tau` 0 it is
/// there at once.
pub fn follow(x: f64, target: f64, dt: f64, tau: f64) -> f64 {
    if tau <= 0.0 {
        target
    } else {
        x + (target - x) * (1.0 - (-dt / tau).exp())
    }
}

/// A damped spring pulling `x` toward `target`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    pub x: f64,
    pub v: f64,
    pub target: f64,
}

impl Spring {
    pub fn at(x: f64) -> Spring {
        Spring {
            x,
            v: 0.0,
            target: x,
        }
    }

    /// Moves on by `dt` seconds at natural frequency `hz` and damping ratio `zeta` (1 = critically damped). Returns
    /// whether it has come to rest (then it sits exactly on the target). Stepped in substeps of at most 4 ms, so a
    /// slow frame can't make it unstable.
    pub fn step(&mut self, dt: f64, hz: f64, zeta: f64, rest: f64) -> bool {
        let w = std::f64::consts::TAU * hz;
        let n = (dt / 0.004).ceil().max(1.0) as usize;
        let h = dt / n as f64;
        for _ in 0..n {
            let a = -w * w * (self.x - self.target) - 2.0 * zeta * w * self.v;
            self.v += a * h;
            self.x += self.v * h;
        }
        let still = (self.x - self.target).abs() < rest && self.v.abs() < rest * w;
        if still {
            self.x = self.target;
            self.v = 0.0;
        }
        still
    }

    #[cfg(test)]
    pub fn moving(&self) -> bool {
        self.x != self.target || self.v != 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_order_and_names() {
        assert!(
            Level::Off < Level::Subtle
                && Level::Subtle < Level::Polished
                && Level::Polished < Level::Playful
        );
        for l in Level::MENU {
            assert_eq!(Level::from_name(l.name()), Some(l));
        }
        // The old file's two values.
        assert_eq!(
            (Level::from_name("Playful\n"), Level::from_name("Off")),
            (Some(Level::Playful), Some(Level::Off))
        );
        assert_eq!(Level::from_name("Entertain me"), None);
        assert_eq!(Level::Off.dur(Duration::from_millis(120)), Duration::ZERO);
        assert_eq!(
            Level::Subtle.dur(Duration::from_millis(100)),
            Duration::from_millis(60)
        );
        assert_eq!(
            Level::Playful.dur(Duration::from_millis(120)),
            Duration::from_millis(120)
        );
    }

    #[test]
    fn tween_eases_out_by_time() {
        let t0 = Instant::now();
        let t = Tween::new(t0, Duration::from_millis(120));
        assert_eq!(t.progress(t0), 0.0);
        assert!(
            (t.eased(t0 + Duration::from_millis(40)) - (1.0 - (2.0f64 / 3.0).powi(3))).abs() < 1e-9
        );
        assert!(
            t.eased(t0 + Duration::from_millis(40)) > 0.6,
            "ease-out: most of the way in the first third"
        );
        assert!(
            t.done(t0 + Duration::from_millis(120)) && !t.done(t0 + Duration::from_millis(119))
        );
        assert!(
            Tween::new(t0, Duration::ZERO).done(t0),
            "no length: at the end at once"
        );
    }

    /// The same follow over the same time ends in the same place at any frame rate.
    #[test]
    fn follow_is_frame_rate_independent() {
        let run = |dt: f64| {
            let mut x = 0.0;
            let mut t = 0.0;
            while t < 0.1 - 1e-9 {
                x = follow(x, 1.0, dt, 0.06);
                t += dt;
            }
            x
        };
        let (a, b, c) = (run(1.0 / 180.0), run(1.0 / 60.0), run(1.0 / 40.0));
        assert!((a - b).abs() < 1e-9 && (a - c).abs() < 1e-9, "{a} {b} {c}");
        assert_eq!(follow(0.0, 5.0, 0.01, 0.0), 5.0);
    }

    /// Critically damped: no overshoot. Damping 0.12: overshoots, then settles.
    #[test]
    fn spring_damping() {
        let mut s = Spring::at(0.0);
        s.target = 100.0;
        let mut max: f64 = 0.0;
        for _ in 0..200 {
            s.step(1.0 / 60.0, 8.0, 1.0, 0.05);
            max = max.max(s.x);
        }
        assert!(
            max <= 100.0 + 1e-6 && s.x == 100.0,
            "critically damped: {max}"
        );
        let mut s = Spring::at(0.0);
        s.target = 100.0;
        let mut max: f64 = 0.0;
        let mut settled = None;
        for i in 0..600 {
            if s.step(1.0 / 60.0, 2.0, 0.12, 0.05) && settled.is_none() {
                settled = Some(i);
            }
            max = max.max(s.x);
        }
        assert!(max > 130.0, "overshoots: {max}");
        assert!(settled.is_some() && !s.moving());
    }
}

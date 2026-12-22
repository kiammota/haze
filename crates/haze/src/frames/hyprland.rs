// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Hyprland as the window manager of the detached frames (XWayland windows).
//! - It lists `_NET_WM_MOVERESIZE` as supported but ignores it, so a title-bar drag would not move the frame. Moving it
//!   ourselves through X11 shakes: XWayland reports the pointer against where the window is drawn, which lags behind
//!   where it was asked to go, and every step overshoots. So the drag asks Hyprland where the pointer is and has it put
//!   the window there, both in its own coordinates (`Drag`).
//! - It draws its border and shadow around every window, the frame's own title bar and edge included, and animates
//!   moves (a dragged window would trail the pointer): once a frame is on screen, its IPC socket takes all three off
//!   that window (`plain`).

use std::collections::HashSet;
use std::io::{Read as _, Write as _};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Hyprland runs this session.
pub fn running() -> bool {
    std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some()
}

/// The windows already made plain (Hyprland addresses). Pruned against live clients on each poll
/// so closed plugin frames do not retain stale addresses indefinitely.
static PLAIN: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// Ensures at most one short-lived Hyprland IPC worker thread is active at a time.
static PLAIN_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
/// Signals an active worker to extend its watch window when another frame maps concurrently.
static PLAIN_REARM: AtomicBool = AtomicBool::new(false);

/// A frame was just mapped: within the next second and a half, takes the border and shadow off every XWayland window of
/// this process that Hyprland shows (all of them are frames; the main window is a Wayland one, or no frame is apart
/// from it). In the background: nothing waits for the compositor.
///
/// Coalesced so opening multiple plugin frames simultaneously never spawns redundant polling threads.
pub fn plain() {
    if !running() {
        return;
    }
    PLAIN_REARM.store(true, Ordering::Release);
    if PLAIN_IN_FLIGHT.swap(true, Ordering::AcqRel) {
        return;
    }
    let spawned = std::thread::Builder::new().name("haze-hyprland-plain".into()).spawn(|| {
        struct Guard;
        impl Drop for Guard {
            fn drop(&mut self) {
                PLAIN_IN_FLIGHT.store(false, Ordering::Release);
            }
        }
        let _guard = Guard;

        loop {
            PLAIN_REARM.store(false, Ordering::Release);
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(1500) {
                std::thread::sleep(Duration::from_millis(40));
                let Some(fresh) = ours() else { return };
                if fresh.is_empty() {
                    continue;
                }
                for a in &fresh {
                    set(a, "border_size", "0");
                    set(a, "no_shadow", "1");
                    set(a, "no_anim", "1");
                }
                PLAIN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashSet::new).extend(fresh);
                break;
            }
            if !PLAIN_REARM.load(Ordering::Acquire) {
                return;
            }
        }
    });
    if spawned.is_err() {
        PLAIN_IN_FLIGHT.store(false, Ordering::Release);
    }
}

/// A title-bar drag: the window under the pointer (one of ours) and where the pointer holds it.
pub struct Drag {
    address: String,
    /// The pointer from the window's top-left (Hyprland's logical px).
    hold: (f64, f64),
    last: Instant,
}

impl Drag {
    /// Starts dragging the frame under the pointer; `None` when Hyprland does not answer or none of ours is there (the
    /// most recently focused one, where they overlap).
    pub fn start() -> Option<Drag> {
        let (cx, cy) = cursor()?;
        let list: serde_json::Value = serde_json::from_str(&ask("j/clients")?).ok()?;
        let pid = std::process::id() as u64;
        let num = |v: &serde_json::Value, i: usize| v[i].as_f64().unwrap_or(0.0);
        let (c, at) = list
            .as_array()?
            .iter()
            .filter(|c| c["pid"].as_u64() == Some(pid) && c["xwayland"].as_bool() == Some(true))
            .map(|c| (c, (num(&c["at"], 0), num(&c["at"], 1)), (num(&c["size"], 0), num(&c["size"], 1))))
            .filter(|(_, at, size)| cx >= at.0 && cy >= at.1 && cx < at.0 + size.0 && cy < at.1 + size.1)
            .min_by_key(|(c, ..)| c["focusHistoryID"].as_i64().unwrap_or(i64::MAX))
            .map(|(c, at, _)| (c, at))?;
        let address = c["address"].as_str()?.to_owned();
        Some(Drag { address, hold: (cx - at.0, cy - at.1), last: Instant::now() - Duration::from_secs(1) })
    }

    /// The pointer moved: the window goes with it, at most every 8 ms (`now`: the release, always).
    pub fn follow(&mut self, now: bool) {
        if !now && self.last.elapsed() < Duration::from_millis(8) {
            return;
        }
        self.last = Instant::now();
        let Some((cx, cy)) = cursor() else { return };
        let (x, y) = ((cx - self.hold.0).round(), (cy - self.hold.1).round());
        let a = &self.address;
        let lua = format!("dispatch hl.dsp.window.move({{ x = {x}, y = {y}, window = 'address:{a}' }})");
        if ask(&lua).as_deref() != Some("ok") {
            ask(&format!("dispatch movewindowpixel exact {x} {y},address:{a}"));
        }
    }
}

/// The pointer (Hyprland's logical px).
fn cursor() -> Option<(f64, f64)> {
    let v: serde_json::Value = serde_json::from_str(&ask("j/cursorpos")?).ok()?;
    Some((v["x"].as_f64()?, v["y"].as_f64()?))
}

/// This process's XWayland windows not made plain yet (`None`: no answer from Hyprland).
/// Also prunes addresses of closed windows from `PLAIN`.
fn ours() -> Option<Vec<String>> {
    let list: serde_json::Value = serde_json::from_str(&ask("j/clients")?).ok()?;
    let pid = std::process::id() as u64;
    let live: HashSet<&str> = list
        .as_array()?
        .iter()
        .filter(|c| c["pid"].as_u64() == Some(pid) && c["xwayland"].as_bool() == Some(true))
        .filter_map(|c| c["address"].as_str())
        .collect();
    let mut done = PLAIN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(known) = done.as_mut() {
        known.retain(|addr| live.contains(addr.as_str()));
    }
    Some(
        live.into_iter()
            .filter(|a| !done.as_ref().is_some_and(|d| d.contains(*a)))
            .map(str::to_owned)
            .collect(),
    )
}

/// Sets a window property: a Lua dispatch (Hyprland's Lua configuration), else the older syntax.
fn set(address: &str, prop: &str, value: &str) {
    let lua = format!(
        "dispatch hl.dsp.window.set_prop({{ prop = '{prop}', value = '{value}', window = 'address:{address}' }})"
    );
    if ask(&lua).as_deref() != Some("ok") {
        ask(&format!("dispatch setprop address:{address} {prop} {value}"));
    }
}

/// One request on Hyprland's socket, its answer.
fn ask(request: &str) -> Option<String> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")?;
    let sig = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
    let path = std::path::Path::new(&dir).join("hypr").join(sig).join(".socket.sock");
    let mut s = UnixStream::connect(path).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(500))).ok()?;
    s.write_all(request.as_bytes()).ok()?;
    let mut out = String::new();
    s.read_to_string(&mut out).ok()?;
    Some(out.trim().to_owned())
}

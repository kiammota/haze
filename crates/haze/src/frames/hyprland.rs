// Copyright (C) 2026 ItsAlphaNeon
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Hyprland as the window manager of the detached frames (XWayland windows).
//! - It lists `_NET_WM_MOVERESIZE` as supported but ignores it, so a title-bar drag would not move the frame. Moving it
//!   ourselves through X11 shakes: XWayland reports the pointer against where the window is drawn, which lags behind
//!   where it was asked to go, and every step overshoots. So the drag asks Hyprland where the pointer is and has it put
//!   the window there, both in its own coordinates (`Drag`).
//! - It draws its border and shadow around every window, the frame's own title bar and edge included, and animates
//!   moves (a dragged window would trail the pointer): once a frame is on screen, its IPC socket takes all three off
//!   that window, floats it, keeps it on Haze's workspace, and centers it over Haze's main window (`plain`).

use std::collections::HashSet;
use std::io::{BufRead as _, Read as _, Write as _};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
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
/// True while the user is actively dragging a plugin frame title bar.
static DRAGGING: AtomicBool = AtomicBool::new(false);
/// Cached Hyprland IPC dialect: 0 = unknown, 1 = classic dispatcher syntax, 2 = Lua dispatcher syntax.
static IPC_DIALECT: AtomicU8 = AtomicU8::new(0);
/// Ensures at most one `.socket2.sock` workspace-guard thread is active.
static GUARD_STARTED: AtomicBool = AtomicBool::new(false);

struct MainWindow {
    ws_id: i64,
    ws_spec: String,
    at: (f64, f64),
    size: (f64, f64),
}

struct TargetFrame {
    address: String,
    size: (f64, f64),
    needs_plain: bool,
    wrong_ws: bool,
    needs_float: bool,
}

/// Centered starting position inside Haze's native Wayland main window (in X11/logical coordinates)
/// so a newly created XWayland plugin frame does not receive a stale `XQueryPointer` position from
/// another monitor or workspace.
pub fn main_center_for(w_px: u16, h_px: u16, scale: f32) -> Option<(i32, i32)> {
    if !running() {
        return None;
    }
    let list: serde_json::Value = serde_json::from_str(&ask("j/clients")?).ok()?;
    let clients = list.as_array()?;
    let main = find_main_window(clients, std::process::id() as u64)?;
    let k = f64::from(scale.max(0.5));
    let lw = f64::from(w_px) / k;
    let lh = f64::from(h_px) / k;
    let x = (main.at.0 + (main.size.0 - lw).max(0.0) * 0.5).round() as i32;
    let y = (main.at.1 + (main.size.1 - lh).max(0.0) * 0.5).round() as i32;
    Some((x, y))
}

/// A frame was just mapped or raised: within the next second and a half, ensures every XWayland plugin
/// window belonging to Haze (or an isolated plugin worker child) is floating, on Haze's workspace,
/// centered over Haze's main window, borderless, shadowless, and raised above Haze.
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
    let spawned = std::thread::Builder::new()
        .name("haze-hyprland-plain".into())
        .spawn(|| {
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
                let mut settled_until: Option<Instant> = None;
                while start.elapsed() < Duration::from_millis(1500) {
                    std::thread::sleep(Duration::from_millis(30));
                    let Some((targets, main, worker_addrs)) = ours() else {
                        return;
                    };
                    if !targets.is_empty() {
                        apply_targets(targets, main.as_ref(), &worker_addrs);
                        settled_until = Some(Instant::now() + Duration::from_millis(300));
                    } else if settled_until.is_some_and(|until| Instant::now() >= until) {
                        break;
                    }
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

/// Starts a single event-driven watcher on Hyprland's `.socket2.sock` so any plugin frame moved
/// to another workspace (e.g. via compositor keybinds) is immediately pulled back onto Haze's
/// workspace, and moving Haze itself to another workspace brings its plugin frames along.
pub fn ensure_workspace_guard() {
    if !running() || GUARD_STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("haze-hyprland-guard".into())
        .spawn(|| {
            struct Guard;
            impl Drop for Guard {
                fn drop(&mut self) {
                    GUARD_STARTED.store(false, Ordering::Release);
                }
            }
            let _guard = Guard;
            let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") else {
                return;
            };
            let Some(sig) = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE") else {
                return;
            };
            let path = std::path::Path::new(&dir)
                .join("hypr")
                .join(sig)
                .join(".socket2.sock");
            let Ok(stream) = UnixStream::connect(path) else {
                return;
            };
            let mut reader = std::io::BufReader::new(stream);
            let mut line = String::new();
            loop {
                line.clear();
                match reader.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        if line.starts_with("movewindow>>")
                            || line.starts_with("movewindowv2>>")
                            || line.starts_with("workspace>>")
                            || line.starts_with("workspacev2>>")
                        {
                            sync_workspace();
                        }
                    }
                }
            }
        });
    if spawned.is_err() {
        GUARD_STARTED.store(false, Ordering::Release);
    }
}

/// One-shot non-blocking check when Haze regains focus or Hyprland reports a workspace/window move:
/// pulls any open plugin frames onto Haze's current workspace without spinning.
pub fn sync_workspace() {
    if !running() {
        return;
    }
    if PLAIN_IN_FLIGHT.swap(true, Ordering::AcqRel) {
        PLAIN_REARM.store(true, Ordering::Release);
        return;
    }
    let spawned = std::thread::Builder::new()
        .name("haze-hyprland-sync".into())
        .spawn(|| {
            struct Guard;
            impl Drop for Guard {
                fn drop(&mut self) {
                    PLAIN_IN_FLIGHT.store(false, Ordering::Release);
                }
            }
            let _guard = Guard;
            loop {
                PLAIN_REARM.store(false, Ordering::Release);
                if let Some((targets, main, worker_addrs)) = ours()
                    && !targets.is_empty()
                {
                    apply_targets(targets, main.as_ref(), &worker_addrs);
                }
                if !PLAIN_REARM.load(Ordering::Acquire) {
                    break;
                }
            }
        });
    if spawned.is_err() {
        PLAIN_IN_FLIGHT.store(false, Ordering::Release);
    }
}

fn apply_targets(targets: Vec<TargetFrame>, main: Option<&MainWindow>, worker_addrs: &[String]) {
    let mut newly_plain = Vec::new();
    for item in targets {
        // Float BEFORE moving so a tiled XWayland window never splits Haze's workspace layout.
        if item.needs_float {
            float_window(&item.address);
        }
        if item.wrong_ws
            && let Some(m) = main
        {
            move_to_workspace(&item.address, m);
        }
        if (item.needs_plain || item.wrong_ws)
            && !DRAGGING.load(Ordering::Acquire)
            && let Some(m) = main
            && m.size.0 > 0.0
            && m.size.1 > 0.0
        {
            let x = (m.at.0 + (m.size.0 - item.size.0).max(0.0) * 0.5).round() as i64;
            let y = (m.at.1 + (m.size.1 - item.size.1).max(0.0) * 0.5).round() as i64;
            move_window(&item.address, x, y);
        }
        if item.needs_plain {
            set_prop(&item.address, "border_size", "bordersize", "0");
            set_prop(&item.address, "no_shadow", "noshadow", "1");
            set_prop(&item.address, "no_anim", "noanim", "1");
            newly_plain.push(item.address.clone());
        }
        ask(&format!(
            "dispatch alterzorder top,address:{}",
            item.address
        ));
    }
    // Keep any open plugin-worker XWayland popups (e.g. JUCE/Surge XT menus) above Haze's frames.
    for addr in worker_addrs {
        let _ = ask(&format!("dispatch alterzorder top,address:{addr}"));
    }
    if !newly_plain.is_empty() {
        PLAIN
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(HashSet::new)
            .extend(newly_plain);
    }
}

/// Raises or lowers all of Haze's detached XWayland plugin frames in Hyprland's floating stack
/// so they stay above Haze when active and step behind other applications when Haze loses focus.
pub fn set_zorder(top: bool) {
    if !running() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("haze-hyprland-zorder".into())
        .spawn(move || {
            let pid = std::process::id() as u64;
            // If focus moved to a popup menu or dialog owned by an isolated plugin worker (e.g. JUCE/Surge XT),
            // keep Haze's plugin frames raised so the plugin window and its popup stay above Haze.
            if !top
                && let Some(active_raw) = ask("j/activewindow")
                && let Ok(active) = serde_json::from_str::<serde_json::Value>(&active_raw)
                && active["pid"]
                    .as_u64()
                    .is_some_and(|p| p == pid || is_worker_pid(p, pid))
            {
                return;
            }
            let Some(raw) = ask("j/clients") else { return };
            let Ok(list) = serde_json::from_str::<serde_json::Value>(&raw) else {
                return;
            };
            let Some(clients) = list.as_array() else {
                return;
            };
            let dir = if top { "top" } else { "bottom" };
            // Adjust Haze's own plugin frame windows, and when raising, keep any open worker-owned
            // popup menus/dialogs (e.g. JUCE/Surge XT) stacked on top of the plugin frames.
            for c in clients {
                if c["xwayland"].as_bool() == Some(true)
                    && c["pid"].as_u64() == Some(pid)
                    && let Some(addr) = c["address"].as_str()
                {
                    let _ = ask(&format!("dispatch alterzorder {dir},address:{addr}"));
                }
            }
            if top {
                for c in clients {
                    if c["xwayland"].as_bool() == Some(true)
                        && c["pid"].as_u64().is_some_and(|p| is_worker_pid(p, pid))
                        && let Some(addr) = c["address"].as_str()
                    {
                        let _ = ask(&format!("dispatch alterzorder top,address:{addr}"));
                    }
                }
            }
        });
}

/// A title-bar drag: the window under the pointer (one of ours) and where the pointer holds it.
pub struct Drag {
    address: String,
    /// The pointer from the window's top-left (Hyprland's logical px).
    hold: (f64, f64),
    /// Optional `(min_x, min_y, max_x, max_y)` clamp inside Haze's main window for non-detached frames.
    bounds: Option<(i64, i64, i64, i64)>,
    last: Instant,
    last_pos: Option<(i64, i64)>,
}

impl Drop for Drag {
    fn drop(&mut self) {
        DRAGGING.store(false, Ordering::Release);
    }
}

impl Drag {
    /// Starts dragging the frame under the pointer; `None` when Hyprland does not answer or none of ours is there (the
    /// most recently focused one, where they overlap). When `clamp_to_main` is true, dragging stays inside Haze's
    /// main window bounds.
    pub fn start(clamp_to_main: bool) -> Option<Drag> {
        let (cx, cy) = cursor()?;
        let list: serde_json::Value = serde_json::from_str(&ask("j/clients")?).ok()?;
        let clients = list.as_array()?;
        let pid = std::process::id() as u64;
        let num = |v: &serde_json::Value, i: usize| v[i].as_f64().unwrap_or(0.0);
        let (c, at, win_size) = clients
            .iter()
            .filter(|c| c["xwayland"].as_bool() == Some(true) && c["pid"].as_u64() == Some(pid))
            .map(|c| {
                (
                    c,
                    (num(&c["at"], 0), num(&c["at"], 1)),
                    (num(&c["size"], 0), num(&c["size"], 1)),
                )
            })
            .filter(|(_, at, size)| {
                cx >= at.0 && cy >= at.1 && cx < at.0 + size.0 && cy < at.1 + size.1
            })
            .min_by_key(|(c, ..)| c["focusHistoryID"].as_i64().unwrap_or(i64::MAX))?;
        let address = c["address"].as_str()?.to_owned();
        let bounds = clamp_to_main
            .then(|| find_main_window(clients, pid))
            .flatten()
            .filter(|m| m.size.0 > 0.0 && m.size.1 > 0.0)
            .map(|m| {
                let min_x = m.at.0.round() as i64;
                let min_y = m.at.1.round() as i64;
                let max_x = (m.at.0 + m.size.0 - win_size.0).round() as i64;
                let max_y = (m.at.1 + m.size.1 - win_size.1).round() as i64;
                (min_x, min_y, max_x.max(min_x), max_y.max(min_y))
            });
        // Ensure compositor move animations are disabled immediately before the first drag step
        // so Hyprland never rubber-bands the window behind the cursor.
        set_prop(&address, "no_anim", "noanim", "1");
        DRAGGING.store(true, Ordering::Release);
        Some(Drag {
            address,
            hold: (cx - at.0, cy - at.1),
            bounds,
            last: Instant::now() - Duration::from_secs(1),
            last_pos: Some((at.0.round() as i64, at.1.round() as i64)),
        })
    }

    /// The pointer moved: the window goes with it, at most every 4 ms (`now`: the release, always).
    pub fn follow(&mut self, now: bool) {
        if !now && self.last.elapsed() < Duration::from_millis(4) {
            return;
        }
        self.last = Instant::now();
        let Some((cx, cy)) = cursor() else { return };
        let mut x = (cx - self.hold.0).round() as i64;
        let mut y = (cy - self.hold.1).round() as i64;
        if let Some((min_x, min_y, max_x, max_y)) = self.bounds {
            x = x.clamp(min_x, max_x);
            y = y.clamp(min_y, max_y);
        }
        let pos = (x, y);
        if !now && self.last_pos == Some(pos) {
            return;
        }
        self.last_pos = Some(pos);
        move_window(&self.address, pos.0, pos.1);
    }
}

/// The pointer (Hyprland's logical px).
fn cursor() -> Option<(f64, f64)> {
    let v: serde_json::Value = serde_json::from_str(&ask("j/cursorpos")?).ok()?;
    Some((v["x"].as_f64()?, v["y"].as_f64()?))
}

fn workspace_spec(ws: &serde_json::Value) -> Option<(i64, String)> {
    let id = ws["id"].as_i64()?;
    let name = ws["name"].as_str().unwrap_or("");
    let spec = if id > 0 {
        id.to_string()
    } else if name.starts_with("special:") {
        name.to_owned()
    } else if !name.is_empty() {
        format!("name:{name}")
    } else {
        id.to_string()
    };
    Some((id, spec))
}

fn find_main_window(clients: &[serde_json::Value], pid: u64) -> Option<MainWindow> {
    let main = clients
        .iter()
        .find(|c| c["pid"].as_u64() == Some(pid) && c["xwayland"].as_bool() == Some(false))?;
    let (ws_id, ws_spec) = workspace_spec(&main["workspace"])?;
    let at = (
        main["at"][0].as_f64().unwrap_or(0.0),
        main["at"][1].as_f64().unwrap_or(0.0),
    );
    let size = (
        main["size"][0].as_f64().unwrap_or(0.0),
        main["size"][1].as_f64().unwrap_or(0.0),
    );
    Some(MainWindow {
        ws_id,
        ws_spec,
        at,
        size,
    })
}

/// Returns true when `client_pid` is a direct child process of Haze (such as `haze-plugin-worker`).
pub(super) fn is_worker_pid(client_pid: u64, self_pid: u64) -> bool {
    if client_pid == 0 || client_pid == self_pid {
        return false;
    }
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{client_pid}/stat")) else {
        return false;
    };
    let Some(end_comm) = stat.rfind(')') else {
        return false;
    };
    let Some(ppid_str) = stat[end_comm + 1..].split_whitespace().nth(1) else {
        return false;
    };
    ppid_str.parse::<u64>().ok() == Some(self_pid)
}

/// Detached XWayland windows belonging to Haze that need styling, floating, or workspace
/// correction, together with Haze's main Wayland window geometry/workspace.
/// Also prunes addresses of closed windows from `PLAIN`.
fn ours() -> Option<(Vec<TargetFrame>, Option<MainWindow>, Vec<String>)> {
    let list: serde_json::Value = serde_json::from_str(&ask("j/clients")?).ok()?;
    let clients = list.as_array()?;
    let pid = std::process::id() as u64;
    let main = find_main_window(clients, pid).or_else(|| {
        let active: serde_json::Value = serde_json::from_str(&ask("j/activeworkspace")?).ok()?;
        let (ws_id, ws_spec) = workspace_spec(&active)?;
        Some(MainWindow {
            ws_id,
            ws_spec,
            at: (0.0, 0.0),
            size: (0.0, 0.0),
        })
    });
    struct XWaylandClient<'a> {
        address: &'a str,
        workspace: Option<i64>,
        floating: bool,
        size: (f64, f64),
    }
    let xw: Vec<XWaylandClient<'_>> = clients
        .iter()
        .filter(|c| {
            // Only manage Haze's own XWayland frame windows; never hijack worker-owned popup menus or dialogs.
            c["xwayland"].as_bool() == Some(true) && c["pid"].as_u64() == Some(pid)
        })
        .filter_map(|c| {
            let address = c["address"].as_str()?;
            let workspace = c["workspace"]["id"].as_i64();
            let floating = c["floating"].as_bool().unwrap_or(false);
            let size = (
                c["size"][0].as_f64().unwrap_or(0.0),
                c["size"][1].as_f64().unwrap_or(0.0),
            );
            Some(XWaylandClient {
                address,
                workspace,
                floating,
                size,
            })
        })
        .collect();
    let live: HashSet<&str> = xw.iter().map(|client| client.address).collect();
    let mut done = PLAIN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(known) = done.as_mut() {
        known.retain(|addr| live.contains(addr.as_str()));
    }
    let targets = xw
        .into_iter()
        .filter_map(|client| {
            let needs_plain = !done.as_ref().is_some_and(|d| d.contains(client.address));
            let wrong_ws = main
                .as_ref()
                .is_some_and(|m| client.workspace != Some(m.ws_id));
            let needs_float = !client.floating;
            (needs_plain || wrong_ws || needs_float).then(|| TargetFrame {
                address: client.address.to_owned(),
                size: client.size,
                needs_plain,
                wrong_ws,
                needs_float,
            })
        })
        .collect();
    let worker_addrs: Vec<String> = clients
        .iter()
        .filter(|c| {
            c["xwayland"].as_bool() == Some(true)
                && c["pid"].as_u64().is_some_and(|p| is_worker_pid(p, pid))
        })
        .filter_map(|c| c["address"].as_str().map(str::to_owned))
        .collect();
    Some((targets, main, worker_addrs))
}

/// Sets a window floating (Hyprland Lua dispatch, else classic syntax).
fn float_window(address: &str) {
    let lua =
        format!("dispatch hl.dsp.window.float({{ action = 'set', window = 'address:{address}' }})");
    if ask(&lua).as_deref() != Some("ok") {
        ask(&format!("dispatch setfloating address:{address}"));
    }
}

/// Moves a window silently to Haze's workspace (Hyprland Lua dispatch, else classic syntax).
fn move_to_workspace(address: &str, main: &MainWindow) {
    let ws_lua = if main.ws_id > 0 {
        main.ws_id.to_string()
    } else {
        let escaped = main.ws_spec.replace('\\', "\\\\").replace('\'', "\\'");
        format!("'{escaped}'")
    };
    let lua = format!(
        "dispatch hl.dsp.window.move({{ workspace = {ws_lua}, follow = false, window = 'address:{address}' }})"
    );
    if ask(&lua).as_deref() != Some("ok") {
        ask(&format!(
            "dispatch movetoworkspacesilent {},address:{address}",
            main.ws_spec
        ));
    }
}

/// Moves a window to exact Hyprland logical coordinates, caching whether Hyprland uses classic
/// or Lua dispatcher syntax so drags never pay a failing IPC round-trip per frame.
fn move_window(address: &str, x: i64, y: i64) {
    match IPC_DIALECT.load(Ordering::Relaxed) {
        1 => {
            let _ = ask(&format!(
                "dispatch movewindowpixel exact {x} {y},address:{address}"
            ));
        }
        2 => {
            let _ = ask(&format!(
                "dispatch hl.dsp.window.move({{ x = {x}, y = {y}, window = 'address:{address}' }})"
            ));
        }
        _ => {
            if ask(&format!(
                "dispatch movewindowpixel exact {x} {y},address:{address}"
            ))
            .as_deref()
                == Some("ok")
            {
                IPC_DIALECT.store(1, Ordering::Relaxed);
            } else if ask(&format!(
                "dispatch hl.dsp.window.move({{ x = {x}, y = {y}, window = 'address:{address}' }})"
            ))
            .as_deref()
                == Some("ok")
            {
                IPC_DIALECT.store(2, Ordering::Relaxed);
            }
        }
    }
}

/// Sets a window property, supporting both modern (`no_anim`) and classic (`noanim`) Hyprland names.
fn set_prop(address: &str, modern: &str, classic: &str, value: &str) {
    if IPC_DIALECT.load(Ordering::Relaxed) == 2 {
        let lua = format!(
            "dispatch hl.dsp.window.set_prop({{ prop = '{modern}', value = '{value}', window = 'address:{address}' }})"
        );
        if ask(&lua).as_deref() == Some("ok") {
            return;
        }
    }
    if ask(&format!(
        "dispatch setprop address:{address} {classic} {value}"
    ))
    .as_deref()
        == Some("ok")
    {
        return;
    }
    if modern != classic
        && ask(&format!(
            "dispatch setprop address:{address} {modern} {value}"
        ))
        .as_deref()
            == Some("ok")
    {
        return;
    }
    let lua = format!(
        "dispatch hl.dsp.window.set_prop({{ prop = '{modern}', value = '{value}', window = 'address:{address}' }})"
    );
    if ask(&lua).as_deref() == Some("ok") {
        IPC_DIALECT.store(2, Ordering::Relaxed);
    }
}

/// One request on Hyprland's socket, its answer.
fn ask(request: &str) -> Option<String> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")?;
    let sig = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
    let path = std::path::Path::new(&dir)
        .join("hypr")
        .join(sig)
        .join(".socket.sock");
    let mut s = UnixStream::connect(path).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(500))).ok()?;
    s.write_all(request.as_bytes()).ok()?;
    let mut out = String::new();
    s.read_to_string(&mut out).ok()?;
    Some(out.trim().to_owned())
}

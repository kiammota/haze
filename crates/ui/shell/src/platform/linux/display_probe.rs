// Copyright (C) 2026 Haze contributors
// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Linux display discovery. Probe a separate connection so the window backend owns its own protocol stream.

use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::FileTypeExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Protocol {
    Wayland,
    X11,
    Unknown,
}

#[derive(Debug)]
pub(super) struct Selection {
    pub protocol: Protocol,
    pub x11_available: bool,
    pub compositor: Option<String>,
    pub socket: Option<PathBuf>,
}

static SELECTION: OnceLock<Selection> = OnceLock::new();

pub(super) fn selection() -> &'static Selection {
    SELECTION.get_or_init(discover)
}

/// The only environment mutation happens before Haze starts threads.
pub(super) fn initialize() {
    let selected = selection();
    if selected.protocol == Protocol::Wayland
        && let Some(socket) = &selected.socket
    {
        // SAFETY: called from main before starting threads or initializing winit.
        unsafe {
            std::env::remove_var("WAYLAND_SOCKET");
            std::env::set_var("WAYLAND_DISPLAY", socket);
        }
    }
    eprintln!(
        "Haze display: {:?}, compositor {:?}, socket {:?}, X11 available {}",
        selected.protocol, selected.compositor, selected.socket, selected.x11_available
    );
}

fn choose(wayland: bool, x11: bool, retry_x11: bool) -> Protocol {
    if retry_x11 && x11 {
        Protocol::X11
    } else if wayland {
        Protocol::Wayland
    } else if x11 {
        Protocol::X11
    } else {
        Protocol::Unknown
    }
}

fn nonempty(name: &str) -> Option<OsString> {
    std::env::var_os(name).filter(|v| !v.is_empty())
}

fn runtime_dir() -> PathBuf {
    nonempty("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            // SAFETY: getuid has no preconditions.
            PathBuf::from(format!("/run/user/{}", unsafe { libc::getuid() }))
        })
}

fn candidates() -> Vec<PathBuf> {
    let dir = runtime_dir();
    let mut paths = Vec::new();
    if let Some(display) = nonempty("WAYLAND_DISPLAY") {
        let p = PathBuf::from(display);
        paths.push(if p.is_absolute() { p } else { dir.join(p) });
    }
    // Discover sockets when the session identifies itself as Wayland, or no X display is advertised.
    let wayland_session = nonempty("XDG_SESSION_TYPE").is_some_and(|s| s == "wayland")
        || nonempty("HYPRLAND_INSTANCE_SIGNATURE").is_some()
        || nonempty("DISPLAY").is_none();
    if wayland_session {
        let mut found: Vec<_> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().starts_with("wayland-"))
            .filter(|e| e.file_type().is_ok_and(|t| t.is_socket()))
            .map(|e| e.path())
            .collect();
        found.sort();
        for p in found {
            if !paths.contains(&p) {
                paths.push(p);
            }
        }
    }
    paths
}

fn discover() -> Selection {
    let x11_available = nonempty("DISPLAY").is_some()
        && x11rb::rust_connection::RustConnection::connect(None).is_ok();
    // An inherited socket must remain unread for winit. Validate its peer without consuming bytes.
    if let Some(compositor) = inherited_socket() {
        let retry = nonempty("HAZE_INTERNAL_X11_RETRY").is_some();
        if !retry || !x11_available {
            return Selection {
                protocol: Protocol::Wayland,
                x11_available,
                compositor,
                socket: None,
            };
        }
    }
    let wayland = candidates()
        .into_iter()
        .find_map(|p| probe(&p).map(|name| (p, name)));
    let protocol = choose(
        wayland.is_some(),
        x11_available,
        nonempty("HAZE_INTERNAL_X11_RETRY").is_some(),
    );
    let (socket, compositor) = if protocol == Protocol::Wayland {
        wayland.map(|(p, c)| (Some(p), c)).unwrap_or_default()
    } else {
        (None, None)
    };
    Selection {
        protocol,
        x11_available,
        compositor,
        socket,
    }
}

fn inherited_socket() -> Option<Option<String>> {
    use std::os::fd::FromRawFd;
    let fd: i32 = nonempty("WAYLAND_SOCKET")?.to_str()?.parse().ok()?;
    if fd < 0 {
        return None;
    }
    // SAFETY: dup validates the descriptor. The resulting descriptor is owned by the stream.
    let duplicate = unsafe { libc::dup(fd) };
    if duplicate < 0 {
        return None;
    }
    let stream = unsafe { UnixStream::from_raw_fd(duplicate) };
    stream.peer_addr().ok()?;
    Some(peer_name(&stream))
}

fn peer_name(stream: &UnixStream) -> Option<String> {
    let mut cred: libc::ucred = unsafe { std::mem::zeroed() };
    let mut len = std::mem::size_of_val(&cred) as libc::socklen_t;
    // SAFETY: cred and len point to writable storage of the specified size.
    let result = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut cred as *mut libc::ucred).cast(),
            &mut len,
        )
    };
    if result != 0 || cred.pid <= 0 {
        return None;
    }
    std::fs::read_link(format!("/proc/{}/exe", cred.pid))
        .ok()
        .and_then(|p| p.file_name().map(|s| s.to_string_lossy().into_owned()))
}

fn request(object: u32, opcode: u16, argument: u32) -> [u8; 12] {
    let mut out = [0; 12];
    out[..4].copy_from_slice(&object.to_ne_bytes());
    out[4..8].copy_from_slice(&((12u32 << 16) | u32::from(opcode)).to_ne_bytes());
    out[8..].copy_from_slice(&argument.to_ne_bytes());
    out
}

fn word(bytes: &[u8]) -> u32 {
    u32::from_ne_bytes(bytes[..4].try_into().expect("word"))
}

fn read_until(stream: &mut UnixStream, bytes: &mut [u8], deadline: Instant) -> Option<()> {
    let mut filled = 0;
    while filled < bytes.len() {
        let remaining = deadline.checked_duration_since(Instant::now())?;
        stream.set_read_timeout(Some(remaining)).ok()?;
        match stream.read(&mut bytes[filled..]) {
            Ok(0) | Err(_) => return None,
            Ok(n) => filled += n,
        }
    }
    Some(())
}

/// Query the registry and wait for a sync callback. A socket file alone is insufficient evidence.
fn probe(path: &Path) -> Option<Option<String>> {
    let mut stream = UnixStream::connect(path).ok()?;
    let name = peer_name(&stream);
    let timeout = Duration::from_millis(500);
    stream.set_write_timeout(Some(timeout)).ok()?;
    stream.write_all(&request(1, 1, 2)).ok()?; // wl_display.get_registry
    stream.write_all(&request(1, 0, 3)).ok()?; // wl_display.sync
    let deadline = Instant::now() + timeout;
    let (mut compositor, mut shell) = (false, false);
    for _ in 0..512 {
        let mut header = [0; 8];
        read_until(&mut stream, &mut header, deadline)?;
        let object = word(&header);
        let code = word(&header[4..]);
        let size = (code >> 16) as usize;
        let opcode = code as u16;
        if size < 8 || !size.is_multiple_of(4) {
            return None;
        }
        let mut body = vec![0; size - 8];
        read_until(&mut stream, &mut body, deadline)?;
        if object == 1 && opcode == 0 {
            return None;
        }
        if object == 2 && opcode == 0 && body.len() >= 12 {
            let len = word(&body[4..]) as usize;
            if len > 0 && len <= body.len() - 8 && body[8 + len - 1] == 0 {
                let interface = &body[8..8 + len - 1];
                compositor |= interface == b"wl_compositor";
                shell |= interface == b"xdg_wm_base";
            }
        }
        if object == 3 && opcode == 0 {
            return (compositor && shell).then_some(name);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_native_wayland_and_falls_back_to_connected_x11() {
        assert_eq!(choose(true, true, false), Protocol::Wayland);
        assert_eq!(choose(false, true, false), Protocol::X11);
        assert_eq!(choose(true, true, true), Protocol::X11);
        assert_eq!(choose(false, false, false), Protocol::Unknown);
    }

    #[test]
    fn rejects_non_socket_and_missing_endpoint() {
        assert!(probe(Path::new("/this-haze-display-does-not-exist")).is_none());
    }

    #[test]
    fn registry_requires_compositor_and_xdg_shell() {
        fn global(name: &[u8]) -> Vec<u8> {
            let mut body = Vec::new();
            body.extend_from_slice(&1u32.to_ne_bytes());
            body.extend_from_slice(&((name.len() + 1) as u32).to_ne_bytes());
            body.extend_from_slice(name);
            body.push(0);
            while body.len() % 4 != 0 {
                body.push(0);
            }
            body.extend_from_slice(&1u32.to_ne_bytes());
            let mut msg = Vec::new();
            msg.extend_from_slice(&2u32.to_ne_bytes());
            msg.extend_from_slice(&((body.len() as u32 + 8) << 16).to_ne_bytes());
            msg.extend(body);
            msg
        }
        let path = std::env::temp_dir().join(format!("haze-wayland-test-{}", std::process::id()));
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let worker = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut requests = [0; 24];
            s.read_exact(&mut requests).unwrap();
            s.write_all(&global(b"wl_compositor")).unwrap();
            s.write_all(&global(b"xdg_wm_base")).unwrap();
            s.write_all(&3u32.to_ne_bytes()).unwrap();
            s.write_all(&(12u32 << 16).to_ne_bytes()).unwrap();
            s.write_all(&0u32.to_ne_bytes()).unwrap();
        });
        assert!(probe(&path).is_some());
        worker.join().unwrap();
        std::fs::remove_file(path).unwrap();
    }
}

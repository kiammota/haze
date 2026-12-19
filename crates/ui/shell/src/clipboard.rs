// Copyright (C) 2026 ItsAlphaNeon
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Asynchronous access to the desktop clipboard.
//!
//! Platform clipboard calls can wait for another process or compositor. They
//! run on a dedicated worker, while the shell event loop is only woken when a
//! requested value has arrived.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardEvent {
    Text { request: u64, value: Option<String> },
    Files { request: u64, paths: Vec<PathBuf> },
    Failed { request: u64, message: String },
}

enum Command {
    ReadText(u64),
    ReadFiles(u64),
    WriteText(String),
}

/// Event-driven clipboard handle. `poll` is intended for the UI event loop;
/// reads and writes themselves happen on the worker thread.
pub struct Clipboard {
    commands: Sender<Command>,
    events: Receiver<ClipboardEvent>,
}

impl Clipboard {
    pub fn start(wake: impl Fn() + Send + 'static) -> Self {
        let (commands, rx) = mpsc::channel();
        let (tx, events) = mpsc::channel();
        std::thread::Builder::new()
            .name("haze-clipboard".into())
            .spawn(move || worker(rx, tx, wake))
            .expect("clipboard worker thread");
        Self { commands, events }
    }

    pub fn read_text(&self, request: u64) -> Result<(), &'static str> {
        self.commands.send(Command::ReadText(request)).map_err(|_| "clipboard worker stopped")
    }

    pub fn read_files(&self, request: u64) -> Result<(), &'static str> {
        self.commands.send(Command::ReadFiles(request)).map_err(|_| "clipboard worker stopped")
    }

    pub fn write_text(&self, value: String) -> Result<(), &'static str> {
        self.commands.send(Command::WriteText(value)).map_err(|_| "clipboard worker stopped")
    }

    pub fn poll(&self) -> Vec<ClipboardEvent> {
        self.events.try_iter().collect()
    }
}

fn worker(commands: Receiver<Command>, events: Sender<ClipboardEvent>, wake: impl Fn()) {
    let mut native = None;
    while let Ok(command) = commands.recv() {
        let event = match command {
            Command::ReadText(request) => Some(read_text(&mut native, request)),
            Command::ReadFiles(request) => Some(read_files(request)),
            Command::WriteText(value) => {
                if let Err(message) = write_text(&mut native, &value) {
                    let _ = events.send(ClipboardEvent::Failed { request: 0, message });
                    wake();
                }
                None
            }
        };
        if let Some(event) = event {
            let _ = events.send(event);
            wake();
        }
    }
}

fn clipboard(native: &mut Option<arboard::Clipboard>) -> Result<&mut arboard::Clipboard, String> {
    if native.is_none() {
        *native = Some(arboard::Clipboard::new().map_err(|e| e.to_string())?);
    }
    Ok(native.as_mut().expect("clipboard initialized"))
}

fn read_text(native: &mut Option<arboard::Clipboard>, request: u64) -> ClipboardEvent {
    match clipboard(native).and_then(|cb| cb.get_text().map_err(|e| e.to_string())) {
        Ok(value) => ClipboardEvent::Text { request, value: Some(value) },
        Err(_) => ClipboardEvent::Text { request, value: None },
    }
}

fn write_text(native: &mut Option<arboard::Clipboard>, value: &str) -> Result<(), String> {
    clipboard(native)?.set_text(value.to_owned()).map_err(|e| e.to_string())
}

fn read_files(request: u64) -> ClipboardEvent {
    #[cfg(target_os = "linux")]
    {
        if let Some(paths) = read_wayland_files() {
            return ClipboardEvent::Files { request, paths };
        }
    }
    // X11 file managers commonly publish URI lists in the ordinary text
    // selection. The clipboard library may expose that representation as text.
    let paths = arboard::Clipboard::new()
        .and_then(|mut cb| cb.get_text())
        .ok()
        .map(|text| parse_uri_list(text.as_bytes()))
        .unwrap_or_default();
    ClipboardEvent::Files { request, paths }
}

#[cfg(target_os = "linux")]
fn read_wayland_files() -> Option<Vec<PathBuf>> {
    use std::io::Read;
    use wl_clipboard_rs::paste::{ClipboardType, MimeType, Seat};

    let (mut stream, mime) = wl_clipboard_rs::paste::get_contents(
        ClipboardType::Regular,
        Seat::Unspecified,
        MimeType::Specific("text/uri-list"),
    )
    .ok()?;
    if mime != "text/uri-list" {
        return None;
    }
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes).ok()?;
    Some(parse_uri_list(&bytes))
}

/// Decode RFC 2483 URI-list file references, preserving non-UTF-8 path bytes
/// on Unix. Comments, remote hosts, malformed escapes and non-file URLs are
/// ignored; valid entries retain their source order.
pub fn parse_uri_list(bytes: &[u8]) -> Vec<PathBuf> {
    #[cfg(unix)]
    use std::os::unix::ffi::OsStringExt;

    let mut paths = Vec::new();
    for line in bytes.split(|b| *b == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.is_empty() || line[0] == b'#' || !line.starts_with(b"file://") {
            continue;
        }
        let rest = &line[b"file://".len()..];
        let (host, encoded_path) = if rest.starts_with(b"/") {
            (b"".as_slice(), rest)
        } else if let Some(slash) = rest.iter().position(|b| *b == b'/') {
            (&rest[..slash], &rest[slash..])
        } else {
            continue;
        };
        if !host.is_empty() && host != b"localhost" {
            continue;
        }
        if encoded_path.windows(1).enumerate().any(|(i, b)| {
            b[0] == b'%'
                && (i + 2 >= encoded_path.len()
                    || !encoded_path[i + 1].is_ascii_hexdigit()
                    || !encoded_path[i + 2].is_ascii_hexdigit())
        }) {
            continue;
        }
        let Ok(encoded) = std::str::from_utf8(encoded_path) else { continue };
        let decoded = percent_encoding::percent_decode_str(encoded).collect::<Vec<_>>();
        #[cfg(unix)]
        let path = PathBuf::from(std::ffi::OsString::from_vec(decoded));
        #[cfg(not(unix))]
        let path = PathBuf::from(String::from_utf8_lossy(&decoded).into_owned());
        if path.is_absolute() {
            paths.push(path);
        }
    }
    paths
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri_list_decodes_spaces_accents_and_multiple_files() {
        let got =
            parse_uri_list(b"# generated list\r\nfile:///tmp/one%20file.mp3\r\nfile:///tmp/caf%C3%A9%20%23.wav\r\n");
        assert_eq!(got, vec![PathBuf::from("/tmp/one file.mp3"), PathBuf::from("/tmp/caf\u{e9} #.wav")]);
    }

    #[test]
    fn uri_list_rejects_remote_and_malformed_entries() {
        let got = parse_uri_list(b"file://server/share.mp3\nfile:///tmp/%QQ.wav\nhttps://example.com/a.wav\n");
        assert!(got.is_empty());
    }
}

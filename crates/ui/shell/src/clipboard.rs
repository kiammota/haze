// Copyright (C) 2026 Kiam Mota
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
    WriteFiles(Vec<PathBuf>),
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
        self.commands
            .send(Command::ReadText(request))
            .map_err(|_| "clipboard worker stopped")
    }

    pub fn read_files(&self, request: u64) -> Result<(), &'static str> {
        self.commands
            .send(Command::ReadFiles(request))
            .map_err(|_| "clipboard worker stopped")
    }

    pub fn write_text(&self, value: String) -> Result<(), &'static str> {
        self.commands
            .send(Command::WriteText(value))
            .map_err(|_| "clipboard worker stopped")
    }

    pub fn write_files(&self, paths: Vec<PathBuf>) -> Result<(), &'static str> {
        self.commands
            .send(Command::WriteFiles(paths))
            .map_err(|_| "clipboard worker stopped")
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
            Command::ReadFiles(request) => Some(read_files(&mut native, request)),
            Command::WriteText(value) => {
                if let Err(message) = write_text(&mut native, &value) {
                    let _ = events.send(ClipboardEvent::Failed {
                        request: 0,
                        message,
                    });
                    wake();
                }
                None
            }
            Command::WriteFiles(paths) => {
                if let Err(message) = write_files(&mut native, &paths) {
                    let _ = events.send(ClipboardEvent::Failed {
                        request: 0,
                        message,
                    });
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
        Ok(value) => ClipboardEvent::Text {
            request,
            value: Some(value),
        },
        Err(_) => ClipboardEvent::Text {
            request,
            value: None,
        },
    }
}

fn write_text(native: &mut Option<arboard::Clipboard>, value: &str) -> Result<(), String> {
    clipboard(native)?
        .set_text(value.to_owned())
        .map_err(|e| e.to_string())
}

fn write_files(native: &mut Option<arboard::Clipboard>, paths: &[PathBuf]) -> Result<(), String> {
    clipboard(native)?
        .set()
        .file_list(paths)
        .map_err(|e| e.to_string())
}

fn read_files(native: &mut Option<arboard::Clipboard>, request: u64) -> ClipboardEvent {
    #[cfg(target_os = "linux")]
    let last_error = match read_wayland_files() {
        Ok(Some(paths)) => return ClipboardEvent::Files { request, paths },
        Ok(None) => None,
        Err(message) => Some(message),
    };
    // Prefer each platform's native file-list type (CF_HDROP, file URLs, or URI-list).
    if let Ok(paths) =
        clipboard(native).and_then(|cb| cb.get().file_list().map_err(|e| e.to_string()))
        && !paths.is_empty()
    {
        return ClipboardEvent::Files { request, paths };
    }
    // Some X11 file managers expose only text/uri-list through the ordinary text selection.
    let text_paths = clipboard(native)
        .and_then(|cb| cb.get_text().map_err(|e| e.to_string()))
        .map(|text| parse_uri_list(text.as_bytes()));
    match text_paths {
        Ok(paths) if !paths.is_empty() => ClipboardEvent::Files { request, paths },
        #[cfg(target_os = "linux")]
        Ok(_) => match last_error {
            Some(message) => ClipboardEvent::Failed { request, message },
            None => ClipboardEvent::Files {
                request,
                paths: Vec::new(),
            },
        },
        #[cfg(target_os = "linux")]
        Err(error) => match last_error {
            Some(message) => ClipboardEvent::Failed {
                request,
                message: format!("{error}; {message}"),
            },
            None => ClipboardEvent::Files {
                request,
                paths: Vec::new(),
            },
        },
        #[cfg(not(target_os = "linux"))]
        _ => ClipboardEvent::Files {
            request,
            paths: Vec::new(),
        },
    }
}

#[cfg(target_os = "linux")]
fn read_wayland_files() -> Result<Option<Vec<PathBuf>>, String> {
    use std::io::Read;
    use wl_clipboard_rs::paste::{ClipboardType, MimeType, Seat};

    let offered =
        match wl_clipboard_rs::paste::get_mime_types(ClipboardType::Regular, Seat::Unspecified) {
            Ok(offered) => offered,
            Err(
                wl_clipboard_rs::paste::Error::NoSeats
                | wl_clipboard_rs::paste::Error::ClipboardEmpty,
            ) => return Ok(None),
            Err(error) => return Err(error.to_string()),
        };
    let mut last_error = None;
    for mime in [
        "text/uri-list",
        "x-special/gnome-copied-files",
        "text/plain",
    ] {
        if !offered.contains(mime) {
            continue;
        }
        let (mut stream, selected) = match wl_clipboard_rs::paste::get_contents(
            ClipboardType::Regular,
            Seat::Unspecified,
            MimeType::Specific(mime),
        ) {
            Ok(pair) => pair,
            Err(error) => {
                last_error = Some(error.to_string());
                continue;
            }
        };
        if selected != mime {
            continue;
        }
        let mut bytes = Vec::new();
        if let Err(error) = stream.read_to_end(&mut bytes) {
            last_error = Some(error.to_string());
            continue;
        }
        let paths = if mime == "x-special/gnome-copied-files" {
            parse_gnome_copied_files(&bytes)
        } else {
            parse_uri_list(&bytes)
        };
        if !paths.is_empty() {
            return Ok(Some(paths));
        }
    }
    if let Some(error) = last_error {
        Err(error)
    } else {
        Ok(None)
    }
}

/// Decode GNOME's file clipboard form (`copy` or `cut` followed by a URI list).
pub fn parse_gnome_copied_files(bytes: &[u8]) -> Vec<PathBuf> {
    let Some(separator) = bytes.iter().position(|b| *b == b'\n') else {
        return Vec::new();
    };
    let (mode, rest) = bytes.split_at(separator);
    let uris = &rest[1..];
    if !matches!(mode.strip_suffix(b"\r").unwrap_or(mode), b"copy" | b"cut") {
        return Vec::new();
    }
    parse_uri_list(uris)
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
        if encoded_path.iter().any(|b| matches!(b, b'?' | b'#')) {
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
        let Ok(encoded) = std::str::from_utf8(encoded_path) else {
            continue;
        };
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn uri_list_decodes_spaces_accents_and_multiple_files() {
        let got =
            parse_uri_list(b"# generated list\r\nfile:///tmp/one%20file.mp3\r\nfile:///tmp/caf%C3%A9%20%23.wav\r\n");
        assert_eq!(
            got,
            vec![
                PathBuf::from("/tmp/one file.mp3"),
                PathBuf::from("/tmp/caf\u{e9} #.wav")
            ]
        );
    }

    #[test]
    fn uri_list_rejects_remote_and_malformed_entries() {
        let got = parse_uri_list(
            b"file://server/share.mp3\nfile:///tmp/%QQ.wav\nhttps://example.com/a.wav\n",
        );
        assert!(got.is_empty());
    }

    #[test]
    fn uri_list_accepts_localhost_and_decodes_control_and_hash_bytes() {
        let got = parse_uri_list(b"file://localhost/tmp/line%0Abreak%23.wav\n");
        assert_eq!(got, vec![PathBuf::from("/tmp/line\nbreak#.wav")]);
    }

    #[test]
    fn gnome_file_clipboard_decodes_uri_list_and_preserves_order() {
        let got = parse_gnome_copied_files(
            b"copy\nfile:///tmp/one%20file.wav\nfile:///tmp/two%20file.flac\n",
        );
        assert_eq!(
            got,
            vec![
                PathBuf::from("/tmp/one file.wav"),
                PathBuf::from("/tmp/two file.flac")
            ]
        );
        assert!(parse_gnome_copied_files(b"move\nfile:///tmp/a.wav\n").is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn uri_list_preserves_non_utf8_path_bytes() {
        use std::os::unix::ffi::OsStrExt;

        let got = parse_uri_list(b"file:///tmp/name%FF.wav\n");
        assert_eq!(got[0].as_os_str().as_bytes(), b"/tmp/name\xff.wav");
    }
}

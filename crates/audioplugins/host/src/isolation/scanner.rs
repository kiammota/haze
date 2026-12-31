// Copyright (C) 2026 Kiam Mota
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Haze.

//! Out-of-process isolated discovery and scanning for external plugins.
//!
//! Loading and enumerating third-party plugin binaries is one of the most frequent sources of
//! crashes and hangs in a DAW. Running discovery inside a disposable, timeout-bounded worker
//! ensures that unstable or corrupt plugins never crash Haze during scanning.

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use crate::{Descriptor, Format};

use super::protocol::{decode_descriptors, read_frame, MSG_ERROR, MSG_SCAN_RESULT};
use super::supervisor::ChildGuard;

/// Worker CLI flag for isolated library scanning.
pub const SCAN_ARG: &str = "--haze-plugin-scan";

/// Scans `path` for plugins of `format` inside a short-lived isolated worker process.
///
/// If the plugin binary segfaults, aborts, or hangs beyond `timeout`, the child is terminated
/// and an error is returned while the host process remains unaffected.
pub fn scan_library(
    format: Format,
    path: &Path,
    timeout: Duration,
) -> Result<Vec<Descriptor>, String> {
    scan_with_executable(&super::worker_executable()?, format, path, timeout)
}

fn scan_with_executable(
    exe: &Path,
    format: Format,
    path: &Path,
    timeout: Duration,
) -> Result<Vec<Descriptor>, String> {
    let deadline = Instant::now() + timeout;
    let mut child = Command::new(exe)
        .arg(SCAN_ARG)
        .arg(format.as_str())
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            format!(
                "cannot start {} scanner for {}: {e}",
                format.as_str(),
                path.display()
            )
        })?;

    let stdout = match child.stdout.take() {
        Some(s) => s,
        None => {
            let _ = child.kill();
            let _ = child.wait();
            return Err("plugin scanner stdout was not available".into());
        }
    };
    let stderr = child.stderr.take();
    let stderr_reader = stderr.map(|err| {
        std::thread::Builder::new()
            .name("haze-plugin-scan-err".into())
            .spawn(move || {
                use std::io::Read;
                let mut buf = Vec::new();
                let _ = err.take(4096).read_to_end(&mut buf);
                String::from_utf8_lossy(&buf).trim().to_string()
            })
    });

    let mut guard = ChildGuard(child);
    let (tx, rx) = mpsc::sync_channel(1);
    let reader = std::thread::Builder::new()
        .name("haze-plugin-scan-read".into())
        .spawn(move || {
            let mut stdout = stdout;
            let res = read_frame(&mut stdout);
            let _ = tx.send(res);
        })
        .map_err(|e| format!("cannot spawn scanner reader thread: {e}"))?;

    let collect_stderr =
        |handle: Option<std::io::Result<std::thread::JoinHandle<String>>>| -> String {
            handle
                .and_then(|r| r.ok())
                .filter(|h| h.is_finished())
                .and_then(|h| h.join().ok())
                .unwrap_or_default()
        };

    let frame = match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        Ok(Ok(frame)) => frame,
        Ok(Err(read_err)) => {
            // Check if the child exited with a signal or non-zero status.
            let status_note = match guard.0.try_wait() {
                Ok(Some(status)) => format!("scanner process terminated unexpectedly ({status})"),
                _ => format!("scanner channel closed: {read_err}"),
            };
            drop(guard);
            let _ = reader.join();
            let stderr_text = collect_stderr(stderr_reader);
            if !stderr_text.is_empty() {
                return Err(format!("{}: {status_note} — {stderr_text}", path.display()));
            }
            return Err(format!("{}: {status_note}", path.display()));
        }
        Err(_) => {
            drop(guard);
            // A plugin may have inherited the pipe in another process. Joining
            // the reader here could turn a bounded scan into an unbounded wait.
            drop(reader);
            let _ = collect_stderr(stderr_reader);
            return Err(format!(
                "{}: plugin scan timed out after {} ms",
                path.display(),
                timeout.as_millis()
            ));
        }
    };

    // A plugin can hang during library teardown after sending its result.
    // Apply the same deadline to process exit as to reading the result.
    let status = loop {
        match guard.0.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(
                    Duration::from_millis(5)
                        .min(deadline.saturating_duration_since(Instant::now())),
                );
            }
            Ok(None) => {
                drop(guard);
                let _ = collect_stderr(stderr_reader);
                return Err(format!(
                    "{}: plugin scanner did not exit within {} ms",
                    path.display(),
                    timeout.as_millis()
                ));
            }
            Err(error) => {
                return Err(format!(
                    "{}: cannot monitor plugin scanner: {error}",
                    path.display()
                ));
            }
        }
    };
    drop(guard);
    let _ = reader.join();
    let stderr_text = collect_stderr(stderr_reader);
    let (kind, payload) = frame;
    match kind {
        MSG_SCAN_RESULT if !status.success() => Err(format!(
            "{}: plugin scanner exited with {status}: {stderr_text}",
            path.display()
        )),
        MSG_SCAN_RESULT => decode_descriptors(&payload),
        MSG_ERROR => {
            let mut msg = String::from_utf8_lossy(&payload).into_owned();
            if !stderr_text.is_empty() && !msg.contains(&stderr_text) {
                msg.push_str(" (");
                msg.push_str(&stderr_text);
                msg.push(')');
            }
            Err(msg)
        }
        other => Err(format!("unexpected plugin scanner response {other}")),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;

    #[test]
    fn scanner_deadline_covers_exit_after_a_result() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "haze-scan-exit-test-{}-{nonce}",
            std::process::id()
        ));
        // Send a complete control frame, then simulate a hung plugin destructor.
        let mut script = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o700)
            .open(&path)
            .unwrap();
        script.write_all(b"#!/bin/sh\nprintf 'HZPI\\001\\000\\167\\000\\000\\000\\000\\000'\nexec sleep 10\n").unwrap();
        drop(script);
        let result = scan_with_executable(
            &path,
            Format::Clap,
            Path::new("test.clap"),
            // Allow the shell to start on a busy CI runner before testing its hung exit.
            Duration::from_secs(2),
        );
        let _ = std::fs::remove_file(&path);
        let error = result.unwrap_err();
        assert!(error.contains("did not exit"), "{error}");
    }
}

// Copyright (C) 2026 ItsAlphaNeon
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
use std::time::Duration;

use crate::{Descriptor, Format};

use super::protocol::{decode_descriptors, read_frame, MSG_ERROR, MSG_SCAN_RESULT};
use super::supervisor::ChildGuard;

/// Worker CLI flag for isolated library scanning.
pub const SCAN_ARG: &str = "--haze-plugin-scan";

/// Scans `path` for plugins of `format` inside a short-lived isolated worker process.
///
/// If the plugin binary segfaults, aborts, or hangs beyond `timeout`, the child is terminated
/// and an error is returned while the host process remains unaffected.
pub fn scan_library(format: Format, path: &Path, timeout: Duration) -> Result<Vec<Descriptor>, String> {
    let exe = super::worker_executable()?;
    let mut child = Command::new(exe)
        .arg(SCAN_ARG)
        .arg(format.as_str())
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot start {} scanner for {}: {e}", format.as_str(), path.display()))?;

    let stdout = match child.stdout.take() {
        Some(s) => s,
        None => {
            let _ = child.kill();
            let _ = child.wait();
            return Err("plugin scanner stdout was not available".into());
        }
    };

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

    let frame = match rx.recv_timeout(timeout) {
        Ok(Ok(frame)) => frame,
        Ok(Err(read_err)) => {
            // Check if the child exited with a signal or non-zero status.
            let status_note = match guard.0.try_wait() {
                Ok(Some(status)) => format!("scanner process terminated unexpectedly ({status})"),
                _ => format!("scanner channel closed: {read_err}"),
            };
            drop(guard);
            let _ = reader.join();
            return Err(format!("{}: {status_note}", path.display()));
        }
        Err(_) => {
            drop(guard);
            let _ = reader.join();
            return Err(format!(
                "{}: plugin scan timed out after {} ms",
                path.display(),
                timeout.as_millis()
            ));
        }
    };

    let _ = guard.0.wait();
    drop(guard);
    let _ = reader.join();

    let (kind, payload) = frame;
    match kind {
        MSG_SCAN_RESULT => decode_descriptors(&payload),
        MSG_ERROR => Err(String::from_utf8_lossy(&payload).into_owned()),
        other => Err(format!("unexpected plugin scanner response {other}")),
    }
}

# HazeLog

## Overview

`hazelog` is the shared textual logging crate at `crates/shared/hazelog`. It has no dependency on the audio engine, UI,
or plugin-host implementation. Components can use `hazelog::{trace, debug, info, warn, error}!` or the structured
`hazelog::event!` macro.

## Configuration

The global logger must be initialized before real-time audio starts. `HAZE_LOG` sets the minimum level (`TRACE`,
`DEBUG`, `INFO`, `WARN`, `ERROR`, or `OFF`; default `INFO`) and `HAZE_LOG_FILE` overrides the destination. Otherwise,
events are appended to `Logs/haze.log` in Haze's user directory. Files rotate at 8 MiB, retaining one previous file.
Long-running child processes can call `hazelog::init_process("label")` to use a PID-suffixed file derived from the same
configured base path, avoiding concurrent writers and rotations while preserving process identity in each event.

## Runtime behavior

Producers format into a fixed-size stack buffer and use a bounded lock-free queue. A full queue drops the newest event;
the writer records the dropped count. File creation, rotation, formatting, and writes happen only on the writer thread.
## Event fields

Events include a nanosecond UTC timestamp, process name and ID, hashed thread ID, severity, category, optional plugin
instance/task IDs, and a bounded message. Before initialization, logs are dropped rather than lazily starting a thread
on an arbitrary caller. The audio capture ring and the specialized panic report remain separate: they have different
payload and crash-time guarantees.

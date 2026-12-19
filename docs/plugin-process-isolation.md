# CLAP process isolation

## Overview

Haze keeps built-in CLAP plugins and the existing VST hosts in-process. Third-party CLAP plugins discovered by the
plugin scan are hosted in a child process by default. Set `HAZE_CLAP_IN_PROCESS=1` before launching Haze to opt into
the previous in-process CLAP host. A helper is the same executable as its parent, started with the private
`--haze-clap-worker` arguments; the Haze, `haze-play`, and `haze-render` entry points dispatch that mode before normal
startup.

## Thread and failure boundaries

The helper's main thread loads the CLAP library, creates the instance, activates it, restores/saves state, updates
parameters, and calls `idle`. This preserves the host's CLAP main-thread contract; the host does not move these calls
to an arbitrary worker thread. A separate helper audio thread enters `engine::parallel::AudioScope` and processes
audio and events. It may be delayed by a plugin or by the helper's control thread, but the Haze audio callback never
waits for that thread.

The parent submits blocks into fixed-size shared-memory slots and consumes only completed blocks. If no corresponding
output is ready after the pipeline delay, an instrument produces silence and an effect passes its input through.
Queues and slot counts are bounded; full queues drop work and increment counters. A supervisor watches child exit,
control-operation deadlines, heartbeats, and blocks stuck in processing. A failed helper is terminated as a process,
its plugin instance is marked stopped, and a lifecycle error is logged. The existing project-owned plugin state is
kept in the parent and is not cleared when the child stops.

## IPC v1

Control traffic uses stdin/stdout pipes and frames containing the `HZCP` magic, protocol version, message kind,
payload length, and payload. The current commands cover activation, load state, save state, parameter changes, and
shutdown. Responses carry initial/activation metadata, acknowledgements, state snapshots, errors, and heartbeats.
Payloads are capped at 64 MiB. Standard output is reserved for protocol frames.

Audio uses a file-backed mapping in the user's temporary directory, created with a unique name and restricted
permissions where the platform supports them. Its `HZCLAP01` header includes a protocol version, shutdown and
diagnostic counters, and eight slots. Each slot has a sequence/frame number, sample rate, transport, bounded event
array, four input channels, and sixteen output channels. Atomic slot states transfer ownership between parent and
helper; audio is not serialized through the control pipe. A 512-frame base delay is reported to the engine and grows
for larger blocks. Events beyond the fixed per-block capacity and blocks without a free slot are dropped rather than
blocking audio.

Control callbacks run only in the helper. The parent-side proxy's audio methods only copy to/from the shared mapping,
update atomics, and return a bounded fallback; they do not wait on a control response. The helper is supervised with
a 30-second control deadline and 5-second heartbeat/audio-stall deadlines. These deadlines terminate the helper; they
cannot interrupt a callback inside the parent process.

## HazeLog

The parent and each helper use the shared `hazelog` crate. Helpers use distinct PID-suffixed log files based on the
configured Haze log path to avoid concurrent file rotation/writes; the structured records include process and thread
identifiers so events can be correlated. See [HazeLog](./hazelog.md) for levels, queue behavior, and configuration.

## Current limitations

This is an initial CLAP hosting path, not a complete isolation product. Native plugin editor windows are not embedded
or proxied; opening an isolated editor returns an explanatory error. A stopped plugin is reported and can be retried
by reopening the project, but there is not yet a per-instance restart control. State restoration is acknowledged by
the helper, while project saves return the parent's most recently cached state snapshot; the host trait is synchronous,
so a fresh snapshot is not awaited on the UI thread if the helper is unresponsive. VST2/VST3 isolation, recovery
policies, and latency/overrun telemetry in the UI remain future work. The `reagge.flp` Vital hang was exercised:
three helper processes loaded and activated Vital, then stopped responding during state restoration; Haze terminated
them at the 30-second control deadline and continued answering its headless control endpoint. Successful Vital state
restoration/audio playback and the broader simulated crash/disconnect test matrix remain unverified.

The shared-memory ABI and control frame version must be incremented when their layouts or semantics change. The
current tests cover frame validation, mapping initialization, transport conversion, audio fallbacks, the CLAP host, and
HazeLog; they do not establish compatibility with every third-party CLAP implementation or prove recovery from every
class of plugin failure.

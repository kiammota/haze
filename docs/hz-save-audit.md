# HZ incremental save audit

Status: implementation audit

## Overview

This audit describes the incremental HZ save path and compares its behavior with the previous synchronous writer.

## Current before/after summary

Before this implementation, `save_to` called the synchronous project writer on the interface thread:

```text
save_to
  -> write_project
  -> write_with
  -> project_io::write_in
  -> FLP apply/create
  -> HZ serialization
  -> Zstandard/FLAC compression
  -> SHA-256/CRC32
  -> atomic temporary-file write
```

The result was not incremental in the UI thread: every HZ save reconstructed the project chunk, compact
caches, plugin indexes, asset indexes and ZIP container. Chunk names and hashes were available for
deduplication metrics, but payload bytes were recompressed and copied into a new container.

## Implemented logical reuse

The HZ writer now:

- compares each chunk's SHA-256 with the existing HZ index;
- loads unchanged payload bytes from the existing container;
- writes unchanged payload bytes back without recompressing or reserializing them;
- reports `rewritten_chunks` and `reused_chunks`;
- preserves compact-cache `source_sha256`;
- validates cache byte layout and finite floats;
- creates a `.hz.bak` before replacing a valid file.

This is incremental serialization and compression reuse. It is not append-only or a physical
fixed-region ZIP updater.

## Physical writing

The current ZIP/ZIP64 container still has to be rebuilt for the updated central directory and local
headers. Therefore:

- unchanged payload bytes are reused;
- the ZIP container is still physically rewritten;
- bytes for changed chunks are written normally;
- append-only growth and automatic compaction are not implemented.

This limitation is compatible with HZ v1/v2 and does not change the container format.

## Snapshot and concurrency

Release builds capture a `SaveSnapshot` and spawn `haze-project-save`.

The snapshot contains:

- revision;
- target path;
- cloned project/model state;
- existing FLP file, if one exists;
- Haze UI events;
- resolved sample source paths.

The worker performs:

- FLP apply/create;
- compact index derivation;
- plugin-state derivation;
- asset reads;
- compression and hashing;
- HZ ZIP writing;
- atomic replacement.

The UI is not joined or blocked by the worker. Results return through a bounded `mpsc` channel.
A second save request while one is active replaces only the pending target/revision slot; it does not
create an unlimited queue.

The snapshot revision is compared to the current save revision on completion. If editing happens
during the write, the revision differs and the UI remains unsaved until the newer snapshot completes.

## UI indicator

The main window paints a compact non-modal status near the lower-right corner for:

- preparing snapshot;
- serializing changes;
- compressing chunks;
- writing file;
- verifying integrity;
- completed;
- failure.

No modal loading panel is used for project saving. The indicator does not capture mouse or keyboard
input. It has no invented percentage: the save stages are indeterminate.

## Dirty tracking limitations

Current dirty tracking is by project revision/activity, not yet by exact component (patterns,
playlist, mixer, plugin state, metadata and assets). The HZ writer reuses chunks by content hash,
but there is not yet a complete per-subsystem dirty map. This means a save may still build derived
caches and indexes even if a future component-level tracker could avoid it.

## Test coverage

Validated:

- HZ HZ v1/v2 round-trip;
- incremental unchanged chunks;
- canonical VarInt and cache validation;
- FLAC embedding metadata;
- snapshot HZ execution outside the session;
- Haze executable build.

Not yet a complete benchmark or real-large-project corpus for this implementation.

## Remaining work

- exact component dirty tracking;
- per-component serialization and cache invalidation;
- append-only or region-reuse ZIP physical layout;
- autosave and save-copy routing through the same worker;
- real progress fractions measured per stage;
- UI completion timeout/flicker policy;
- real-project and large-file benchmarks;
- worker cancellation and disk-failure injection tests.

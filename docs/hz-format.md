# HZ project format

HZ is Haze's native project container. Files use the `.hz` extension and must contain the internal manifest magic
`HAZE-HZ`.

## Container

HZ v1/v2 use ZIP/ZIP64-compatible entries and the ZIP central directory as the random-access index. Entry decompression
is independent. HZ v2 uses Zstandard for chunks at least 256 bytes when Zstandard is smaller than stored data plus
its framing overhead; small chunks remain stored. The container and each chunk have bounded entry, file, and
decompressed sizes.

HZ v2 also indexes `model/patterns.hzn` and `model/automations.hza` for compact access. These chunks carry exact
musical values using delta positions and VarInt/ZigZag encoding; they do not replace the compatibility
`project.hzm` chunk, which remains authoritative for unmodified FLP semantics and unknown payload preservation.

## WAV assets

When an asset is a PCM WAV file, HZ v2 may encode it losslessly as FLAC and store channel count, sample rate and
bits per sample in `assets/index.json`. The physical entry is named by SHA-256 and deduplicated. If conversion fails,
the original bytes remain preserved as `codec=original`.

## Portability and binary contract

HZ integers in indexes and compact binary chunks are written little-endian. Compact IEEE-754 floating-point values
must be finite; NaN and infinity are rejected where decoded. Strings are UTF-8 and entry names use `/` separators
only. Entry names are never interpreted as native filesystem paths, and traversal or absolute names are rejected.

CRC32 detects accidental payload corruption; SHA-256 identifies chunk content. Neither provides authentication:
an attacker who can modify a file can also replace or recompute integrity metadata.

Plugin states and assets remain opaque. Container validation does not make third-party plugin state safe to execute;
plugins may contain vulnerabilities independent of HZ validation.

## Implementation modules

The HZ crate separates format constants, limits, explicit endian readers, CRC/SHA helpers, Zstandard handling,
typed errors and container implementation. The public `lib.rs` remains the compatibility facade for Haze.

Core entries:

- `manifest.json`: magic, format version, Haze version, project ID, PPQ and initial BPM.
- `project.hzm`: Haze's compatibility-preserving project chunk for HZ v1.
- `plugins/index.json`: plugin instance metadata.
- `plugins/<sha256>.state`: deduplicated opaque plugin states.
- `assets/index.json`: external source-path to content-hash mappings.
- `assets/<sha256>.bin`: deduplicated asset payloads.
- `index.json`: central chunk metadata with type, version, sizes, codec and CRC/SHA.

V1 intentionally keeps the existing Haze/FLP project model in `project.hzm`, preserving every wrapper record and
unknown FLP event already retained by the parser. This makes the first HZ implementation lossless for existing Haze
projects and FLP imports; it is not yet a wholly independent hierarchical `.hzm` model. A future format version can
replace `project.hzm` without changing or discarding unknown entries.

## Integrity and limits

The reader validates the manifest and index, entry names, entry count, chunk sizes, total size, project chunk size,
SHA-256 and CRC32. Malformed or unsupported chunks fail with a precise container error. Unknown chunks present in a
HZ container are preserved during read/write operations.

## Plugin states

Plugin states remain opaque where their format or wrapper is unknown. Metadata identifies plugin ID, format, name,
vendor and SHA-256. Raw bytes are never interpreted, converted or truncated before storage. VST3 and VST2 parsers
preserve unknown wrapper chunks instead of treating a chunk kind they do not recognize as whole-state corruption.

## Lemon migration

The legacy `.lemon` extension remains readable for migration compatibility. Opening a legacy project does not
overwrite or rename it. Saving it uses `.hz`; `.lemon` is not the default save extension or a current user-facing format.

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
Each compact cache chunk SHOULD record `source_sha256`: SHA-256 of `project.hzm` at derivation time. A reader MUST
treat the cache as disposable and discard or regenerate it when this hash differs. `project.hzm` remains the source
of truth.

## WAV assets

When an asset is a PCM WAV file, HZ v2 may encode it losslessly as FLAC and store channel count, sample rate and
bits per sample in `assets/index.json`. The physical entry is named by SHA-256 and deduplicated. If conversion fails,
the original bytes remain preserved as `codec=original`.

`lossless` means identical integer PCM sample values after decoding, not byte-for-byte identity of the WAV container.
WAV-only chunks such as `smpl`, `cue`, `bext`, or `LIST` are not required to survive conversion because HZ currently
stores assets independently of FLP sample metadata. The original SHA-256 is retained in `original_sha256`, and the
physical FLAC SHA-256 is retained in `sha256`. IEEE-754 32-bit floating-point WAV inputs MUST remain
`codec=original`; FLAC PCM conversion is not attempted for them.
Absolute source paths are currently preserved for project reopening; a future portable/export mode SHOULD offer
either relative paths or metadata removal rather than silently rewriting the existing Haze project.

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

## ZIP and external tooling

HZ v2 stores Zstandard payloads using ZIP-independent framing inside ZIP entries. Standard ZIP readers that do not
implement method 93 may report such entries as unsupported. This is a compatibility limitation, not a Haze container
error. For maximum interoperability, an external Zstandard implementation must be used or the payload must remain
`stored`.

The reader validates that local headers, central-directory headers and entry names agree, rejects duplicate and
case-ambiguous names, rejects overlapping data ranges, and applies a maximum decompression expansion ratio. It also
rejects absolute, traversal, reserved Windows names and names containing control characters.

## Manifest and plugin metadata

`manifest.json` MUST contain `magic`, `format_version`, `haze_version`, `project_id`, `ppq`, and MAY contain
`bpm`. HZ v2 MAY also contain `min_reader_version`, `required_features`, and `optional_features`. Unknown required
features MUST cause a clear rejection; unknown optional features MUST NOT prevent opening core project data.
`project_id` is a stable logical identifier, not a claim of UUID syntax in v1/v2; "Save As" MUST define whether it
keeps or creates a new identifier.

`plugins/index.json` SHOULD contain `plugin_id`, `format`, `name`, `vendor`, `version`, `architecture`, and `sha256`.
Version and architecture are diagnostic metadata; they do not identify executables and MUST NOT cause HZ to load a
library. If a plugin is missing, Haze SHALL preserve the opaque state and report it as unavailable.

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

## Compact binary record layout

All compact HZ integers are little-endian. Unsigned VarInts use base-128 unsigned LEB128: low 7 bits first, the
high bit set when another byte follows. ZigZag signed integers use `((value << 1) ^ (value >> 63))`; values are then
unsigned VarInts. Temporal deltas are ZigZag differences of the absolute position or beat.

`model/patterns.hzn` MUST begin with ASCII `HZNOTES1`, followed by the VarInt pattern count. Each pattern record is:
pattern number `u16` little-endian, name-length VarInt, UTF-8 name, note-count VarInt, then note records. Each note
record has ZigZag position delta, ZigZag length, ZigZag channel, ZigZag key, then `fine_pitch`, `release`, `pan`,
`velocity`, `mod_x`, `mod_y` as u8, flags u16 little-endian, group u8, unk14 u16 little-endian, and repeat u8.

`model/automations.hza` MUST begin with ASCII `HZAUTO01`, followed by the VarInt automation count. Each automation
record is channel u16 little-endian, target-count VarInt, target u32 little-endian values, point-count VarInt, then:
beat-delta f64 little-endian, value f64 little-endian, tension f32 little-endian, mode u8, flag u8. All IEEE-754
values MUST be finite. This layout is an optimization cache and MUST NOT be authoritative over `project.hzm`.

Known little-endian fixture:

- `0x1234` u16 = `34 12`
- `0x12345678` u32 = `78 56 34 12`
- ZigZag -1 = VarInt `01`
- ZigZag 1 = VarInt `02`

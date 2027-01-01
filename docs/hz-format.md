# HZ v2 Project Format

Status: normative

## Overview

`HZ v2` is Haze's native project container. The file extension MUST be `.hz`. A conforming reader MUST
be able to reject malformed containers with a precise error and MUST NOT execute plugin state or
executable metadata found in the file.

The keywords MUST, MUST NOT, REQUIRED, SHALL, SHOULD, SHOULD NOT, MAY and OPTIONAL are normative.
The reference schemas are in `schemas/hz-v2/`. Golden binary vectors are in
`vectors/hz-v2.md`.

## 1. Design authority

1. `project.hzm` contains the versioned native Haze project and application settings.
2. Embedded assets and plugin states are data and must not execute when a container is inspected.
3. Metadata is descriptive and does not change the musical model.

## 2. Container

An HZ file MUST be a ZIP or ZIP64-compatible container.

The first entry SHOULD be `manifest.json`, stored without compression. This entry MUST NOT contain
binary payloads and SHOULD permit identification before other entries are interpreted.

The writer SHALL use this entry order:

1. `manifest.json`
2. `index.json`
3. `meta/*`
4. `model/*`
5. `plugins/*`
6. `assets/*`
7. unknown entries in their original order

This order is a SHOULD for interoperability and reproducibility, not a requirement for the reader.

### 2.1 Entry names

Entry names MUST:

- be valid UTF-8;
- use `/`, never `\`, as a separator;
- be relative;
- contain no control character;
- contain no traversal component;
- contain no trailing space or period;
- contain no reserved Windows device name;
- contain no colon in a path component;
- normalize to NFC for comparison.

Readers MUST reject duplicate names after Unicode NFC normalization and case-insensitive comparison.
On systems with case-insensitive filesystems, entries differing only in case MUST be treated as
ambiguous duplicates.

### 2.2 Fixed timestamps and deterministic output

ZIP entry timestamps SHOULD be fixed to 1980-01-01 UTC. Real save and edit times MUST be stored in
`meta/timeline.json`, not in ZIP timestamps.

A conforming writer SHALL produce byte-identical output when given the same project, assets, plugin
states and metadata, and SHALL use fixed entry order and fixed ZIP timestamps.

The SHA-256 of `project.hzm` is computed over its decompressed bytes.

### 2.3 Encoding

ZIP method 93 (Zstandard) and ZIP method 0 (stored) are supported container encodings. HZ v2 SHOULD
store Zstandard payloads in ZIP-independent Zstandard frames inside method 0 entries. The physical ZIP
entry codec SHALL remain `stored`; the codec SHALL be declared by `index.json`.

This design permits standard ZIP readers to open the container even though they may not decode
Zstandard payloads. An external ZIP reader SHALL NOT be assumed to understand Zstandard payloads.

The Zstandard frame window MUST NOT exceed 64 MiB. External dictionaries MUST NOT be used. The reader
MUST use the final declared frame size or chunk `uncompressed_size` as a hard decompression bound,
whichever is smaller.

Chunks smaller than 256 bytes MUST remain stored. Stored chunks SHOULD be used unless Zstandard bytes
plus framing are smaller than the original bytes plus 16 bytes.

### 2.4 Atomic writing

Writers MUST:

1. write a complete container to a temporary file in the target directory;
2. flush and fsync the temporary file;
3. close the file and reread it for structural validation;
4. rename the previous file to `.hz.bak`, preserving at most one backup;
5. atomically rename the temporary file to the target path;
6. restore the previous file if the final rename fails.

A backup is a single generation. On opening a corrupt target, Haze SHALL offer the backup first.

## 3. Required and optional limits

Implementations MUST enforce these limits:

| Resource | Limit |
|---|---:|
| ZIP entries | 100,000 |
| file size | 2 GiB |
| model/project chunk | 256 MiB |
| uncompressed chunk | 512 MiB |
| total decompressed data | 2 GiB |
| metadata JSON file | 1 MiB |
| `meta/` total | 16 MiB |
| asset | 4 GiB |
| entry name | 255 bytes |
| plugin instance count | 4096 |
| asset count | 4096 |
| Zstandard expansion | 200:1 |

Assets containing audio samples are exempt from the compression-expansion ratio check.

A limit violation MUST reject the container or chunk. A reader MUST NOT allocate based on attacker-
controlled counts before validating those counts against remaining bytes.

## 4. ZIP integrity

Before project parsing, a reader SHALL:

- validate the End of Central Directory and central directory bounds;
- verify that ZIP64 and 32-bit offsets agree;
- verify local and central entry names;
- verify local and central compression methods and data lengths;
- verify local/central CRC metadata when present;
- reject duplicate, NFC-ambiguous and case-ambiguous names;
- reject absolute and traversal names;
- reject reserved device names and control characters;
- reject overlapping entry data ranges;
- reject entries whose data ranges enter central-directory or End of Central Directory data;
- reject more than 100,000 entries;
- reject decompression output beyond declared and absolute limits.

CRC32 SHALL detect accidental payload corruption. SHA-256 SHALL identify content. Neither provides
authentication. An attacker who can modify a file can also replace integrity metadata.

## 5. Manifest

`manifest.json` MUST conform to `schemas/hz-v2/manifest.schema.json`.

Required fields:

- `magic`: exactly `HAZE-HZ`;
- `format_version`: integer `1` or `2`;
- `haze_version`: UTF-8 Haze version;
- `project_id`: string of 1 to 64 characters matching `[A-Za-z0-9_-]+`;
- `ppq`: positive integer.

Optional fields:

- `bpm`: positive finite number. It is diagnostic only and SHALL be named `bpm_hint`; the writer MUST
  NOT treat it as authoritative musical state.
- `min_reader_version`;
- `required_features`;
- `optional_features`.

Unknown required features MUST cause rejection. Unknown optional features MUST NOT prevent opening core
project data.

`project_id` SHALL use lowercase UUIDv4 text when Haze creates a new project. Readers SHOULD accept any
valid `[A-Za-z0-9_-]` string up to 64 characters for forward compatibility.

Saving the same project SHALL preserve `project_id` and increment `revision`. Save As and export for
collaboration SHALL create a new `project_id`, set `lineage.derived_from` to the source project ID, and
reset `revision` to `1`.

## 6. Central index

`index.json` MUST conform to `schemas/hz-v2/index.schema.json`.

Each chunk entry MUST contain:

- `name`;
- `kind`;
- `version`;
- `compressed_size`;
- `uncompressed_size`;
- `crc32`;
- `sha256` for non-empty payloads;
- `codec`;
- optional `source_sha256`.

The index SHALL be validated independently of the ZIP central directory. The reader MUST verify:

- chunk name safety;
- declared sizes;
- CRC32;
- SHA-256;
- codec support;
- the presence of `project.hzm`;
- index-to-ZIP entry correspondence;
- no duplicate index names.

Unknown chunks SHALL be preserved. Unknown optional features SHALL not prevent opening.

## 7. Native project payload

`project.hzm` starts with the eight bytes `HAZEPRJ\0`, followed by a
little-endian 32-bit payload version. Version 1 contains the Haze project model
followed by application settings, encoded with the Postcard 1 wire format using
variable-length integers and little-endian floating-point values. The authoritative layout is defined by
the versioned Rust types in `hz`. Changes to their serialized layout require a
new payload version.

The decoder rejects unknown versions, invalid signatures, truncated data and
trailing bytes. It applies the project chunk size limit. Recognized automation
targets are stored by their semantic variant. Unknown targets retain their
original address. Plugin state remains opaque.

## 8. External FLP files

The native payload contains no FLP event stream. `flpcompat` uses OpenFLP to
read external FLP files and maps the supported data to the Haze model. Saving
an imported project writes a new HZ payload. Legacy FLP-based HZ payloads are
not migrated.

## 9. Assets

Asset entries SHALL use:

```text
assets/<original_sha256>.<extension>
```

The original SHA-256 SHALL identify the source asset and remain stable if a FLAC encoder changes.
The physical payload SHA-256 SHALL be stored in `assets/index.json`.

Integer PCM WAV input SHALL be converted to FLAC only when:

- bits per sample are exactly 16 or 24;
- channel count is from 1 through 8;
- sample format is integer;
- the WAV layout and format are unambiguous.

`WAVE_FORMAT_EXTENSIBLE` with an unusual channel mask, float WAV, 8-bit WAV, 32-bit integer WAV,
unknown WAV layout and any conversion uncertainty SHALL use `codec=original`.

Decoded FLAC PCM SHALL be compared sample-for-sample with the original PCM. Conversion SHALL be accepted
only if all decoded samples are identical. Otherwise, the original bytes SHALL be stored and the
`original` codec SHALL be used.

FLAC "lossless" means identical integer PCM sample values. It does not imply preservation of WAV-only
container chunks such as `smpl`, `cue`, `bext`, or `LIST`.

Physical extensions SHALL be `.flac`, `.wav` or `.raw`. The actual codec SHALL come from
`assets/index.json`, not the extension.

`assets/index.json` MUST conform to `schemas/hz-v2/assets-index.schema.json`.

Asset rows SHALL contain:

- `portable_name`;
- `relative_path` when applicable;
- `source_path` only in the private namespace;
- `embedded`;
- `codec`;
- `sha256`;
- `original_sha256`.

Local saves SHALL preserve private source information. `collab` and `release` exports SHALL remove
`source_path`. Export SHALL default to `collab`.

Missing or corrupt assets SHALL not block opening. Haze SHALL mark the asset as missing and preserve
its index entry.

## 10. Plugin metadata

`plugins/index.json` SHALL conform to `schemas/hz-v2/plugins-index.schema.json`.

Plugin entries SHALL include:

- `plugin_id`;
- `format`;
- `name`;
- `vendor`;
- `version`;
- `architecture`;
- `sha256`.

`sha256` identifies opaque plugin state. `version` and `architecture` are diagnostic only.
Haze SHALL NOT use them to infer executable paths or automatically load libraries.

Plugin state is opaque and SHALL be stored without interpreting or truncating it. Opening an unknown
`.hz` SHALL offer an option to open without loading plugins. Haze SHALL NEVER install or download a
plugin referenced by the file.

Missing plugins SHALL preserve their opaque state and be marked unavailable.

## 11. Metadata

All JSON files in `meta/` SHALL:

- be UTF-8;
- contain `schema` and `schema_version`;
- reject duplicate JSON keys;
- preserve unknown fields in memory and reserialize them unless an export profile explicitly removes
  private fields;
- use NFC text normalization;
- use valid UTF-8.

Absent fields mean unknown. JSON `null` means intentionally empty.

The v2.0 metadata entries are:

- `meta/project.json`
- `meta/people.json`
- `meta/timeline.json`
- `meta/software.json`
- `meta/history.json`
- `meta/content.json`
- `meta/rights.json`
- `meta/privacy.json`
- `meta/notes.md`
- `meta/custom/<reverse-domain-name>.json`

The associated schemas are under `schemas/hz-v2/`.

Strings SHALL be limited to 4096 UTF-8 bytes unless a schema declares 64 KiB. Languages SHALL use BCP
47 tags. SPDX/CC license identifiers SHALL be used where applicable.

### 11.1 Privacy

Haze SHALL NOT write hostname, OS username, MAC address, IP address, hardware serial number or software
license keys without a separate, explicitly opt-in support artifact.

An OS description SHALL contain only family, version, architecture and locale in `shared` metadata.
Audio-device details are private.

### 11.2 Export profiles

| Profile | Behavior |
|---|---|
| `full` | Personal backup; private fields retained |
| `collab` | Private fields removed; default export profile |
| `release` | Private fields and detailed history removed |

### 11.3 Dates and edit time

Dates SHALL use RFC 3339 UTC with `Z`. When an offset is known, `utc_offset_minutes` and an IANA
`timezone` SHALL be included as descriptive fields.

`total_edit_seconds` SHALL count active editing only. Inactivity greater than five minutes SHALL not
count.

`history.saves` SHALL contain at most 64 entries; older entries SHALL be discarded.

Every save-history entry SHALL contain the SHA-256 of the decompressed `project.hzm` for that revision.

## 12. Sharing

Saving SHALL preserve `project_id` and increment `revision`.

Save As and "Export for Collaboration" SHALL create a new `project_id`, set lineage to the source
project and reset revision.

On receiving a file with the same `project_id` and incompatible save history, Haze SHALL report
divergent versions and offer "Open as Copy". Haze SHALL NOT overwrite the local copy automatically.

People and credit entries SHALL merge by stable `id`, not by wholesale JSON replacement.

Plugin versions and architectures SHALL be diagnostic only. A different plugin version SHALL warn and
SHALL NOT block opening.

FLP import reports compatibility and conversion warnings to the caller.

## 13. Failure policy

| Condition | Required behavior |
|---|---|
| invalid container | reject with precise error |
| invalid manifest or index | reject |
| unknown required feature | reject |
| corrupt `project.hzm` | reject; offer `.hz.bak` |
| invalid metadata JSON | open; preserve original bytes; warn |
| unknown optional feature/chunk | open; preserve |
| missing/corrupt asset | open; mark unavailable; preserve index |
| missing plugin | open; preserve opaque state; mark unavailable |

## 14. Version compatibility

The container and native payload have separate versions. A reader rejects
unsupported required features and native payload versions. FLP-based HZ
payloads and legacy `.lemon` projects are not migrated by the native decoder.
External `.flp` files are imported through OpenFLP according to the supported
version policy in `flpcompat`.

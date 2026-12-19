# HZ / FLP fidelity audit

## Overview

This audit records which FLP and HZ data the current readers and writers preserve, including known loss boundaries.

## Container preservation

The FLP container parser preserves chunk order, raw header payloads, raw unknown chunks and trailing bytes. Unknown
event IDs are parsed as the FLP event kind and kept verbatim, including non-minimal variable-length prefixes when
they remain valid.

When a model edit is applied, `flp::project::apply` updates only structures represented by the model and reuses the
original serialized bytes of unchanged structures where the implementation supports it. Unknown event and record
bytes are retained rather than replaced with inferred values.

## HZ v2 preservation

HZ v2 stores the compatibility FLP bytes in `project.hzm`. It also stores:

- opaque plugin wrapper states and plugin metadata;
- opaque assets and their original source path;
- a compact notes index for partial/random access;
- an HZ index with SHA-256 and CRC32 metadata;
- unknown ZIP chunks and unrecognized HZ entries when a current reader can validate them.

Unknown plugin wrapper records remain in the wrapper payload. Unknown FLP chunks and trailing bytes remain in
`project.hzm`. Unknown model fields are not invented or mapped to a semantic Haze value.

## Known loss boundaries

The Haze model explicitly reports structures not retained or not implemented by the project writer. A semantic change
to an understood structure is only written by the corresponding model field. Unsupported structures are preserved
opaqely when the original FLP parser has not interpreted them.

HZ v2 does not claim semantic reconstruction of data that Haze cannot identify. Binary preservation is the guarantee;
semantic equivalence applies only to structures that Haze reads into the model and serializes back.

## Round-trip validation

The FLP crate test suite verifies:

- unknown event IDs;
- unknown wrapper records;
- unknown chunks and trailing bytes;
- non-minimal length prefixes;
- unmodified container byte reproduction;
- plugin wrapper unknown-record retention.

The current machine run recorded:

- FLP crate unit tests: 123 passed.
- FLP integration tests: 24 passed, 1 ignored.
- HZ feature tests: 7 passed.

The 8 MiB synthetic benchmark produced a 2,768-byte HZ file, with 22 ms write and 28 ms read time on this machine.
It is a synthetic benchmark, not a representative project-size or real-FLP measurement.

# Haze projects

## Overview

The `hz` crate owns the native `.hz` container and project payload.

## Modules

- `models/` is the shared project model, organized by musical domain.
- `src/encoder/` and `src/decoder/` encode and decode the versioned native payload.
- `src/document.rs` defines the payload signature, version and document.
- `src/settings.rs` stores application settings alongside the project.
- The remaining modules handle archive integrity, embedded assets, metadata and recovery.

The native payload uses the Haze model directly. External FLP import is handled by
[`flpcompat`](../flpcompat/README.md). Older FLP-based HZ payloads are rejected.

See the [HZ format specification](../../../docs/hz-format.md).

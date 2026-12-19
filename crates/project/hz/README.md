# `hz` (`project/hz`)

## Overview

The HZ crate reads and writes Haze's native project container. It stores project data, assets, and opaque entries in a versioned archive.

## Responsibilities

- Validate archive layout, entry names, checksums, and format limits before reading project content.
- Preserve opaque entries and embedded assets when the format permits their retention.
- Read and write the project manifest, index, and binary data used by HZ projects.

## References

See the [HZ v2 format specification](../../../docs/hz-format.md) and [fidelity audit](../../../docs/hz-fidelity-audit.md) for compatibility details.

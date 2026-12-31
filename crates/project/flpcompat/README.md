# `flp` (`project/flp`)

## Overview

OpenFLP parses external FL Studio projects. This crate converts its typed data to the Haze project model and retains the native project codec for HZ saves and older Haze projects.

## Responsibilities
- Convert OpenFLP project data to `project/model` types.
- Preserve opaque events and plugin state for native project saves.
- Read and write Haze’s FLP-based native project representation.

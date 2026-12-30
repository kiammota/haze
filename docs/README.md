# Haze documentation

## Overview

This index links to the main references for using, developing, and validating Haze.

## User and feature reference

- [Feature status](status.md) tracks implemented workflows and known gaps.
- [Playlist shortcuts](playlist-shortcuts.md) lists editing shortcuts and their focus requirements.
- [HazeTune](haze-tune.md) describes vocal correction controls, processing, and Pitcher import.
- [Installers](installers.md) explains installation locations and platform-specific behavior.

## Development and operations

- [Development notes](development.md) cover building, running, and testing from source.
- [Engineering tools](../eng/README.md) describe the Python CLI and validation workflows.
- [Control plane](control-plane.md) documents the local JSON-RPC interface.
- [HazeLog](hazelog.md) documents logging configuration and event fields.
- [CLAP process isolation](plugin-process-isolation.md) explains plugin process boundaries.
- [Releasing Haze](releasing.md) describes release channels and publishing.
- [Documentation style](documentation-style.md) defines the conventions for repository documentation.

## Formats and compatibility

- [HZ v2 format](hz-format.md) specifies the native project container.
- [HZ v2 golden vectors](vectors/hz-v2.md) provide encoding examples.
- [HZ and FLP fidelity audit](hz-fidelity-audit.md) records preservation guarantees and loss boundaries.
- [Incremental save audit](hz-save-audit.md) describes the HZ save path.

## Validation and measurements

- [Haze QA](../eng/QA.md) describes native smoke tests and benchmarks.
- [Backend and interaction profiling](backend-interaction-profiling.md) records measured interaction behavior.
- [Runtime stabilization audit](runtime-stabilization.md) tracks runtime validation and remaining checks.
- [Haze 1.0 release readiness](release-readiness-1.0.md) tracks scope, evidence and acceptance work.
- [Alpha checklist](alpha-checklist.md) records release acceptance criteria.

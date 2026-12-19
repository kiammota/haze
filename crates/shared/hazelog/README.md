# `hazelog` (`shared/hazelog`)

## Overview

The logging crate provides a bounded, process-aware event logger for Haze and its helpers.

## Responsibilities

- Format events into fixed-size buffers and enqueue them without blocking the audio thread.
- Write and rotate log files on a background thread and count dropped events.
- Configure log levels and destinations through environment variables.

## Configuration

See [HazeLog](../../../docs/hazelog.md) for initialization requirements, environment variables, and event fields.

# `updater`

## Overview

The `haze-updater` helper checks release channels, stages verified updates, and replaces the application after it exits.

## Responsibilities

- Check signed release manifests for the selected channel and platform.
- Download and stage updates while reporting progress as JSON lines.
- Apply the staged build and report the result to the next application launch.

## References

See [Releasing Haze](../../docs/releasing.md) for release channels and update behavior. Source builds without an embedded release key cannot check for updates.

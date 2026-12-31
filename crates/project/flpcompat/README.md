# External FLP import

## Overview

This crate converts external FL Studio projects to the Haze model. It uses the
published `openflp` crate for parsing. The adapter owns compatibility checks,
conversion and warnings.

## Responsibilities

Haze currently accepts the FL Studio 2026.2 version family. Older, unknown and
unvalidated versions receive a diagnostic. Imported projects are saved as native
`.hz` files by the [HZ codec](../hz/README.md). This crate has no FLP writer.

# HZ and FLP import fidelity

## Overview

Native HZ saves serialize the shared Haze project model and application settings.
The archive also stores embedded samples, opaque plugin state and metadata.
A missing plugin can retain its state for a later save.

## FLP import

External FLP projects are parsed by OpenFLP and converted by `flpcompat`.
The adapter reports unsupported features and external MIDI links. Import is
semantic, so unknown FLP events and original FLP byte layout are not preserved.
The original FLP file is left unchanged when saving as HZ.

FL Studio 2026.2 is the enabled import family. Other versions are rejected
with a diagnostic. The native decoder rejects older FLP-based HZ payloads.

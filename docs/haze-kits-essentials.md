# Haze Kits Essentials

## Overview

The bundled BWB index lives in `assets/haze-kits/essentials/manifest.json`.
The adjacent `audit.json` records path changes and entries requiring review.
Each manifest entry retains its original name, source path, origin, license
declaration and SHA-256. Existing IDs remain unchanged even when a sample moves
to another category. Historical kit-relative paths remain searchable and resolve
through the index.

## Reproduce the audit

Run these commands from the repository root.

```sh
python3 -m eng.scripts.assets.validate_bwb assets/haze-kits/essentials
python3 -m eng.scripts.assets.audit_bwb assets/haze-kits/essentials --check
python3 -m unittest -v eng.tests.test_bwb_audit eng.tests.test_bwb_kit
```

The audit prioritizes explicit file descriptions, then the nearest descriptive
source folder. Ambiguous cases retain the previous category and enter the
review list. Sound types use explicit loop labels and approximate PCM attack
measurements. Repeated attacks alone do not establish a musical loop.
Peak and RMS screening uses the high byte of each channel at approximately
2 kHz and can miss transients. Listening remains necessary for uncertain cases.

To migrate a newly imported version of the kit, first run the audit without a
mode flag to inspect the plan, then use `--apply`. The migration renames files
without rewriting WAV data and records old paths as aliases. Run `--check` and
the full validator afterward. The import tool requires its existing external
archive and conversion tools when importing source archives.

# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.
"""Inspect or apply the physical Haze Kits category layout without rewriting audio."""

import argparse
import os
from pathlib import Path
import shutil
import tempfile

from . import audit_bwb, validate_bwb
from .bwb_layout import LAYOUT, build_layout


def apply_layout(root, manifest, report, moves, verify=validate_bwb.validate):
    """Move files through a staging directory and roll back on failure."""
    root = root.resolve(strict=True)
    sources = {root / source for source, _ in moves}
    destinations = {str(destination).casefold() for _, destination in moves}
    if len(sources) != len(moves) or len(destinations) != len(moves):
        raise ValueError("Duplicate source or destination")
    for source, destination in moves:
        source, destination = root / source, root / destination
        if (not source.is_file() or source.is_symlink() or
                not source.resolve().is_relative_to(root) or
                not destination.parent.resolve().is_relative_to(root)):
            raise ValueError(f"Unsafe move: {source} -> {destination}")
        if destination.exists() and not any(
                os.path.samefile(destination, candidate) for candidate in sources):
            raise ValueError(f"Destination already exists: {destination}")

    stage = Path(tempfile.mkdtemp(prefix="bwb-layout-", dir=root.parent))
    staged, installed, written = [], [], []
    try:
        for name, data in (("manifest.json", manifest), ("audit.json", report)):
            shutil.copyfile(root / name, stage / ("old-" + name))
            (stage / name).write_text(audit_bwb.encoded(data), encoding="utf-8")
        for index, (source, destination) in enumerate(moves):
            temporary = stage / str(index)
            os.replace(root / source, temporary)
            staged.append((root / source, root / destination, temporary))
        for source, destination, temporary in staged:
            destination.parent.mkdir(parents=True, exist_ok=True)
            os.replace(temporary, destination)
            installed.append((source, destination, temporary))
        for name in ("manifest.json", "audit.json"):
            os.replace(stage / name, root / name)
            written.append(name)
        verify(root)
    except BaseException:
        try:
            for name in reversed(written):
                os.replace(stage / ("old-" + name), root / name)
            for source, destination, temporary in reversed(installed):
                os.replace(destination, temporary)
            for source, destination, temporary in staged:
                if temporary.exists():
                    os.replace(temporary, source)
        except OSError as rollback_error:
            raise RuntimeError(f"Rollback failed. Recovery files remain in {stage}") from rollback_error
        shutil.rmtree(stage)
        raise
    shutil.rmtree(stage)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--apply", action="store_true")
    args = parser.parse_args()
    root = args.root.resolve(strict=True)
    import json
    current = json.loads((root / "manifest.json").read_text(encoding="utf-8"))
    if current.get("layout") == LAYOUT:
        raise SystemExit("The category layout is already installed. Run audit_bwb --check.")
    manifest, report, moves = audit_bwb.plan(root)
    if moves:
        raise SystemExit("The existing audit has pending moves. Resolve them first.")
    manifest, report, moves = build_layout(manifest, report)
    if args.apply:
        apply_layout(root, manifest, report, moves)
    print(f"{len(manifest['samples'])} samples, {len(moves)} physical moves")


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Validate the bundled Haze Kits Essentials manifest and its audio files."""
import argparse
from collections import defaultdict
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import wave

CATEGORIES = ("Kicks", "Snares", "Claps", "Hi-hats", "Percussion", "808s", "Bass", "Keys", "Synths", "Instruments", "FX", "Textures")
LICENSE = "unspecified (user-declared redistributable)"
NAME = re.compile(r"^[A-Z0-9][^_\[\]]* \[(\d{3})\]\.wav$")

def validate(root, *, audio=True):
    root = Path(root).resolve(strict=True)
    manifest = json.loads((root / "manifest.json").read_text(encoding="utf-8"))
    if manifest.get("version") != 1 or not isinstance(manifest.get("samples"), list):
        raise ValueError("Unsupported kit manifest")
    ids, paths, hashes, groups = set(), set(), set(), defaultdict(list)
    for item in manifest["samples"]:
        category, relative = item["category"], item["path"]
        p = PurePosixPath(relative)
        if (category not in CATEGORIES or p.is_absolute() or len(p.parts) != 2 or
                p.parts[0] != category or "\\" in relative or ".." in p.parts):
            raise ValueError(f"Invalid path: {relative}")
        match = NAME.fullmatch(p.name)
        if not match or p.name != f"{item['name']} [{match.group(1)}].wav":
            raise ValueError(f"Invalid sample name: {relative}")
        number = int(match.group(1))
        expected_id = f"{category.lower().replace(' ', '-')}-{number:03}"
        if item["id"] != expected_id or item["id"] in ids or relative in paths:
            raise ValueError(f"Duplicate or invalid ID/path: {relative}")
        if item["origin"] != "BWB" or item["license"] != LICENSE or not item["original_name"]:
            raise ValueError(f"Invalid provenance: {relative}")
        checksum = item["sha256"]
        if not re.fullmatch("[0-9a-f]{64}", checksum) or checksum in hashes:
            raise ValueError(f"Duplicate or invalid hash: {relative}")
        file = root.joinpath(*p.parts)
        if file.is_symlink() or not file.is_file() or not file.resolve().is_relative_to(root):
            raise ValueError(f"Missing or unsafe file: {relative}")
        if audio:
            h = hashlib.sha256()
            with file.open("rb") as stream:
                for chunk in iter(lambda: stream.read(1024 * 1024), b""):
                    h.update(chunk)
            if h.hexdigest() != checksum:
                raise ValueError(f"Hash mismatch: {relative}")
            with wave.open(str(file), "rb") as w:
                rate, frames = w.getframerate(), w.getnframes()
                if rate != item["sample_rate"] or frames <= 0 or abs(frames / rate - item["duration"]) > 0.000001:
                    raise ValueError(f"Audio metadata mismatch: {relative}")
                expected = frames * w.getnchannels() * w.getsampwidth()
                size, audible = 0, False
                for chunk in iter(lambda: w.readframes(65536), b""):
                    size += len(chunk)
                    audible |= any(b != 128 for b in chunk) if w.getsampwidth() == 1 else any(chunk)
                if size != expected or not audible:
                    raise ValueError(f"Truncated or silent audio: {relative}")
        ids.add(item["id"]); paths.add(relative); hashes.add(checksum)
        groups[category].append(number)
    if set(groups) != set(CATEGORIES):
        raise ValueError("Every category must contain samples")
    for category, numbers in groups.items():
        if sorted(numbers) != list(range(1, len(numbers) + 1)):
            raise ValueError(f"Nonconsecutive numbering in {category}")
    actual = {p.relative_to(root).as_posix() for p in root.rglob("*") if p.is_file()}
    if actual != paths | {"manifest.json"}:
        raise ValueError(f"Unexpected kit files: {sorted(actual - paths - {'manifest.json'})[:5]}")
    return len(paths)

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--metadata-only", action="store_true")
    args = parser.parse_args()
    print(f"Validated {validate(args.root, audio=not args.metadata_only)} BWB samples")

if __name__ == "__main__":
    main()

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
from .bwb_catalog import CATEGORIES
from .bwb_review import BROWSE_CATEGORIES
from .bwb_layout import LAYOUT

LICENSE = "unspecified (user-declared redistributable)"
NAME = re.compile(r"^[A-Z0-9][^_\[\]]* \[(\d{3})\]\.wav$")

def validate(root, *, audio=True):
    root = Path(root).resolve(strict=True)
    manifest = json.loads((root / "manifest.json").read_text(encoding="utf-8"))
    version = manifest.get("version")
    if version not in (1, 2) or not isinstance(manifest.get("samples"), list):
        raise ValueError("Unsupported kit manifest")
    layout = manifest.get("layout")
    if layout not in (None, LAYOUT):
        raise ValueError("Unsupported kit layout")
    categories = BROWSE_CATEGORIES if layout == LAYOUT else CATEGORIES
    ids, paths, hashes, groups, aliases = set(), set(), set(), defaultdict(list), {}
    id_prefixes = {c.lower().replace(" ", "-") for c in CATEGORIES}
    for item in manifest["samples"]:
        category, relative = item["category"], item["path"]
        p = PurePosixPath(relative)
        if (category not in categories or p.is_absolute() or len(p.parts) != 2 or
                p.parts[0] != category or "\\" in relative or ".." in p.parts):
            raise ValueError(f"Invalid path: {relative}")
        match = NAME.fullmatch(p.name)
        if not match or p.name != f"{item['name']} [{match.group(1)}].wav":
            raise ValueError(f"Invalid sample name: {relative}")
        number = int(match.group(1))
        prefix, _, serial = item["id"].rpartition("-")
        if (prefix not in id_prefixes or not re.fullmatch(r"\d{3}", serial) or serial == "000" or
                (version == 1 and item["id"] != f"{category.lower().replace(' ', '-')}-{number:03}") or
                item["id"] in ids or relative.casefold() in paths):
            raise ValueError(f"Duplicate or invalid ID/path: {relative}")
        if version == 2:
            if (not item.get("original_path") or item.get("kind") not in ("loop", "one-shot", "uncertain")
                    or not isinstance(item.get("classification", {}).get("signal"), dict)
                    or not isinstance(item.get("aliases"), list)):
                raise ValueError(f"Missing audit metadata: {relative}")
            if "browse_category" in item:
                if (item["browse_category"] not in BROWSE_CATEGORIES or
                        not isinstance(item["classification"].get("browse_needs_review"), bool) or
                        not item["classification"].get("browse_rule")):
                    raise ValueError(f"Invalid browse metadata: {relative}")
            if layout == LAYOUT:
                source = item.get("layout_source")
                if (not isinstance(source, dict) or set(source) != {"name", "category", "path", "aliases"}
                        or item.get("browse_category") != category
                        or (source["path"] != relative and source["path"] not in item["aliases"])):
                    raise ValueError(f"Invalid layout provenance: {relative}")
            if "display_name" in item and (not isinstance(item["display_name"], str) or
                                           not item["display_name"].strip() or
                                           any(c in item["display_name"] for c in "/\\[]")):
                raise ValueError(f"Invalid display name: {relative}")
            for alias in item["aliases"]:
                ap = PurePosixPath(alias)
                if (ap.is_absolute() or len(ap.parts) != 2 or ap.parts[0] not in BROWSE_CATEGORIES or
                        ".." in ap.parts or "\\" in alias or not NAME.fullmatch(ap.name)):
                    raise ValueError(f"Invalid alias: {alias}")
                if alias.casefold() in aliases and aliases[alias.casefold()] != item["id"]:
                    raise ValueError(f"Duplicate alias: {alias}")
                aliases[alias.casefold()] = item["id"]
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
        ids.add(item["id"]); paths.add(relative.casefold()); hashes.add(checksum)
        if version == 2 and aliases.get(relative.casefold(), item["id"]) != item["id"]:
            raise ValueError(f"Path conflicts with alias: {relative}")
        groups[category].append(number)
    expected = ({item["browse_category"] for item in manifest["samples"]}
                if layout == LAYOUT else set(CATEGORIES))
    if set(groups) != expected:
        raise ValueError("Category folders do not match the catalog")
    for category, numbers in groups.items():
        if sorted(numbers) != list(range(1, len(numbers) + 1)):
            raise ValueError(f"Nonconsecutive numbering in {category}")
    actual = {p.relative_to(root).as_posix().casefold() for p in root.rglob("*") if p.is_file()}
    allowed = paths | {"manifest.json"} | ({"audit.json"} if version == 2 else set())
    if actual != allowed:
        raise ValueError(f"Unexpected or missing kit files: {sorted(actual ^ allowed)[:5]}")
    if version == 2:
        report = json.loads((root / "audit.json").read_text(encoding="utf-8"))
        if report.get("version") != 1 or report.get("samples") != len(ids):
            raise ValueError("Invalid kit audit report")
        for item in manifest["samples"]:
            if aliases.get(item["path"].casefold(), item["id"]) != item["id"]:
                raise ValueError(f"Path conflicts with alias: {item['path']}")
    return len(paths)

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("--metadata-only", action="store_true")
    args = parser.parse_args()
    print(f"Validated {validate(args.root, audio=not args.metadata_only)} BWB samples")

if __name__ == "__main__":
    main()

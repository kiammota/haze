# Copyright (C) 2026 ItsAlphaNeon
# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Audit the installed BWB kit. Use --apply to migrate files and indexes.

The default mode only reports the plan. --check verifies that the checked-in
manifest and audit report match a fresh analysis. No WAV data is rewritten.
"""

import argparse
from collections import Counter
import json
import os
from pathlib import Path, PurePosixPath
import re
import tempfile

from .bwb_audio import measure
from .bwb_catalog import CATEGORIES, category_for, describe_name, kind_for
from .bwb_review import annotate, assign_display_names
from .bwb_layout import LAYOUT, build_layout, source_manifest

SUFFIX = re.compile(r" \[(\d{3})\]\.wav$")


def encoded(value):
    return json.dumps(value, ensure_ascii=False, indent=2) + "\n"


def plan(root):
    manifest = json.loads((root / "manifest.json").read_text(encoding="utf-8"))
    if manifest.get("version") not in (1, 2):
        raise ValueError("Unsupported kit manifest")
    physical_paths = None
    if manifest.get("layout") == LAYOUT:
        physical_paths = {item["id"]: item["path"] for item in manifest["samples"]}
        manifest = source_manifest(manifest)
    elif "layout" in manifest:
        raise ValueError("Unsupported kit layout")
    samples = []
    for old in manifest["samples"]:
        path = PurePosixPath(old["path"])
        if (len(path.parts) != 2 or path.parts[0] not in CATEGORIES or
                not SUFFIX.search(path.name) or "\\" in old["path"]):
            raise ValueError(f"Unsafe sample path: {path}")
        physical = PurePosixPath(physical_paths[old["id"]]) if physical_paths is not None else path
        if (len(physical.parts) != 2 or physical.parts[0] not in (*CATEGORIES, "Vocals", "Loops")
                or not SUFFIX.search(physical.name) or "\\" in str(physical)):
            raise ValueError(f"Unsafe physical path: {physical}")
        file = root.joinpath(*physical.parts)
        if file.is_symlink() or not file.resolve(strict=True).is_relative_to(root.resolve()):
            raise ValueError(f"Unsafe sample file: {physical}")
        signal = measure(file)
        if (signal.pop("sha256") != old["sha256"] or
                signal["sample_rate"] != old["sample_rate"] or
                abs(signal["duration"] - old["duration"]) > 0.000001):
            raise ValueError(f"Changed sample data: {path}")
        category, rule = category_for(old["original_name"], old["original_path"], old["category"])
        kind, evidence = kind_for(old["original_name"], old["original_path"], category, signal)
        samples.append((old, path, category, describe_name(old["name"]), rule, kind, evidence, signal))

    # Keep existing numbers whenever possible. Fill holes with moved samples
    # and the highest remaining numbers. IDs retain their original identities.
    numbers = {}
    for category in CATEGORIES:
        group = [entry for entry in samples if entry[2] == category]
        if len(group) > 999:
            raise ValueError(f"Too many samples in {category}")
        used, remaining = set(), []
        for old, path, target, *_ in group:
            n = int(SUFFIX.search(path.name)[1])
            if path.parts[0] == target and 1 <= n <= len(group) and n not in used:
                numbers[old["id"]] = n
                used.add(n)
            else:
                remaining.append(old)
        available = iter(sorted(set(range(1, len(group) + 1)) - used))
        for old in sorted(remaining, key=lambda x: x["id"]):
            numbers[old["id"]] = next(available)

    prior_paths = {}
    for old, path, *_ in samples:
        for previous in (path.as_posix(), *old.get("aliases", [])):
            key = previous.casefold()
            if key in prior_paths and prior_paths[key] != old["id"]:
                raise ValueError(f"Ambiguous historical path: {previous}")
            prior_paths[key] = old["id"]

    result, moves, changes, review, browse_changes = [], [], [], [], []
    for old, path, category, name, rule, kind, evidence, signal in samples:
        dest = PurePosixPath(category, f"{name} [{numbers[old['id']]:03}].wav")
        if prior_paths.get(dest.as_posix().casefold(), old["id"]) != old["id"]:
            # Preserve access to the old path even when a number was reused.
            base = name
            for variation in range(1, 1000):
                name = f"{base} variation {variation}"
                dest = PurePosixPath(category, f"{name} [{numbers[old['id']]:03}].wav")
                if prior_paths.get(dest.as_posix().casefold(), old["id"]) == old["id"]:
                    break
            else:
                raise ValueError(f"Cannot preserve historical path for {old['id']}")
        aliases = list(old.get("aliases", []))
        if dest != path:
            if path.as_posix() not in aliases:
                aliases.append(path.as_posix())
            moves.append((path, dest))
        item = {k: old[k] for k in ("id", "original_name", "original_path", "origin", "license", "sha256")}
        item.update(name=name, category=category, path=dest.as_posix(), duration=signal["duration"],
                    sample_rate=signal["sample_rate"], aliases=aliases, kind=kind,
                    classification={"category_rule": rule, "kind_evidence": evidence, "signal": signal})
        browse_category, category_review = annotate(item)
        if browse_category != category:
            browse_changes.append({"id": old["id"], "stored_category": category, "browse_category": browse_category,
                                   "rule": item["classification"]["browse_rule"]})
        result.append(item)
        if aliases:
            changes.append({"id": old["id"], "previous_path": aliases[0], "path": dest.as_posix(),
                            "category_rule": rule})
        reasons = []
        if category_review:
            reasons.append("category needs review")
        if kind == "uncertain":
            reasons.append(evidence)
        if reasons:
            review.append({"id": old["id"], "reasons": reasons})
    assign_display_names(result)
    name_changes = [{"id": item["id"], "stored_name": item["name"], "display_name": item["display_name"]}
                    for item in result]
    report = {
        "version": 1,
        "method": "Names and source folders guide browse categories. PCM measurements screen attacks only.",
        "limitations": "No listening assessment. Decimated 8-bit peak/RMS and attack windows are approximate. Repetition alone does not prove a loop.",
        "samples": len(result), "categories": dict(Counter(x["category"] for x in result)),
        "kinds": dict(Counter(x["kind"] for x in result)), "changes": changes, "review": review,
        "browse_categories": dict(Counter(x["browse_category"] for x in result)),
        "browse_changes": browse_changes, "name_changes": name_changes,
    }
    legacy = {"version": 2, "samples": result}
    if physical_paths is None:
        return legacy, report, moves
    if moves:
        raise ValueError("The original catalog is no longer reproducible")
    expected, report, _ = build_layout(legacy, report)
    actual_moves = [
        (PurePosixPath(physical_paths[item["id"]]), PurePosixPath(item["path"]))
        for item in expected["samples"] if physical_paths[item["id"]] != item["path"]
    ]
    return expected, report, actual_moves


def apply(root, manifest, report, moves):
    # Stage all renamed paths first so that swaps never overwrite a WAV.
    sources = {src for src, _ in moves}
    destinations = {dest for _, dest in moves}
    if len(destinations) != len(moves):
        raise ValueError("Duplicate destination")
    for _, dest in moves:
        if (root / dest).exists() and dest not in sources:
            raise ValueError(f"Destination exists: {dest}")
    with tempfile.TemporaryDirectory(prefix="bwb-migrate-", dir=root.parent) as tmp:
        staging = Path(tmp)
        indexes = (("manifest.json", manifest), ("audit.json", report))
        previous = {}
        for name, value in indexes:
            path = root / name
            previous[name] = path.read_bytes() if path.exists() else None
            (staging / name).write_text(encoded(value), encoding="utf-8")
        staged, installed, written = [], [], []
        try:
            for i, (src, dest) in enumerate(moves):
                temp = staging / str(i)
                os.replace(root / src, temp)
                staged.append((src, dest, temp))
            for src, dest, temp in staged:
                (root / dest).parent.mkdir(parents=True, exist_ok=True)
                os.replace(temp, root / dest)
                installed.append((src, dest, temp))
            for name, _ in indexes:
                os.replace(staging / name, root / name)
                written.append(name)
        except OSError:
            for name in reversed(written):
                if previous[name] is None:
                    (root / name).unlink()
                else:
                    (root / name).write_bytes(previous[name])
            for src, dest, temp in reversed(installed):
                os.replace(root / dest, temp)
            for src, dest, temp in staged:
                if temp.exists():
                    os.replace(temp, root / src)
            raise


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--apply", action="store_true")
    mode.add_argument("--check", action="store_true")
    args = parser.parse_args()
    root = args.root.resolve(strict=True)
    manifest, report, moves = plan(root)
    if args.apply:
        apply(root, manifest, report, moves)
    if args.check:
        if (moves or (root / "manifest.json").read_text(encoding="utf-8") != encoded(manifest) or
                (root / "audit.json").read_text(encoding="utf-8") != encoded(report)):
            raise SystemExit("Kit audit is out of date")
    print(json.dumps({"samples": report["samples"], "kinds": report["kinds"],
                      "moves": len(moves), "review": len(report["review"])}, indent=2))


if __name__ == "__main__":
    main()

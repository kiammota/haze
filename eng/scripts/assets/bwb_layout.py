# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.
"""Physical category layout with stable IDs and collision-free historical paths."""

from collections import defaultdict
from copy import deepcopy

from .bwb_review import BROWSE_CATEGORIES, display_title

LAYOUT = "category-folders-v1"


def source_manifest(manifest):
    """Recover the previous catalog so the audit can independently reproduce it."""
    samples = []
    for item in manifest["samples"]:
        previous = item["layout_source"]
        sample = {key: value for key, value in item.items() if key != "layout_source"}
        sample.update(previous)
        samples.append(sample)
    return {"version": 2, "samples": samples}


def build_layout(manifest, report):
    """Plan contiguous numbering without reusing another sample's historical path."""
    historical = {}
    groups = defaultdict(list)
    for sample in manifest["samples"]:
        for path in (sample["path"], *sample["aliases"]):
            key = path.casefold()
            if historical.setdefault(key, sample["id"]) != sample["id"]:
                raise ValueError(f"Ambiguous historical path: {path}")
        category = sample["browse_category"]
        if category not in BROWSE_CATEGORIES:
            raise ValueError(f"Unknown category: {category}")
        groups[category].append((sample, display_title(sample)))

    destinations = {}
    for category, group in groups.items():
        if len(group) > 999:
            raise ValueError(f"Too many samples in {category}")
        group.sort(key=lambda pair: pair[0]["id"])
        owners = {}

        def assign(index, visited):
            sample, title = group[index]
            for number in range(1, len(group) + 1):
                if number in visited:
                    continue
                path = f"{category}/{title} [{number:03}].wav"
                if historical.get(path.casefold(), sample["id"]) != sample["id"]:
                    continue
                visited.add(number)
                if number not in owners or assign(owners[number], visited):
                    owners[number] = index
                    return True
            return False

        for index in range(len(group)):
            if not assign(index, set()):
                raise ValueError(f"Cannot preserve historical paths in {category}")
        for number, index in owners.items():
            sample, title = group[index]
            destinations[sample["id"]] = (category, title, f"{category}/{title} [{number:03}].wav")

    result, moves = [], []
    for sample in manifest["samples"]:
        category, title, path = destinations[sample["id"]]
        previous = {key: deepcopy(sample[key]) for key in ("name", "category", "path", "aliases")}
        aliases = list(sample["aliases"])
        if sample["path"] != path:
            if sample["path"] not in aliases:
                aliases.append(sample["path"])
            moves.append((sample["path"], path))
        result.append(dict(sample, name=title, category=category, path=path,
                           aliases=aliases, layout_source=previous))

    audit = deepcopy(report)
    audit["layout"] = LAYOUT
    audit["layout_migrations"] = [
        {"id": before["id"], "previous_path": before["path"], "path": after["path"]}
        for before, after in zip(manifest["samples"], result) if before["path"] != after["path"]
    ]
    from collections import Counter
    audit["categories"] = dict(Counter(item["category"] for item in result))
    return {"version": 2, "layout": LAYOUT, "samples": result}, audit, moves

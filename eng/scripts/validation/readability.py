# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Inventory Rust readability candidates without rewriting source text.

The patterns are intentionally advisory. Rustfmt performs syntax-aware formatting;
reviewers decide whether a candidate needs a structural change.
"""

import argparse
import json
import re
import subprocess
import tomllib
from pathlib import Path

from eng.scripts.common.process import ROOT

STRING = re.compile(r'"(?:\\.|[^"\\])*"')
METHOD_CALL = re.compile(r"\.[A-Za-z_]\w*\s*\(")
CLOSURE = re.compile(r"(?:^|[=(,:]\s*|\b(?:move|return)\s+)\|[^|\n]*\|")

def compact_statements(code):
    """Ignore semicolons inside array types, array values, and macro arguments."""
    depth = 0
    for index, character in enumerate(code):
        if character in "([":
            depth += 1
        elif character in ")]":
            depth = max(0, depth - 1)
        elif character == ";" and depth == 0:
            remainder = code[index + 1:].lstrip()
            if remainder and remainder[0] not in "}]":
                return True
    return False


def candidates(line):
    """Find lines worth reviewing; strings and comments can produce false positives."""
    result = []
    if len(line) > 100:
        result.append("long_line")

    code = STRING.sub('""', line).split("//", 1)[0]
    if compact_statements(code):
        result.append("compact_statements")
    calls = len(METHOD_CALL.findall(code))
    if calls >= 4 or (calls >= 2 and len(line) > 100):
        result.append("method_chain")
    closure = CLOSURE.search(code)
    if closure:
        body = code[closure.end():]
        complex_body = any(token in body for token in (";", " if ", " match ", " for "))
        if complex_body or len(line) > 100:
            result.append("complex_closure")
    return result


def excluded(path, text):
    """Keep vendored and generated sources out of the review inventory."""
    return "vendor" in path.parts or "@generated" in text[:1000] or "DO NOT EDIT" in text[:1000]


def inventory(root=ROOT):
    tracked = subprocess.check_output(["git", "ls-files", "-z", "--", "*.rs"], cwd=root)
    files = []
    for name in tracked.decode("utf-8").split("\0"):
        if not name:
            continue
        path = Path(name)
        text = (root / path).read_text(encoding="utf-8")
        if excluded(path, text):
            continue
        findings = []
        for number, line in enumerate(text.splitlines(), 1):
            for kind in candidates(line):
                findings.append({"line": number, "kind": kind})
        files.append({"path": name, "candidates": findings})
    return files


def format_configurations(root=ROOT):
    """Report tracked rustfmt settings that conflict with the preferred layout."""
    tracked = subprocess.check_output(
        ["git", "ls-files", "-z", "--", "*rustfmt.toml"], cwd=root
    )
    configurations = []
    for name in tracked.decode("utf-8").split("\0"):
        if not name:
            continue
        with (root / name).open("rb") as file:
            settings = tomllib.load(file)
        conflicts = []
        if settings.get("max_width", 100) != 100:
            conflicts.append("max_width")
        if settings.get("use_small_heuristics", "Default") != "Default":
            conflicts.append("use_small_heuristics")
        if settings.get("hard_tabs", False) or settings.get("tab_spaces", 4) != 4:
            conflicts.append("indentation")
        configurations.append({"path": name, "conflicts": conflicts})
    return configurations


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, help="Write the advisory line inventory as JSON")
    args = parser.parse_args(argv)
    files = inventory()
    configurations = format_configurations()
    counts = {}
    for file in files:
        for finding in file["candidates"]:
            kind = finding["kind"]
            counts[kind] = counts.get(kind, 0) + 1
    print(f"Rust files scanned: {len(files)}")
    print(json.dumps(counts, sort_keys=True))
    print(f"Formatting configurations: {json.dumps(configurations)}")
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        report = {"files": files, "configurations": configurations}
        args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

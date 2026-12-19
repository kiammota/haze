# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Check or regenerate the Rust dependency notices."""

import argparse
import os
import subprocess
import sys
import tempfile
from pathlib import Path

from eng.scripts.common.files import write_text_atomic
from eng.scripts.common.process import ROOT, capture

FILE = "THIRD-PARTY-NOTICES.txt"
HEADING = "12. The Rust crates in Cargo.lock"
TEXTS = "The licence texts follow, each after the crates it covers."
WIDTH = 79


def section_start(text):
    index = text.find(f"\n{HEADING}\n")
    return None if index < 0 else text.rfind("\n", 0, index) + 1


def wrap(line, width=WIDTH):
    head, separator, rest = line.partition(": ")
    items = [item for item in rest.split(", ") if item] if separator else []
    pieces = [head + ":" if items else head]
    pieces.extend(item + ("," if i < len(items) - 1 else "") for i, item in enumerate(items))
    lines, current = [], ""
    for piece in pieces:
        if current.strip() and len(current) + 1 + len(piece) > width:
            lines.append(current)
            current = "    "
        elif current:
            current += " "
        current += piece
    return "\n".join([*lines, current])


def tidy(raw):
    lines, blank = [], 0
    for line in raw.replace("\r", "").splitlines():
        line = line.rstrip()
        blank = blank + 1 if not line else 0
        if blank > 2:
            continue
        lines.append(wrap("--- " + line[4:].rstrip(", ")) if line.startswith("--- ") else line)
    return "\n".join(lines).rstrip() + "\n"


def listed(section):
    result = []
    for line in section.splitlines():
        if line == TEXTS:
            break
        if line.startswith("  ") and " (" in line:
            result.append(line[2:].split(" (", 1)[0])
    return result


def shipped_from_tree(output):
    crates = set()
    for line in output.splitlines():
        head, _, paren = line.partition(" (")
        source = paren.split(")", 1)[0]
        ours = bool(source and source != "*" and not source.startswith(("http", "registry")))
        name, separator, version = head.strip().partition(" v")
        if separator and not ours:
            crates.add(f"{name} {version}")
    return sorted(crates)


def cargo_output(args, root=ROOT):
    result = capture([os.environ.get("CARGO", "cargo"), *args], cwd=root, timeout=1800)
    if result.returncode:
        raise RuntimeError((result.stderr or result.stdout).strip()[-6000:])
    return result.stdout


def check_notices(root=ROOT):
    text = (root / FILE).read_text(encoding="utf-8")
    start = section_start(text)
    if start is None:
        raise ValueError(f"Missing generated section in {FILE}")
    headings = []
    lines = text.splitlines()
    rule = "-" * WIDTH
    for a, b, c in zip(lines, lines[1:], lines[2:]):
        if a == c == rule:
            headings.append(b)
    _, separator, contents = text.partition("\nContents\n")
    if not separator:
        raise ValueError("Missing Contents")
    contents = contents.lstrip("\n").split("\n\n", 1)[0].splitlines()
    if [line.strip() for line in contents] != headings or not headings or headings[-1] != HEADING:
        raise ValueError("Contents does not match section headings")
    tree = cargo_output(["tree", "--workspace", "--locked", "--offline", "--color", "never", "--target", "all",
                         "-e", "normal,no-proc-macro", "--prefix", "none", "--format", "{p}"], root)
    shipped = shipped_from_tree(tree)
    if len(shipped) <= 100:
        raise ValueError(f"Unexpected cargo tree size: {len(shipped)}")
    missing = sorted(set(shipped) - set(listed(text[start:])))
    if missing:
        raise ValueError("Crates missing from notices: " + ", ".join(missing))
    return len(shipped)


def generate_notices(root=ROOT):
    # cargo-about requires an output file when invoked from PowerShell.
    with tempfile.TemporaryDirectory(prefix="haze-notices-") as directory:
        output = Path(directory) / "notices.txt"
        cargo_output(["about", "generate", "--locked", "-c", "eng/config/notices/about.toml",
                      "--output-file", str(output), "eng/config/notices/about.hbs"], root)
        raw = output.read_text(encoding="utf-8")
    path = root / FILE
    text = path.read_text(encoding="utf-8")
    start = section_start(text)
    kept = text if start is None else text[:start]
    section = tidy(raw)
    write_text_atomic(path, kept.rstrip("\n") + "\n\n" + section)
    return len(listed(section))


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check", action="store_true", help="Check notices without changing files (default)")
    mode.add_argument("--generate", action="store_true", help="Regenerate using cargo-about")
    args = parser.parse_args(argv)
    try:
        count = generate_notices() if args.generate else check_notices()
        print(f"{FILE}: {count} crates")
    except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired) as error:
        print(f"Notices: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

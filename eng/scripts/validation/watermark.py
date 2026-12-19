# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Check copyright and licence headers in repository source files."""

import argparse
import json
import os
import re
import sys
from pathlib import Path

from eng.scripts.common.process import ROOT

LICENCE = "GPL-3.0-or-later"
SHARED_NOTE = "It also holds others' work, which keeps its authors' copyright and licence, named below."
COPYRIGHT = re.compile(r"Copyright \(C\) [0-9]{4}(?:-[0-9]{4})?(?:, [0-9]{4}(?:-[0-9]{4})?)* \S.*")
STYLES = {
    **dict.fromkeys((".rs", ".rc"), ("//", "//", None)),
    **dict.fromkeys((".c", ".h", ".cpp", ".hpp", ".m", ".mm"), ("/*", " *", " */")),
    **dict.fromkeys((".py", ".sh", ".ps1"), ("#", "#", None)),
}
EXCLUDED = {".git", ".claude", "__pycache__", "target", "artifacts", ".venv", "node_modules"}


def has_header(text, style, licence=LICENCE, shared=False):
    first, other, close = style
    lines = text.lstrip("\ufeff").splitlines()
    index = int(bool(lines and lines[0].startswith("#!")))
    count = 0
    while index < len(lines):
        marker = first if count == 0 else other
        prefix = marker + " "
        if not lines[index].startswith(prefix) or not COPYRIGHT.fullmatch(lines[index][len(prefix):]):
            break
        count += 1
        index += 1
    expected = [f"{other} SPDX-License-Identifier: {licence}", f"{other} This file is part of Haze."]
    if shared:
        expected.append(f"{other} {SHARED_NOTE}")
    if close:
        expected.append(close)
    return bool(count and lines[index:index + len(expected)] == expected
                and (index + len(expected) == len(lines) or lines[index + len(expected)] == ""))


def sources(root):
    for directory, dirs, files in os.walk(root, followlinks=False):
        dirs[:] = [name for name in dirs if name not in EXCLUDED and not name.startswith("target-")
                   and not (Path(directory) / name).is_symlink()]
        for name in files:
            path = Path(directory) / name
            if path.suffix in STYLES and not path.is_symlink():
                yield path


def check(root=ROOT):
    config = json.loads((root / "eng/config/watermark.json").read_text(encoding="utf-8"))
    shared, vendored = config["shared"], config["vendored"]
    files = {path.relative_to(root).as_posix(): path for path in sources(root)}
    errors = [f"Shared source not found: {name}" for name in shared if name not in files]
    errors += [f"Vendored source not found: {prefix}" for prefix in vendored
               if not any(name.startswith(prefix) for name in files)]
    if not files:
        errors.append("No source files found")
    for name, path in files.items():
        if any(name.startswith(prefix) for prefix in vendored):
            continue
        try:
            valid = has_header(path.read_text(encoding="utf-8"), STYLES[path.suffix],
                               shared.get(name, LICENCE), name in shared)
        except (OSError, UnicodeError):
            valid = False
        if not valid:
            errors.append(name)
    return sorted(errors), len(files)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.parse_args(argv)
    try:
        errors, count = check()
    except (OSError, ValueError) as error:
        print(f"Watermark: {error}", file=sys.stderr)
        return 1
    if errors:
        print(f"{len(errors)} source header errors:\n  " + "\n  ".join(errors), file=sys.stderr)
        return 1
    print(f"Validated headers for {count} source files")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

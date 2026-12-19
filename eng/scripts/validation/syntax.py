# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Compile engineering Python sources in memory without writing bytecode."""

from eng.scripts.common.process import ROOT


def check(directory):
    paths = sorted(path for path in directory.rglob("*.py") if "__pycache__" not in path.parts)
    for path in paths:
        compile(path.read_bytes(), str(path), "exec")
    if not paths:
        raise ValueError("No Python sources found")
    return len(paths)


if __name__ == "__main__":
    print(f"Checked {check(ROOT / 'eng')} Python files")

# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Preview or remove engineering reports and optionally Cargo build outputs."""

import argparse
import shutil

from eng.scripts.common.process import ROOT
from eng.scripts.common.runner import Step, run_steps


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--execute", action="store_true", help="Actually remove the selected outputs")
    parser.add_argument("--cargo", action="store_true", help="Also remove Cargo build artifacts")
    args = parser.parse_args(argv)
    reports = ROOT / "artifacts/eng"
    if not args.execute:
        print(f"Would remove {reports}")
        if args.cargo:
            print("Would run cargo clean")
        return 0
    if reports.is_symlink() or not reports.resolve().is_relative_to(ROOT.resolve()):
        parser.error("Engineering output path must be inside the workspace and cannot be a symlink")
    if reports.exists():
        shutil.rmtree(reports)
    if args.cargo:
        return run_steps([Step("cargo_clean", ["cargo", "clean"])], label="clean", timeout=1800)
    return 0

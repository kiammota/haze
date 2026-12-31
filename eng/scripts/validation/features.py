# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Check feature combinations for the program on supported platforms."""

import argparse
import tomllib
from pathlib import Path

from eng.scripts.common.process import ROOT
from eng.scripts.common.runner import Step, run_steps


def feature_steps(manifest, jobs, platform_checks=False):
    """Use the program's manifest as the source of truth for optional features."""
    features = sorted(name for name in manifest["features"] if name != "default")
    if platform_checks:
        # Exercise features with platform-specific backends on every runner.
        platform_features = {"device", "midi-io", "fl-native", "plugin-windows", "vst2", "vst3"}
        features = [feature for feature in features if feature in platform_features]
    base = ["cargo", "check", "--locked", "-p", "haze", "--all-targets", "--jobs", str(jobs),
            "--no-default-features"]
    return [
        Step("none", base),
        *(Step("feature-" + feature, [*base, "--features", feature]) for feature in features),
        Step("all", [*base, "--all-features"]),
    ]


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--platform-checks", action="store_true", help="Check platform-sensitive features and endpoints")
    parser.add_argument("--jobs", type=int, default=2)
    parser.add_argument("--timeout", type=float, default=1800, help="Seconds per check")
    parser.add_argument("--report", type=Path)
    args = parser.parse_args(argv)
    if args.jobs < 1 or args.timeout <= 0:
        parser.error("jobs and timeout must be positive")
    with (ROOT / "crates/haze/Cargo.toml").open("rb") as manifest:
        steps = feature_steps(tomllib.load(manifest), args.jobs, args.platform_checks)
    return run_steps(steps, label="features", timeout=args.timeout, report_path=args.report)


if __name__ == "__main__":
    raise SystemExit(main())

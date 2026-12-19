# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Run a focused, bounded Cargo build, check or test."""

import argparse
import logging
import time
import uuid
from pathlib import Path

from eng.scripts.common.process import ROOT, run_logged


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("build", "check", "test"))
    scope = parser.add_mutually_exclusive_group()
    scope.add_argument("-p", "--package", action="append", dest="packages")
    scope.add_argument("--workspace", action="store_true")
    parser.add_argument("--jobs", type=int, default=2)
    parser.add_argument("--timeout", type=float, default=1800)
    parser.add_argument("--output", type=Path, default=ROOT / "artifacts" / "cargo")
    parser.add_argument("--no-default-features", action="store_true")
    parser.add_argument("--features", action="append", default=[])
    parser.add_argument("--test-filter")
    args = parser.parse_args(argv)
    if args.jobs < 1 or args.timeout <= 0:
        parser.error("--jobs and --timeout must be positive")
    if args.test_filter and args.action != "test":
        parser.error("--test-filter requires test")
    command = ["cargo", args.action, "--locked", "--jobs", str(args.jobs)]
    if args.workspace:
        command.append("--workspace")
    else:
        for package in args.packages or ["haze"]:
            command.extend(["-p", package])
    if args.no_default_features:
        command.append("--no-default-features")
    for feature in args.features:
        command.extend(["--features", feature])
    if args.test_filter:
        command.append(args.test_filter)
    stamp = time.strftime("%Y%m%dT%H%M%SZ", time.gmtime())
    output = args.output.resolve() / f"{args.action}-{stamp}-{uuid.uuid4().hex[:8]}"
    return run_logged(command, cwd=ROOT, output=output, timeout=args.timeout)


if __name__ == "__main__":
    logging.basicConfig(level=logging.INFO, format="%(levelname)s %(message)s")
    raise SystemExit(main())

# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Run a filtered Rust test and require at least one test to execute."""

import argparse
import os
import re
import subprocess
import sys

from eng.scripts.common.process import capture
from eng.scripts.test.environment import NO_MODAL


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--package", required=True)
    parser.add_argument("--filter", required=True)
    parser.add_argument("--ignored", action="store_true")
    parser.add_argument("--marker", help="Require this case's explicit success marker")
    parser.add_argument("--timeout", type=float, default=1800)
    args = parser.parse_args(argv)
    command = ["cargo", "test", "--locked", "-p", args.package, "--lib", args.filter, "--", "--nocapture"]
    if args.ignored:
        command.append("--ignored")
    try:
        result = capture(command, timeout=args.timeout, env=dict(os.environ, **NO_MODAL))
    except (OSError, ValueError, subprocess.TimeoutExpired) as error:
        print(error, file=sys.stderr)
        return 1
    print(result.stdout, end="")
    print(result.stderr, end="", file=sys.stderr)
    count = re.search(r"test result: ok\. (\d+) passed; (\d+) failed", result.stdout)
    output = result.stdout + "\n" + result.stderr
    marker = f"HAZE_TEST_PASS case={args.marker}" if args.marker else None
    if (result.returncode or not count or int(count[1]) < 1 or int(count[2]) != 0
            or "HAZE_TEST_SKIP " in output or (marker and marker not in output.splitlines())):
        print("The requested Rust test did not pass", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Validate native full-profile reports for one exact commit."""

import argparse
import json
import sys
from pathlib import Path

REQUIRED = {("Windows", "x86_64"): "native_windows", ("Linux", "x86_64"): "native_linux",
            ("Darwin", "arm64"): "native_macos", ("Darwin", "x86_64"): "native_macos"}
CHECKS = {"format", "syntax", "python", "check", "clippy", "plugins", "rust_tests", "notices", "watermark",
          "clap", "vst3"}


def architecture(value):
    value = (value or "").lower()
    return {"amd64": "x86_64", "aarch64": "arm64"}.get(value, value)


def verify(directory, commit):
    if not commit:
        raise ValueError("A commit is required")
    found = set()
    for path in directory.glob("*.json"):
        report = json.loads(path.read_text(encoding="utf-8"))
        if report.get("schema") != 1 or report.get("profile") != "full":
            continue
        key = report.get("system"), architecture(report.get("machine", ""))
        if key not in REQUIRED or report.get("commit") != commit or report.get("dirty") is not False:
            continue
        steps = {step["name"]: step for step in report.get("steps", [])}
        needed = CHECKS | {REQUIRED[key]}
        if all(steps.get(name, {}).get("status") == "passed" for name in needed) and all(
                step.get("status") == "passed" for step in steps.values() if step.get("required")):
            found.add(key)
    missing = sorted(set(REQUIRED) - found)
    if missing:
        raise ValueError("Missing clean native full-profile reports for " + ", ".join(f"{s}/{a}" for s, a in missing))
    return True


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--directory", type=Path, required=True)
    parser.add_argument("--commit", required=True)
    args = parser.parse_args(argv)
    try:
        verify(args.directory, args.commit)
    except (OSError, ValueError, KeyError) as error:
        print(error, file=sys.stderr)
        return 1
    print("Native reports verified")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

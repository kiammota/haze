# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Record or verify GPU measurements from a native profiling CSV."""

import argparse
import csv
import hashlib
import json
import math
import platform
import sys
from pathlib import Path

from eng.scripts.common.process import write_json
from eng.scripts.common.runner import revision


def measurements(path):
    phases = {}
    with path.open(encoding="utf-8-sig", newline="") as f:
        for row in csv.DictReader(f):
            phase = row.get("phase")
            if phase not in ("settled", "baseline", "playing"):
                continue
            try:
                utilization = float(row["gpu_utilization"])
                memory = float(row["gpu_dedicated_bytes"])
            except (KeyError, ValueError, TypeError):
                continue
            if math.isfinite(utilization) and math.isfinite(memory) and utilization >= 0 and memory >= 0:
                phases.setdefault("idle" if phase != "playing" else "playing", []).append((utilization, memory))
    if not {"idle", "playing"} <= phases.keys():
        raise ValueError("GPU utilization and dedicated memory are required for idle and playing phases")
    return {phase: {"samples": len(rows), "max_utilization": max(row[0] for row in rows),
                    "max_dedicated_bytes": max(row[1] for row in rows)} for phase, rows in phases.items()}


def digest(path):
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def record(source, output):
    commit, dirty = revision()
    if not commit or dirty is not False:
        raise ValueError("Record GPU evidence from a clean commit")
    if source.parent.resolve() != output.parent.resolve():
        raise ValueError("Place the source CSV beside the evidence report")
    report = {"schema": 1, "commit": commit, "system": platform.system(), "machine": platform.machine(),
              "source": source.name, "sha256": digest(source), "measurements": measurements(source)}
    write_json(output, report)


def verify(path, commit):
    report = json.loads(path.read_text(encoding="utf-8"))
    if report.get("schema") != 1 or not commit or report.get("commit") != commit:
        raise ValueError("GPU report does not match the commit")
    source_name = report.get("source", "")
    if not source_name or Path(source_name).name != source_name or not report.get("system"):
        raise ValueError("Invalid GPU report source")
    source = path.parent / source_name
    if digest(source) != report.get("sha256") or measurements(source) != report.get("measurements"):
        raise ValueError("GPU evidence does not match its source CSV")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    modes = parser.add_subparsers(dest="mode", required=True)
    create = modes.add_parser("record")
    create.add_argument("--csv", type=Path, required=True)
    create.add_argument("--output", type=Path, required=True)
    check = modes.add_parser("verify")
    check.add_argument("--report", type=Path, required=True)
    check.add_argument("--commit", required=True)
    # Also accept the profile runner's direct verification arguments.
    args = parser.parse_args(argv)
    try:
        if args.mode == "record":
            record(args.csv.resolve(), args.output.resolve())
        else:
            verify(args.report, args.commit)
    except (OSError, ValueError, KeyError) as error:
        print(error, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

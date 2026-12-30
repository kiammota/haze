# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Measure Haze process memory across headless playback and stop transitions."""

import argparse
import logging
import math
import os
import subprocess
import time
from datetime import datetime, timezone
from pathlib import Path

from eng.scripts.common.control import Control
from eng.scripts.common.metrics import sample_tree
from eng.scripts.common.process import ROOT, start_process, stop_tree, write_json
from eng.scripts.common.reports import CsvReport, run_directory

FIELDS = (
    "timestamp", "phase", "pid", "cpu_percent_one_core", "private_bytes", "resident_bytes",
    "threads", "handles", "child_processes", "child_private_bytes", "child_resident_bytes",
    "tree_private_bytes", "tree_resident_bytes", "gpu_dedicated_bytes", "gpu_shared_bytes",
    "gpu_utilization",
)


def total(rows, key):
    values = [r[key] for r in rows]
    return sum(values) if all(v is not None for v in values) else None


def record(report, pid, phase, gpu):
    rows = sample_tree(pid, 0.05, gpu=gpu)
    main, children = rows[0], rows[1:]
    row = {
        "timestamp": datetime.now(timezone.utc).isoformat(), "phase": phase, "pid": pid,
        **{k: main[k] for k in ("cpu_percent_one_core", "private_bytes", "resident_bytes", "threads",
                                "handles", "gpu_dedicated_bytes", "gpu_shared_bytes", "gpu_utilization")},
        "child_processes": len(children), "child_private_bytes": total(children, "private_bytes"),
        "child_resident_bytes": total(children, "resident_bytes"),
        "tree_private_bytes": total(rows, "private_bytes"), "tree_resident_bytes": total(rows, "resident_bytes"),
    }
    report.write(row)
    return row["tree_resident_bytes"]


def resident_summary(samples, limit_mib):
    """Summarize sampled process-tree RSS. Missing measurements cannot pass a budget."""
    complete = bool(samples) and all(value is not None for value in samples)
    peak = max(samples) if complete else None
    passed = None if limit_mib is None else complete and peak <= limit_mib * 1024 * 1024
    return {"sample_count": len(samples), "peak_sampled_tree_resident_bytes": peak,
            "resident_limit_mib": limit_mib, "within_limit": passed}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--executable", type=Path, default=ROOT / "target" / "release" / ("haze.exe" if os.name == "nt" else "haze"))
    parser.add_argument("--output", type=Path)
    parser.add_argument("--project", type=Path, help="Open this HZ or FLP project instead of an empty session")
    parser.add_argument("--sample-interval", type=float, default=1, help="Seconds between playing memory samples")
    parser.add_argument("--resident-limit-mib", type=float, help="Fail if sampled process-tree RSS exceeds this limit")
    parser.add_argument("--port", type=int, default=17891)
    parser.add_argument("--settle", type=float, default=5)
    parser.add_argument("--playing", type=float, default=10)
    parser.add_argument("--after-stop", type=float, default=10)
    parser.add_argument("--long-idle", type=float, default=60)
    parser.add_argument("--stress-iterations", type=int, default=0)
    parser.add_argument("--control-timeout", type=float, default=30)
    parser.add_argument("--rpc-timeout", type=float, default=15)
    parser.add_argument("--no-gpu", action="store_true")
    args = parser.parse_args(argv)
    durations = (args.settle, args.playing, args.after_stop, args.long_idle, args.sample_interval,
                 args.control_timeout, args.rpc_timeout)
    if not all(math.isfinite(value) for value in durations) or min(
            args.settle, args.playing, args.after_stop, args.long_idle, args.stress_iterations) < 0:
        parser.error("durations and iterations must be nonnegative")
    if min(args.control_timeout, args.rpc_timeout, args.sample_interval) <= 0 or not 1 <= args.port <= 65535:
        parser.error("invalid timeouts or port")
    if args.resident_limit_mib is not None and (not math.isfinite(args.resident_limit_mib) or args.resident_limit_mib <= 0):
        parser.error("resident limit must be positive")
    exe = args.executable.resolve(strict=True)
    project = args.project.resolve(strict=True) if args.project else None
    root = run_directory(args.output, "memory-play-stop", ROOT)
    profile = root / "profile"
    profile.mkdir()
    env = dict(os.environ, HAZE_USER_DIR=str(profile))
    process = None
    samples = []
    try:
        with (root / "haze.log").open("xb") as log, CsvReport(root / "process.csv", FIELDS) as report:
            command = [str(exe), "--serve", str(args.port), "--control-token", "haze-memory-bench", "--control-level", "edit"]
            if project:
                command.append(str(project))
            process = start_process(
                command, env=env, stdout=log, stderr=subprocess.STDOUT,
            )
            try:
                with Control.connect(process, args.port, args.control_timeout, args.rpc_timeout) as control:
                    control.call(1, "hello", name="memory benchmark", token="haze-memory-bench")
                    if project:
                        state = control.call(6, "state")
                        if not state.get("file") or Path(state["file"]).resolve() != project:
                            raise RuntimeError(f"Requested project was not opened: {project}")
                    time.sleep(args.settle)
                    samples.append(record(report, process.pid, "baseline", not args.no_gpu))
                    control.call(2, "play")
                    samples.append(record(report, process.pid, "play", not args.no_gpu))
                    deadline = time.monotonic() + args.playing
                    while (remaining := deadline - time.monotonic()) > 0:
                        time.sleep(min(args.sample_interval, remaining))
                        if time.monotonic() < deadline:
                            samples.append(record(report, process.pid, "playing_sample", False))
                    samples.append(record(report, process.pid, "playing", not args.no_gpu))
                    control.call(3, "stop")
                    samples.append(record(report, process.pid, "stop", not args.no_gpu))
                    time.sleep(args.after_stop)
                    samples.append(record(report, process.pid, "after_stop", not args.no_gpu))
                    time.sleep(args.long_idle)
                    samples.append(record(report, process.pid, "long_idle", not args.no_gpu))
                    if args.stress_iterations:
                        for i in range(args.stress_iterations):
                            control.call(10 + i * 2, "play")
                            time.sleep(0.1)
                            control.call(11 + i * 2, "stop")
                            time.sleep(0.1)
                        samples.append(record(report, process.pid, f"after_stress_{args.stress_iterations}x", not args.no_gpu))
                        write_json(root / "diagnostics.json", control.call(1_000_000_000, "diagnostics"))
                    control.call(4, "close_device")
                    time.sleep(2)
                    samples.append(record(report, process.pid, "after_close_device", not args.no_gpu))
                    control.call(5, "trim_memory")
                    time.sleep(2)
                    samples.append(record(report, process.pid, "after_trim", not args.no_gpu))
            finally:
                stop_tree(process)
                process = None
    finally:
        if process is not None:
            stop_tree(process)
    summary = resident_summary(samples, args.resident_limit_mib)
    write_json(root / "memory-summary.json", {"project": str(project) if project else None, **summary})
    print(root / "process.csv")
    return 1 if summary["within_limit"] is False else 0


if __name__ == "__main__":
    logging.basicConfig(level=logging.INFO, format="%(levelname)s %(message)s")
    raise SystemExit(main())

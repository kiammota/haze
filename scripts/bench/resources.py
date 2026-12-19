# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Sample Haze process-tree resources after startup and idle periods."""

import argparse
import logging
import os
import shutil
import subprocess
import time
from pathlib import Path

from eng.scripts.common.control import Control
from eng.scripts.common.metrics import sample_tree
from eng.scripts.common.process import start_process, stop_tree
from eng.scripts.common.reports import CsvReport, run_directory

FIELDS = (
    "phase", "role", "pid", "parent", "name", "cpu_percent_one_core", "resident_bytes",
    "private_bytes", "peak_resident_bytes", "virtual_bytes", "threads", "handles",
    "gpu_dedicated_bytes", "gpu_shared_bytes", "gpu_utilization",
)


def record(report, pid, phase, duration, gpu):
    for row in sample_tree(pid, duration, gpu=gpu):
        report.write({"phase": phase, "role": "main" if row["pid"] == pid else "child", **row})


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--executable", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--project", type=Path)
    parser.add_argument("--settings-source", type=Path)
    parser.add_argument("--settle", type=float, default=90)
    parser.add_argument("--idle", type=float, default=300)
    parser.add_argument("--sample", type=float, default=10)
    parser.add_argument("--no-gpu", action="store_true")
    parser.add_argument("--headless", action="store_true", help="Use the headless control server")
    parser.add_argument("--allow-interactive", action="store_true", help="Permit launching the graphical application")
    parser.add_argument("--port", type=int, default=17892)
    parser.add_argument("--control-timeout", type=float, default=30)
    args = parser.parse_args(argv)
    if args.settle < 0 or args.idle < 0 or args.sample <= 0 or args.control_timeout <= 0:
        parser.error("invalid durations")
    if not args.headless and not args.allow_interactive:
        parser.error("use --headless or explicitly allow a graphical launch with --allow-interactive")
    if not 1 <= args.port <= 65535:
        parser.error("invalid port")
    executable = args.executable.resolve(strict=True)
    project = args.project.resolve(strict=True) if args.project else None
    settings = args.settings_source.resolve(strict=True) if args.settings_source else None
    root = run_directory(args.output, "resources", Path.cwd())
    profile = root / "profile"
    profile.mkdir()
    if settings:
        for name in ("settings.txt", "plugin_cache.json"):
            source = settings / name
            if source.is_file():
                shutil.copy2(source, profile / name)
    env = dict(os.environ, HAZE_USER_DIR=str(profile), OS_FRAMES=str(root / "frames.log"))
    command = [str(executable)]
    if args.headless:
        command += ["--serve", str(args.port), "--control-token", "haze-resource-bench", "--control-level", "edit"]
    if project:
        command.append(str(project))
    process = None
    try:
        with (root / "haze.log").open("xb") as log, CsvReport(root / "process.csv", FIELDS) as report:
            process = start_process(command, env=env, stdout=log, stderr=subprocess.STDOUT)
            if args.headless:
                with Control.connect(process, args.port, args.control_timeout) as control:
                    control.call(1, "hello", name="resource benchmark", token="haze-resource-bench")
                    if project:
                        state = control.call(2, "state")
                        if not state.get("file") or Path(state["file"]).resolve() != project:
                            raise RuntimeError(f"Requested project was not opened: {project}")
            time.sleep(args.settle)
            record(report, process.pid, "settled", args.sample, not args.no_gpu)
            time.sleep(args.idle)
            record(report, process.pid, "after_idle", args.sample, not args.no_gpu)
    finally:
        if process is not None:
            stop_tree(process)
    print(root / "process.csv")
    return 0


if __name__ == "__main__":
    logging.basicConfig(level=logging.INFO, format="%(levelname)s %(message)s")
    try:
        raise SystemExit(main())
    except (OSError, RuntimeError, ValueError) as error:
        logging.error("%s", error)
        raise SystemExit(1)

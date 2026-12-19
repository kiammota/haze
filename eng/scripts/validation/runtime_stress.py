# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Exercise Haze's headless control endpoint on projects in separate processes."""

import argparse
import csv
import logging
import os
import subprocess
import tempfile
from pathlib import Path

from eng.scripts.common.control import Control
from eng.scripts.common.process import ROOT, start_process, stop_tree

LOG = logging.getLogger(__name__)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--executable", type=Path, required=True)
    parser.add_argument("--project", type=Path, action="append", required=True)
    parser.add_argument("--iterations", type=int, default=5)
    parser.add_argument("--queries", type=int, default=20)
    parser.add_argument("--base-port", type=int, default=17777)
    parser.add_argument("--control-timeout", type=float, default=30)
    parser.add_argument("--rpc-timeout", type=float, default=15)
    parser.add_argument("--output", type=Path, default=ROOT / "artifacts" / "runtime-stress.csv")
    args = parser.parse_args(argv)
    if args.iterations < 1 or args.queries < 1 or args.control_timeout <= 0 or args.rpc_timeout <= 0:
        parser.error("iterations, queries and timeouts must be positive")
    if args.base_port < 1 or args.base_port + len(args.project) * args.iterations > 65536:
        parser.error("port range is invalid")
    executable = args.executable.resolve(strict=True)
    projects = [p.resolve(strict=True) for p in args.project]
    args.output.parent.mkdir(parents=True, exist_ok=True)
    failed = False
    logs = args.output.with_suffix(".logs")
    with args.output.open("x", newline="", encoding="utf-8") as f:
        writer = csv.DictWriter(f, fieldnames=("project", "iteration", "port", "queries", "exit_code", "result"))
        writer.writeheader()
        index = 0
        for project in projects:
            for iteration in range(1, args.iterations + 1):
                port = args.base_port + index
                index += 1
                process = None
                log = None
                profile = None
                result = "ok"
                try:
                    logs.mkdir(parents=True, exist_ok=True)
                    log = (logs / f"{index - 1:05d}.log").open("xb")
                    profile = tempfile.TemporaryDirectory(prefix="haze-stress-")
                    process = start_process(
                        [str(executable), "--serve", str(port), "--control-token", "haze-runtime-stress",
                         "--control-level", "edit", str(project)], env=dict(os.environ, HAZE_USER_DIR=profile.name),
                        stdout=log, stderr=subprocess.STDOUT,
                    )
                    with Control.connect(process, port, args.control_timeout, args.rpc_timeout) as control:
                        control.call(1, "hello", name="runtime stress", token="haze-runtime-stress")
                        for query in range(args.queries):
                            state = control.call(query + 2, "state")
                            opened = state.get("file") if isinstance(state, dict) else None
                            if not opened or Path(opened).resolve() != project:
                                raise RuntimeError(f"Requested project was not opened: {project} (reported {opened!r})")
                except (OSError, ValueError, RuntimeError) as exc:
                    result = str(exc)
                    failed = True
                    LOG.error("%s iteration %s: %s", project, iteration, exc)
                finally:
                    code = process.poll() if process else None
                    if process is not None:
                        stop_tree(process)
                    if log is not None:
                        log.close()
                    if profile is not None:
                        profile.cleanup()
                    writer.writerow(dict(project=str(project), iteration=iteration, port=port, queries=args.queries,
                                         exit_code=code, result=result))
                    f.flush()
                if failed:
                    return 1
    return int(failed)


if __name__ == "__main__":
    logging.basicConfig(level=logging.INFO, format="%(levelname)s %(message)s")
    raise SystemExit(main())

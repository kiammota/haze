# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Execute named engineering checks with bounded processes and structured reports."""

import json
import os
import platform
import shutil
import subprocess
import sys
import time
import uuid
from dataclasses import dataclass, field
from pathlib import Path

from eng.scripts.common.process import ROOT, capture, run_logged, write_json


@dataclass
class Step:
    name: str
    command: list[str] = field(default_factory=list)
    requires: list[str] = field(default_factory=list)
    depends: list[str] = field(default_factory=list)
    blocked: str | None = None
    skip: str | None = None
    env: dict[str, str] = field(default_factory=dict)
    required: bool = True
    rust_results: bool = False
    python_results: bool = False


def revision():
    try:
        head = capture(["git", "rev-parse", "HEAD"])
        dirty = capture(["git", "status", "--porcelain"])
        return (head.stdout.strip() if head.returncode == 0 else None,
                bool(dirty.stdout.strip()) if dirty.returncode == 0 else None)
    except (OSError, subprocess.TimeoutExpired):
        return None, None


def run_steps(steps, *, label, timeout, report_path=None, context=None, downloads=None):
    if timeout <= 0:
        raise ValueError("timeout must be positive")
    stamp = time.strftime("%Y%m%dT%H%M%SZ", time.gmtime())
    output = ROOT / "artifacts/eng" / label / f"{stamp}-{uuid.uuid4().hex[:8]}"
    output.mkdir(parents=True)
    commit, dirty = revision()
    report = {"schema": 1, "profile": label, "commit": commit, "dirty": dirty,
              "system": platform.system(), "machine": platform.machine(), "steps": [], "logs": str(output),
              "context": context or {}}
    if downloads is not None:
        report["downloads"] = downloads
    statuses = {}
    interrupted = False
    for step in steps:
        if step.name in statuses:
            raise ValueError(f"Duplicate step: {step.name}")
        item = {"name": step.name, "required": step.required, "command": step.command}
        reason = step.blocked
        if interrupted:
            item.update(status="not_run", reason="Interrupted")
        elif step.skip:
            item.update(status="not_run", reason=step.skip)
        elif reason:
            item.update(status="blocked", reason=reason)
        elif any(statuses.get(name) != "passed" for name in step.depends):
            item.update(status="blocked", reason="A prerequisite did not pass")
        elif missing := [tool for tool in ([step.command[0]] if step.command else []) + step.requires
                         if not shutil.which(tool)]:
            item.update(status="blocked", reason="Missing tools: " + ", ".join(missing))
        else:
            print(f"Running {step.name}", flush=True)
            try:
                code = run_logged(step.command, cwd=ROOT, output=output / step.name, timeout=timeout,
                                  env=dict(os.environ, **step.env))
                item.update(status="passed" if code == 0 else "failed", exit_code=code)
                if step.rust_results:
                    from eng.scripts.test.results import rust_results

                    log = (output / step.name).with_suffix(".stdout.log")
                    if log.is_file():
                        with log.open(encoding="utf-8", errors="replace") as stream:
                            counts = rust_results(stream)
                        item["test_results"] = counts
                        if code == 0 and (not counts["suites"] or not counts["PASS"] or counts["FAIL"]):
                            item.update(status="failed", reason="No executed Rust tests passed")
                    elif code == 0:
                        item.update(status="failed", reason="Missing Rust test output")
                if step.python_results:
                    log = (output / step.name).with_suffix(".stdout.log")
                    try:
                        with log.open(encoding="utf-8", errors="replace") as stream:
                            lines = (line.removeprefix("HAZE_PYTHON_RESULTS ").strip() for line in stream
                                     if line.startswith("HAZE_PYTHON_RESULTS "))
                            counts = json.loads(next(lines))
                        item["test_results"] = counts
                        if code == 0 and (not counts["PASS"] or counts["FAIL"]):
                            item.update(status="failed", reason="No successful Python test results")
                    except (OSError, StopIteration, ValueError, KeyError):
                        if code == 0:
                            item.update(status="failed", reason="Missing Python test results")
                if code:
                    if step.rust_results and log.is_file():
                        from eng.scripts.test.results import failure_details

                        with log.open(encoding="utf-8", errors="replace") as stream:
                            details = failure_details(stream)
                        if details:
                            print(details, file=sys.stderr, flush=True)
                    for suffix in (".stdout.log", ".stderr.log"):
                        log = (output / step.name).with_suffix(suffix)
                        if log.is_file():
                            print(log.read_bytes()[-6000:].decode("utf-8", errors="replace"), file=sys.stderr)
            except KeyboardInterrupt:
                interrupted = True
                item.update(status="not_run", reason="Interrupted")
        statuses[step.name] = item["status"]
        item["outcome"] = {"passed": "PASS", "failed": "FAIL", "blocked": "SKIP", "not_run": "SKIP"}[item["status"]]
        report["steps"].append(item)
        print(f"{step.name}: {item['status']}" + (f" ({item['reason']})" if "reason" in item else ""), flush=True)
        if "test_results" in item:
            counts = item["test_results"]
            print("Tests " + ", ".join(f"{key}={counts[key]}" for key in
                                       ("PASS", "FAIL", "SKIP", "HARDWARE_REQUIRED")), flush=True)
        write_json(output / "report.json", report)
        if report_path:
            write_json(Path(report_path), report)
    print(f"Report: {output / 'report.json'}", flush=True)
    if interrupted:
        return 130
    return int(any(item["required"] and item["status"] != "passed" for item in report["steps"]))


def python_module(name, *args):
    return [sys.executable, "-m", name, *map(str, args)]

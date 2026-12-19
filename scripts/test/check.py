# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Validate Python development scripts and report selected suite results."""

import argparse
import logging
import sys
import time
import uuid
from pathlib import Path

from eng.scripts.common.process import ROOT, run_logged, write_json


def check_syntax(directory: Path) -> int:
    count = 0
    for path in sorted(directory.rglob("*.py")):
        if "__pycache__" in path.parts:
            continue
        compile(path.read_bytes(), str(path), "exec")
        count += 1
    return count


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--suite", choices=("syntax", "process", "unit"), action="append")
    parser.add_argument("--report", type=Path)
    parser.add_argument("--timeout", type=float, default=300)
    args = parser.parse_args(argv)
    if args.timeout <= 0:
        parser.error("timeout must be positive")
    suites = list(dict.fromkeys(args.suite or ["syntax", "unit"]))
    output = ROOT / "artifacts" / "script-check" / uuid.uuid4().hex
    results = []
    for suite in suites:
        start = time.monotonic()
        error = None
        code = 0
        try:
            if suite == "syntax":
                check_syntax(ROOT / "scripts")
            else:
                command = [sys.executable, "-m", "unittest"]
                if suite == "process":
                    command += ["scripts.test.test_process", "scripts.test.test_control", "scripts.test.test_stress"]
                else:
                    command += ["discover", "-s", "scripts/test", "-p", "test_*.py"]
                code = run_logged(command, cwd=ROOT, output=output / suite, timeout=args.timeout)
        except (OSError, SyntaxError, ValueError) as exc:
            code, error = 1, str(exc)
        results.append({"suite": suite, "status": "passed" if code == 0 else "failed",
                        "exit_code": code, "seconds": round(time.monotonic() - start, 3), "error": error})
        print(f"{suite}: {results[-1]['status']}" + (f" ({error})" if error else ""))
    if args.report:
        write_json(args.report, {"suites": results, "logs": str(output)})
    if any(result["exit_code"] for result in results):
        print(f"Logs: {output}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    logging.basicConfig(level=logging.INFO, format="%(levelname)s %(message)s")
    raise SystemExit(main())

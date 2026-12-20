# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Run a native window smoke test and require evidence from the created backend.

Hosted Windows and macOS runners can expose a virtual desktop without physical
audio devices. A successful window test covers that desktop session only. Linux
requires the separate Xvfb/Weston harness in linux_backends.
"""

import argparse
import os
import platform
import subprocess
import sys
import time
from pathlib import Path

from eng.scripts.common.process import capture, write_json
from eng.scripts.test.environment import NO_MODAL

NATIVE_BACKENDS = {"Windows": "windows", "Darwin": "macos"}
BACKENDS = frozenset((*NATIVE_BACKENDS.values(), "x11", "wayland"))


def native_backend(system):
    return NATIVE_BACKENDS.get(system)


def verify_smoke(result, backend, *, require_retry=False):
    """An exit code of zero alone can also mean that Cargo ran no tests."""
    if backend not in BACKENDS:
        raise ValueError(f"Unknown backend {backend}")
    if result.returncode:
        raise RuntimeError(f"Platform smoke failed with exit code {result.returncode}")
    marker = f"HAZE_PLATFORM_SMOKE_PASS backend={backend}"
    lines = {line.strip() for line in result.stdout.splitlines()}
    if marker not in lines:
        raise RuntimeError(f"No successful native window evidence for {backend}")
    if require_retry and "HAZE_X11_FALLBACK_RETRY from=wayland" not in lines:
        raise RuntimeError("The Wayland to X11 retry was not exercised")


def run_smoke(backend, env, timeout, *, require_retry=False):
    if backend not in BACKENDS or timeout <= 0:
        raise ValueError("A supported backend and positive timeout are required")
    command = ["cargo", "test", "--locked", "-p", "shell", "--test", "platform_smoke", "--", "--nocapture"]
    environment = dict(env, **NO_MODAL, HAZE_QA_BACKEND=backend)
    environment.setdefault("CARGO_BUILD_JOBS", "2")
    result = capture(command, timeout=timeout, env=environment)
    print(result.stdout, end="", flush=True)
    print(result.stderr, end="", file=sys.stderr, flush=True)
    verify_smoke(result, backend, require_retry=require_retry)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--backend", choices=tuple(NATIVE_BACKENDS.values()), required=True)
    parser.add_argument("--timeout", type=float, default=1800)
    parser.add_argument("--report", type=Path)
    args = parser.parse_args(argv)
    if args.timeout <= 0:
        parser.error("timeout must be positive")
    system = platform.system()
    if args.backend != native_backend(system):
        parser.error(f"{args.backend} requires its native host, got {system}")
    started = time.monotonic()
    result = {"name": args.backend, "system": system, "outcome": "FAIL"}
    try:
        run_smoke(args.backend, os.environ, args.timeout)
        result["outcome"] = "PASS"
    except (OSError, ValueError, RuntimeError, subprocess.TimeoutExpired) as error:
        result["reason"] = str(error)
        print(error, file=sys.stderr)
    finally:
        result["seconds"] = round(time.monotonic() - started, 3)
        if args.report:
            write_json(args.report, result)
        print(f"{args.backend}: {result['outcome']}", flush=True)
    return int(result["outcome"] != "PASS")


if __name__ == "__main__":
    raise SystemExit(main())

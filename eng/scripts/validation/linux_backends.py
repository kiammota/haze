# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Run native X11 and Wayland smoke tests on isolated Linux displays."""

import argparse
import logging
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from eng.scripts.common.process import ROOT, start_process, stop_tree, write_json
from eng.scripts.test.environment import NO_MODAL


def isolated_environment(runtime: Path, *, display=None, wayland=None, retry=False):
    env = os.environ.copy()
    for name in ("DISPLAY", "WAYLAND_DISPLAY", "WAYLAND_SOCKET", "XAUTHORITY", "HAZE_INTERNAL_X11_RETRY",
                 "XDG_SESSION_TYPE", "XDG_SESSION_DESKTOP", "XDG_CURRENT_DESKTOP", "HYPRLAND_INSTANCE_SIGNATURE"):
        env.pop(name, None)
    env["XDG_RUNTIME_DIR"] = str(runtime)
    if display:
        env["DISPLAY"] = display
    if wayland:
        env["WAYLAND_DISPLAY"] = wayland
    if retry:
        env["HAZE_INTERNAL_X11_RETRY"] = "1"
    return env


def wait_ready(process, ready, timeout):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        code = process.poll()
        if code is not None:
            raise RuntimeError(f"Display server exited before becoming ready ({code})")
        if ready():
            return
        time.sleep(.1)
    raise TimeoutError("Display server did not become ready")


def display_number(path):
    try:
        value = path.read_text(encoding="utf-8").strip().splitlines()[0]
        return ":" + value if value.isdigit() else None
    except (OSError, IndexError):
        return None


def run_smoke(env, timeout):
    command = ["cargo", "test", "--locked", "-p", "shell", "--test", "platform_smoke", "--", "--nocapture"]
    env = dict(env)
    env.update(NO_MODAL)
    env.setdefault("CARGO_BUILD_JOBS", "2")
    process = start_process(command, cwd=ROOT, env=env)
    try:
        code = process.wait(timeout=timeout)
        if code:
            raise RuntimeError(f"Platform smoke test failed ({code})")
    finally:
        stop_tree(process)


def run_displays(timeout, startup_timeout, steps):
    with tempfile.TemporaryDirectory(prefix="haze-platform-qa-") as temporary:
        root = Path(temporary)
        runtime = root / "runtime"
        runtime.mkdir(mode=0o700)
        display_file = root / "display"
        x_log = root / "xvfb.log"
        w_log = root / "weston.log"
        xvfb = weston = None
        try:
            with display_file.open("wb") as display_output, x_log.open("wb") as x_output, w_log.open("wb") as w_output:
                base = isolated_environment(runtime)
                xvfb = start_process(
                    ["Xvfb", "-displayfd", "1", "-screen", "0", "1280x720x24", "-nolisten", "tcp", "-ac"],
                    env=base, stdout=display_output, stderr=x_output,
                )
                wait_ready(xvfb, lambda: display_number(display_file) is not None, startup_timeout)
                display = display_number(display_file)
                weston = start_process(
                    ["weston", "--backend=headless", "--use-pixman", "--no-config",
                     "--socket=wayland-haze-qa", "--idle-time=0"],
                    env=base, stdout=w_output, stderr=subprocess.STDOUT,
                )
                wait_ready(weston, lambda: (runtime / "wayland-haze-qa").exists(), startup_timeout)
                cases = (
                    ("x11", isolated_environment(runtime, display=display), "x11"),
                    ("wayland", isolated_environment(runtime, wayland="wayland-haze-qa"), "wayland"),
                    ("x11-retry", isolated_environment(runtime, display=display, wayland="wayland-haze-qa", retry=True), "x11"),
                )
                for name, env, backend in cases:
                    print(f"Testing {name}", flush=True)
                    env["HAZE_QA_BACKEND"] = backend
                    started = time.monotonic()
                    step = {"name": name, "status": "failed"}
                    steps.append(step)
                    try:
                        run_smoke(env, timeout)
                        step["status"] = "passed"
                    finally:
                        step["seconds"] = round(time.monotonic() - started, 3)
        except (OSError, RuntimeError, TimeoutError, subprocess.TimeoutExpired):
            for path in (x_log, w_log):
                if path.exists():
                    print(f"{path.name}:\n{path.read_text(encoding='utf-8', errors='replace')}", file=sys.stderr)
            raise
        finally:
            for process in (weston, xvfb):
                if process is not None:
                    stop_tree(process)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--timeout", type=float, default=1800, help="Maximum seconds per Cargo test")
    parser.add_argument("--startup-timeout", type=float, default=10)
    parser.add_argument("--report", type=Path)
    args = parser.parse_args(argv)
    if not sys.platform.startswith("linux"):
        parser.error("Linux is required")
    if min(args.timeout, args.startup_timeout) <= 0:
        parser.error("timeouts must be positive")
    steps = []
    error = None
    interrupted = False
    try:
        missing = [tool for tool in ("Xvfb", "weston", "cargo") if not shutil.which(tool)]
        if missing:
            raise RuntimeError(f"Missing tools: {', '.join(missing)}")
        run_displays(args.timeout, args.startup_timeout, steps)
    except (OSError, RuntimeError, TimeoutError, subprocess.TimeoutExpired) as exc:
        error = str(exc)
        logging.error("%s", error)
    except KeyboardInterrupt:
        error = "Interrupted"
        interrupted = True
    finally:
        if args.report:
            write_json(args.report, {"status": "failed" if error else "passed", "steps": steps, "error": error})
    return 130 if interrupted else int(error is not None)


if __name__ == "__main__":
    logging.basicConfig(level=logging.INFO, format="%(levelname)s %(message)s")
    raise SystemExit(main())

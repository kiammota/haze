# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Exercise Haze's UI on a dedicated Windows desktop with explicit consent."""

import argparse
import logging
import os
import subprocess
import time
from pathlib import Path

from eng.scripts.common.metrics import process_tree
from eng.scripts.common.process import start_process, stop_tree
from eng.scripts.common.reports import CsvReport, run_directory
from eng.scripts.common.windows_input import WindowsInput

MEMORY_FIELDS = ("phase", "repetitions", "resident_bytes", "private_bytes", "peak_resident_bytes", "threads", "handles")


def interact(input_device, hwnd, scenario, repetitions):
    for i in range(repetitions):
        if scenario in ("keyboard", "all"):
            input_device.key(hwnd, 0x20 if repetitions == 1 else 0x1B)
        if scenario in ("mouse", "all"):
            input_device.move(hwnd, 340 + i % 80, 220 + i % 80)
            if repetitions == 1:
                input_device.click(hwnd)
        if scenario in ("scroll", "all"):
            input_device.move(hwnd, 340, 220)
            input_device.scroll(hwnd)
            if repetitions > 1:
                input_device.scroll(hwnd, control=True)
        if scenario in ("resize", "all"):
            if repetitions == 1:
                input_device.resize(hwnd, 100, 100, 1100, 720)
                time.sleep(.3)
                input_device.resize(hwnd, 80, 80, 1280, 800)
            elif i % 2 == 0:
                input_device.resize(hwnd, 100, 100, 1100, 720)
            else:
                input_device.resize(hwnd, 80, 80, 1280, 800)


def memory(report, pid, phase, repetitions):
    item = process_tree(pid)[0]
    report.write({"phase": phase, "repetitions": repetitions,
                  **{name: getattr(item, name) for name in MEMORY_FIELDS[2:]}})


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--executable", type=Path, required=True)
    parser.add_argument("--project", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--duration", type=float, default=12)
    parser.add_argument("--repetitions", type=int, default=1)
    parser.add_argument("--scenario", choices=("keyboard", "mouse", "scroll", "resize", "all"), default="all")
    parser.add_argument("--allow-interactive", action="store_true", help="Authorize input on a dedicated test desktop")
    args = parser.parse_args(argv)
    if not args.allow_interactive or os.name != "nt":
        parser.error("requires Windows and --allow-interactive on a dedicated test desktop")
    if args.duration < 0 or not 1 <= args.repetitions <= 10000:
        parser.error("invalid duration or repetition count")
    executable = args.executable.resolve(strict=True)
    project = args.project.resolve(strict=True) if args.project else None
    root = run_directory(args.output, "wake-ui", Path.cwd())
    profile = root / "profile"
    profile.mkdir()
    env = dict(os.environ, HAZE_USER_DIR=str(profile), OS_FRAMES=str(root / "frames.log"))
    device = WindowsInput()
    process = None
    try:
        with (root / "haze.log").open("xb") as log, CsvReport(root / "memory.csv", MEMORY_FIELDS) as report:
            process = start_process([str(executable)] + ([str(project)] if project else []),
                                    env=env, stdout=log, stderr=subprocess.STDOUT)
            hwnd, windows = device.wait_for_window(process.pid, process)
            with CsvReport(root / "windows.csv", ("handle", "title", "area")) as window_report:
                for window in windows:
                    window_report.write(window)
            device.activate(hwnd)
            device.resize(hwnd, 80, 80, 1280, 800)
            time.sleep(.3)
            if args.repetitions > 1:
                memory(report, process.pid, "before_interactions", args.repetitions)
            interact(device, hwnd, args.scenario, args.repetitions)
            if args.repetitions > 1:
                memory(report, process.pid, "after_interactions", args.repetitions)
                elapsed = 0
                for checkpoint in (10, 30, 60, 120):
                    if checkpoint > args.duration:
                        break
                    time.sleep(checkpoint - elapsed)
                    elapsed = checkpoint
                    memory(report, process.pid, f"idle_{checkpoint}s", args.repetitions)
                time.sleep(max(0, args.duration - elapsed))
            else:
                time.sleep(args.duration)
    finally:
        if process is not None:
            stop_tree(process)
    print(root)
    return 0


if __name__ == "__main__":
    logging.basicConfig(level=logging.INFO, format="%(levelname)s %(message)s")
    try:
        raise SystemExit(main())
    except (OSError, RuntimeError, ValueError) as error:
        logging.error("%s", error)
        raise SystemExit(1)

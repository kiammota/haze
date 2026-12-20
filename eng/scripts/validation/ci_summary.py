# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Summarize only recorded CI evidence, including unavailable hardware."""

import argparse
import json
import os
import platform
from pathlib import Path

from eng.scripts.validation.platform_smoke import native_backend


def read_report(path):
    if not path.is_file():
        return None
    return json.loads(path.read_text(encoding="utf-8"))


def summarize(directory, system):
    rows = []
    rust = read_report(directory / "rust-validation.json")
    if rust:
        step = next((s for s in rust.get("steps", []) if s["name"] == "rust"), {})
        counts = step.get("test_results")
        rows.append(("Shared Rust tests", step.get("outcome", "SKIP"),
                     ", ".join(f"{k}={counts[k]}" for k in ("PASS", "FAIL", "SKIP", "HARDWARE_REQUIRED"))
                     if counts else "No test counts recorded"))
    else:
        rows.append(("Shared Rust tests", "SKIP", "Report not produced"))

    python = read_report(directory / "script-validation.json")
    if python:
        step = next((s for s in python.get("steps", []) if s["name"] == "python"), {})
        counts = step.get("test_results")
        rows.append(("Python tests", step.get("outcome", "SKIP"),
                     ", ".join(f"{k}={counts[k]}" for k in ("PASS", "FAIL", "SKIP", "HARDWARE_REQUIRED"))
                     if counts else "No test counts recorded"))
    else:
        rows.append(("Python tests", "SKIP", "Report not produced"))

    window = read_report(directory / "window-validation.json")
    if system == "Linux":
        steps = (window or {}).get("steps", [])
        if window and window.get("outcome") == "FAIL":
            rows.append(("Linux display harness", "FAIL", window.get("error") or "Display test failed"))
        for name in ("x11", "wayland", "x11-retry"):
            step = next((s for s in steps if s["name"] == name), {})
            rows.append((name, step.get("outcome", "SKIP"), step.get("reason", "Isolated Linux display" if step else
                                                                           "Display test did not run")))
    else:
        rows.append((native_backend(system) or system, (window or {}).get("outcome", "SKIP"),
                     (window or {}).get("reason", "Hosted desktop only; physical input and displays are not guaranteed"
                                        if window else "Window test did not run")))
    audio = read_report(directory / "audio-validation.json")
    enumeration = (audio or {}).get("enumeration", {})
    rows.append(("Native audio enumeration", enumeration.get("outcome", "SKIP"),
                 enumeration.get("reason", f"{enumeration.get('host', 'Unavailable')}; "
                                 f"inputs={enumeration.get('inputs', 0)}, outputs={enumeration.get('outputs', 0)}"
                                 if enumeration else "Probe did not run")))
    if system == "Linux":
        virtual = read_report(directory / "virtual-audio-validation.json")
        result = (virtual or {}).get("virtual_audio", {})
        rows.append(("Virtual audio round trip", result.get("outcome", "SKIP"),
                     result.get("reason", "Private null sink and monitor" if virtual else
                                "Virtual audio test did not run")))
    rows.append(("Physical audio / loopback", "HARDWARE_REQUIRED", "SKIP · requires real audio hardware and session"))
    return rows


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--directory", type=Path, required=True)
    args = parser.parse_args(argv)
    rows = summarize(args.directory, platform.system())
    lines = ["## Platform validation", "", "| Check | Outcome | Evidence |", "| --- | --- | --- |"]
    for name, outcome, detail in rows:
        detail = str(detail).replace("|", "\\|").replace("\n", " ")
        lines.append(f"| {name} | {outcome} | {detail} |")
    output = "\n".join(lines) + "\n"
    print(output)
    if path := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(path, "a", encoding="utf-8") as summary:
            summary.write(output)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

#!/usr/bin/env python3
# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.
"""Run Haze's offscreen benchmarks and compare reports from the same machine."""

import argparse
import hashlib
import json
import math
import os
import platform
import re
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from eng.scripts.test.environment import NO_MODAL

from eng.scripts.common.process import ROOT, capture, start_process, stop_tree, write_json

METRIC = re.compile(r"QA_METRIC ([a-z0-9_]+) ([0-9]+(?:\.[0-9]+)?)")
FRAMES = re.compile(
    r"input p50 ([\d.]+) p95 ([\d.]+), paint p50 ([\d.]+) p95 ([\d.]+) max ([\d.]+)"
)
PLAYBACK = re.compile(r"Play-to-signal ms: (\[[^\]]+\]); underruns (\d+)")


def parse_metrics(output):
    metrics = {name: float(value) for name, value in METRIC.findall(output)}
    if match := FRAMES.search(output):
        metrics.update(zip(
            ("input_p50_ms", "input_p95_ms", "paint_p50_ms", "paint_p95_ms", "paint_max_ms"),
            map(float, match.groups()),
        ))
    if match := PLAYBACK.search(output):
        times = json.loads(match.group(1))
        if not times or any(not isinstance(t, (int, float)) or not math.isfinite(t) or t <= 0 for t in times):
            raise ValueError("invalid playback latency samples")
        times.sort()
        metrics.update({
            "play_signal_p50_ms": statistics.median(times),
            "play_signal_p95_ms": times[math.ceil(0.95 * len(times)) - 1],
            "play_signal_max_ms": times[-1],
            "play_underruns": int(match.group(2)),
        })
    return metrics


def file_hash(path):
    digest = hashlib.sha256()
    with path.open("rb") as file:
        for chunk in iter(lambda: file.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def command_output(args):
    result = capture(args)
    if result.returncode:
        raise RuntimeError(f"{args[0]} failed: {result.stderr}")
    return result.stdout.strip()


def build_tests(timeout=600, package="app"):
    command = ["cargo", "test", "--locked", "-p", package, "--lib", "--no-run", "--message-format=json"]
    build = capture(command, timeout=timeout)
    if build.returncode:
        raise RuntimeError(f"cargo could not build the benchmark tests: {build.stderr[-6000:]}")
    for line in build.stdout.splitlines():
        try:
            item = json.loads(line)
        except json.JSONDecodeError:
            continue
        if (item.get("reason") == "compiler-artifact" and item.get("executable")
                and item.get("profile", {}).get("test") and item["target"]["name"] == package):
            return Path(item["executable"])
    raise RuntimeError(f"cargo did not report the {package} test executable")


def find_test(executable, suffix):
    result = capture([str(executable), "--list"])
    if result.returncode:
        raise RuntimeError(f"Could not list benchmark tests: {result.stderr}")
    tests = result.stdout
    matches = [line.removesuffix(": test") for line in tests.splitlines()
               if line.endswith(": test") and line.removesuffix(": test").endswith(suffix)]
    if len(matches) != 1:
        raise RuntimeError(f"expected one test ending in {suffix}, got {matches}")
    return matches[0]


def linux_sample(pid):
    try:
        status = Path(f"/proc/{pid}/status").read_text()
        fields = dict(re.findall(r"^(VmHWM|Threads):\s*(\d+)", status, re.MULTILINE))
        return {"peak_rss_bytes": int(fields["VmHWM"]) * 1024,
                "peak_threads": int(fields["Threads"]), "peak_handles": len(list(Path(f"/proc/{pid}/fd").iterdir()))}
    except (FileNotFoundError, ProcessLookupError, KeyError):
        return {}


def windows_sampler(process):
    import ctypes
    from ctypes import wintypes

    class Memory(ctypes.Structure):
        _fields_ = [("cb", wintypes.DWORD), ("faults", wintypes.DWORD)] + [
            (name, ctypes.c_size_t) for name in (
                "peak_rss", "rss", "peak_paged", "paged", "peak_nonpaged", "nonpaged", "pagefile", "peak_pagefile")]

    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    psapi = ctypes.WinDLL("psapi", use_last_error=True)
    kernel.GetProcessTimes.argtypes = [wintypes.HANDLE] + [ctypes.POINTER(wintypes.FILETIME)] * 4
    kernel.GetProcessHandleCount.argtypes = [wintypes.HANDLE, ctypes.POINTER(wintypes.DWORD)]
    psapi.GetProcessMemoryInfo.argtypes = [wintypes.HANDLE, ctypes.POINTER(Memory), wintypes.DWORD]

    def sample():
        handle = wintypes.HANDLE(int(process._handle))
        result = {}
        memory = Memory()
        memory.cb = ctypes.sizeof(memory)
        if psapi.GetProcessMemoryInfo(handle, ctypes.byref(memory), memory.cb):
            result["peak_rss_bytes"] = memory.peak_rss
        count = wintypes.DWORD()
        if kernel.GetProcessHandleCount(handle, ctypes.byref(count)):
            result["peak_handles"] = count.value
        times = [wintypes.FILETIME() for _ in range(4)]
        if kernel.GetProcessTimes(handle, *(ctypes.byref(t) for t in times)):
            ticks = lambda t: (t.dwHighDateTime << 32) | t.dwLowDateTime
            result["cpu_seconds"] = (ticks(times[2]) + ticks(times[3])) / 10_000_000
        return result

    return sample


def mac_sample(pid):
    try:
        rss = subprocess.check_output(["ps", "-o", "rss=", "-p", str(pid)], text=True,
                                      stdin=subprocess.DEVNULL, timeout=5).strip()
        return {"peak_rss_bytes": int(rss) * 1024} if rss else {}
    except (OSError, subprocess.SubprocessError, ValueError):
        return {}


def child_cpu():
    import resource
    usage = resource.getrusage(resource.RUSAGE_CHILDREN)
    return usage.ru_utime + usage.ru_stime


def run_test(executable, test, environment, timeout):
    environment = dict(environment, **NO_MODAL)
    with tempfile.TemporaryFile(mode="w+", encoding="utf-8", errors="replace") as output:
        before_cpu = child_cpu() if sys.platform.startswith("linux") else None
        started = time.monotonic()
        process = start_process([str(executable), test, "--exact", "--ignored", "--nocapture", "--test-threads=1"],
                                cwd=ROOT, env=environment, stdout=output, stderr=subprocess.STDOUT)
        sampler = (windows_sampler(process) if sys.platform == "win32" else
                   (lambda: linux_sample(process.pid)) if sys.platform.startswith("linux") else
                   (lambda: mac_sample(process.pid)) if sys.platform == "darwin" else lambda: {})
        resources = {}
        try:
            while True:
                for name, value in sampler().items():
                    resources[name] = max(resources.get(name, 0), value)
                if process.poll() is not None:
                    break
                if time.monotonic() - started > timeout:
                    raise TimeoutError(f"{test} exceeded {timeout} seconds")
                time.sleep(0.05 if sys.platform != "darwin" else 0.25)
        finally:
            stop_tree(process)
        if before_cpu is not None:
            resources["cpu_seconds"] = child_cpu() - before_cpu
        elapsed = time.monotonic() - started
        output.seek(0)
        log = output.read()
    if process.returncode or "test result: ok. 1 passed" not in log:
        raise RuntimeError(f"{test} failed ({process.returncode}):\n{log[-6000:]}")
    metrics = parse_metrics(log)
    if not metrics:
        raise RuntimeError(f"{test} did not emit metrics:\n{log[-3000:]}")
    return {**metrics, **resources, "wall_seconds": elapsed}


def compare(report, baseline, threshold):
    if report["configuration"] != baseline["configuration"]:
        raise ValueError("baseline configuration differs from this run")
    if report["cases"].keys() != baseline["cases"].keys():
        raise ValueError("baseline benchmark cases differ from this run")
    regressions = []
    for case, result in report["cases"].items():
        previous = baseline["cases"][case]["median"]
        if result["median"].keys() != previous.keys():
            raise ValueError(f"baseline metrics differ for {case}")
        for name, current in result["median"].items():
            old = previous[name]
            floor = (0.0 if name == "play_underruns" else 1_048_576 if name.endswith("_bytes") else
                     2.0 if name.endswith("_pct") else 0.05 if name.endswith("_seconds") else 1.0)
            if current > old + max(abs(old) * threshold, floor):
                regressions.append(f"{case} {name}: {old:.3f} -> {current:.3f}")
    return regressions


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--project", action="append", default=[], type=Path, help="HZ or FLP project to open and render")
    parser.add_argument("--repeat", type=int, default=3)
    parser.add_argument("--audio-seconds", type=int, default=10)
    parser.add_argument("--playback", action="store_true", help="Measure Play to signal on the simulated audio device")
    parser.add_argument("--timeout", type=int, default=600)
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--threshold", type=float, default=0.20)
    args = parser.parse_args()
    if args.repeat < 1 or args.audio_seconds < 1 or args.timeout < 1 or args.threshold < 0:
        parser.error("repeat, audio-seconds and timeout must be positive and threshold nonnegative")
    projects = [path.resolve(strict=True) for path in args.project]
    if any(not path.is_file() or path.suffix.lower() not in (".hz", ".flp") for path in projects):
        parser.error("projects must be HZ or FLP files")
    configuration = {
        "schema": 1, "system": platform.system(), "release": platform.release(), "machine": platform.machine(),
        "host": platform.node(), "cpu_count": os.cpu_count(), "rustc": command_output(["rustc", "--version"]),
        "audio_seconds": args.audio_seconds, "audio_rate": 48000, "repeat": args.repeat, "playback": args.playback,
        "projects": [file_hash(path) for path in projects], "profile": "dev-test",
    }
    revision = command_output(["git", "rev-parse", "HEAD"])
    executable = build_tests(args.timeout)
    executables = {"app": executable}
    if args.playback:
        executables["session"] = build_tests(args.timeout, package="session")
    cases = [("playlist", "profile_playlist_frames", {})]
    if args.playback:
        cases.append(("playback", "profile_play_after_idle", {}))
    for index, path in enumerate(projects):
        cases.extend([(f"project_{index}_open", "open_bench::open_load", {"OS_OPEN_BENCH": str(path)}),
                      (f"project_{index}_audio", "audio_bench::audio_load", {
                          "OS_AUDIO_BENCH": str(path), "OS_AUDIO_BENCH_SECS": str(args.audio_seconds),
                          "OS_AUDIO_BENCH_RATE": "48000"})])
    dirty = bool(command_output(["git", "status", "--porcelain"]))
    report = {"configuration": configuration, "commit": revision, "worktree_dirty": dirty, "cases": {}}
    with tempfile.TemporaryDirectory(prefix="haze-qa-") as profile:
        for name, suffix, overrides in cases:
            test_executable = executables["session" if name == "playback" else "app"]
            test = find_test(test_executable, suffix)
            env = {key: value for key, value in os.environ.items()
                   if not key.startswith(("OS_OPEN_BENCH", "OS_AUDIO_BENCH", "OS_MIX_"))}
            env.update({"HAZE_USER_DIR": profile, **overrides})
            samples = [run_test(test_executable, test, env, args.timeout) for _ in range(args.repeat)]
            keys = samples[0].keys()
            if any(sample.keys() != keys for sample in samples):
                raise RuntimeError(f"inconsistent resource metrics in {name}")
            median = {key: statistics.median(sample[key] for sample in samples) for key in keys}
            report["cases"][name] = {"samples": samples, "median": median}
            print(f"{name}: {json.dumps(median, sort_keys=True)}")
    args.output.parent.mkdir(parents=True, exist_ok=True)
    write_json(args.output, report)
    if args.baseline:
        baseline = json.loads(args.baseline.read_text(encoding="utf-8"))
        regressions = compare(report, baseline, args.threshold)
        if regressions:
            print("Performance regressions:\n" + "\n".join(regressions), file=sys.stderr)
            return 1
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, RuntimeError, ValueError, TimeoutError, subprocess.CalledProcessError) as error:
        print(f"benchmark failed: {error}", file=sys.stderr)
        sys.exit(2)

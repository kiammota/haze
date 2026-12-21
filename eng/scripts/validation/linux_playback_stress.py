# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Run ten minutes of Haze playback and live editing through a private PulseAudio null sink."""

import argparse
import json
import math
import os
import secrets
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from eng.scripts.common.process import ROOT, write_json
from eng.scripts.validation import linux_audio

PREFIX = "PLAYBACK_STRESS_REPORT="
TARGET_SECONDS = 600
DEFAULT_PROFILE = "audio-dev"
ALSA_CONFIG = "pcm.!default { type null }\n"

def test_command(profile):
    optimization = ["--release"] if profile == "release" else ["--profile", profile]
    return ["cargo", "test", "--locked", *optimization, "-p", "session", "--features", "test-util", "--test",
            "playback_stress", "--", "--ignored", "--exact", "playback_during_live_edits", "--nocapture"]


def private_environment(root, sink, inherited):
    env = linux_audio.private_environment(root, sink, inherited)
    for key in list(env):
        if key.startswith("ALSA_") or key in ("OS_SIM_DEVICE", "AUDIODEV"):
            del env[key]
    profile = root / "profile"
    profile.mkdir(mode=0o700)
    (root / "alsa.conf").write_text(ALSA_CONFIG, encoding="utf-8")
    env.update(ALSA_CONFIG_PATH=str(root / "alsa.conf"), HAZE_USER_DIR=str(profile))
    return env


def run_test(command, env, root, timeout):
    """Stream progress while bounding Cargo and all its descendants."""
    log_path = root / "playback.log"
    with log_path.open("w", encoding="utf-8") as log, log_path.open(encoding="utf-8") as reader:
        process = subprocess.Popen(command, cwd=ROOT, env=env, stdin=subprocess.DEVNULL, stdout=log,
                                   stderr=subprocess.STDOUT, start_new_session=True)
        deadline = time.monotonic() + timeout
        try:
            while process.poll() is None:
                output = reader.read()
                if output:
                    print(output, end="", flush=True)
                if time.monotonic() >= deadline:
                    raise RuntimeError("playback test timed out")
                time.sleep(min(1.0, max(0.0, deadline - time.monotonic())))
            output = reader.read()
            if output:
                print(output, end="", flush=True)
            return process.returncode, log_path.read_text(encoding="utf-8")
        finally:
            linux_audio.stop_group(process)


def verify_output(code, output, seconds=TARGET_SECONDS):
    lines = [line[len(PREFIX):] for line in output.splitlines() if line.startswith(PREFIX)]
    if len(lines) != 1:
        raise RuntimeError(f"missing or duplicate playback report (exit {code})")
    report = json.loads(lines[0])
    if not isinstance(report, dict):
        raise RuntimeError("playback report must be an object")
    report["test_exit_code"] = code
    report["physical_io"] = "HARDWARE_REQUIRED"
    if code != 0 or report.get("outcome") != "PASS":
        report["outcome"] = "FAIL"
        report["ten_minute_target_met"] = False
        if not report.get("reason"):
            report["reason"] = f"playback failed (exit {code})"
        return report
    def integer(name, minimum):
        value = report.get(name)
        return type(value) is int and value >= minimum

    def finite(name, minimum):
        value = report.get(name)
        return type(value) in (int, float) and math.isfinite(value) and value >= minimum

    expected_frames = 48_000 * seconds
    minimum_frames = max(expected_frames - max(expected_frames // 100, 48_000), expected_frames * 9 // 10)
    mode = "full" if seconds == TARGET_SECONDS else "smoke"
    if (report.get("mode") != mode or report.get("requested_seconds") != seconds
            or report.get("ten_minute_target_met") is not (seconds == TARGET_SECONDS)
            or not finite("seconds", seconds) or not integer("edits", seconds * 3)
            or not integer("note_edits", (seconds * 3 + 7) // 8)
            or not integer("monitor_frames", minimum_frames) or report.get("sample_rate") != 48_000
            or not finite("monitor_peak", 1e-4) or not integer("underruns", 0) or report["underruns"] != 0
            or not integer("heard_dropouts", 0) or report["heard_dropouts"] != 0
            or not integer("guard_trips", 0) or report["guard_trips"] != 0
            or not integer("non_finite_samples", 0) or report["non_finite_samples"] != 0
            or not finite("process_cpu_seconds", 0) or not integer("process_peak_rss_kib_lifetime", 1)
            or not integer("process_max_observed_threads", 1)):
        report["outcome"] = "FAIL"
        report["ten_minute_target_met"] = False
        report["reason"] = "incomplete playback report"
    return report


def validate(executable, module_path, timeout, seconds=TARGET_SECONDS, profile=DEFAULT_PROFILE):
    with tempfile.TemporaryDirectory(prefix="haze-stress-", dir="/tmp") as directory:
        root = Path(directory)
        sink = "haze_probe_" + secrets.token_hex(8)
        env = private_environment(root, sink, os.environ)
        env["HAZE_PLAYBACK_STRESS_SECONDS"] = str(seconds)
        server_env = {k: env[k] for k in ("PATH", "HOME", "XDG_RUNTIME_DIR", "XDG_CONFIG_HOME", "XDG_STATE_HOME",
                                          "PULSE_RUNTIME_PATH", "PULSE_STATE_PATH", "PULSE_CONFIG_PATH", "PULSE_COOKIE")
                      if k in env}
        if "LD_LIBRARY_PATH" in env:
            server_env["LD_LIBRARY_PATH"] = env["LD_LIBRARY_PATH"]
        with (root / "server.log").open("w+", encoding="utf-8") as log:
            server = subprocess.Popen(linux_audio.server_command(executable, root, sink, module_path), env=server_env,
                                      stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT,
                                      start_new_session=True)
            try:
                linux_audio.wait_for_socket(server, root / "native", min(15, timeout))
                code, output = run_test(test_command(profile), env, root, timeout)
                report = verify_output(code, output, seconds)
                report["cargo_profile"] = profile
                return report
            except (OSError, ValueError, RuntimeError):
                log.flush()
                log.seek(0)
                print("Private PulseAudio log:\n" + log.read()[-8000:], file=sys.stderr)
                raise
            finally:
                linux_audio.stop_group(server)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pulseaudio", help="Path to the PulseAudio daemon")
    parser.add_argument("--module-path", help="Optional PulseAudio module directory")
    parser.add_argument("--timeout", type=float, default=1800, help="Maximum seconds including compilation")
    parser.add_argument("--seconds", type=int, default=TARGET_SECONDS,
                        help="Playback duration, 1..600. Values below 600 are smoke tests")
    build = parser.add_mutually_exclusive_group()
    build.add_argument("--profile", choices=("dev", "audio-dev", "release"),
                       help="Cargo profile (default: audio-dev)")
    build.add_argument("--release", action="store_true", help="Use the Cargo release profile")
    parser.add_argument("--report", type=Path, help="Write a JSON report")
    args = parser.parse_args(argv)
    if not math.isfinite(args.timeout) or args.timeout <= 0:
        parser.error("timeout must be finite and positive")
    if not 1 <= args.seconds <= TARGET_SECONDS:
        parser.error("seconds must be in 1..600")
    start = time.monotonic()
    report = {"outcome": "FAIL", "physical_io": "HARDWARE_REQUIRED"}
    try:
        if sys.platform != "linux":
            raise RuntimeError("linux_required")
        executable = args.pulseaudio or shutil.which("pulseaudio")
        if not executable:
            raise RuntimeError("pulseaudio_missing")
        mode = "full" if args.seconds == TARGET_SECONDS else "smoke"
        print(f"Starting {args.seconds}s playback stress through a private null sink (mode={mode}).", flush=True)
        profile = "release" if args.release else args.profile or DEFAULT_PROFILE
        report = validate(executable, args.module_path, args.timeout, args.seconds, profile)
    except (OSError, ValueError, RuntimeError, KeyboardInterrupt) as error:
        report["reason"] = "interrupted" if isinstance(error, KeyboardInterrupt) else str(error)
        print(f"PLAYBACK_STRESS_VALIDATION=FAIL reason={report['reason']}", file=sys.stderr)
    finally:
        report["validation_seconds"] = round(time.monotonic() - start, 3)
        if args.report:
            write_json(args.report, report)
    if report["outcome"] == "PASS":
        print(f"PLAYBACK_STRESS_VALIDATION=PASS mode={report['mode']} "
              f"ten_minute_target_met={str(report['ten_minute_target_met']).lower()}")
    else:
        print(f"PLAYBACK_STRESS_VALIDATION=FAIL reason={report.get('reason', 'unknown')}", file=sys.stderr)
    return int(report["outcome"] != "PASS")


if __name__ == "__main__":
    def interrupt(_signum, _frame):
        raise KeyboardInterrupt

    signal.signal(signal.SIGTERM, interrupt)
    raise SystemExit(main())

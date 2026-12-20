# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Check native device enumeration without playing sound or recording.

Hosted runners do not guarantee physical devices, an audible output, or a
loopback input. Those require a separate opt-in hardware test on a real machine.
Enumeration with zero devices does not validate physical audio I/O.
"""

import argparse
import os
import re
import subprocess
import sys
import time
from pathlib import Path

from eng.scripts.common.process import capture, write_json
from eng.scripts.test.environment import NO_MODAL

ENUMERATION = re.compile(r"NATIVE_AUDIO_ENUMERATION=PASS host=(\S+) devices=(\d+) inputs=(\d+) outputs=(\d+)")
PHYSICAL = "NATIVE_AUDIO_PHYSICAL_IO=HARDWARE_REQUIRED status=SKIP"


def verify_probe(result):
    lines = {line.strip() for line in result.stdout.splitlines()}
    matches = [match for line in lines if (match := ENUMERATION.fullmatch(line))]
    if result.returncode or len(matches) != 1 or PHYSICAL not in lines:
        raise RuntimeError("Native audio enumeration did not produce successful evidence")
    match = matches[0]
    return {"outcome": "PASS", "host": match[1], "devices": int(match[2]),
            "inputs": int(match[3]), "outputs": int(match[4])}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--timeout", type=float, default=1800)
    parser.add_argument("--report", type=Path)
    args = parser.parse_args(argv)
    if args.timeout <= 0:
        parser.error("timeout must be positive")
    started = time.monotonic()
    report = {"enumeration": {"outcome": "FAIL"}, "physical_io": {"outcome": "HARDWARE_REQUIRED",
              "status": "SKIP", "reason": "Requires a physical audio device and loopback session"}}
    command = ["cargo", "test", "--locked", "-p", "session", "--test", "native_audio_probe", "--", "--ignored", "--nocapture"]
    try:
        result = capture(command, timeout=args.timeout, env=dict(os.environ, **NO_MODAL))
        print(result.stdout, end="", flush=True)
        print(result.stderr, end="", file=sys.stderr, flush=True)
        report["enumeration"] = verify_probe(result)
    except (OSError, ValueError, RuntimeError, subprocess.TimeoutExpired) as error:
        report["enumeration"]["reason"] = str(error)
        print(error, file=sys.stderr)
    finally:
        report["seconds"] = round(time.monotonic() - started, 3)
        if args.report:
            write_json(args.report, report)
        print(f"Audio enumeration: {report['enumeration']['outcome']}; physical I/O: HARDWARE_REQUIRED (SKIP)")
    return int(report["enumeration"]["outcome"] != "PASS")


if __name__ == "__main__":
    raise SystemExit(main())

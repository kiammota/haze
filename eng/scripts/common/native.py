# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Run native release tools with bounded execution and process cleanup."""

import argparse
import os
import subprocess
import sys

from eng.scripts.common.process import capture


def run_native(command, *, env=None, cwd=None, quiet=False, check=True, timeout=1800):
    command = [str(arg) for arg in command]
    result = capture(command, env=env, **({"cwd": cwd} if cwd is not None else {}), timeout=timeout)
    if not quiet:
        if result.stdout:
            print(result.stdout, end="", flush=True)
        if result.stderr:
            print(result.stderr, end="", file=sys.stderr, flush=True)
    if check and result.returncode:
        detail = (result.stderr or result.stdout).strip()[-6000:]
        raise RuntimeError(f"{command[0]} failed ({result.returncode}): {detail}")
    return result


def cli_error(error):
    print(f"Packaging failed: {error}", file=sys.stderr)
    return 1


def require_platform(platform):
    if not sys.platform.startswith(platform):
        raise RuntimeError(f"This package requires {platform}")


def channel_name(channel):
    if channel not in ("stable", "nightly"):
        raise argparse.ArgumentTypeError("channel must be stable or nightly")
    return channel

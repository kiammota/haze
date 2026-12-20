# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Haze's cross-platform engineering command line."""

import argparse
import importlib
import sys

COMMANDS = {
    "build": ("eng.scripts.build.command", "Build or check Cargo packages"),
    "check": ("eng.scripts.validation.incremental", "Validate changed packages incrementally"),
    "test": ("eng.scripts.test.command", "Run Python and Rust tests"),
    "validate": ("eng.scripts.validation.profiles", "Run a validation profile"),
    "benchmark": ("eng.scripts.benchmark.command", "Measure playback, opening and rendering"),
    "profile": ("eng.scripts.profiling.command", "Measure process resources or transport"),
    "package": ("eng.scripts.package.command", "Build distribution packages"),
    "release": ("eng.scripts.release.command", "Plan or verify a release"),
    "doctor": ("eng.scripts.build.doctor", "Inspect toolchains and native dependencies"),
    "clean": ("eng.scripts.build.clean", "Clean engineering outputs"),
}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=COMMANDS, help="Engineering operation")
    parser.add_argument("arguments", nargs=argparse.REMAINDER, help="Arguments for the selected operation")
    args = parser.parse_args(argv)
    module = importlib.import_module(COMMANDS[args.command][0])
    try:
        return module.main(args.arguments)
    except (OSError, RuntimeError, ValueError) as error:
        print(f"{args.command}: {error}", file=sys.stderr)
        return 1

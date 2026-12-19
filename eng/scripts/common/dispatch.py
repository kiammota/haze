# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Forward a command to an existing engineering module."""

import runpy
import sys


def dispatch(module, args):
    previous = sys.argv
    try:
        sys.argv = [module, *args]
        runpy.run_module(module, run_name="__main__")
        return 0
    except SystemExit as result:
        return result.code if isinstance(result.code, int) else int(result.code is not None)
    finally:
        sys.argv = previous


def select(argv, choices, description):
    import argparse

    parser = argparse.ArgumentParser(description=description)
    parser.add_argument("operation", choices=choices)
    parser.add_argument("arguments", nargs=argparse.REMAINDER)
    return parser.parse_args(argv)

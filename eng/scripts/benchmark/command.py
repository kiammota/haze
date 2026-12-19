# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Run the Haze benchmark suite."""

from eng.scripts.common.dispatch import dispatch


def main(argv=None):
    return dispatch("eng.scripts.benchmark.bench", argv or [])

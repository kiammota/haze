# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Profile process resources or transport transitions."""

from eng.scripts.common.dispatch import dispatch, select

OPERATIONS = {"resources": "eng.scripts.profiling.resources", "playback": "eng.scripts.benchmark.play_stop"}


def main(argv=None):
    args = select(argv, OPERATIONS, __doc__)
    return dispatch(OPERATIONS[args.operation], args.arguments)

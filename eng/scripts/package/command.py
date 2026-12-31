# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Build Haze application, plugin and installer packages."""

from eng.scripts.common.dispatch import dispatch, select

OPERATIONS = {name: f"eng.scripts.package.{name}" for name in
              ("app", "plugins", "appimage", "dmg", "inno", "msi", "assemble", "integrity")}


def main(argv=None):
    args = select(argv, OPERATIONS, __doc__)
    return dispatch(OPERATIONS[args.operation], args.arguments)

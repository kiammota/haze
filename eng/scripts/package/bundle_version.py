# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Convert a release version to the numeric version accepted by macOS bundles."""

import re


def bundle_version(version):
    # macOS accepts three numeric components. The full release version remains
    # available in the application and the release manifest.
    match = re.fullmatch(r"([0-9]+\.[0-9]+)(?:\.([0-9]+))?(?:\.[0-9]+)?(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?", version)
    if not match:
        raise ValueError(f"Invalid bundle version: {version}")
    return match.group(1) + "." + (match.group(2) or "0")

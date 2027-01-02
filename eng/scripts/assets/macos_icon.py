# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Build an ICNS from the Haze icon using the native macOS tools."""

import argparse
import logging
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from eng.scripts.common.native import run_native
from eng.scripts.common.process import ROOT

SOURCE = ROOT / "assets/icon/haze-icon-1024.png"
ASSETS = ROOT / "crates/ui/app/assets"


def generate_icon(source, assets, work, nightly, run=run_native):
    iconset = work / "haze.iconset"
    iconset.mkdir()
    for size in (16, 32, 128, 256, 512):
        for scale in (1, 2):
            suffix = "@2x" if scale == 2 else ""
            output = iconset / f"icon_{size}x{size}{suffix}.png"
            pixels = str(size * scale)
            run(["sips", "-z", pixels, pixels, source, "--out", output], quiet=True)
    image = work / "haze.icns"
    run(["iconutil", "-c", "icns", "-o", image, iconset])
    destination = assets / ("haze-nightly.icns" if nightly else "haze.icns")
    shutil.copy2(image, destination)
    return destination


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--nightly", action="store_true")
    args = parser.parse_args(argv)
    if sys.platform != "darwin":
        parser.error("macOS with sips and iconutil is required")
    try:
        with tempfile.TemporaryDirectory(prefix="haze-icon-") as temporary:
            print(generate_icon(SOURCE, ASSETS, Path(temporary), args.nightly))
    except (OSError, RuntimeError, subprocess.TimeoutExpired) as error:
        logging.error("%s", error)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

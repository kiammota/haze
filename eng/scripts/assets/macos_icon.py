# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Generate macOS app icons with Xcode and Icon Composer."""

import argparse
import logging
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from eng.scripts.common.process import ROOT, capture

SWIFT = ROOT / "eng/packaging/macos/to8.swift"


def run_native(command, env):
    result = capture([str(arg) for arg in command], env=env, timeout=180)
    if result.returncode:
        raise RuntimeError(f"{command[0]} failed ({result.returncode}): {result.stderr or result.stdout}")


def generate_icon(assets, work, nightly, ictool, env, run=run_native):
    source = assets / "logo" / ("macOS-nightly.icon" if nightly else "macOS.icon")
    output = "haze-nightly" if nightly else "haze"
    if not source.is_dir():
        raise FileNotFoundError(source)
    shutil.copytree(source, work / "haze.icon")
    car = work / "car"
    car.mkdir()
    run(["xcrun", "actool", work / "haze.icon", "--compile", car, "--platform", "macosx",
         "--minimum-deployment-target", "11.0", "--app-icon", "haze",
         "--output-partial-info-plist", car / "partial.plist", "--errors", "--warnings"], env)
    iconset = work / "haze.iconset"
    iconset.mkdir()
    images = []
    for size in (16, 32, 128, 256, 512):
        for scale in (1, 2):
            name = f"icon_{size}x{size}" + ("@2x" if scale == 2 else "") + ".png"
            image = iconset / name
            run([ictool, source, "--export-image", "--output-file", image, "--platform", "macOS",
                 "--rendition", "Default", "--width", str(size), "--height", str(size),
                 "--scale", str(scale)], env)
            images.append(image)
    run(["xcrun", "swift", SWIFT, *images], env)
    icns = work / f"{output}.icns"
    run(["iconutil", "-c", "icns", "-o", icns, iconset], env)
    # Publish only after both native tools have completed successfully.
    shutil.copy2(car / "Assets.car", assets / f"{output}.car")
    shutil.copy2(icns, assets / f"{output}.icns")
    return assets / f"{output}.car", assets / f"{output}.icns"


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--nightly", action="store_true")
    parser.add_argument("--ictool", type=Path, default=Path(os.environ.get(
        "ICTOOL", "/Applications/Icon Composer.app/Contents/Executables/ictool")))
    parser.add_argument("--developer-dir", type=Path, default=Path(os.environ.get(
        "DEVELOPER_DIR", "/Applications/Xcode.app/Contents/Developer")))
    args = parser.parse_args(argv)
    if sys.platform != "darwin":
        parser.error("macOS with Xcode and Icon Composer is required")
    env = dict(os.environ, DEVELOPER_DIR=str(args.developer_dir))
    assets = ROOT / "crates/ui/app/assets"
    try:
        with tempfile.TemporaryDirectory(prefix="haze-icon-") as temporary:
            for path in generate_icon(assets, Path(temporary), args.nightly, args.ictool, env):
                print(path)
    except (OSError, RuntimeError, subprocess.TimeoutExpired) as error:
        logging.error("%s", error)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

# Copyright (C) 2026 ItsAlphaNeon
# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Build a macOS disk image with its installer layout."""

import argparse
import logging
import os
import plistlib
import shutil
import subprocess
import tempfile
import time
from pathlib import Path

from eng.scripts.common.process import ROOT
from eng.scripts.common.native import channel_name, cli_error, require_platform, run_native

HERE = ROOT / "eng/packaging/macos"
LAYOUT = HERE / "finder_layout.applescript"


def instructions(name, appname):
    return f"""How to open {name} the first time

{name} isn't notarized by Apple (that needs a paid Apple developer account the project doesn't have), so macOS stops
it the first time it is opened.

1. Drag {name} to Applications (in this window).
2. Open it from Applications. macOS says it can't check it: choose Done.
3. Open System Settings, then Privacy & Security. Near the bottom, next to "{name}" was blocked, choose Open Anyway,
   and then Open.

Or, instead of 2 and 3, paste this into Terminal and press Return:

    xattr -dr com.apple.quarantine "/Applications/{appname}"

After that it opens like any other app, and the updates it installs itself don't ask again.

Its plugins for other DAWs (VST3 and CLAP) aren't in here: they're the release's plugin download.
"""


def mounted_path(plist):
    data = plistlib.loads(plist.encode("utf-8"))
    for entity in data.get("system-entities", []):
        if entity.get("mount-point"):
            return Path(entity["mount-point"])
    raise RuntimeError("hdiutil did not report a mount point")


def find_image_mount(image, run):
    result = run(["hdiutil", "info", "-plist"], quiet=True, check=False)
    if result.returncode:
        return None
    data = plistlib.loads(result.stdout.encode("utf-8"))
    for item in data.get("images", []):
        path = item.get("image-path")
        if path and Path(path).resolve() == image.resolve():
            for entity in item.get("system-entities", []):
                if entity.get("mount-point"):
                    return Path(entity["mount-point"])
    return None


def detach(mount, run):
    result = run(["hdiutil", "detach", mount, "-quiet"], check=False)
    if result.returncode:
        time.sleep(3)
        run(["hdiutil", "detach", mount, "-quiet", "-force"])


def build_dmg(app, output, channel="stable", *, run=run_native, here=HERE):
    app = Path(app).resolve(strict=True)
    output = Path(output).resolve()
    output.parent.mkdir(parents=True, exist_ok=True)
    name = "Haze Nightly" if channel == "nightly" else "Haze"
    art = Path(here) / "art" / channel
    with tempfile.TemporaryDirectory(prefix="haze-dmg-") as temporary:
        work = Path(temporary)
        stage = work / "stage"
        (stage / ".background").mkdir(parents=True)
        run(["ditto", app, stage / app.name])
        (stage / "Applications").symlink_to("/Applications", target_is_directory=True)
        run(["tiffutil", "-cathidpicheck", art / "background.png", art / "background@2x.png",
             "-out", stage / ".background/background.tiff"], quiet=True)
        icons = sorted((app / "Contents/Resources").glob("*.icns"))
        if icons:
            shutil.copy2(icons[0], stage / ".VolumeIcon.icns")
        (stage / f"How to open {name}.txt").write_text(instructions(name, app.name), encoding="utf-8")
        size = int(run(["du", "-sm", stage], quiet=True).stdout.split()[0]) + 40
        image = work / "rw.dmg"
        run(["hdiutil", "create", "-quiet", "-srcfolder", stage, "-volname", name,
             "-fs", "HFS+", "-format", "UDRW", "-size", f"{size}m", image])
        mount = None
        attach_attempted = False
        try:
            attach_attempted = True
            result = run(["hdiutil", "attach", "-plist", "-readwrite", "-noverify", "-noautoopen", image], quiet=True)
            mount = mounted_path(result.stdout)
            if (mount / ".VolumeIcon.icns").exists() and shutil.which("SetFile"):
                run(["SetFile", "-a", "C", mount], check=False)
            try:
                layout = run(["osascript", LAYOUT, mount.name, app.name, name], quiet=True, check=False, timeout=30)
                if layout.returncode:
                    logging.warning("Finder could not lay out the window: %s", layout.stderr.strip())
            except (OSError, subprocess.TimeoutExpired) as error:
                logging.warning("Finder could not lay out the window: %s", error)
            for _ in range(10):
                if (mount / ".DS_Store").exists():
                    break
                time.sleep(1)
            run(["chmod", "-Rf", "go-w", mount], check=False)
            run(["sync"])
            detach(mount, run)
            attach_attempted = False
        finally:
            if attach_attempted:
                try:
                    mount = mount or find_image_mount(image, run)
                    if mount:
                        run(["hdiutil", "detach", mount, "-quiet", "-force"], check=False)
                except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired) as error:
                    logging.error("Could not clean up mounted image: %s", error)
        # Keep an existing output intact if conversion fails.
        with tempfile.TemporaryDirectory(prefix=".haze-dmg-", dir=output.parent) as destination:
            compressed = Path(destination) / "final.dmg"
            run(["hdiutil", "convert", "-quiet", image, "-format", "UDZO",
                 "-imagekey", "zlib-level=9", "-o", compressed])
            os.replace(compressed, output)
    return output


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("channel", nargs="?", type=channel_name, default="stable")
    args = parser.parse_args(argv)
    try:
        require_platform("darwin")
        print(build_dmg(args.app, args.output, args.channel))
        return 0
    except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired, plistlib.InvalidFileException) as error:
        return cli_error(error)


if __name__ == "__main__":
    logging.basicConfig(level=logging.INFO, format="%(levelname)s %(message)s")
    raise SystemExit(main())

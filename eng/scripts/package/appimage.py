# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Build a Linux AppImage from a Haze executable."""

import argparse
import os
import platform
import shutil
import subprocess
import tempfile
from pathlib import Path

from eng.scripts.common.process import ROOT
from eng.scripts.common.native import channel_name, cli_error, require_platform, run_native


def desktop_entry(source, version, name, icon):
    if "\n" in version or "\r" in version:
        raise ValueError("Version must fit on one line")
    lines = []
    for line in source.splitlines():
        for key, value in (("Name=", name), ("Icon=", icon), ("StartupWMClass=", icon)):
            if line.startswith(key):
                line = key + value
                break
        lines.append(line)
        if line == "[Desktop Entry]":
            lines.append("X-AppImage-Version=" + version)
    return "\n".join(lines) + "\n"


def copy_runtime_assets(source, destination):
    kits = Path(source) / "haze-kits"
    if kits.is_dir():
        shutil.copytree(kits, Path(destination) / "haze-kits")


def build_appimage(program, version, output, channel="stable", *, run=run_native, assets=None, runtime_assets=None):
    program = Path(program).resolve(strict=True)
    output = Path(output).resolve()
    assets = Path(assets) if assets else ROOT / "crates/ui/app/assets"
    icon_id, name = ("haze-nightly", "Haze Nightly") if channel == "nightly" else ("haze", "Haze")
    with tempfile.TemporaryDirectory(prefix="haze-appimage-") as temporary:
        appdir = Path(temporary) / "Haze.AppDir"
        binary = appdir / "usr/bin/haze"
        applications = appdir / "usr/share/applications"
        icons = appdir / "usr/share/icons/hicolor/256x256/apps"
        for directory in (binary.parent, applications, icons):
            directory.mkdir(parents=True)
        copy_runtime_assets(runtime_assets or ROOT / "assets", appdir / "usr/share/haze")
        shutil.copyfile(program, binary)
        binary.chmod(0o755)
        for icon in (icons / f"{icon_id}.png", appdir / f"{icon_id}.png"):
            shutil.copyfile(assets / "haze-desktop.png", icon)
            icon.chmod(0o644)
        (appdir / ".DirIcon").symlink_to(f"{icon_id}.png")
        desktop = desktop_entry((assets / "haze.desktop").read_text(encoding="utf-8"), version, name, icon_id)
        (appdir / f"{icon_id}.desktop").write_text(desktop, encoding="utf-8")
        (applications / f"{icon_id}.desktop").write_text(desktop, encoding="utf-8")
        # AppImage accepts an executable symlink as AppRun. The kernel runs the program directly.
        (appdir / "AppRun").symlink_to("usr/bin/haze")
        env = dict(os.environ, ARCH=platform.machine())
        run([os.environ.get("APPIMAGETOOL", "appimagetool"), "--no-appstream", appdir, output], env=env)
    return output


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("program", type=Path)
    parser.add_argument("version")
    parser.add_argument("output", type=Path)
    parser.add_argument("channel", nargs="?", type=channel_name, default="stable")
    args = parser.parse_args(argv)
    try:
        require_platform("linux")
        print(build_appimage(args.program, args.version, args.output, args.channel))
        return 0
    except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired) as error:
        return cli_error(error)


if __name__ == "__main__":
    raise SystemExit(main())

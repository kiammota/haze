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
    source = Path(source)
    destination = Path(destination)
    if source.exists() and not source.is_dir():
        raise ValueError(f"Runtime assets must be a directory: {source}")
    destination.mkdir(parents=True, exist_ok=True)
    if source.exists():
        shutil.copytree(source, destination, dirs_exist_ok=True)


def stage_desktop(prefix, version, channel, assets):
    """Install the desktop entry and icon under a Linux prefix."""
    icon_id, name = ("haze-nightly", "Haze Nightly") if channel == "nightly" else ("haze", "Haze")
    applications = Path(prefix) / "share/applications"
    icons = Path(prefix) / "share/icons/hicolor/256x256/apps"
    for directory in (applications, icons):
        directory.mkdir(parents=True, exist_ok=True)
    desktop = desktop_entry((Path(assets) / "haze.desktop").read_text(encoding="utf-8"), version, name, icon_id)
    (applications / f"{icon_id}.desktop").write_text(desktop, encoding="utf-8")
    shutil.copyfile(Path(assets) / "haze-desktop.png", icons / f"{icon_id}.png")
    (icons / f"{icon_id}.png").chmod(0o644)
    return icon_id, desktop


def build_appimage(program, version, output, channel="stable", *, run=run_native, assets=None, runtime_assets=None,
                   license_root=ROOT):
    program = Path(program).resolve(strict=True)
    output = Path(output).resolve()
    assets = Path(assets) if assets else ROOT / "crates/ui/app/assets"
    with tempfile.TemporaryDirectory(prefix="haze-appimage-") as temporary:
        appdir = Path(temporary) / "Haze.AppDir"
        binary = appdir / "usr/bin/haze"
        binary.parent.mkdir(parents=True)
        icon_id, desktop = stage_desktop(appdir / "usr", version, channel, assets)
        copy_runtime_assets(runtime_assets or ROOT / "assets", appdir / "usr/share/haze")
        licenses = appdir / "usr/share/licenses/haze"
        licenses.mkdir(parents=True)
        for name in ("LICENSE", "THIRD-PARTY-NOTICES.txt"):
            shutil.copy2(Path(license_root) / name, licenses / name)
        shutil.copyfile(program, binary)
        binary.chmod(0o755)
        icon = appdir / f"{icon_id}.png"
        shutil.copyfile(assets / "haze-desktop.png", icon)
        icon.chmod(0o644)
        (appdir / ".DirIcon").symlink_to(f"{icon_id}.png")
        (appdir / f"{icon_id}.desktop").write_text(desktop, encoding="utf-8")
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

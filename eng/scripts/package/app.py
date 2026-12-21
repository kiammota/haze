# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Build and sign the macOS application bundle."""

import argparse
import os
import plistlib
import shutil
import subprocess
from pathlib import Path

from eng.scripts.common.config import target_directory, workspace_version
from eng.scripts.common.files import remove_path
from eng.scripts.common.native import cli_error, require_platform, run_native
from eng.scripts.common.process import ROOT
from eng.scripts.package.bundle_version import bundle_version


def identity(channel):
    if channel == "nightly":
        return "Haze Nightly", "io.github.kiammota.haze.nightly", "haze-nightly"
    return "Haze", "io.github.kiammota.haze", "haze"


def info_plist(name, identifier, version):
    short = bundle_version(version)
    return {
        "CFBundleName": name, "CFBundleDisplayName": name, "CFBundleExecutable": "haze",
        "CFBundleIdentifier": identifier, "CFBundleIconFile": "haze", "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": short, "CFBundleVersion": short, "CFBundleInfoDictionaryVersion": "6.0",
        "LSApplicationCategoryType": "public.app-category.music", "LSMinimumSystemVersion": "11.0",
        "NSHighResolutionCapable": True,
        "NSMicrophoneUsageDescription": "Haze records and monitors your audio inputs on its mixer tracks.",
        "CFBundleDocumentTypes": [{"CFBundleTypeName": "FL Studio project", "CFBundleTypeRole": "Editor",
                                   "LSHandlerRank": "Alternate", "CFBundleTypeExtensions": ["flp"]}],
    }


def build_app(root, target, channel, version, *, install=False, home=None, run=run_native):
    name, identifier, icon = identity(channel)
    env = dict(os.environ, CARGO_TARGET_DIR=str(target))
    # The native runner executes in the repository root.
    run([os.environ.get("CARGO", "cargo"), "build", "--locked", "--release", "--bin", "haze", "-p", "haze"],
        env=env, cwd=root)
    app = target / "bundled" / f"{name}.app"
    remove_path(app)
    contents = app / "Contents"
    (contents / "MacOS").mkdir(parents=True)
    (contents / "Resources").mkdir()
    shutil.copy2(target / "release/haze", contents / "MacOS/haze")
    if (root / "assets").is_dir():
        shutil.copytree(root / "assets", contents / "Resources", dirs_exist_ok=True)
    shutil.copy2(root / "crates/ui/app/assets" / f"{icon}.icns", contents / "Resources/haze.icns")
    (contents / "Info.plist").write_bytes(plistlib.dumps(info_plist(name, identifier, version)))
    (contents / "PkgInfo").write_text("APPL????", encoding="ascii")
    run(["codesign", "--force", "--sign", "-", app], cwd=root)
    if install:
        destination = (Path.home() if home is None else home) / "Applications" / app.name
        destination.parent.mkdir(parents=True, exist_ok=True)
        remove_path(destination)
        run(["ditto", app, destination], cwd=root)
    return app


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--install", action="store_true")
    parser.add_argument("--channel", choices=("stable", "nightly"),
                        default=os.environ.get("HAZE_CHANNEL", "stable"))
    parser.add_argument("--version", default=os.environ.get("HAZE_VERSION"))
    args = parser.parse_args(argv)
    try:
        require_platform("darwin")
        app = build_app(ROOT, target_directory(), args.channel, args.version or workspace_version(), install=args.install)
        print(app)
    except (OSError, RuntimeError, subprocess.TimeoutExpired) as error:
        return cli_error(error)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

#!/usr/bin/env python3
# Copyright (C) 2026 ItsAlphaNeon
# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""The release's download names, per platform (docs/releasing.md). The build jobs name their files one way (`built`);
the release publishes them under `published`'s names. Those differ only for a nightly's zips, which say Nightly and
their platform rather than a version (the release they are in has it):

    Haze-Nightly-macOS-arm64.zip             the .app, zipped  (built: Haze-<version>-macos-aarch64.zip)
    Haze-Nightly-Plugins-Windows-x64.zip     the plugins       (Haze-Plugins-<version>-windows-x86_64.zip)
    Haze-Nightly-Plugins-Linux-x64.zip
    Haze-Nightly-Plugins-macOS-arm64.zip

Haze's release page finds the files by these names.

    names.py rename <dist> <channel> <version>     gives the built files in <dist> their published names
"""

import os
import sys

# Rust's platform names (the manifest's), and the download's.
PLATFORMS = {"windows-x86_64": "Windows-x64", "linux-x86_64": "Linux-x64", "macos-aarch64": "macOS-arm64"}


def built(channel, version):
    """Per platform: the program/portable download, installer and plugins zip, as the build jobs name them."""
    stem = "HazeNightly" if channel == "nightly" else "Haze"
    prefix = "haze-nightly" if channel == "nightly" else "haze"
    portable_prefix = "Haze-Nightly" if channel == "nightly" else "Haze"
    plugins = lambda p: f"Haze-Plugins-{version}-{p}.zip"
    return {
        "windows-x86_64": {
            "program": f"{portable_prefix}-{version}-win-x64-portable.zip",
            "portable": f"{portable_prefix}-{version}-win-x64-portable.zip",
            "installer": f"{prefix}-{version}-win-x64-setup.exe",
            "plugins": plugins("windows-x86_64"),
        },
        "linux-x86_64": {
            "program": f"{prefix}-{version}-linux-x86_64.AppImage",
            "installer": None,
            "plugins": plugins("linux-x86_64"),
            "archive": f"{portable_prefix}-{version}-linux-x86_64.tar.gz",
        },
        "macos-aarch64": {
            "program": f"Haze-{version}-macos-aarch64.zip",
            "installer": f"{stem}.dmg",
            "plugins": plugins("macos-aarch64"),
        },
    }


def published(channel, version):
    """The same files, as the release offers them."""
    out = built(channel, version)
    if channel == "nightly":
        out["macos-aarch64"]["program"] = "Haze-Nightly-macOS-arm64.zip"
        for p, files in out.items():
            files["plugins"] = f"Haze-Nightly-Plugins-{PLATFORMS[p]}.zip"
    return out


def rename(dist, channel, version):
    old, new = built(channel, version), published(channel, version)
    for p in old:
        for kind, name in old[p].items():
            src = name and os.path.join(dist, name)
            if src and os.path.isfile(src) and name != new[p][kind]:
                os.replace(src, os.path.join(dist, new[p][kind]))
                print(f"{name} -> {new[p][kind]}")


if __name__ == "__main__":
    if len(sys.argv) != 5 or sys.argv[1] != "rename":
        sys.exit(__doc__.rstrip().rsplit("\n", 1)[-1].strip())
    rename(*sys.argv[2:])

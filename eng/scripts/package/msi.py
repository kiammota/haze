# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Build the per-user Windows MSI with WiX 6."""

import argparse
import os
import re
import subprocess
import tempfile
from pathlib import Path

from eng.scripts.common.process import ROOT
from eng.scripts.common.native import cli_error, require_platform, run_native

PACKAGING = ROOT / "eng/packaging/windows"


def msi_version(version, channel):
    if channel == "stable":
        match = re.fullmatch(r"([0-9]+)\.([0-9]+)(?:\.([0-9]+))?(?:-rc\.([1-9][0-9]*))?", version)
        if not match:
            raise ValueError(f"Invalid stable version: {version}")
        if match.group(3) is None and not re.fullmatch(
            r"[0-9]{2}\.[1-9][0-9]*(?:-rc\.[1-9][0-9]*)?", version
        ):
            raise ValueError(f"Invalid stable version: {version}")
        major, minor, patch = (int(part or 0) for part in match.groups()[:3])
        candidate = int(match.group(4)) if match.group(4) else None
        # Windows Installer compares only three numeric components. Reserve
        # two decimal digits per patch for RCs and the final release.
        if major > 255 or minor > 255 or patch > 654 or (candidate is not None and candidate > 98):
            raise ValueError(f"Version exceeds MSI limits: {version}")
        build = patch * 100 + (candidate if candidate is not None else 99)
        return f"{major}.{minor}.{build}"
    match = re.fullmatch(r"([0-9]+)\.([0-9]+)\.([0-9]+)\.([0-9]+)", version)
    if not match:
        raise ValueError(f"Nightly version must be YEAR.MONTH.DAY.N: {version}")
    year, month, day, number = map(int, match.groups())
    if not 1 <= month <= 12 or not 1 <= day <= 31 or not 1 <= number < 100:
        raise ValueError(f"Invalid nightly version: {version}")
    return f"{year % 100}.{month}.{day * 100 + number}"


def build_msi(program, version, channel, plugins, output, *, run=run_native, packaging=PACKAGING, root=ROOT):
    if channel not in ("stable", "nightly"):
        raise ValueError(f"Unknown channel: {channel}")
    program = Path(program).resolve(strict=True)
    plugins = Path(plugins).resolve(strict=True)
    output = Path(output).resolve()
    msiversion = msi_version(version, channel)
    for kind in ("VST3", "CLAP"):
        folder = plugins / kind
        if not folder.is_dir() or not any(folder.iterdir()):
            raise ValueError(f"No {kind} plugins in {folder}")
    probes = sorted(path.name for path in (plugins / "CLAP").iterdir() if not path.name.startswith("."))
    if not probes:
        raise ValueError(f"No visible CLAP plugins in {plugins / 'CLAP'}")
    base = "HazeNightly" if channel == "nightly" else "Haze"
    assets = Path(root) / "crates/ui/app/assets"
    icon = assets / ("haze-nightly.ico" if channel == "nightly" else "haze.ico")
    packaging = Path(packaging).resolve()
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".haze-msi-", dir=output) as temporary:
        work = Path(temporary)
        installer = work / f"{base}.msi"
        command = [
            "wix", "build", "-arch", "x64", "-ext", "WixToolset.Util.wixext",
            "-d", f"Channel={channel}", "-d", f"Version={version}", "-d", f"MsiVersion={msiversion}",
            "-d", f"ProgramFile={program}", "-d", f"Plugins={plugins}", "-d", f"RuntimeAssets={Path(root) / 'assets'}", "-d", f"Probe={probes[0]}",
            "-d", f"Art={packaging / 'art' / channel}", "-d", f"Icon={icon}",
            "-d", f"DesktopIcon={assets / 'haze-desktop.ico'}",
            "-intermediatefolder", work / "msi", "-o", installer, packaging / "Package.wxs", packaging / "UI.wxs",
        ]
        run(command)
        os.replace(installer, output / installer.name)
    return output / f"{base}.msi"


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("program", type=Path)
    parser.add_argument("version")
    parser.add_argument("channel", choices=("stable", "nightly"))
    parser.add_argument("plugins", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args(argv)
    try:
        require_platform("win32")
        print(build_msi(args.program, args.version, args.channel, args.plugins, args.output))
        return 0
    except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired) as error:
        return cli_error(error)


if __name__ == "__main__":
    raise SystemExit(main())

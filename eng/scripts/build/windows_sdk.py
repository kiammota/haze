# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Locate MSVC and Windows SDK components without assuming a developer shell."""

import os
import shutil
import subprocess
from pathlib import Path

from eng.scripts.common.process import capture


def newest(directory):
    try:
        paths = [path for path in directory.iterdir() if path.is_dir()]
    except OSError:
        return []

    def version(path):
        return tuple(int(part) if part.isdigit() else -1 for part in path.name.split("."))

    return sorted(paths, key=version, reverse=True)


def discover(env=None, find=shutil.which, run=capture):
    env = os.environ if env is None else env
    roots = []
    if env.get("VCToolsInstallDir"):
        roots.append(Path(env["VCToolsInstallDir"]))
    cl = find("cl")
    if cl:
        directory = Path(cl).parent
        if (directory / "link.exe").is_file() and (directory / "cl.exe").is_file():
            compiler, linker = directory / "cl.exe", directory / "link.exe"
        else:
            compiler = linker = None
    else:
        compiler = linker = None
    programs = Path(env.get("ProgramFiles(x86)", "C:/Program Files (x86)"))
    vswhere = find("vswhere") or str(programs / "Microsoft Visual Studio/Installer/vswhere.exe")
    if not compiler and Path(vswhere).is_file():
        try:
            result = run([vswhere, "-latest", "-products", "*", "-requires",
                          "Microsoft.VisualStudio.Component.VC.Tools.x86.x64", "-property", "installationPath"],
                         timeout=15)
            if result.returncode == 0 and result.stdout.strip():
                roots.extend(newest(Path(result.stdout.strip()) / "VC/Tools/MSVC"))
        except (OSError, subprocess.TimeoutExpired):
            pass
    for root in roots:
        if compiler:
            break
        for bin_dir in (root / "bin/Hostx64/x64", root / "bin/Hostarm64/x64"):
            if (bin_dir / "cl.exe").is_file() and (bin_dir / "link.exe").is_file():
                compiler, linker = bin_dir / "cl.exe", bin_dir / "link.exe"
                break

    sdk_roots = [Path(env["WindowsSdkDir"])] if env.get("WindowsSdkDir") else []
    sdk_roots.append(programs / "Windows Kits/10")
    sdk = None
    for root in sdk_roots:
        for include in newest(root / "Include"):
            version = include.name
            if ((include / "um/Windows.h").is_file() and (root / "Lib" / version / "um/x64/kernel32.lib").is_file()
                    and (root / "Lib" / version / "ucrt/x64/ucrt.lib").is_file()):
                sdk = {"path": str(root), "version": version}
                break
        if sdk:
            break
    return {"cl": str(compiler) if compiler else None, "link": str(linker) if linker else None, "sdk": sdk}

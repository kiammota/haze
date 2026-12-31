# Copyright (C) 2026 Kiam Mota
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


EXCLUDED_LIBRARY_PREFIXES = (
    "ld-linux",
    "libc.so",
    "libm.so",
    "libdl.so",
    "libpthread.so",
    "librt.so",
    "libresolv.so",
    "libutil.so",
    "libnsl.so",
    "libnss_",
    "libanl.so",
    "libBrokenLocale.so",
    "libthread_db.so",
    "libgcc_s.so",
    "libstdc++.so",
    # Never bundle system GPU drivers, Vulkan/OpenGL loaders, or display/audio server protocols.
    "libGL",
    "libEGL",
    "libGLES",
    "libGLX",
    "libGLdispatch",
    "libOpenGL",
    "libvulkan",
    "libdrm",
    "libgbm",
    "libnvidia",
    "libcuda",
    "libOpenCL",
    "libLLVM",
    "libgallium",
    "libglapi",
    "libMesa",
    "libX11",
    "libXext",
    "libXrender",
    "libXrandr",
    "libXcursor",
    "libXi",
    "libXfixes",
    "libxcb",
    "libxkbcommon",
    "libwayland",
    "libasound.so",
    "libjack",
    "libpulse",
    "libpipewire",
    "libspa",
    "libdbus",
    "libsystemd",
    "libselinux",
    "libcap",
    "libfontconfig",
    "libfreetype",
    "libharfbuzz",
    "libexpat",
    "libz.so",
)


def is_excluded_library(name):
    return any(name.startswith(prefix) for prefix in EXCLUDED_LIBRARY_PREFIXES)


def parse_ldd_libraries(output):
    """Extract resolved shared library paths from `ldd` output."""
    libraries = []
    for line in output.splitlines():
        if "=>" not in line:
            continue
        _, right = line.split("=>", 1)
        right = right.strip()
        if right.startswith("not found"):
            raise RuntimeError(f"Unresolved dynamic library in AppImage binary: {line.strip()}")
        path_text = right.split(" (", 1)[0].strip()
        if path_text.startswith("/"):
            libraries.append(Path(path_text))
    return libraries


def bundle_runtime_libraries(binary, appdir, *, run=run_native):
    """Copy non-system runtime shared libraries into `usr/lib`, excluding GPU drivers and core ABI libs."""
    with binary.open("rb") as stream:
        if stream.read(4) != b"\x7fELF":
            return []
    if not shutil.which("ldd"):
        return []
    result = subprocess.run(["ldd", str(binary)], capture_output=True, text=True, timeout=60)
    if result.returncode != 0:
        return []
    bundled = []
    lib_dir = appdir / "usr/lib"
    for source in parse_ldd_libraries(result.stdout):
        if is_excluded_library(source.name) or not source.is_file():
            continue
        lib_dir.mkdir(parents=True, exist_ok=True)
        dest = lib_dir / source.name
        if not dest.exists():
            shutil.copy2(source.resolve(), dest)
            dest.chmod(0o644)
            bundled.append(dest)
    if bundled and shutil.which("patchelf"):
        run(["patchelf", "--set-rpath", "$ORIGIN/../lib", binary])
    return bundled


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
        bundled_libs = bundle_runtime_libraries(binary, appdir, run=run)
        icon = appdir / f"{icon_id}.png"
        shutil.copyfile(assets / "haze-desktop.png", icon)
        icon.chmod(0o644)
        (appdir / ".DirIcon").symlink_to(f"{icon_id}.png")
        (appdir / f"{icon_id}.desktop").write_text(desktop, encoding="utf-8")
        # AppImage accepts an executable symlink as AppRun when no extra usr/lib path is needed.
        if bundled_libs and not shutil.which("patchelf"):
            apprun = appdir / "AppRun"
            apprun.write_text(
                '#!/bin/sh\n'
                'HERE="$(dirname "$(readlink -f "$0")")"\n'
                'export LD_LIBRARY_PATH="${HERE}/usr/lib${LD_LIBRARY_PATH:+:${LD_LIBRARY_PATH}}"\n'
                'exec "${HERE}/usr/bin/haze" "$@"\n',
                encoding="utf-8",
            )
            apprun.chmod(0o755)
        else:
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

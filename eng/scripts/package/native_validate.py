# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Inspect native release installers and render audio with their packaged programs."""

import argparse
import filecmp
import os
import plistlib
import struct
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

from eng.scripts.common.process import ROOT, capture
from eng.scripts.package.bundle_version import bundle_version
from eng.scripts.package.linux_validate import check_reference_tone, check_runtime_assets, compare_audio, make_project
from eng.scripts.package.plugins import plugin_config
from eng.scripts.release.names import built


def checked(command, directory, *, env=None, timeout=180):
    result = capture([str(arg) for arg in command], cwd=directory, env=env, timeout=timeout)
    if result.returncode:
        raise RuntimeError(f"{command[0]} exited {result.returncode}: "
                           f"{(result.stderr + result.stdout)[-6000:]}")
    return result.stdout


def pe_machine(stream):
    """Read the PE machine field without executing the file."""
    header = stream.read(64)
    if len(header) != 64 or header[:2] != b"MZ":
        raise ValueError("Invalid Windows executable")
    offset = struct.unpack_from("<I", header, 60)[0]
    if not 64 <= offset <= 1024 * 1024:
        raise ValueError("Invalid PE header offset")
    stream.seek(offset)
    pe = stream.read(6)
    if len(pe) != 6 or pe[:4] != b"PE\0\0":
        raise ValueError("Invalid PE header")
    return struct.unpack_from("<H", pe, 4)[0]


def check_windows_plugins(path):
    names = [item["name"] for item in plugin_config()["plugins"]]
    with zipfile.ZipFile(path) as archive:
        entries = archive.namelist()
        for name in names:
            for suffix in (f"/VST3/{name}.vst3/Contents/x86_64-win/{name}.vst3",
                           f"/CLAP/{name}.clap"):
                matches = [entry for entry in entries if ("/" + entry.lstrip("/")).endswith(suffix)]
                if len(matches) != 1:
                    raise ValueError(f"Expected one {suffix} in {path}")
                with archive.open(matches[0]) as stream:
                    if pe_machine(stream) != 0x8664:
                        raise ValueError(f"Expected x86-64 plugin: {matches[0]}")


def windows_programs(downloads, names, work):
    portable = downloads / names["program"]
    with portable.open("rb") as stream:
        if pe_machine(stream) != 0x8664:
            raise ValueError(f"Expected x86-64 executable: {portable}")
    check_windows_plugins(downloads / names["plugins"])
    extracted = work / "msi"
    extracted.mkdir()
    # An administrative image extracts the package without installing it.
    checked(["msiexec.exe", "/a", downloads / names["installer"], "/qn",
             f"TARGETDIR={extracted}", "/l*v", work / "msi.log"], work, timeout=600)
    matches = [path for path in extracted.rglob("*") if path.is_file() and path.name.lower() == portable.name.lower()]
    if len(matches) != 1 or not filecmp.cmp(portable, matches[0], shallow=False):
        raise ValueError("The MSI did not contain the same executable as the portable download")
    return [portable, matches[0]]


def check_installed_kit(resources):
    source = ROOT / "assets/haze-kits/essentials"
    if not (source / "manifest.json").is_file():
        raise ValueError(f"Source kit manifest missing: {source}")
    check_runtime_assets(source, resources / "haze-kits/essentials")


def mac_app(bundle, version, work):
    with (bundle / "Contents/Info.plist").open("rb") as stream:
        info = plistlib.load(stream)
    if (info.get("CFBundleExecutable"), info.get("CFBundleShortVersionString"),
            info.get("CFBundleVersion")) != ("haze", bundle_version(version), bundle_version(version)):
        raise ValueError(f"Invalid application metadata: {bundle}")
    executable = bundle / "Contents/MacOS/haze"
    if not executable.is_file():
        raise ValueError(f"Missing application executable: {bundle}")
    if "arm64" not in checked(["lipo", "-archs", executable], work).split():
        raise ValueError(f"Missing arm64 application architecture: {bundle}")
    checked(["codesign", "--verify", "--deep", "--strict", bundle], work)
    return executable


def mac_programs(downloads, names, version, channel, work):
    extracted = work / "zip"
    extracted.mkdir()
    checked(["ditto", "-x", "-k", downloads / names["program"], extracted], work)
    appname = "Haze Nightly.app" if channel == "nightly" else "Haze.app"
    zipped = mac_app(extracted / appname, version, work)
    check_installed_kit(zipped.parent.parent / "Resources")
    plugins = work / "plugins"
    plugins.mkdir()
    checked(["ditto", "-x", "-k", downloads / names["plugins"], plugins], work)
    for plugin in plugin_config()["plugins"]:
        for extension, folder in (("vst3", "VST3"), ("clap", "CLAP")):
            bundles = list(plugins.glob(f"*/{folder}/{plugin['name']}.{extension}"))
            if len(bundles) != 1:
                raise ValueError(f"Expected one signed {plugin['name']}.{extension}")
            executable = bundles[0] / "Contents/MacOS" / plugin["name"]
            if "arm64" not in checked(["lipo", "-archs", executable], work).split():
                raise ValueError(f"Missing arm64 plugin architecture: {executable}")
            checked(["codesign", "--verify", "--strict", bundles[0]], work)
    image = downloads / names["installer"]
    checked(["hdiutil", "verify", image], work, timeout=300)
    mount = work / "mount"
    mount.mkdir()
    attached = False
    try:
        checked(["hdiutil", "attach", "-readonly", "-nobrowse", "-noautoopen", "-mountpoint", mount,
                 image], work, timeout=300)
        attached = True
        mounted = mac_app(mount / appname, version, work)
        check_installed_kit(mounted.parent.parent / "Resources")
        if not filecmp.cmp(zipped, mounted, shallow=False):
            raise ValueError("The DMG and ZIP application executables differ")
        # Render from the extracted ZIP after the image is detached.
        return [zipped]
    finally:
        if attached or os.path.ismount(mount):
            checked(["hdiutil", "detach", mount], work, timeout=180)


def isolated_env(directory):
    directory.mkdir()
    env = dict(os.environ)
    for name in ("HAZE_FACTORY", "HAZE_GPU_ADAPTER", "HAZE_GPU_BACKEND"):
        env.pop(name, None)
    for name in ("HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "HAZE_USER_DIR", "TMP", "TEMP", "TMPDIR"):
        path = directory / name.lower()
        path.mkdir()
        env[name] = str(path.resolve())
    return env


def smoke_audio(programs, reference, work):
    project = make_project(work / "project")
    outputs = []
    for index, binary in enumerate([reference, *programs]):
        output = work / f"render-{index}.wav"
        env = isolated_env(work / f"profile-{index}")
        checked([binary, "--render", project, output, "--builtin-only", "--seconds", "1"],
                work, env=env, timeout=180)
        if index == 0:
            check_reference_tone(output, project.parent / "tone.wav")
        else:
            error = compare_audio(outputs[0], output)
            print(f"{binary.name}: audio max error {error:g}", flush=True)
        outputs.append(output)


def validate(directory, platform, version, channel, reference):
    directory = directory.resolve(strict=True)
    reference = reference.resolve(strict=True)
    names = built(channel, version)[platform]
    for name in names.values():
        if name and not (directory / name).is_file():
            raise ValueError(f"Missing download: {name}")
    if (platform == "windows-x86_64" and sys.platform != "win32") or (
            platform == "macos-aarch64" and sys.platform != "darwin"):
        raise ValueError("Native package validation requires its matching operating system")
    with tempfile.TemporaryDirectory(prefix="haze-native-") as temporary:
        work = Path(temporary)
        if platform == "windows-x86_64":
            programs = windows_programs(directory, names, work)
            check_installed_kit(programs[1].parent / "share/haze")
        elif platform == "macos-aarch64":
            programs = mac_programs(directory, names, version, channel, work)
        else:
            raise ValueError(f"Unsupported platform: {platform}")
        smoke_audio(programs, reference, work)
    print(f"{platform}: native downloads inspected and audio verified", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--directory", type=Path, required=True)
    parser.add_argument("--platform", choices=("windows-x86_64", "macos-aarch64"), required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--channel", choices=("stable", "nightly"), required=True)
    parser.add_argument("--reference", type=Path, required=True)
    args = parser.parse_args()
    try:
        validate(args.directory, args.platform, args.version, args.channel, args.reference)
    except (OSError, ValueError, RuntimeError, subprocess.TimeoutExpired, zipfile.BadZipFile) as error:
        print(f"Native package validation: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

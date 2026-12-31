# Copyright (C) 2026 Kiam Mota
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


def check_windows_portable(path, channel, work):
    """Safely extract the portable ZIP and validate its executable, helpers, and resources."""
    exe_name = "HazeNightly.exe" if channel == "nightly" else "Haze.exe"
    extracted = work / "portable"
    extracted.mkdir(parents=True, exist_ok=True)
    root = extracted.resolve()
    with zipfile.ZipFile(path) as archive:
        bad = archive.testzip()
        if bad:
            raise ValueError(f"Corrupt entry in {path.name}: {bad}")
        for info in archive.infolist():
            rel = Path(*[part for part in info.filename.replace("\\", "/").split("/") if part])
            if info.filename.startswith(("/", "\\")) or ".." in rel.parts:
                raise ValueError(f"Unsafe zip entry in {path.name}: {info.filename}")
            dest = (root / rel).resolve()
            if not dest.is_relative_to(root):
                raise ValueError(f"Zip path traversal in {path.name}: {info.filename}")
            if info.is_dir():
                dest.mkdir(parents=True, exist_ok=True)
            else:
                dest.parent.mkdir(parents=True, exist_ok=True)
                with archive.open(info) as src, dest.open("wb") as dst:
                    dst.write(src.read())
    exes = [p for p in extracted.rglob("*") if p.is_file() and p.name.lower() == exe_name.lower()]
    if len(exes) != 1:
        raise ValueError(f"Expected one {exe_name} in {path.name}")
    portable_exe = exes[0]
    portable_dir = portable_exe.parent
    with portable_exe.open("rb") as stream:
        if pe_machine(stream) != 0x8664:
            raise ValueError(f"Expected x86-64 executable: {portable_exe}")
    if not (portable_dir / ".haze-portable").is_file():
        raise ValueError(f"Missing .haze-portable marker in {path.name}")
    for license_name in ("LICENSE", "THIRD-PARTY-NOTICES.txt"):
        if not (portable_dir / license_name).is_file():
            raise ValueError(f"Missing {license_name} in {path.name}")
    helper = portable_dir / "haze-bridge32.exe"
    if helper.is_file():
        with helper.open("rb") as stream:
            if pe_machine(stream) != 0x14c:
                raise ValueError(f"Expected 32-bit x86 bridge helper: {helper}")
    check_installed_kit(portable_dir / "share/haze")
    return portable_exe


def check_windows_registry(channel, install_dir):
    """Verify Inno Setup registered Uninstall, install record, and .hz file association."""
    import winreg

    record_name = "Nightly" if channel == "nightly" else "Stable"
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, rf"Software\Haze\Install\{record_name}") as key:
        path_val, _ = winreg.QueryValueEx(key, "Path")
        installer_val, _ = winreg.QueryValueEx(key, "Installer")
        uninstall_subkey, _ = winreg.QueryValueEx(key, "UninstallKey")
        if Path(path_val).resolve() != install_dir.resolve() or installer_val != "inno":
            raise ValueError(f"Unexpected install record: {path_val!r}, {installer_val!r}")
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, uninstall_subkey) as key:
        display_name, _ = winreg.QueryValueEx(key, "DisplayName")
        if "Haze" not in display_name:
            raise ValueError(f"Unexpected Uninstall DisplayName: {display_name!r}")
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Software\Classes\.hz") as key:
        prog_id, _ = winreg.QueryValueEx(key, "")
        expected_prog = "HazeNightly.Project" if channel == "nightly" else "Haze.Project"
        if prog_id != expected_prog:
            raise ValueError(f"Unexpected .hz association ProgId: {prog_id!r}")


def windows_programs(downloads, names, work, *, channel="stable", reference=None, test_install=False):
    portable_zip = downloads / names["portable"]
    portable_exe = check_windows_portable(portable_zip, channel, work)
    if reference is not None and not filecmp.cmp(reference, portable_exe, shallow=False):
        raise ValueError("The portable ZIP did not contain the same executable as the release build")
    check_windows_plugins(downloads / names["plugins"])
    installer = downloads / names["installer"]
    with installer.open("rb") as stream:
        if pe_machine(stream) not in (0x14c, 0x8664):
            raise ValueError(f"Expected valid PE installer: {installer}")
    programs = [portable_exe]
    if test_install:
        install_dir = work / "installed"
        log_file = work / "inno-install.log"
        checked([
            installer,
            "/VERYSILENT",
            "/SUPPRESSMSGBOXES",
            "/NORESTART",
            "/SP-",
            f"/DIR={install_dir}",
            '/TASKS=associatehz,!desktopicon,!installplugins',
            f"/LOG={log_file}",
        ], work, timeout=600)
        exe_name = "HazeNightly.exe" if channel == "nightly" else "Haze.exe"
        installed_exe = install_dir / exe_name
        if not installed_exe.is_file() or not filecmp.cmp(portable_exe, installed_exe, shallow=False):
            raise ValueError("The Inno Setup installer did not install the expected Haze executable")
        if not (install_dir / "unins000.exe").is_file():
            raise ValueError("Missing unins000.exe after Inno Setup installation")
        check_installed_kit(install_dir / "share/haze")
        check_windows_registry(channel, install_dir)
        # Verify upgrade preserves user files and updates cleanly.
        user_marker = install_dir / "user-keep-check.txt"
        user_marker.write_text("keep", encoding="utf-8")
        checked([
            installer,
            "/VERYSILENT",
            "/SUPPRESSMSGBOXES",
            "/NORESTART",
            "/SP-",
            f"/DIR={install_dir}",
            '/TASKS=associatehz,!desktopicon,!installplugins',
        ], work, timeout=600)
        if not user_marker.is_file() or user_marker.read_text(encoding="utf-8") != "keep":
            raise ValueError("Installer upgrade removed user files")
        user_marker.unlink()
        programs.append(installed_exe)
    return programs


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


def validate(directory, platform, version, channel, reference, *, test_install=False):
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
            try:
                programs = windows_programs(directory, names, work, channel=channel,
                                            reference=reference, test_install=test_install)
                smoke_audio(programs, reference, work)
            finally:
                if test_install:
                    uninstaller = work / "installed/unins000.exe"
                    if uninstaller.is_file():
                        checked([uninstaller, "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"], work, timeout=600)
                    exe_name = "HazeNightly.exe" if channel == "nightly" else "Haze.exe"
                    if (work / "installed" / exe_name).exists():
                        raise ValueError("Silent uninstaller did not remove the installed Haze executable")
        elif platform == "macos-aarch64":
            programs = mac_programs(directory, names, version, channel, work)
            smoke_audio(programs, reference, work)
        else:
            raise ValueError(f"Unsupported platform: {platform}")
    print(f"{platform}: native downloads inspected and audio verified", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--directory", type=Path, required=True)
    parser.add_argument("--platform", choices=("windows-x86_64", "macos-aarch64"), required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--channel", choices=("stable", "nightly"), required=True)
    parser.add_argument("--reference", type=Path, required=True)
    parser.add_argument("--test-install", action="store_true",
                        help="Run silent Inno Setup install, upgrade, audio check, and uninstall on Windows")
    args = parser.parse_args()
    try:
        validate(args.directory, args.platform, args.version, args.channel, args.reference,
                 test_install=args.test_install)
    except (OSError, ValueError, RuntimeError, subprocess.TimeoutExpired, zipfile.BadZipFile) as error:
        print(f"Native package validation: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

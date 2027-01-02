# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Build the Windows Inno Setup installer and portable ZIP package."""

import argparse
import base64
import os
import re
import shutil
import subprocess
import tempfile
import zipfile
from pathlib import Path

from eng.scripts.common.native import cli_error, require_platform, run_native
from eng.scripts.common.process import ROOT
from eng.scripts.release.names import built

PACKAGING = ROOT / "eng/packaging/windows"


def find_iscc():
    """Locate the Inno Setup compiler (`ISCC.exe`)."""
    candidates = []
    if env := os.environ.get("ISCC"):
        candidates.append(Path(env))
    if which := shutil.which("iscc"):
        candidates.append(Path(which))
    for base in (
        os.environ.get("LOCALAPPDATA"),
        os.environ.get("ProgramFiles(x86)"),
        os.environ.get("ProgramFiles"),
    ):
        if base:
            candidates.append(Path(base) / "Programs/Inno Setup 6/ISCC.exe")
            candidates.append(Path(base) / "Inno Setup 6/ISCC.exe")
    for candidate in candidates:
        if candidate.is_file():
            return candidate
    raise RuntimeError("Inno Setup compiler (ISCC.exe) not found; install Inno Setup 6 or set ISCC")


def find_signtool():
    """Locate Windows SDK `signtool.exe`, or return None when unavailable."""
    if env := os.environ.get("SIGNTOOL"):
        path = Path(env)
        if path.is_file():
            return path
    if which := shutil.which("signtool"):
        return Path(which)
    kits = Path(os.environ.get("ProgramFiles(x86)", r"C:\Program Files (x86)")) / r"Windows Kits\10\bin"
    if kits.is_dir():
        for version in sorted(kits.iterdir(), reverse=True):
            candidate = version / "x64/signtool.exe"
            if candidate.is_file():
                return candidate
    return None


def signing_config(work):
    """Prepare optional Authenticode signing credentials from environment variables."""
    pfx_b64 = os.environ.get("WINDOWS_SIGN_CERT_BASE64", "").strip()
    pfx_path_env = os.environ.get("WINDOWS_SIGN_CERT_PATH", "").strip()
    if not pfx_b64 and not pfx_path_env:
        return None
    signtool = find_signtool()
    if signtool is None:
        raise RuntimeError("Windows signing certificate is configured, but signtool.exe was not found")
    if pfx_b64:
        pfx_path = work / "codesign.pfx"
        pfx_path.write_bytes(base64.b64decode(pfx_b64))
    else:
        pfx_path = Path(pfx_path_env).resolve(strict=True)
    password = os.environ.get("WINDOWS_SIGN_CERT_PASSWORD", "")
    timestamp = os.environ.get("WINDOWS_SIGN_TIMESTAMP_URL", "http://timestamp.digicert.com").strip()
    return {
        "signtool": signtool,
        "pfx": pfx_path,
        "password": password,
        "timestamp": timestamp,
    }


def sign_binary(path, config, *, run=run_native):
    """Authenticode-sign a Windows executable when signing credentials are provided."""
    if config is None:
        return False
    command = [
        config["signtool"], "sign", "/fd", "SHA256",
        "/f", config["pfx"],
    ]
    if config["password"]:
        command.extend(["/p", config["password"]])
    if config["timestamp"]:
        command.extend(["/tr", config["timestamp"], "/td", "SHA256"])
    command.append(path)
    run(command)
    return True


def numeric_version(version, channel):
    """Convert a stable or nightly version string into a 4-part Windows VERSIONINFO string."""
    if channel == "stable":
        match = re.fullmatch(r"([0-9]+)\.([0-9]+)(?:\.([0-9]+))?(?:-rc\.([1-9][0-9]*))?", version)
        if not match:
            raise ValueError(f"Invalid stable version: {version}")
        if match.group(3) is None and not re.fullmatch(
            r"[0-9]{2}\.[1-9][0-9]*(?:-rc\.[1-9][0-9]*)?", version
        ):
            raise ValueError(f"Invalid stable version: {version}")
        major, minor, patch = (int(part or 0) for part in match.groups()[:3])
        candidate = int(match.group(4)) if match.group(4) else 0
        if any(value > 65535 for value in (major, minor, patch, candidate)):
            raise ValueError(f"Version exceeds Windows numeric limit: {version}")
        return f"{major}.{minor}.{patch}.{candidate}"
    match = re.fullmatch(r"([0-9]+)\.([0-9]+)\.([0-9]+)\.([0-9]+)", version)
    if not match:
        raise ValueError(f"Nightly version must be YEAR.MONTH.DAY.N: {version}")
    parts = [int(group) for group in match.groups()]
    if not 1 <= parts[1] <= 12 or not 1 <= parts[2] <= 31 or not 1 <= parts[3] <= 65535 or parts[0] > 65535:
        raise ValueError(f"Invalid nightly version: {version}")
    return ".".join(str(part) for part in parts)


def copy_runtime_assets(source, destination):
    source = Path(source)
    destination = Path(destination)
    destination.mkdir(parents=True, exist_ok=True)
    if source.is_dir():
        shutil.copytree(source, destination, dirs_exist_ok=True)


def stage_app_tree(program, destination, version, channel, *, bridge32=None, root=ROOT, portable=False):
    """Stage the Windows application directory with helper processes, resources, and licenses."""
    program = Path(program).resolve(strict=True)
    destination = Path(destination)
    destination.mkdir(parents=True, exist_ok=True)
    exe_name = "HazeNightly.exe" if channel == "nightly" else "Haze.exe"
    shutil.copy2(program, destination / exe_name)
    if bridge32 is not None:
        bridge32 = Path(bridge32).resolve(strict=True)
        shutil.copy2(bridge32, destination / "haze-bridge32.exe")
    copy_runtime_assets(Path(root) / "assets", destination / "share/haze")
    for name in ("LICENSE", "THIRD-PARTY-NOTICES.txt"):
        shutil.copy2(Path(root) / name, destination / name)
    if portable:
        (destination / ".haze-portable").write_text(
            f"channel={channel}\nversion={version}\n", encoding="utf-8", newline="\n"
        )
    return destination / exe_name


def build_portable_zip(program, version, channel, output, *, bridge32=None, root=ROOT,
                       sign_config=None, run=run_native):
    """Build `Haze-<version>-win-x64-portable.zip`."""
    if channel not in ("stable", "nightly"):
        raise ValueError(f"Unknown channel: {channel}")
    output = Path(output).resolve()
    output.parent.mkdir(parents=True, exist_ok=True)
    filename = built(channel, version)["windows-x86_64"]["portable"]
    folder_name = Path(filename).stem
    with tempfile.TemporaryDirectory(prefix=".haze-portable-", dir=output.parent) as temporary:
        work = Path(temporary)
        stage = work / folder_name
        exe = stage_app_tree(program, stage, version, channel, bridge32=bridge32, root=root, portable=True)
        if sign_config is not None:
            sign_binary(exe, sign_config, run=run)
            helper = stage / "haze-bridge32.exe"
            if helper.is_file():
                sign_binary(helper, sign_config, run=run)
        staged_zip = work / filename
        with zipfile.ZipFile(staged_zip, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as archive:
            for item in sorted(stage.rglob("*")):
                arcname = item.relative_to(work).as_posix()
                if item.is_dir():
                    archive.write(item, arcname + "/")
                else:
                    archive.write(item, arcname)
        os.replace(staged_zip, output)
    return output


def build_inno(program, version, channel, plugins, output, *, bridge32=None, run=run_native,
               packaging=PACKAGING, root=ROOT):
    """Build `haze-<version>-win-x64-setup.exe` using Inno Setup 6 (`ISCC.exe`)."""
    if channel not in ("stable", "nightly"):
        raise ValueError(f"Unknown channel: {channel}")
    program = Path(program).resolve(strict=True)
    plugins = Path(plugins).resolve(strict=True)
    output = Path(output).resolve()
    for kind in ("VST3", "CLAP"):
        folder = plugins / kind
        if not folder.is_dir() or not any(folder.iterdir()):
            raise ValueError(f"No {kind} plugins in {folder}")
    num_version = numeric_version(version, channel)
    setup_name = built(channel, version)["windows-x86_64"]["installer"]
    setup_stem = Path(setup_name).stem
    assets = Path(root) / "crates/ui/app/assets"
    icon = assets / ("haze-nightly.ico" if channel == "nightly" else "haze.ico")
    desktop_icon = assets / "haze-desktop.ico"
    packaging = Path(packaging).resolve()
    output.mkdir(parents=True, exist_ok=True)
    iscc = find_iscc()
    with tempfile.TemporaryDirectory(prefix=".haze-inno-", dir=output) as temporary:
        work = Path(temporary)
        sign_cfg = signing_config(work)
        stage = work / "app"
        exe = stage_app_tree(program, stage, version, channel, bridge32=bridge32, root=root, portable=False)
        if sign_cfg is not None:
            sign_binary(exe, sign_cfg, run=run)
            helper = stage / "haze-bridge32.exe"
            if helper.is_file():
                sign_binary(helper, sign_cfg, run=run)
        out_dir = work / "out"
        out_dir.mkdir()
        command = [
            iscc,
            "/Qp",
            f"/DChannel={channel}",
            f"/DDisplayVersion={version}",
            f"/DNumericVersion={num_version}",
            f"/DSourceDir={stage}",
            f"/DPluginsDir={plugins}",
            f"/DIconFile={icon}",
            f"/DDesktopIconFile={desktop_icon}",
            f"/DOutputDir={out_dir}",
            f"/DOutputBase={setup_stem}",
        ]
        if sign_cfg is not None:
            sign_spec = f'"{sign_cfg["signtool"]}" sign /fd SHA256 /f "{sign_cfg["pfx"]}"'
            if sign_cfg["password"]:
                sign_spec += f' /p "{sign_cfg["password"]}"'
            if sign_cfg["timestamp"]:
                sign_spec += f' /tr "{sign_cfg["timestamp"]}" /td SHA256'
            sign_spec += " $f"
            command.extend(["/DSignToolSpec=1", f"/Shaze={sign_spec}"])
        command.append(packaging / "haze.iss")
        run(command)
        installer = out_dir / setup_name
        if not installer.is_file():
            raise RuntimeError(f"Inno Setup did not produce {installer}")
        os.replace(installer, output / setup_name)
    return output / setup_name


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("program", type=Path)
    parser.add_argument("version")
    parser.add_argument("channel", choices=("stable", "nightly"))
    parser.add_argument("plugins", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--bridge32", type=Path)
    parser.add_argument("--portable-out", type=Path)
    args = parser.parse_args(argv)
    try:
        require_platform("win32")
        installer = build_inno(args.program, args.version, args.channel, args.plugins, args.output,
                               bridge32=args.bridge32)
        print(installer)
        if args.portable_out:
            with tempfile.TemporaryDirectory(prefix=".haze-sign-") as tmp:
                sign_cfg = signing_config(Path(tmp))
                portable = build_portable_zip(args.program, args.version, args.channel, args.portable_out,
                                              bridge32=args.bridge32, sign_config=sign_cfg)
                print(portable)
        return 0
    except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired) as error:
        return cli_error(error)


if __name__ == "__main__":
    raise SystemExit(main())

# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Assemble one platform's release downloads from previously built artifacts."""

import argparse
import os
import platform
import shutil
import stat
import subprocess
import tarfile
import tempfile
import zipfile
from pathlib import Path

from eng.scripts.common.config import target_directory
from eng.scripts.common.native import cli_error, run_native
from eng.scripts.common.process import ROOT
from eng.scripts.package import appimage, dmg, inno
from eng.scripts.package.plugins import plugin_config
from eng.scripts.release.names import built

HOSTS = {("Windows", "x86_64"): "windows-x86_64", ("Linux", "x86_64"): "linux-x86_64",
         ("Darwin", "arm64"): "macos-aarch64"}


def host_target(system, machine):
    machine = {"amd64": "x86_64", "aarch64": "arm64"}.get(machine.lower(), machine.lower())
    return HOSTS.get((system, machine))


def copy_entry(source, destination):
    if source.is_dir():
        shutil.copytree(source, destination, symlinks=True)
    else:
        shutil.copy2(source, destination, follow_symlinks=False)


def zip_tree(source, output):
    """Preserve executable modes and symlinks in Linux plugin bundles."""
    def add(archive, path):
        name = path.relative_to(source.parent).as_posix()
        if path.is_symlink():
            info = zipfile.ZipInfo(name)
            info.create_system = 3
            info.external_attr = (stat.S_IFLNK | 0o777) << 16
            archive.writestr(info, os.readlink(path))
        elif path.is_dir():
            archive.write(path, name + "/")
            for child in sorted(path.iterdir()):
                add(archive, child)
        else:
            archive.write(path, name)

    with zipfile.ZipFile(output, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as archive:
        add(archive, source)


def linux_archive(program, output, version, root, channel="stable"):
    prefix_name = "Haze-Nightly" if channel == "nightly" else "Haze"
    with tempfile.TemporaryDirectory(prefix="haze-linux-") as temporary:
        tree = Path(temporary) / f"{prefix_name}-{version}-linux-x86_64"
        (tree / "bin").mkdir(parents=True)
        shutil.copy2(program, tree / "bin/haze")
        (tree / "bin/haze").chmod(0o755)
        for name in ("LICENSE", "THIRD-PARTY-NOTICES.txt"):
            shutil.copy2(root / name, tree / name)
        appimage.stage_desktop(tree, version, channel, root / "crates/ui/app/assets")
        appimage.copy_runtime_assets(root / "assets", tree / "share/haze")
        with tarfile.open(output, "w:gz") as archive:
            archive.add(tree, arcname=tree.name)


def stage_plugins(root, target, destination):
    for kind, extension in (("VST3", ".vst3"), ("CLAP", ".clap")):
        (destination / kind).mkdir(parents=True)
        for plugin in plugin_config(root)["plugins"]:
            name = plugin["name"] + extension
            source = target / "bundled" / name
            if not source.exists():
                raise ValueError(f"Missing built plugin: {source}")
            copy_entry(source, destination / kind / name)
    shutil.copy2(root / "eng/packaging/plugins-readme.txt", destination / "README.txt")
    for name in ("LICENSE", "THIRD-PARTY-NOTICES.txt"):
        shutil.copy2(root / name, destination / name)


def assemble(host, channel, version, output, *, root=ROOT, target=None, run=run_native):
    if host not in HOSTS.values() or channel not in ("stable", "nightly"):
        raise ValueError("Unsupported platform or channel")
    target = target or target_directory(root)
    output = Path(output).resolve()
    output.parent.mkdir(parents=True, exist_ok=True)
    names = built(channel, version)[host]
    with tempfile.TemporaryDirectory(prefix=".haze-release-", dir=output.parent) as temporary:
        work = Path(temporary)
        downloads = work / "downloads"
        downloads.mkdir()
        plugins = work / f"Haze-Plugins-{version}"
        stage_plugins(root, target, plugins)
        if host == "macos-aarch64":
            app = target / "bundled" / ("Haze Nightly.app" if channel == "nightly" else "Haze.app")
            if not app.is_dir():
                raise ValueError(f"Missing built application: {app}")
            run(["ditto", "-c", "-k", "--keepParent", app, downloads / names["program"]])
            run(["ditto", "-c", "-k", "--keepParent", plugins, downloads / names["plugins"]])
            dmg.build_dmg(app, downloads / names["installer"], channel, run=run)
        else:
            program = target / "release" / ("haze.exe" if host == "windows-x86_64" else "haze")
            if not program.is_file():
                raise ValueError(f"Missing built application: {program}")
            zip_tree(plugins, downloads / names["plugins"])
            if host == "windows-x86_64":
                bridge32 = target / "i686-pc-windows-msvc/release/haze-bridge32.exe"
                bridge = bridge32 if bridge32.is_file() else None
                sign_cfg = inno.signing_config(work)
                inno.build_portable_zip(program, version, channel, downloads / names["portable"],
                                        bridge32=bridge, root=root, sign_config=sign_cfg, run=run)
                inno.build_inno(program, version, channel, plugins, downloads, bridge32=bridge,
                                run=run, root=root, packaging=root / "eng/packaging/windows")
            else:
                appimage.build_appimage(program, version, downloads / names["program"], channel, run=run,
                                        assets=root / "crates/ui/app/assets", runtime_assets=root / "assets",
                                        license_root=root)
                linux_archive(program, downloads / names["archive"], version, root, channel)
        expected = {name for name in names.values() if name}
        if {path.name for path in downloads.iterdir() if path.is_file()} != expected:
            raise ValueError("Packaging did not produce all expected downloads")
        output.mkdir(parents=True, exist_ok=True)
        for name in sorted(expected):
            os.replace(downloads / name, output / name)
    return [output / name for name in sorted(expected)]


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    native = host_target(platform.system(), platform.machine())
    parser.add_argument("--platform", choices=tuple(HOSTS.values()), default=native)
    parser.add_argument("--channel", choices=("stable", "nightly"), default=os.environ.get("HAZE_CHANNEL", "stable"))
    parser.add_argument("--version", default=os.environ.get("HAZE_VERSION"), required=not os.environ.get("HAZE_VERSION"))
    parser.add_argument("--output", type=Path, default=ROOT / "dist")
    args = parser.parse_args(argv)
    try:
        if not args.platform or native != args.platform:
            raise ValueError("Release assembly requires the matching native platform and architecture")
        for path in assemble(args.platform, args.channel, args.version, args.output):
            print(path)
        return 0
    except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired) as error:
        return cli_error(error)


if __name__ == "__main__":
    raise SystemExit(main())

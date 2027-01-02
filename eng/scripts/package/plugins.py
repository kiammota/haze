# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Build VST3 and CLAP bundles and optionally install them for the current user."""

import argparse
import json
import os
import platform
import plistlib
import shutil
import subprocess
import sys
import tomllib
from pathlib import Path

from eng.scripts.common.config import target_directory, workspace_version
from eng.scripts.common.files import remove_path
from eng.scripts.common.native import cli_error, run_native
from eng.scripts.common.process import ROOT
from eng.scripts.package.bundle_version import bundle_version


def plugin_config(root=ROOT):
    with (root / "eng/config/plugins.json").open(encoding="utf-8") as f:
        return json.load(f)


def bundle_layout(system, machine):
    arm = machine.lower() in ("arm64", "aarch64")
    if system == "Darwin":
        return "MacOS", "", "lib", ".dylib"
    if system == "Windows":
        return ("arm64-win" if arm else "x86_64-win"), ".vst3", "", ".dll"
    if system == "Linux":
        return ("aarch64-linux" if arm else "x86_64-linux"), ".so", "lib", ".so"
    raise RuntimeError(f"Unsupported plugin platform: {system}")


def install_dirs(system, env, home):
    if system == "Windows":
        if not env.get("LOCALAPPDATA"):
            raise RuntimeError("LOCALAPPDATA is required to install plugins")
        base = Path(env["LOCALAPPDATA"]) / "Programs/Common"
        return base / "VST3", base / "CLAP"
    if system == "Darwin":
        base = home / "Library/Audio/Plug-Ins"
        return base / "VST3", base / "CLAP"
    return home / ".vst3", home / ".clap"


def module_path(bundle, name, system, arch, suffix):
    if system != "Darwin" and bundle.suffix == ".clap":
        return bundle
    return bundle / "Contents" / arch / (name + suffix)


def plugin_plist(package, name, extension, version):
    numeric_version = bundle_version(version)
    # Keep the macOS bundle identity stable across the sampler's package rename.
    bundle_package = "lemon-sampler" if package == "haze-sampler" else package
    return {
        "CFBundleDevelopmentRegion": "English", "CFBundleExecutable": name,
        "CFBundleIdentifier": f"org.lemonstudio.{bundle_package}.{extension}",
        "CFBundleInfoDictionaryVersion": "6.0", "CFBundleName": name, "CFBundleDisplayName": name,
        "CFBundlePackageType": "BNDL", "CFBundleSignature": "????",
        "CFBundleShortVersionString": numeric_version, "CFBundleVersion": numeric_version, "NSHighResolutionCapable": True,
    }


def stamp(path, timestamp):
    os.utime(path, ns=(timestamp, timestamp))


def same_build(source, destination):
    try:
        a, b = source.stat(), destination.stat()
        return (a.st_size, a.st_mtime_ns) == (b.st_size, b.st_mtime_ns)
    except FileNotFoundError:
        return False


def build_batches(root, plugins):
    """Separate standalone exports from plugins also used with the linked feature."""
    linked = set()
    for manifest in (root / "plugins").glob("*/Cargo.toml"):
        with manifest.open("rb") as file:
            data = tomllib.load(file)
        for section in [data, *data.get("target", {}).values()]:
            for kind in ("dependencies", "build-dependencies", "dev-dependencies"):
                for dependency in section.get(kind, {}).values():
                    if (isinstance(dependency, dict) and "linked" in dependency.get("features", [])
                            and "path" in dependency):
                        with (manifest.parent / dependency["path"] / "Cargo.toml").open("rb") as file:
                            linked.add(tomllib.load(file)["package"]["name"])
    shared = [plugin["package"] for plugin in plugins if plugin["package"] not in linked]
    separate = [[plugin["package"]] for plugin in plugins if plugin["package"] in linked]
    return ([shared] if shared else []) + separate


def make_bundle(library, bundle, package, name, version, system, arch, suffix, *, run):
    remove_path(bundle)
    if system == "Darwin":
        contents = bundle / "Contents"
        module = contents / arch / name
        module.parent.mkdir(parents=True)
        shutil.copy2(library, module)
        (contents / "PkgInfo").write_text("BNDL????", encoding="ascii")
        (contents / "Info.plist").write_bytes(plistlib.dumps(plugin_plist(package, name, bundle.suffix[1:], version)))
        run(["codesign", "--force", "--sign", "-", bundle])
    elif bundle.suffix == ".clap":
        bundle.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(library, bundle)
        module = bundle
    else:
        module = module_path(bundle, name, system, arch, suffix)
        module.parent.mkdir(parents=True)
        shutil.copy2(library, module)
    stamp(module, library.stat().st_mtime_ns)
    return module


def build_plugins(root=ROOT, target=None, *, install=False, packages=None, system=None, machine=None,
                  env=None, home=None, run=run_native):
    env = dict(os.environ if env is None else env)
    system = system or platform.system()
    machine = machine or platform.machine()
    home = home or Path.home()
    target = target or target_directory(root, env)
    arch, suffix, prefix, extension = bundle_layout(system, machine)
    config = plugin_config(root)
    plugins = config["plugins"]
    if packages:
        unknown = set(packages) - {plugin["package"] for plugin in plugins}
        if unknown:
            raise ValueError(f"Unknown plugin packages: {', '.join(sorted(unknown))}")
        plugins = [plugin for plugin in plugins if plugin["package"] in packages]
    version = env.get("HAZE_VERSION") or workspace_version(root)
    output, build = target / "bundled", target
    output.mkdir(parents=True, exist_ok=True)
    env["CARGO_TARGET_DIR"] = str(build)
    if install:
        vst3_dir, clap_dir = install_dirs(system, env, home)
        # A partial build must not remove legacy installations of unrelated plugins.
        if not packages:
            for old in config["legacy_names"]:
                for directory, suffix_old in ((vst3_dir, ".vst3"), (clap_dir, ".clap")):
                    remove_path(directory / (old + suffix_old))

    # Share compilation where feature unification cannot suppress a plugin's exports.
    for batch in build_batches(root, plugins):
        packages_to_build = [arg for package in batch for arg in ("-p", package)]
        run([env.get("CARGO", "cargo"), "build", "--locked", "--release", "--lib", *packages_to_build],
            cwd=root, env=env)
    bundles = []
    for plugin in plugins:
        package, stem, name = (plugin[key] for key in ("package", "stem", "name"))
        library = build / "release" / (prefix + stem + extension)
        if not library.is_file():
            raise RuntimeError(f"Cargo did not produce {library}")
        vst3, clap = output / (name + ".vst3"), output / (name + ".clap")
        for bundle in (vst3, clap):
            make_bundle(library, bundle, package, name, version, system, arch, suffix, run=run)
            bundles.append(bundle)
            print(bundle)
        if install:
            copies = ((vst3, vst3_dir / vst3.name), (clap, clap_dir / clap.name))
            if all(same_build(module_path(src, name, system, arch, suffix),
                              module_path(dst, name, system, arch, suffix)) for src, dst in copies):
                print(f"{name} is installed and up to date")
                continue
            for src, dst in copies:
                remove_path(dst)
                dst.parent.mkdir(parents=True, exist_ok=True)
                if src.is_dir():
                    shutil.copytree(src, dst)
                else:
                    shutil.copy2(src, dst)
    return bundles


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--install", action="store_true")
    parser.add_argument("--package", action="append", help="Build only this plugin package (repeatable)")
    args = parser.parse_args(argv)
    try:
        build_plugins(install=args.install, packages=args.package)
    except (OSError, RuntimeError, ValueError, subprocess.TimeoutExpired) as error:
        return cli_error(error)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

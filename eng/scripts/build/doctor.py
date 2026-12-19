# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Inspect installed Rust toolchains and native build dependencies."""

import argparse
import platform
import shutil
import subprocess
from pathlib import Path

from eng.scripts.build.windows_sdk import discover as windows_sdk
from eng.scripts.common.process import capture, write_json


def inspect():
    system = platform.system()
    required = ["cargo", "rustc"]
    native = {"Windows": ["cl", "link", "wix"], "Darwin": ["xcode-select", "xcrun", "codesign", "hdiutil"],
              "Linux": ["cc", "pkg-config", "clang"]}.get(system, [])
    tools = {name: shutil.which(name) for name in dict.fromkeys(required + native + ["rustup", "git"])}
    details = {}
    libraries = {}
    if system == "Windows":
        msvc = windows_sdk()
        tools.update({name: msvc[name] for name in ("cl", "link")})
        libraries["windows_sdk"] = msvc["sdk"]
    for name, command in (("rustc", ["rustc", "-vV"]), ("cargo", ["cargo", "--version"]),
                          ("rust_targets", ["rustup", "target", "list", "--installed"]),
                          ("xcode", ["xcode-select", "-p"])):
        if name == "xcode" and system != "Darwin":
            continue
        if not tools.get(command[0]):
            continue
        try:
            result = capture(command, timeout=15)
            details[name] = {"exit_code": result.returncode, "output": (result.stdout or result.stderr).strip()}
        except (OSError, subprocess.TimeoutExpired) as error:
            details[name] = {"error": str(error)}
    if system == "Darwin" and tools.get("xcrun"):
        try:
            result = capture(["xcrun", "--show-sdk-path"], timeout=15)
            libraries["macos_sdk"] = result.stdout.strip() if result.returncode == 0 else None
            result = capture(["xcrun", "--find", "clang"], timeout=15)
            tools["clang"] = result.stdout.strip() if result.returncode == 0 else None
        except (OSError, subprocess.TimeoutExpired):
            libraries["macos_sdk"] = None
            tools["clang"] = None
    if system == "Linux" and tools.get("pkg-config"):
        for name in ("alsa", "jack", "wayland-client", "xkbcommon"):
            try:
                libraries[name] = capture(["pkg-config", "--modversion", name], timeout=15).stdout.strip() or None
            except (OSError, subprocess.TimeoutExpired):
                libraries[name] = None
    return {"system": system, "machine": platform.machine(), "tools": tools, "details": details,
            "native_libraries": libraries, "missing_required": [name for name in required if not tools[name]],
            "missing_native": [name for name in native if not tools[name]] + [name for name, version in libraries.items()
                                                                            if not version]
                              + (["clang"] if system == "Darwin" and not tools.get("clang") else [])}


def main(argv=None):
    import json

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--report", type=Path)
    parser.add_argument("--strict", action="store_true", help="Fail when native tools are missing too")
    args = parser.parse_args(argv)
    report = inspect()
    print(json.dumps(report, indent=2))
    if args.report:
        write_json(args.report, report)
    return int(bool(report["missing_required"] or (args.strict and report["missing_native"])))

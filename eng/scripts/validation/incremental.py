# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Validate changed workspace packages and their dependents using Cargo's existing target."""

import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import time
import tomllib

from eng.scripts.common.process import ROOT, start_process, stop_tree
from eng.scripts.test.environment import NO_MODAL


def query(command, *, root=ROOT, timeout=60):
    result = subprocess.run(command, cwd=root, stdin=subprocess.DEVNULL, capture_output=True,
                            timeout=timeout, check=False)
    if result.returncode:
        raise ValueError(result.stderr.decode(errors="replace").strip() or f"{command[0]} failed")
    return result.stdout


def changed_files(base=None, *, root=ROOT):
    if base is None:
        dirty = query(["git", "status", "--porcelain", "-z"], root=root)
        if dirty:
            base = "HEAD"
        else:
            parent = subprocess.run(["git", "rev-parse", "--verify", "HEAD^"], cwd=root,
                                    stdin=subprocess.DEVNULL, capture_output=True, timeout=30)
            if parent.returncode:
                return None
            base = "HEAD^"
    tracked = query(["git", "diff", "--name-only", "--no-renames", "-z", base, "--"], root=root)
    untracked = query(["git", "ls-files", "--others", "--exclude-standard", "-z"], root=root)
    return {os.fsdecode(p) for p in (tracked + untracked).split(b"\0") if p}


def workspace_packages(*, root=ROOT):
    data = json.loads(query([os.environ.get("CARGO", "cargo"), "metadata", "--locked", "--no-deps",
                             "--format-version", "1"], root=root))
    members = set(data["workspace_members"])
    return [package for package in data["packages"] if package["id"] in members]


def affected_packages(packages, paths, *, root=ROOT, requested=()):
    """Return None for the whole workspace, or names including reverse dependencies."""
    directories = {Path(p["manifest_path"]).parent.resolve(): p["name"] for p in packages}
    names = set(directories.values())
    if unknown := set(requested) - names:
        raise ValueError("Unknown workspace packages: " + ", ".join(sorted(unknown)))
    selected = set(requested)
    if paths is None and not requested:
        return None
    for path in paths or ():
        relative = Path(path)
        if (path in ("Cargo.toml", "Cargo.lock", "rustfmt.toml", "deny.toml")
                or path.startswith((".cargo/", "rust-toolchain"))):
            return None
        absolute = (root / relative).resolve()
        owners = [(directory, name) for directory, name in directories.items()
                  if absolute.is_relative_to(directory)]
        if owners:
            selected.add(max(owners, key=lambda item: len(item[0].parts))[1])
        elif relative.parts and relative.parts[0] in ("crates", "plugins") and relative.suffix in (".rs", ".toml"):
            return None
    dependents = {name: set() for name in names}
    # Registry and Git dependencies can resolve to a workspace member through [patch].
    patched = {}
    manifest = root / "Cargo.toml"
    if manifest.is_file():
        with manifest.open("rb") as file:
            patches = tomllib.load(file).get("patch", {})
        for registry in patches.values():
            for alias, entry in registry.items():
                if isinstance(entry, dict) and "path" in entry:
                    if name := directories.get((root / entry["path"]).resolve()):
                        patched[entry.get("package", alias)] = name
    for package in packages:
        for dependency in package["dependencies"]:
            path = dependency.get("path")
            name = directories.get(Path(path).resolve()) if path else patched.get(dependency["name"])
            if name:
                dependents[name].add(package["name"])
    pending = list(selected)
    while pending:
        for name in dependents[pending.pop()] - selected:
            selected.add(name)
            pending.append(name)
    return sorted(selected)


def commands(packages, *, python=False, build=False, jobs=None):
    cargo = os.environ.get("CARGO", "cargo")
    result = [("format", [cargo, "fmt", "--all", "--", "--check"], {})]
    if python:
        result.append(("python", [sys.executable, "-m", "unittest", "discover", "-s", "eng/tests",
                                  "-p", "test_*.py"], {}))
    if packages == []:
        return result
    scope = ["--workspace"] if packages is None else [arg for name in packages for arg in ("-p", name)]
    common = ["--locked", *scope, *(["--jobs", str(jobs)] if jobs else [])]
    result.append(("clippy", [cargo, "clippy", *common, "--all-targets", "--", "-D", "warnings", "--force-warn", "clippy::style"], {}))
    if build:
        result.append(("build", [cargo, "build", *common], {}))
    result.append(("test", [cargo, "test", *common, "--no-fail-fast", "--", "--show-output"], NO_MODAL))
    return result


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    scope = parser.add_mutually_exclusive_group()
    scope.add_argument("--base", help="Compare tracked changes against this Git revision")
    scope.add_argument("-p", "--package", action="append", default=[], help="Include a package and its dependents")
    scope.add_argument("--workspace", action="store_true", help="Validate every workspace package")
    parser.add_argument("--build", action="store_true", help="Also build the selected packages")
    parser.add_argument("--jobs", type=int)
    parser.add_argument("--timeout", type=float, default=1800, help="Timeout in seconds per step")
    parser.add_argument("--plan", action="store_true", help="Print commands without running them")
    args = parser.parse_args(argv)
    if args.timeout <= 0 or (args.jobs is not None and args.jobs < 1):
        parser.error("jobs and timeout must be positive")
    try:
        paths = set() if args.package or args.workspace else changed_files(args.base)
        packages = None if args.workspace else affected_packages(workspace_packages(), paths, requested=args.package)
        python = args.workspace or paths is None or any(
            p.startswith(("eng/", ".github/workflows/")) and p.endswith((".py", ".yml", ".yaml")) for p in paths
        )
        steps = commands(packages, python=python, build=args.build, jobs=args.jobs)
    except (OSError, ValueError, subprocess.TimeoutExpired) as error:
        parser.error(str(error))
    for name, command, extra_env in steps:
        print(f"{name}: {' '.join(command)}", flush=True)
        if args.plan:
            continue
        started = time.monotonic()
        process = start_process(command, cwd=ROOT, env=dict(os.environ, **extra_env))
        try:
            try:
                code = process.wait(timeout=args.timeout)
            except subprocess.TimeoutExpired:
                code = 124
        finally:
            stop_tree(process)
        print(f"{name}: exit {code}, {time.monotonic() - started:.2f}s", flush=True)
        if code:
            return code if code > 0 else 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

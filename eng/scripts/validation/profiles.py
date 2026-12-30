# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Run quick, standard, full or release validation with explicit evidence."""

import argparse
import contextlib
import dataclasses
import json
import platform
import tempfile
import uuid
from pathlib import Path

from eng.scripts.common.config import target_directory
from eng.scripts.common.process import ROOT
from eng.scripts.common.runner import Step, python_module, revision, run_steps
from eng.scripts.test.environment import NO_MODAL


def rust_case(package, name, *, ignored=False):
    command = python_module("eng.scripts.test.rust_case", "--package", package, "--filter", name)
    if package in ("clap", "vst2", "vst3"):
        command.extend(["--marker", name])
    if ignored:
        command.append("--ignored")
    return command


def file_requirement(path, description):
    return None if path and path.is_file() else f"Provide an existing {description}"


def make_steps(args, *, system=None, commit=None, data=None):
    system = system or platform.system()
    data = data or ROOT / "artifacts/eng/validation-data" / uuid.uuid4().hex
    jobs = str(args.jobs)
    cargo = ["cargo", "--locked"]
    steps = [
        Step("format", ["cargo", "fmt", "--all", "--", "--check"]),
        Step("syntax", python_module("eng.scripts.validation.syntax")),
        Step("python", python_module("eng.scripts.test.python_suite"), python_results=True),
    ]
    scope = ["-p", "haze"] if args.profile == "quick" else ["--workspace", "--all-targets"]
    steps.append(Step("check", [cargo[0], "check", *cargo[1:], "--jobs", jobs, *scope]))
    if args.profile == "quick":
        return steps
    if args.profile == "standard":
        steps.append(Step("project_tests", ["cargo", "test", "--locked", "--jobs", jobs,
                                            "-p", "hz", "-p", "flp", "-p", "session", "--", "--show-output"],
                          env=NO_MODAL, rust_results=True))
        return steps

    steps.extend([
        Step("clippy", ["cargo", "clippy", "--locked", "--workspace", "--all-targets", "--jobs", jobs,
                        "--", "-D", "warnings", "--force-warn", "clippy::style"]),
        Step("plugins", python_module("eng.scripts.package.plugins"), requires=["cargo"]),
        Step("rust_tests", ["cargo", "test", "--locked", "--workspace", "--jobs", jobs, "--", "--show-output"],
             depends=["plugins"], env=NO_MODAL, rust_results=True),
        Step("notices", python_module("eng.scripts.validation.notices", "--check"), requires=["cargo"]),
        Step("watermark", python_module("eng.scripts.validation.watermark")),
    ])
    bundle = target_directory() / "bundled"
    clap, vst3 = bundle / "HazeComp.clap", bundle / "HazeComp.vst3"
    steps.extend([
        Step("clap", rust_case("clap", "hosts_an_effect"), depends=["plugins"], env={"OS_CLAP_FX": str(clap)}),
        Step("vst3", rust_case("vst3", "hosts_a_plugin_from_env"), depends=["plugins"],
             env={"OS_VST3_PLUGIN": str(vst3)}),
    ])
    native = {"Windows": "windows", "Darwin": "macos", "Linux": "linux"}.get(system)
    if not native:
        steps.append(Step("native_unknown", skip=f"Unsupported host {system}", required=False))
    elif not args.native_window:
        steps.append(Step("native_" + native, skip="Use --native-window on a dedicated test desktop", required=False))
    elif system == "Linux":
        steps.append(Step("native_linux", python_module("eng.scripts.validation.linux_backends"),
                          requires=["cargo", "Xvfb", "weston"]))
    else:
        steps.append(Step("native_" + native, python_module("eng.scripts.validation.platform_smoke", "--backend", native),
                          env={**NO_MODAL, "HAZE_QA_BACKEND": native}))
    if args.profile != "release":
        return steps

    projects = [path.resolve() for path in args.project]
    valid_projects = all(path.is_file() and path.suffix.lower() in (".hz", ".flp") for path in projects)
    have_projects = valid_projects and {p.suffix.lower() for p in projects} >= {".hz", ".flp"}
    project_args = [item for path in projects for item in ("--project", str(path))]
    steps.append(Step("playback_latency", rust_case("session", "profile_play_after_idle", ignored=True)))
    steps.append(Step("projects_audio", python_module("eng.scripts.benchmark.bench", "--output", data / "bench.json",
                                                       "--repeat", "3", *project_args),
                      blocked=None if have_projects else "Provide existing HZ and FLP projects"))
    steps.append(Step("runtime_stress", python_module("eng.scripts.validation.runtime_stress", "--executable",
                                                       args.executable or "", "--output", data / "stress.csv",
                                                       *project_args),
                      blocked=(file_requirement(args.executable, "Haze executable") or
                               (None if have_projects else "Provide existing HZ and FLP projects"))))
    steps.append(Step("vst2", rust_case("vst2", "hosts_a_plugin_from_env"),
                      blocked=file_requirement(args.vst2, "VST2 fixture"),
                      env={"OS_VST2_PLUGIN": str(args.vst2.resolve())} if args.vst2 else {}))
    steps.append(Step("native_evidence", python_module("eng.scripts.validation.evidence", "--directory",
                                                        args.evidence or "", "--commit", commit or ""),
                      blocked=None if args.evidence and args.evidence.is_dir() and commit else
                      "Provide native full-profile reports for this commit"))
    integrity = python_module("eng.scripts.package.integrity", "--directory", args.artifacts or "",
                              "--channel", args.channel or "stable", "--version", args.version or "",
                              "--commit", commit or "")
    steps.append(Step("artifacts", integrity, requires=["minisign"],
                      blocked=None if args.artifacts and args.channel and args.version and commit else
                      "Provide --artifacts, --channel and --version"))
    steps.append(Step("gpu", python_module("eng.scripts.profiling.gpu_evidence", "verify", "--report",
                                            args.gpu_report or "", "--commit", commit or ""),
                      blocked=None if args.gpu_report and args.gpu_report.is_file() and commit else
                      "Provide measured GPU evidence from a native run"))
    return steps


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--profile", choices=("quick", "standard", "full", "release"), default="standard")
    parser.add_argument("--jobs", type=int, default=2)
    parser.add_argument("--timeout", type=float, default=1800, help="Seconds per step")
    parser.add_argument("--report", type=Path)
    parser.add_argument("--plan", action="store_true", help="Print steps without executing them")
    parser.add_argument("--native-window", action="store_true", help="Run native window tests on a dedicated desktop")
    parser.add_argument("--project", type=Path, action="append", default=[])
    parser.add_argument("--executable", type=Path)
    parser.add_argument("--vst2", type=Path)
    parser.add_argument("--evidence", type=Path)
    parser.add_argument("--gpu-report", type=Path)
    parser.add_argument("--artifacts", type=Path)
    parser.add_argument("--channel", choices=("stable", "nightly"))
    parser.add_argument("--version")
    args = parser.parse_args(argv)
    if args.jobs < 1 or args.timeout <= 0:
        parser.error("jobs and timeout must be positive")
    commit, _ = revision()
    if args.plan:
        steps = make_steps(args, commit=commit)
        print(json.dumps([dataclasses.asdict(step) for step in steps], indent=2))
        return 0
    context = {"channel": args.channel, "version": args.version} if args.profile == "release" else {}
    with contextlib.ExitStack() as stack:
        downloads, snapshot_error = None, None
        if args.profile == "release" and args.artifacts and args.channel and args.version:
            from eng.scripts.release.candidate import snapshot

            try:
                private = Path(stack.enter_context(tempfile.TemporaryDirectory(prefix="haze-candidate-"))) / "dist"
                downloads = snapshot(args.artifacts, private, args.channel, args.version)
                args.artifacts = private
            except (OSError, ValueError) as error:
                snapshot_error = str(error)
        steps = make_steps(args, commit=commit)
        if snapshot_error:
            next(step for step in steps if step.name == "artifacts").blocked = f"Cannot snapshot candidate: {snapshot_error}"
        return run_steps(steps, label=args.profile, timeout=args.timeout, report_path=args.report, context=context,
                         downloads=downloads)

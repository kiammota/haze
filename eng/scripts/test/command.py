# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Run Python infrastructure tests and selected Rust tests."""

import argparse

from eng.scripts.build.command import add_cargo_options, cargo_command
from eng.scripts.common.config import target_directory
from eng.scripts.common.runner import Step, python_module, run_steps
from eng.scripts.test.bundles import missing_modules
from eng.scripts.test.environment import NO_MODAL


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    add_cargo_options(parser)
    parser.add_argument("--suite", choices=("all", "python", "rust"), default="all")
    parser.add_argument("--filter", help="Rust test name filter")
    parser.add_argument("--no-fail-fast", action="store_true", help="Continue testing other packages after a failure")
    parser.add_argument("--bundled-plugins", action="store_true", help="Require and test the built HazeComp bundles")
    args = parser.parse_args(argv)
    if args.filter and args.suite == "python":
        parser.error("--filter requires Rust tests")
    if args.bundled_plugins and args.suite == "python":
        parser.error("--bundled-plugins requires Rust tests")
    try:
        rust = cargo_command("test", args, default_workspace=True)
    except ValueError as error:
        parser.error(str(error))
    if args.filter:
        rust.append(args.filter)
    if args.no_fail_fast:
        rust.append("--no-fail-fast")
    env = dict(NO_MODAL)
    if args.bundled_plugins:
        bundle = target_directory() / "bundled"
        fixtures = {"OS_CLAP_FX": bundle / "HazeComp.clap", "OS_VST3_PLUGIN": bundle / "HazeComp.vst3"}
        missing = [str(path) for path in missing_modules(bundle)]
        if missing:
            parser.error("Missing bundled plugin modules " + ", ".join(missing))
        env["HAZE_TEST_BUNDLE_DIR"] = str(bundle.resolve())
        env.update({name: str(path.resolve()) for name, path in fixtures.items()})
    steps = []
    if args.suite in ("all", "python"):
        steps.append(Step("syntax", python_module("eng.scripts.validation.syntax")))
        steps.append(Step("python", python_module("eng.scripts.test.python_suite"), python_results=True))
    if args.suite in ("all", "rust"):
        steps.append(Step("rust", [*rust, "--", "--show-output"], env=env, rust_results=True))
    return run_steps(steps, label="test", timeout=args.timeout, report_path=args.report)

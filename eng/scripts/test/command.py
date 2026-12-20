# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Run Python infrastructure tests and selected Rust tests."""

import argparse

from eng.scripts.build.command import add_cargo_options, cargo_command
from eng.scripts.common.runner import Step, python_module, run_steps
from eng.scripts.test.environment import NO_MODAL


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    add_cargo_options(parser)
    parser.add_argument("--suite", choices=("all", "python", "rust"), default="all")
    parser.add_argument("--filter", help="Rust test name filter")
    parser.add_argument("--no-fail-fast", action="store_true", help="Continue testing other packages after a failure")
    args = parser.parse_args(argv)
    if args.filter and args.suite == "python":
        parser.error("--filter requires Rust tests")
    try:
        rust = cargo_command("test", args, default_workspace=True)
    except ValueError as error:
        parser.error(str(error))
    if args.filter:
        rust.append(args.filter)
    if args.no_fail_fast:
        rust.append("--no-fail-fast")
    steps = []
    if args.suite in ("all", "python"):
        steps.append(Step("syntax", python_module("eng.scripts.validation.syntax")))
        steps.append(Step("python", python_module("unittest", "discover", "-s", "eng/tests", "-p", "test_*.py")))
    if args.suite in ("all", "rust"):
        steps.append(Step("rust", rust, env=NO_MODAL))
    return run_steps(steps, label="test", timeout=args.timeout, report_path=args.report)

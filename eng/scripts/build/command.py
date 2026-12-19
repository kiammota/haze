# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Build selected Cargo packages or the workspace."""

import argparse

from eng.scripts.common.runner import Step, run_steps


def add_cargo_options(parser):
    scope = parser.add_mutually_exclusive_group()
    scope.add_argument("-p", "--package", action="append", dest="packages")
    scope.add_argument("--workspace", action="store_true")
    parser.add_argument("--release", action="store_true")
    parser.add_argument("--target")
    parser.add_argument("--jobs", type=int, default=2)
    parser.add_argument("--features", action="append", default=[])
    parser.add_argument("--no-default-features", action="store_true")
    parser.add_argument("--all-targets", action="store_true")
    parser.add_argument("--timeout", type=float, default=1800)
    parser.add_argument("--report")


def cargo_command(action, args, *, default_workspace=False):
    if args.jobs < 1 or args.timeout <= 0:
        raise ValueError("jobs and timeout must be positive")
    command = ["cargo", action, "--locked", "--jobs", str(args.jobs)]
    if args.workspace or (default_workspace and not args.packages):
        command.append("--workspace")
    else:
        for package in args.packages or ["haze"]:
            command.extend(["-p", package])
    if args.release:
        command.append("--release")
    if args.target:
        command.extend(["--target", args.target])
    if args.all_targets:
        command.append("--all-targets")
    if args.no_default_features:
        command.append("--no-default-features")
    for feature in args.features:
        command.extend(["--features", feature])
    return command


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    add_cargo_options(parser)
    parser.add_argument("--check", action="store_true", help="Type-check without producing binaries")
    args = parser.parse_args(argv)
    try:
        command = cargo_command("check" if args.check else "build", args)
    except ValueError as error:
        parser.error(str(error))
    return run_steps([Step("cargo", command)], label="build", timeout=args.timeout, report_path=args.report)

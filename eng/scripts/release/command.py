# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Plan releases, verify release reports and create manifests."""

import argparse
import json
import os
from pathlib import Path

from eng.scripts.common.dispatch import dispatch
from eng.scripts.common.process import ROOT, capture
from eng.scripts.release import plan
from eng.scripts.validation.profiles import main as validate

REQUIRED = {"format", "syntax", "python", "check", "clippy", "plugins", "rust_tests", "notices", "watermark",
            "clap", "vst3", "playback_latency", "projects_audio", "runtime_stress", "vst2",
            "native_evidence", "artifacts", "gpu"}


def verify_report(path, commit, channel, version, artifacts=None):
    report = json.loads(path.read_text(encoding="utf-8"))
    if (report.get("schema"), report.get("profile"), report.get("commit"), report.get("dirty")) != (
            1, "release", commit, False):
        raise ValueError("Release report must describe the exact clean commit")
    if report.get("context") != {"channel": channel, "version": version}:
        raise ValueError("Release report channel or version does not match")
    steps = {step["name"]: step for step in report.get("steps", [])}
    missing = sorted(name for name in REQUIRED if steps.get(name, {}).get("status") != "passed"
                     or not steps.get(name, {}).get("required"))
    if missing or any(step.get("status") != "passed" for step in steps.values() if step.get("required")):
        raise ValueError("Release validation did not pass: " + ", ".join(missing))
    if artifacts is not None:
        from eng.scripts.release.candidate import hashes

        if report.get("downloads") != hashes(artifacts, channel, version):
            raise ValueError("Downloads differ from the validated candidate")


def main(argv=None):
    argv = list(argv or ["plan"])
    if argv[0] in ("-h", "--help"):
        parser = argparse.ArgumentParser(description=__doc__)
        parser.add_argument("operation", choices=("plan", "verify", "gate", "manifest", "stage"), nargs="?")
        parser.print_help()
        return 0
    operation = argv.pop(0)
    if operation == "manifest":
        return dispatch("eng.scripts.release.manifest", argv)
    if operation == "stage":
        return dispatch("eng.scripts.release.candidate", argv)
    if operation == "verify":
        if "--profile" in argv:
            raise ValueError("Release verification always uses the release profile")
        return validate(["--profile", "release", *argv])
    if operation == "gate":
        parser = argparse.ArgumentParser(description="Require a successful release validation report")
        parser.add_argument("--report", type=Path, required=True)
        parser.add_argument("--artifacts", type=Path, required=True)
        parser.add_argument("--commit", required=True)
        parser.add_argument("--channel", choices=("stable", "nightly"), required=True)
        parser.add_argument("--version", required=True)
        args = parser.parse_args(argv)
        verify_report(args.report, args.commit, args.channel, args.version, args.artifacts)
        print("Release validation report verified")
        return 0
    if operation != "plan":
        raise ValueError("Expected plan, verify, gate, manifest or stage")
    parser = argparse.ArgumentParser(description="Preview a release plan without publishing")
    parser.add_argument("--dry-run", action="store_true", help="Planning is always a dry run")
    parser.add_argument("--ci", action="store_true", help="Use the release workflow environment and output")
    parser.add_argument("--ref", help="Git ref to rehearse")
    parser.add_argument("--rehearse-tag")
    args = parser.parse_args(argv)
    if args.ci:
        if args.ref or args.rehearse_tag or args.dry_run:
            parser.error("--ci uses the workflow environment")
        return plan.main()
    env = dict(os.environ, DRY_RUN="true")
    env.pop("REHEARSE_TAG", None)
    if args.ref:
        ref = args.ref
    elif env.get("GITHUB_REF"):
        ref = env["GITHUB_REF"]
    else:
        result = capture(["git", "symbolic-ref", "-q", "HEAD"])
        ref = result.stdout.strip() if result.returncode == 0 else "detached"
    env.update(GITHUB_REF=ref, GITHUB_REF_NAME=ref.rsplit("/", 1)[-1])
    if args.rehearse_tag:
        env["REHEARSE_TAG"] = args.rehearse_tag
    print(json.dumps(plan.make_plan(env, ROOT), indent=2))
    return 0

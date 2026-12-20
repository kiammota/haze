# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Plan a stable or nightly release from GitHub Actions environment variables."""

import os
import re
import sys
from datetime import datetime, timezone
from pathlib import Path

from eng.scripts.common.process import capture


class PlanError(RuntimeError):
    pass


def git(cwd, *args, optional=False):
    result = capture(["git", *args], cwd=cwd)
    if result.returncode and not optional:
        raise PlanError(result.stderr.strip() or f"git {' '.join(args)} failed")
    return result.stdout.strip(), result.returncode


def workspace_version(cwd):
    in_section = False
    for line in (cwd / "Cargo.toml").read_text(encoding="utf-8").splitlines():
        stripped = line.strip()
        if stripped.startswith("["):
            in_section = stripped == "[workspace.package]"
        elif in_section:
            match = re.match(r'^\s*version\s*=\s*"([^"]+)"', line)
            if match:
                return match.group(1)
    raise PlanError("Workspace package version is missing from Cargo.toml")


def make_plan(env, cwd: Path, now=None):
    ref, name = env.get("GITHUB_REF", ""), env.get("GITHUB_REF_NAME", "")
    dry_run = env.get("DRY_RUN") == "true"
    rehearse = env.get("REHEARSE_TAG")
    if rehearse:
        if not dry_run:
            raise PlanError("A tag can only be rehearsed in a dry run")
        ref, name = "refs/tags/" + rehearse, rehearse
    sha = git(cwd, "rev-parse", "HEAD")[0]
    skip = False
    if ref.startswith("refs/tags/"):
        channel, tag = "stable", name
        if not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+(?:-rc\.[1-9][0-9]*)?", tag):
            raise PlanError(f"{tag} is not a release tag: expected vMAJOR.MINOR.PATCH or vMAJOR.MINOR.PATCH-rc.N")
        version = tag[1:]
        workspace = workspace_version(cwd)
        if version != workspace:
            raise PlanError(f"The tag {tag} does not match workspace version {workspace}")
        if not dry_run and git(cwd, "merge-base", "--is-ancestor", sha, "origin/main", optional=True)[1]:
            raise PlanError(f"{tag} is not on main")
        tags = git(cwd, "tag", "-l", "v*.*.*", "--sort=-v:refname")[0].splitlines()
        # Stable releases compare with stable releases. An RC may compare with
        # the previous RC of the same version, or the last stable release.
        stable = [item for item in tags if re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", item) and item != tag]
        rc = re.fullmatch(r"(v[0-9]+\.[0-9]+\.[0-9]+)-rc\.([1-9][0-9]*)", tag)
        earlier_rc = []
        if rc:
            for item in tags:
                match = re.fullmatch(re.escape(rc.group(1)) + r"-rc\.([1-9][0-9]*)", item)
                if match and int(match.group(1)) < int(rc.group(2)):
                    earlier_rc.append((int(match.group(1)), item))
        previous = max(earlier_rc)[1] if earlier_rc else next(iter(stable), "")
    else:
        if ref != "refs/heads/main" and not dry_run:
            raise PlanError(f"Nightlies are built from main (this run is on {ref})")
        channel = "nightly"
        now = now or datetime.now(timezone.utc)
        day = f"{now.year}.{now.month}.{now.day}"
        today = git(cwd, "tag", "-l", f"nightly-{day}.*")[0].splitlines()
        version = f"{day}.{len(today) + 1}"
        tag = "nightly-" + version
        tags = git(cwd, "tag", "-l", "nightly-*.*.*.*", "--sort=-v:refname")[0].splitlines()
        previous = tags[0] if tags else ""
        if previous and git(cwd, "rev-list", "-n1", previous)[0] == sha:
            skip = env.get("FORCE") != "true" and not dry_run
    return {"channel": channel, "version": version, "tag": tag, "previous": previous,
            "sha": sha, "skip": str(skip).lower()}


def main():
    try:
        plan = make_plan(os.environ, Path.cwd())
        suffix = ", dry run" if os.environ.get("DRY_RUN") else ""
        print(f"{plan['channel']} {plan['version']} ({plan['tag']} at {plan['sha']}), "
              f"after {plan['previous'] or 'nothing'}{suffix}")
        output = os.environ.get("GITHUB_OUTPUT")
        if output:
            with open(output, "a", encoding="utf-8", newline="\n") as file:
                for key, value in plan.items():
                    file.write(f"{key}={value}\n")
        return 0
    except (OSError, PlanError) as error:
        print(f"::error::{error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())

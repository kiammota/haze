# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Require successful CI for the exact commit being published from main."""

import argparse
import json
import re
import subprocess
import sys


PLATFORMS = {"Linux", "Windows", "macOS"}


def api(endpoint, **fields):
    command = ["gh", "api", "--method", "GET", endpoint]
    for key, value in fields.items():
        command.extend(["-f", f"{key}={value}"])
    result = subprocess.run(command, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=60)
    if result.returncode:
        raise ValueError(f"GitHub API request failed: {result.stderr.strip()}")
    return json.loads(result.stdout)


def matching_runs(runs, sha):
    return [run for run in runs if run.get("head_sha") == sha and run.get("head_branch") == "main"
            and run.get("event") == "push" and run.get("status") == "completed"
            and run.get("conclusion") == "success"]


def platforms_passed(jobs):
    return all(any(job.get("name") == name and job.get("status") == "completed"
                   and job.get("conclusion") == "success" for job in jobs) for name in PLATFORMS)


def verify(repo, sha, request=api):
    if not re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repo) or not re.fullmatch(r"[0-9a-f]{40}", sha):
        raise ValueError("Invalid repository or commit SHA")
    base = f"repos/{repo}"
    main = request(f"{base}/git/ref/heads/main")
    if main.get("object", {}).get("sha") != sha:
        raise ValueError("Release commit is not the current main commit")
    runs = request(f"{base}/actions/workflows/ci.yml/runs", head_sha=sha, per_page=100).get("workflow_runs", [])
    for run in matching_runs(runs, sha):
        jobs = request(f"{base}/actions/runs/{run['id']}/jobs", per_page=100).get("jobs", [])
        if platforms_passed(jobs):
            return run["id"]
    raise ValueError("No successful main CI run with Linux, Windows and macOS jobs for this commit")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", required=True)
    parser.add_argument("--sha", required=True)
    args = parser.parse_args(argv)
    try:
        run = verify(args.repo, args.sha)
    except (ValueError, OSError, subprocess.TimeoutExpired) as error:
        print(f"Release CI gate: {error}", file=sys.stderr)
        return 1
    print(f"Verified CI run {run} for {args.sha}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Check whether an RC still lacks the strict engineering validation evidence."""

import argparse
import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path

from eng.scripts.release.ci import api
from eng.scripts.release.command import verify_report


def download(repo, run_id, directory):
    result = subprocess.run(
        ["gh", "run", "download", str(run_id), "--repo", repo, "--name", "release-validation", "--dir", str(directory)],
        stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=600,
    )
    if result.returncode:
        raise ValueError(f"Cannot retrieve validation artifact from run {run_id}: {result.stderr.strip()}")


def has_validation(repo, sha, version, *, request=api, fetch=download, verify=verify_report):
    if not re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repo) or not re.fullmatch(r"[0-9a-f]{40}", sha):
        raise ValueError("Invalid repository or commit SHA")
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+-rc\.[1-9][0-9]*", version):
        raise ValueError("Expected a release candidate version")
    base = f"repos/{repo}/actions"
    runs = request(f"{base}/workflows/eng-validation.yml/runs", head_sha=sha, per_page=100).get("workflow_runs", [])
    for run in runs:
        if (run.get("head_sha"), run.get("event"), run.get("status"), run.get("conclusion")) != (
                sha, "workflow_dispatch", "completed", "success"):
            continue
        artifacts = request(f"{base}/runs/{run['id']}/artifacts", per_page=100).get("artifacts", [])
        if not any(a.get("name") == "release-validation" and not a.get("expired") for a in artifacts):
            continue
        with tempfile.TemporaryDirectory(prefix="haze-rc-evidence-") as temporary:
            directory = Path(temporary)
            fetch(repo, run["id"], directory)
            report = directory / "release.json"
            data = json.loads(report.read_text(encoding="utf-8"))
            if data.get("context") != {"channel": "stable", "version": version}:
                continue
            verify(report, sha, "stable", version, directory / "dist")
            return True
    return False


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", required=True)
    parser.add_argument("--sha", required=True)
    parser.add_argument("--version", required=True)
    args = parser.parse_args(argv)
    try:
        if has_validation(args.repo, args.sha, args.version):
            raise ValueError("Strict engineering validation already exists; use the fully validated release path")
    except (ValueError, OSError, subprocess.TimeoutExpired) as error:
        print(f"RC evidence gate: {error}", file=sys.stderr)
        return 1
    print("No successful engineering validation artifact for this exact commit and RC version")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

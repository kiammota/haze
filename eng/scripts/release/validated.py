# Copyright (C) 2026 ItsAlphaNeon
# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Retrieve the exact signed downloads approved by native release validation."""

import argparse
import json
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

from eng.scripts.release.candidate import downloads, snapshot
from eng.scripts.release.ci import api
from eng.scripts.release.command import verify_report


def download(repo, run_id, directory):
    result = subprocess.run(
        ["gh", "run", "download", str(run_id), "--repo", repo, "--name", "release-validation", "--dir", str(directory)],
        stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=600,
    )
    if result.returncode:
        raise ValueError(f"Cannot retrieve validation artifact from run {run_id}: {result.stderr.strip()}")


def find_validation(repo, sha, channel, version, *, output=None, request=api, fetch=download, verify=verify_report):
    """Verify a successful native validation artifact, optionally copying it to a new directory.

    The copy retains the signed manifest and every download byte for byte. An existing
    destination is never overwritten.
    """
    if not re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", repo) or not re.fullmatch(r"[0-9a-f]{40}", sha):
        raise ValueError("Invalid repository or commit SHA")
    downloads(channel, version)  # Validate the channel and version before querying GitHub.
    if output is not None and output.exists():
        raise ValueError("Validated output directory already exists")

    base = f"repos/{repo}/actions"
    runs = request(f"{base}/workflows/eng-validation.yml/runs", head_sha=sha, per_page=100).get("workflow_runs", [])
    for run in runs:
        if (run.get("head_sha"), run.get("event"), run.get("status"), run.get("conclusion")) != (
                sha, "workflow_dispatch", "completed", "success"):
            continue
        artifacts = request(f"{base}/runs/{run['id']}/artifacts", per_page=100).get("artifacts", [])
        if not any(a.get("name") == "release-validation" and not a.get("expired") for a in artifacts):
            continue
        with tempfile.TemporaryDirectory(prefix="haze-validated-") as temporary:
            directory = Path(temporary)
            fetch(repo, run["id"], directory)
            report = directory / "release.json"
            data = json.loads(report.read_text(encoding="utf-8"))
            if data.get("context") != {"channel": channel, "version": version}:
                continue
            verify(report, sha, channel, version, directory / "dist")
            if output is not None:
                # Stage beside the destination so an incomplete copy is never published.
                with tempfile.TemporaryDirectory(prefix=".haze-promotion-", dir=output.parent) as staging:
                    approved = Path(staging) / "approved"
                    approved.mkdir()
                    snapshot(directory / "dist", approved / "dist", channel, version)
                    shutil.copy2(report, approved / "release.json")
                    verify(approved / "release.json", sha, channel, version, approved / "dist")
                    approved.rename(output)
            return True
    return False


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repo", required=True)
    parser.add_argument("--sha", required=True)
    parser.add_argument("--channel", choices=("stable", "nightly"), required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args(argv)
    try:
        if not find_validation(args.repo, args.sha, args.channel, args.version, output=args.output):
            raise ValueError("No successful native validation artifact for this commit and version")
    except (ValueError, OSError, subprocess.TimeoutExpired) as error:
        print(f"Validated release gate: {error}", file=sys.stderr)
        return 1
    print(f"Validated downloads for {args.sha} {args.version} staged in {args.output}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Check whether an RC still lacks the strict engineering validation evidence."""

import argparse
import re
import subprocess
import sys

from eng.scripts.release.ci import api
from eng.scripts.release.command import verify_report
from eng.scripts.release.validated import download, find_validation


def has_validation(repo, sha, version, *, request=api, fetch=download, verify=verify_report):
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+-rc\.[1-9][0-9]*", version):
        raise ValueError("Expected a release candidate version")
    return find_validation(repo, sha, "stable", version, request=request, fetch=fetch, verify=verify)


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

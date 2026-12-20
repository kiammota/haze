# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Stage and fingerprint the exact downloads approved for publication."""

import argparse
import json
import re
import shutil
from pathlib import Path

from eng.scripts.common.process import write_json
from eng.scripts.package.integrity import sha256
from eng.scripts.release.names import published


def downloads(channel, version):
    pattern = {"stable": r"[0-9]+\.[0-9]+\.[0-9]+(?:-rc\.[1-9][0-9]*)?",
               "nightly": r"[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+"}
    if channel not in pattern or not re.fullmatch(pattern[channel], version):
        raise ValueError("Invalid release channel or version")
    return sorted({name for files in published(channel, version).values() for name in files.values() if name}
                  | {"LICENSE", "THIRD-PARTY-NOTICES.txt", f"{channel}.json", f"{channel}.json.minisig"})


def files(directory, channel, version):
    names = downloads(channel, version)
    if not directory.is_dir() or {path.name for path in directory.iterdir()} != set(names):
        raise ValueError("Candidate contains missing or unexpected downloads")
    if any((directory / name).is_symlink() or not (directory / name).is_file() for name in names):
        raise ValueError("Candidate downloads must be regular files")
    return names


def hashes(directory, channel, version):
    names = files(directory, channel, version)
    return {name: sha256(directory / name) for name in names}


def snapshot(source, destination, channel, version):
    names = files(source, channel, version)
    destination.mkdir()
    for name in names:
        shutil.copy2(source / name, destination / name)
    return hashes(destination, channel, version)


def stage(report, candidate, output, commit, channel, version):
    from eng.scripts.release.command import verify_report

    verify_report(report, commit, channel, version, candidate)
    data = json.loads(report.read_text(encoding="utf-8"))
    checksums = data["downloads"]
    output.mkdir(parents=True, exist_ok=False)
    destination = output / "dist"
    destination.mkdir()
    for name in checksums:
        shutil.copy2(candidate / name, destination / name)
    write_json(output / "release.json", data)
    verify_report(output / "release.json", commit, channel, version, destination)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--report", type=Path, required=True)
    parser.add_argument("--candidate", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--channel", choices=("stable", "nightly"), required=True)
    parser.add_argument("--version", required=True)
    args = parser.parse_args(argv)
    stage(args.report, args.candidate, args.output, args.commit, args.channel, args.version)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

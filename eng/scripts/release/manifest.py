#!/usr/bin/env python3
# Copyright (C) 2026 ItsAlphaNeon
# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Writes a release channel's manifest (`nightly.json` or `stable.json`) for Haze's updater
(`crates/updater`, whose `manifest` module reads it): the release's version, commit and changes, and per platform the
program to download, with its size and SHA-256. The release workflow signs it with minisign. Other downloads
are also fingerprinted in `downloads`, which older updater versions ignore.

    manifest.py --channel nightly --version 2026.11.7.1 --commit <sha> --repo owner/name --tag nightly-2026.11.7.1 \\
        --notes generated-notes.md --dist dist --out dist/nightly.json

The files are found in `dist` by their published names (names.py). The notes are GitHub's generated release notes,
one pull request a line.
"""

import argparse
import datetime
import hashlib
import json
import re
from pathlib import Path

from eng.scripts.release import names


def notes(markdown):
    """The pull requests' titles in GitHub's generated notes ("* Title by @someone in https://.../pull/1"), from their
    "What's Changed" section (not "New Contributors")."""
    out = []
    listing = True
    for line in markdown.splitlines():
        if line.startswith("#"):
            listing = "what's changed" in line.lower()
            continue
        m = re.match(r"^\s*[*-]\s+(.+?)(?:\s+by\s+@\S+)?(?:\s+in\s+https://\S+)?\s*$", line)
        if listing and m:
            out.append(m.group(1))
    return out


def programs(channel, version):
    """The file holding the program, per platform, as the release offers it (names.py). The updater puts it in place
    of the program it was started from, under that one's name, so a shortcut to it never breaks. macOS's zip is only
    unpacked; the `.app` inside has a fixed name."""
    return {p: files["program"] for p, files in names.published(channel, version).items()}


def download_names(channel, version):
    patterns = {"stable": r"[0-9]+\.[0-9]+\.[0-9]+(?:-rc\.[1-9][0-9]*)?",
                "nightly": r"[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+"}
    if channel not in patterns or not re.fullmatch(patterns[channel], version):
        raise ValueError("Invalid release channel or version")
    return {name for files in names.published(channel, version).values() for name in files.values() if name} | {
        "LICENSE", "THIRD-PARTY-NOTICES.txt",
    }


def sha256(path):
    digest = hashlib.sha256()
    with Path(path).open("rb") as stream:
        for chunk in iter(lambda: stream.read(1 << 20), b""):
            digest.update(chunk)
    return digest.hexdigest()


def fingerprints(dist, channel, version):
    """Fingerprint all published files, excluding the manifest and its signature."""
    result = {}
    for name in sorted(download_names(channel, version)):
        path = Path(dist) / name
        if path.is_symlink() or not path.is_file() or not path.stat().st_size:
            raise ValueError(f"Missing, empty or non-regular download: {name}")
        result[name] = {"size": path.stat().st_size, "sha256": sha256(path)}
    return result


def assets(dist, channel, version, base, *, downloads=None):
    downloads = fingerprints(dist, channel, version) if downloads is None else downloads
    return {platform: {"url": f"{base}/{name}", **downloads[name]}
            for platform, name in programs(channel, version).items()}


def packages(dist, channel, version, base, *, downloads=None):
    """Per-platform package variants so the updater can select installer vs portable vs AppImage."""
    downloads = fingerprints(dist, channel, version) if downloads is None else downloads
    files = names.published(channel, version)

    def entry(filename):
        return {"url": f"{base}/{filename}", **downloads[filename]}

    return {
        "windows-x86_64": {
            "installer": entry(files["windows-x86_64"]["installer"]),
            "portable": entry(files["windows-x86_64"]["portable"]),
        },
        "linux-x86_64": {
            "appimage": entry(files["linux-x86_64"]["program"]),
            "archive": entry(files["linux-x86_64"]["archive"]),
        },
        "macos-aarch64": {
            "app": entry(files["macos-aarch64"]["program"]),
        },
    }


def write_sha256sums(dist, output):
    """Write standard `sha256sum` lines for every release artifact in `dist` (excluding `SHA256SUMS`)."""
    dist = Path(dist)
    output = Path(output)
    lines = []
    for path in sorted(dist.iterdir(), key=lambda item: item.name):
        if path.name == output.name or path.is_symlink() or not path.is_file():
            continue
        lines.append(f"{sha256(path)}  {path.name}\n")
    output.write_text("".join(lines), encoding="utf-8", newline="\n")
    return output


def main():
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    for arg in ("channel", "version", "commit", "repo", "tag", "notes", "dist", "out"):
        p.add_argument("--" + arg, required=True)
    a = p.parse_args()
    try:
        downloads = fingerprints(a.dist, a.channel, a.version)
    except (OSError, ValueError) as error:
        p.error(str(error))
    with open(a.notes, encoding="utf-8") as f:
        changes = notes(f.read())
    page = f"https://github.com/{a.repo}/releases/tag/{a.tag}"
    base = f"https://github.com/{a.repo}/releases/download/{a.tag}"
    found = assets(a.dist, a.channel, a.version, base, downloads=downloads)
    grouped = packages(a.dist, a.channel, a.version, base, downloads=downloads)
    manifest = {
        "channel": a.channel,
        "version": a.version,
        "commit": a.commit,
        "date": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "page": page,
        "notes": changes,
        "assets": found,
        "packages": grouped,
        "downloads": downloads,
    }
    with open(a.out, "w", encoding="utf-8", newline="\n") as f:
        json.dump(manifest, f, indent=2)
        f.write("\n")
    print(f"{a.out}: {a.channel} {a.version}, {', '.join(found)}; {len(changes)} changes")


if __name__ == "__main__":
    main()

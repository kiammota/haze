# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Verify release downloads, plugin archives, manifest hashes and signature."""

import argparse
import hashlib
import json
import os
import subprocess
import tarfile
import sys
import zipfile
from pathlib import Path

from eng.scripts.common.process import ROOT, capture
from eng.scripts.package.plugins import plugin_config
from eng.scripts.release.names import published


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def verify_archive(path, kind, names):
    with zipfile.ZipFile(path) as archive:
        bad = archive.testzip()
        if bad:
            raise ValueError(f"{path.name}: corrupt entry {bad}")
        entries = ["/" + name.replace("\\", "/").lstrip("/") for name in archive.namelist()]
    if kind == "app":
        if not any(".app/Contents/MacOS/haze" in name for name in entries):
            raise ValueError(f"{path.name}: missing application executable")
    else:
        for name in names:
            if not any(f"/VST3/{name}.vst3/Contents/" in entry and
                       entry.rsplit("/", 1)[-1] in (name, name + ".vst3", name + ".so") for entry in entries):
                raise ValueError(f"{path.name}: missing {name} VST3")
            if not any(entry.endswith(f"/CLAP/{name}.clap") or f"/CLAP/{name}.clap/Contents/MacOS/{name}" in entry
                       for entry in entries):
                raise ValueError(f"{path.name}: missing {name} CLAP")


def verify(directory, channel, version, commit, public_key, *, root=ROOT):
    if not public_key:
        raise ValueError("A minisign public key is required")
    names = [plugin["name"] for plugin in plugin_config(root)["plugins"]]
    files = published(channel, version)
    for platform, downloads in files.items():
        for kind, filename in downloads.items():
            if not filename:
                continue
            path = directory / filename
            if not path.is_file() or path.stat().st_size == 0:
                raise ValueError(f"Missing or empty download: {filename}")
            if filename.endswith(".tar.gz"):
                with tarfile.open(path, "r:gz") as archive:
                    entries = archive.getnames()
                    if not any(name.endswith("/bin/haze") for name in entries):
                        raise ValueError(f"{filename}: missing application executable")
            elif filename.endswith(".zip"):
                verify_archive(path, "plugins" if kind == "plugins" else "app", names)
            elif filename.endswith(".exe") or filename.endswith(".msi") or filename.endswith(".AppImage"):
                magic = {".exe": b"MZ", ".msi": bytes.fromhex("d0cf11e0a1b11ae1"), ".AppImage": b"\x7fELF"}
                with path.open("rb") as f:
                    if not f.read(8).startswith(magic[path.suffix]):
                        raise ValueError(f"{filename}: invalid file signature")
            elif filename.endswith(".dmg"):
                with path.open("rb") as f:
                    if path.stat().st_size < 512:
                        raise ValueError(f"{filename}: invalid disk image")
                    f.seek(-512, os.SEEK_END)
                    if f.read(4) != b"koly":
                        raise ValueError(f"{filename}: invalid disk image trailer")
    for filename in ("LICENSE", "THIRD-PARTY-NOTICES.txt"):
        path = directory / filename
        if not path.is_file() or not path.stat().st_size:
            raise ValueError(f"Missing or empty {filename}")
    manifest = directory / f"{channel}.json"
    data = json.loads(manifest.read_text(encoding="utf-8"))
    if (data.get("channel"), data.get("version"), data.get("commit")) != (channel, version, commit):
        raise ValueError("Manifest identity does not match the release")
    for platform, downloads in files.items():
        asset = data.get("assets", {}).get(platform, {})
        program = directory / downloads["program"]
        if (asset.get("size"), asset.get("sha256")) != (program.stat().st_size, sha256(program)):
            raise ValueError(f"Manifest hash or size mismatch for {platform}")
        if not asset.get("url", "").endswith("/" + program.name):
            raise ValueError(f"Manifest URL mismatch for {platform}")
    signature = directory / f"{channel}.json.minisig"
    if not signature.is_file():
        raise ValueError("Missing manifest signature")
    key = [line.strip() for line in public_key.splitlines() if line.strip() and not line.startswith("untrusted comment")]
    if len(key) != 1:
        raise ValueError("Invalid minisign public key")
    result = capture(["minisign", "-V", "-P", key[0], "-m", str(manifest), "-x", str(signature)], timeout=60)
    if result.returncode:
        raise ValueError("Manifest signature verification failed: " + result.stderr.strip())
    return True


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--directory", type=Path, required=True)
    parser.add_argument("--channel", choices=("stable", "nightly"), required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--public-key", default=os.environ.get("MINISIGN_PUBLIC_KEY"))
    args = parser.parse_args(argv)
    try:
        verify(args.directory, args.channel, args.version, args.commit, args.public_key)
        print("Release artifacts verified")
        return 0
    except (OSError, ValueError, KeyError, zipfile.BadZipFile, subprocess.TimeoutExpired) as error:
        print(f"Artifact verification: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())

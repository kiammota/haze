# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Verify release downloads, plugin archives, manifest hashes and signature."""

import argparse
import json
import os
import subprocess
import tarfile
import sys
import zipfile
from pathlib import Path

from eng.scripts.common.process import ROOT, capture
from eng.scripts.package.plugins import plugin_config
from eng.scripts.release.manifest import download_names, fingerprints, sha256
from eng.scripts.release.names import published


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
    expected = download_names(channel, version)
    manifest = directory / f"{channel}.json"
    signature = directory / f"{channel}.json.minisig"
    if not directory.is_dir() or {path.name for path in directory.iterdir()} != expected | {manifest.name, signature.name}:
        raise ValueError("Release directory contains missing or unexpected downloads")
    for path in (manifest, signature):
        if path.is_symlink() or not path.is_file() or not path.stat().st_size:
            raise ValueError(f"Missing, empty or non-regular {path.name}")
    key = [line.strip() for line in public_key.splitlines() if line.strip() and not line.strip().startswith("untrusted comment")]
    if len(key) != 1:
        raise ValueError("Invalid minisign public key")
    result = capture(["minisign", "-V", "-P", key[0], "-m", str(manifest), "-x", str(signature)], timeout=60)
    if result.returncode:
        raise ValueError("Manifest signature verification failed: " + result.stderr.strip())
    data = json.loads(manifest.read_text(encoding="utf-8"))
    if (data.get("channel"), data.get("version"), data.get("commit")) != (channel, version, commit):
        raise ValueError("Manifest identity does not match the release")
    signed = data.get("downloads")
    if not isinstance(signed, dict) or set(signed) != expected:
        raise ValueError("Manifest does not fingerprint every expected download")
    actual = fingerprints(directory, channel, version)
    for name in sorted(expected):
        if signed[name] != actual[name]:
            raise ValueError(f"Manifest hash or size mismatch for {name}")

    names = [plugin["name"] for plugin in plugin_config(root)["plugins"]]
    files = published(channel, version)
    if not isinstance(data.get("assets"), dict) or set(data["assets"]) != set(files):
        raise ValueError("Updater manifest does not match the expected platforms")
    for platform, downloads in files.items():
        asset = data.get("assets", {}).get(platform, {})
        if not isinstance(asset, dict):
            raise ValueError(f"Invalid updater asset for {platform}")
        program = downloads["program"]
        if (asset.get("size"), asset.get("sha256")) != (actual[program]["size"], actual[program]["sha256"]):
            raise ValueError(f"Updater manifest hash or size mismatch for {platform}")
        if not asset.get("url", "").endswith("/" + program):
            raise ValueError(f"Manifest URL mismatch for {platform}")
        for kind, filename in downloads.items():
            if not filename:
                continue
            path = directory / filename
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
    except (OSError, ValueError, KeyError, zipfile.BadZipFile, tarfile.TarError, subprocess.TimeoutExpired) as error:
        print(f"Artifact verification: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())

# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import json
import subprocess
import tarfile
import io
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest.mock import patch

from eng.scripts.package import integrity
from eng.scripts.release import manifest as release_manifest
from eng.scripts.release.names import published


class PackageIntegrityTests(unittest.TestCase):
    def test_complete_release_and_tampering(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "eng/config").mkdir(parents=True)
            (root / "eng/config/plugins.json").write_text(json.dumps({"plugins": [{"name": "Example"}]}),
                                                          encoding="utf-8")
            dist = root / "dist"
            dist.mkdir()
            files = published("stable", "1.0.0")
            for downloads in files.values():
                for kind, name in downloads.items():
                    if not name:
                        continue
                    path = dist / name
                    if name.endswith(".zip"):
                        with zipfile.ZipFile(path, "w") as archive:
                            if kind == "plugins":
                                archive.writestr("root/VST3/Example.vst3/Contents/x86_64-linux/Example.so", b"plugin")
                                archive.writestr("root/CLAP/Example.clap", b"plugin")
                            elif kind == "portable" or "portable" in name:
                                archive.writestr("Haze-1.0.0-win-x64-portable/Haze.exe", b"MZapp")
                                archive.writestr("Haze-1.0.0-win-x64-portable/.haze-portable", b"portable")
                                archive.writestr("Haze-1.0.0-win-x64-portable/share/haze/kit.json", b"{}")
                            else:
                                archive.writestr("Haze.app/Contents/MacOS/haze", b"app")
                    elif name.endswith(".tar.gz"):
                        with tarfile.open(path, "w:gz") as archive:
                            entry = tarfile.TarInfo("Haze/bin/haze")
                            entry.size = 3
                            archive.addfile(entry, io.BytesIO(b"app"))
                    elif name.endswith(".exe"):
                        path.write_bytes(b"MZtest")
                    elif name.endswith(".msi"):
                        path.write_bytes(bytes.fromhex("d0cf11e0a1b11ae1"))
                    elif name.endswith(".AppImage"):
                        path.write_bytes(b"\x7fELFtest")
                    elif name.endswith(".dmg"):
                        path.write_bytes(b"koly" + bytes(508))
            for name in ("LICENSE", "THIRD-PARTY-NOTICES.txt", "stable.json.minisig"):
                (dist / name).write_bytes(b"fixture")
            downloads = release_manifest.fingerprints(dist, "stable", "1.0.0")
            manifest = {"channel": "stable", "version": "1.0.0", "commit": "abc", "downloads": downloads,
                        "assets": release_manifest.assets(dist, "stable", "1.0.0", "https://example.invalid",
                                                          downloads=downloads),
                        "packages": release_manifest.packages(dist, "stable", "1.0.0", "https://example.invalid",
                                                              downloads=downloads)}
            manifest_path = dist / "stable.json"
            manifest_path.write_text(json.dumps(manifest), encoding="utf-8")
            release_manifest.write_sha256sums(dist, dist / "SHA256SUMS")
            success = subprocess.CompletedProcess(["minisign"], 0, "", "")
            with patch.object(integrity, "capture", return_value=success):
                self.assertTrue(integrity.verify(dist, "stable", "1.0.0", "abc", "key", root=root,
                                                 require_checksums=True))
                for name in downloads:
                    with self.subTest(tampered=name):
                        path = dist / name
                        original = path.read_bytes()
                        path.write_bytes(original + b"tampered")
                        with self.assertRaisesRegex(ValueError, "hash or size"):
                            integrity.verify(dist, "stable", "1.0.0", "abc", "key", root=root)
                        path.write_bytes(original)
                changed = dict(manifest, downloads={name: value for name, value in downloads.items()
                                                   if name != "haze-1.0.0-win-x64-setup.exe"})
                manifest_path.write_text(json.dumps(changed), encoding="utf-8")
                with self.assertRaisesRegex(ValueError, "every expected"):
                    integrity.verify(dist, "stable", "1.0.0", "abc", "key", root=root)
                manifest_path.write_text(json.dumps(manifest), encoding="utf-8")
                release_manifest.write_sha256sums(dist, dist / "SHA256SUMS")
                (dist / "SHA256SUMS").write_text(
                    (dist / "SHA256SUMS").read_text(encoding="utf-8").replace(
                        downloads["haze-1.0.0-win-x64-setup.exe"]["sha256"], "0" * 64
                    ),
                    encoding="utf-8",
                )
                with self.assertRaisesRegex(ValueError, "digest mismatch"):
                    integrity.verify(dist, "stable", "1.0.0", "abc", "key", root=root, require_checksums=True)
                (dist / "SHA256SUMS").unlink()
                (dist / "unverified.zip").write_bytes(b"extra")
                with self.assertRaisesRegex(ValueError, "unexpected"):
                    integrity.verify(dist, "stable", "1.0.0", "abc", "key", root=root)

    def test_signature_failure_is_rejected_before_archive_inspection(self):
        with tempfile.TemporaryDirectory() as directory:
            dist = Path(directory)
            for name in release_manifest.download_names("nightly", "2026.1.1.1") | {
                "nightly.json", "nightly.json.minisig",
            }:
                (dist / name).write_bytes(b"not a valid archive or signature")
            failure = subprocess.CompletedProcess(["minisign"], 1, "", "bad signature")
            with patch.object(integrity, "capture", return_value=failure):
                with self.assertRaisesRegex(ValueError, "signature verification failed"):
                    integrity.verify(dist, "nightly", "2026.1.1.1", "abc", "key")

    def test_manifest_requires_every_published_file(self):
        with tempfile.TemporaryDirectory() as directory:
            with self.assertRaisesRegex(ValueError, "Missing, empty or non-regular"):
                release_manifest.fingerprints(Path(directory), "stable", "1.0.0-rc.1")
            with self.assertRaisesRegex(ValueError, "Invalid release"):
                release_manifest.fingerprints(Path(directory), "stable", "../version")

    def test_plugin_archive_requires_a_module(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "plugins.zip"
            with zipfile.ZipFile(path, "w") as archive:
                archive.writestr("root/VST3/Example.vst3/Contents/Info.plist", b"plist")
                archive.writestr("root/CLAP/Example.clap", b"plugin")
            with self.assertRaisesRegex(ValueError, "VST3"):
                integrity.verify_archive(path, "plugins", ["Example"])


if __name__ == "__main__":
    unittest.main()

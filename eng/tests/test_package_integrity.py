# Copyright (C) 2026 ItsAlphaNeon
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
from eng.scripts.release.names import published


class PackageIntegrityTests(unittest.TestCase):
    def test_complete_release_and_tampering(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "eng/config").mkdir(parents=True)
            (root / "eng/config/plugins.json").write_text(json.dumps({"plugins": [{"name": "Example"}]}),
                                                          encoding="utf-8")
            files = published("stable", "1.0.0")
            for downloads in files.values():
                for kind, name in downloads.items():
                    if not name:
                        continue
                    path = root / name
                    if name.endswith(".zip"):
                        with zipfile.ZipFile(path, "w") as archive:
                            if kind == "plugins":
                                archive.writestr("root/VST3/Example.vst3/Contents/x86_64-linux/Example.so", b"plugin")
                                archive.writestr("root/CLAP/Example.clap", b"plugin")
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
                (root / name).write_bytes(b"fixture")
            manifest = {"channel": "stable", "version": "1.0.0", "commit": "abc", "assets": {}}
            for platform, downloads in files.items():
                program = root / downloads["program"]
                manifest["assets"][platform] = {"size": program.stat().st_size, "sha256": integrity.sha256(program),
                                                "url": "https://example.invalid/" + program.name}
            (root / "stable.json").write_text(json.dumps(manifest), encoding="utf-8")
            success = subprocess.CompletedProcess(["minisign"], 0, "", "")
            with patch.object(integrity, "capture", return_value=success):
                self.assertTrue(integrity.verify(root, "stable", "1.0.0", "abc", "key", root=root))
                (root / "Haze.exe").write_bytes(b"MZtampered")
                with self.assertRaisesRegex(ValueError, "hash"):
                    integrity.verify(root, "stable", "1.0.0", "abc", "key", root=root)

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

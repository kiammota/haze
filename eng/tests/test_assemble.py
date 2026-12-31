# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import json
import os
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest.mock import patch

from eng.scripts.package import assemble


class AssembleTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        (self.root / "eng/config").mkdir(parents=True)
        (self.root / "eng/config/plugins.json").write_text(json.dumps({"plugins": [{"name": "Example"}]}))
        (self.root / "eng/packaging").mkdir()
        (self.root / "eng/packaging/plugins-readme.txt").write_text("readme")
        icons = self.root / "crates/ui/app/assets"
        icons.mkdir(parents=True)
        (icons / "haze.desktop").write_text("[Desktop Entry]\nName=Haze\nIcon=haze\nStartupWMClass=haze\n")
        (icons / "haze-desktop.png").write_bytes(b"icon")
        runtime = self.root / "assets/nested"
        runtime.mkdir(parents=True)
        (runtime / "Resource [001].bin").write_bytes(b"resource")
        for name in ("LICENSE", "THIRD-PARTY-NOTICES.txt"):
            (self.root / name).write_text(name)
        self.target = self.root / "target"
        (self.target / "release").mkdir(parents=True)
        for name in ("haze", "haze.exe"):
            (self.target / "release" / name).write_bytes(b"program")
        bundle = self.target / "bundled"
        (bundle / "Example.vst3/Contents/x86_64-linux").mkdir(parents=True)
        (bundle / "Example.vst3/Contents/x86_64-linux/Example.so").write_bytes(b"plugin")
        (bundle / "Example.clap").write_bytes(b"plugin")
        (bundle / "Haze.app").mkdir()

    def test_native_assemblies_and_archive_contents(self):
        def write_image(program, version, output, channel, **kwargs):
            output.write_bytes(b"image")

        def write_inno(program, version, channel, plugins, output, **kwargs):
            self.assertTrue((plugins / "CLAP/Example.clap").is_file())
            (output / f"haze-{version}-win-x64-setup.exe").write_bytes(b"MZinstaller")

        def write_portable(program, version, channel, output, **kwargs):
            with zipfile.ZipFile(output, "w") as z:
                z.writestr(f"Haze-{version}-win-x64-portable/Haze.exe", b"MZprogram")
                z.writestr(f"Haze-{version}-win-x64-portable/.haze-portable", b"portable")
                z.writestr(f"Haze-{version}-win-x64-portable/share/haze/nested/Resource [001].bin", b"resource")

        def write_dmg(app, output, channel, **kwargs):
            output.write_bytes(b"disk image")

        def ditto(command):
            Path(command[-1]).write_bytes(b"archive")

        with patch.object(assemble.appimage, "build_appimage", side_effect=write_image), \
                patch.object(assemble.inno, "build_inno", side_effect=write_inno), \
                patch.object(assemble.inno, "build_portable_zip", side_effect=write_portable), \
                patch.object(assemble.dmg, "build_dmg", side_effect=write_dmg):
            for host in assemble.HOSTS.values():
                output = self.root / host
                files = assemble.assemble(host, "stable", "1.0.0", output, root=self.root,
                                          target=self.target, run=ditto)
                self.assertTrue(all(path.is_file() for path in files))
                if host == "linux-x86_64":
                    archive = next(path for path in files if path.name.endswith(".tar.gz"))
                    with tarfile.open(archive) as tar:
                        self.assertEqual(tar.extractfile("Haze-1.0.0-linux-x86_64/bin/haze").read(), b"program")
                        self.assertEqual(tar.extractfile("Haze-1.0.0-linux-x86_64/share/icons/hicolor/256x256/apps/haze.png").read(), b"icon")
                        self.assertIn(b"Name=Haze", tar.extractfile(
                            "Haze-1.0.0-linux-x86_64/share/applications/haze.desktop").read())
                        self.assertEqual(tar.extractfile(
                            "Haze-1.0.0-linux-x86_64/share/haze/nested/Resource [001].bin").read(), b"resource")
                if host == "windows-x86_64":
                    self.assertIn("haze-1.0.0-win-x64-setup.exe", {p.name for p in files})
                    portable = next(p for p in files if p.name.endswith("-portable.zip"))
                    with zipfile.ZipFile(portable) as z:
                        self.assertIn("Haze-1.0.0-win-x64-portable/Haze.exe", z.namelist())
                if host != "macos-aarch64":
                    archive = next(path for path in files if "Plugins" in path.name and path.suffix == ".zip")
                    with zipfile.ZipFile(archive) as z:
                        self.assertIn("Haze-Plugins-1.0.0/CLAP/Example.clap", z.namelist())
                        self.assertIn("Haze-Plugins-1.0.0/LICENSE", z.namelist())
                        self.assertIsNone(z.testzip())

    def test_missing_plugin_does_not_publish_partial_downloads(self):
        (self.target / "bundled/Example.clap").unlink()
        output = self.root / "dist"
        with self.assertRaisesRegex(ValueError, "Missing built plugin"):
            assemble.assemble("linux-x86_64", "stable", "1.0.0", output, root=self.root, target=self.target)
        self.assertFalse(output.exists())

    def test_release_target_requires_matching_architecture(self):
        self.assertEqual(assemble.host_target("Windows", "AMD64"), "windows-x86_64")
        self.assertEqual(assemble.host_target("Linux", "x86_64"), "linux-x86_64")
        self.assertEqual(assemble.host_target("Darwin", "aarch64"), "macos-aarch64")
        self.assertIsNone(assemble.host_target("Linux", "aarch64"))
        self.assertIsNone(assemble.host_target("Darwin", "x86_64"))
        self.assertIsNone(assemble.host_target("Windows", "ARM64"))

    @unittest.skipIf(os.name == "nt", "Symlink creation may require Windows privileges")
    def test_zip_preserves_symlinks(self):
        tree = self.root / "tree"
        tree.mkdir()
        (tree / "file").write_text("data")
        (tree / "link").symlink_to("file")
        output = self.root / "tree.zip"
        assemble.zip_tree(tree, output)
        with zipfile.ZipFile(output) as z:
            link = z.getinfo("tree/link")
            self.assertEqual(z.read(link), b"file")
            self.assertEqual(link.external_attr >> 16 & 0o170000, 0o120000)


if __name__ == "__main__":
    unittest.main()

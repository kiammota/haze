# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import os
import tempfile
import unittest
from pathlib import Path

from eng.scripts.package.appimage import build_appimage, desktop_entry


class AppImageTests(unittest.TestCase):
    def test_desktop_metadata(self):
        source = "[Desktop Entry]\nName=Haze\nIcon=haze\nStartupWMClass=haze\nExec=haze %f\n"
        result = desktop_entry(source, "2026.1.1.1", "Haze Nightly", "haze-nightly")
        self.assertIn("[Desktop Entry]\nX-AppImage-Version=2026.1.1.1\n", result)
        self.assertIn("Name=Haze Nightly\nIcon=haze-nightly\nStartupWMClass=haze-nightly\n", result)
        self.assertIn("Exec=haze %f\n", result)
        with self.assertRaises(ValueError):
            desktop_entry(source, "1\nName=other", "Haze", "haze")

    @unittest.skipIf(os.name == "nt", "AppImage staging uses Linux symlinks")
    def test_staged_image_and_cleanup(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            assets = root / "assets"
            assets.mkdir()
            (assets / "haze-desktop.png").write_bytes(b"icon")
            (assets / "haze.desktop").write_text("[Desktop Entry]\nName=Haze\nIcon=haze\nStartupWMClass=haze\n")
            runtime = root / "runtime"
            (runtime / "nested").mkdir(parents=True)
            (runtime / "nested/Resource [001].bin").write_bytes(b"resource")
            program = root / "haze"
            program.write_bytes(b"executable")
            output = root / "out.AppImage"
            staging = []

            def fake_tool(command, *, env):
                _, option, appdir, out = command
                self.assertEqual(option, "--no-appstream")
                self.assertEqual(env["ARCH"], __import__("platform").machine())
                staging.append(appdir)
                self.assertEqual((appdir / "AppRun").readlink(), Path("usr/bin/haze"))
                self.assertEqual((appdir / "AppRun").read_bytes(), b"executable")
                self.assertEqual((appdir / "AppRun").stat().st_mode & 0o777, 0o755)
                self.assertEqual((appdir / ".DirIcon").readlink(), Path("haze-nightly.png"))
                desktop = (appdir / "haze-nightly.desktop").read_text()
                self.assertEqual(desktop, (appdir / "usr/share/applications/haze-nightly.desktop").read_text())
                self.assertIn("Name=Haze Nightly", desktop)
                self.assertEqual((appdir / "usr/share/haze/nested/Resource [001].bin").read_bytes(), b"resource")
                self.assertTrue((appdir / "usr/share/licenses/haze/LICENSE").is_file())
                Path(out).write_bytes(b"image")

            self.assertEqual(build_appimage(program, "1", output, "nightly", run=fake_tool, assets=assets,
                                            runtime_assets=runtime), output)
            self.assertEqual(output.read_bytes(), b"image")
            self.assertFalse(staging[0].exists())

    @unittest.skipIf(os.name == "nt", "AppImage staging uses Linux symlinks")
    def test_failure_cleans_staging(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            assets = root / "assets"
            assets.mkdir()
            (assets / "haze-desktop.png").write_bytes(b"icon")
            (assets / "haze.desktop").write_text("[Desktop Entry]\n")
            program = root / "haze"
            program.write_bytes(b"exe")
            staging = []

            def fail(command, **_):
                staging.append(command[2])
                raise RuntimeError("tool failed")

            with self.assertRaisesRegex(RuntimeError, "tool failed"):
                build_appimage(program, "1", root / "out", run=fail, assets=assets)
            self.assertFalse(staging[0].exists())


if __name__ == "__main__":
    unittest.main()

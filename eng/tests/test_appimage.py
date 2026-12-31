# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import os
import tempfile
import unittest
from pathlib import Path

from unittest.mock import patch

from eng.scripts.package.appimage import build_appimage, desktop_entry, is_excluded_library, parse_ldd_libraries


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

    def test_excludes_gpu_drivers_and_core_system_libraries(self):
        for name in ("libc.so.6", "libstdc++.so.6", "libGL.so.1", "libEGL.so.1", "libvulkan.so.1",
                     "libdrm.so.2", "libnvidia-glcore.so.550", "libwayland-client.so.0", "libX11.so.6",
                     "libasound.so.2", "libjack.so.0", "libpulse.so.0"):
            with self.subTest(name=name):
                self.assertTrue(is_excluded_library(name))
        self.assertFalse(is_excluded_library("libcustomdsp.so.1"))

        ldd_out = (
            "\tlinux-vdso.so.1 (0x00007fff)\n"
            "\tlibasound.so.2 => /lib/x86_64-linux-gnu/libasound.so.2 (0x0001)\n"
            "\tlibcustomdsp.so.1 => /opt/custom/libcustomdsp.so.1 (0x0002)\n"
        )
        parsed = parse_ldd_libraries(ldd_out)
        self.assertEqual(parsed, [Path("/lib/x86_64-linux-gnu/libasound.so.2"), Path("/opt/custom/libcustomdsp.so.1")])
        with self.assertRaisesRegex(RuntimeError, "Unresolved dynamic library"):
            parse_ldd_libraries("\tlibmissing.so.1 => not found\n")

    @unittest.skipIf(os.name == "nt", "AppImage staging uses Linux symlinks")
    def test_non_system_runtime_library_is_bundled_and_wrapped(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            assets = root / "assets"
            assets.mkdir()
            (assets / "haze-desktop.png").write_bytes(b"icon")
            (assets / "haze.desktop").write_text("[Desktop Entry]\nName=Haze\nIcon=haze\nStartupWMClass=haze\n")
            extra_lib = root / "libcustomdsp.so.1"
            extra_lib.write_bytes(b"\x7fELFlib")
            program = root / "haze"
            program.write_bytes(b"\x7fELFexe")
            output = root / "out.AppImage"
            ldd_result = type("R", (), {
                "returncode": 0,
                "stdout": (
                    f"\tlibcustomdsp.so.1 => {extra_lib} (0x001)\n"
                    "\tlibGL.so.1 => /usr/lib/libGL.so.1 (0x002)\n"
                ),
            })()

            def fake_tool(command, *, env):
                _, _, appdir, out = command
                self.assertTrue((appdir / "usr/lib/libcustomdsp.so.1").is_file())
                self.assertFalse((appdir / "usr/lib/libGL.so.1").exists())
                self.assertTrue((appdir / "AppRun").is_file())
                self.assertIn("LD_LIBRARY_PATH", (appdir / "AppRun").read_text())
                Path(out).write_bytes(b"image")

            with patch("eng.scripts.package.appimage.shutil.which", side_effect=lambda t: "/usr/bin/ldd" if t == "ldd" else None), \
                    patch("eng.scripts.package.appimage.subprocess.run", return_value=ldd_result):
                build_appimage(program, "1.0.0", output, "stable", run=fake_tool, assets=assets)
            self.assertEqual(output.read_bytes(), b"image")


if __name__ == "__main__":
    unittest.main()

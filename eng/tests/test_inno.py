# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import base64
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest.mock import patch

from eng.scripts.package import inno


class InnoTests(unittest.TestCase):
    def test_numeric_versions(self):
        self.assertEqual(inno.numeric_version("1.0.0", "stable"), "1.0.0.0")
        self.assertEqual(inno.numeric_version("27.10", "stable"), "27.10.0.0")
        self.assertEqual(inno.numeric_version("1.2.3-rc.4", "stable"), "1.2.3.4")
        self.assertEqual(inno.numeric_version("2026.12.31.1", "nightly"), "2026.12.31.1")
        for version, channel in (("bad", "stable"), ("70000.0.0", "stable"), ("2026.13.1.1", "nightly")):
            with self.subTest(version=version, channel=channel), self.assertRaises(ValueError):
                inno.numeric_version(version, channel)

    def test_portable_zip_contains_exe_bridge32_resources_and_marker(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            (root / "assets/haze-kits/essentials").mkdir(parents=True)
            (root / "assets/haze-kits/essentials/manifest.json").write_text("{}", encoding="utf-8")
            (root / "LICENSE").write_text("GPL", encoding="utf-8")
            (root / "THIRD-PARTY-NOTICES.txt").write_text("Notices", encoding="utf-8")
            program = root / "haze.exe"
            program.write_bytes(b"MZprogram")
            bridge = root / "haze-bridge32.exe"
            bridge.write_bytes(b"MZbridge")
            output = root / "dist/Haze-1.0.0-win-x64-portable.zip"

            built = inno.build_portable_zip(program, "1.0.0", "stable", output, bridge32=bridge, root=root)
            self.assertEqual(built, output)
            with zipfile.ZipFile(output) as archive:
                names = set(archive.namelist())
                self.assertIn("Haze-1.0.0-win-x64-portable/Haze.exe", names)
                self.assertIn("Haze-1.0.0-win-x64-portable/haze-bridge32.exe", names)
                self.assertIn("Haze-1.0.0-win-x64-portable/share/haze/haze-kits/essentials/manifest.json", names)
                self.assertIn("Haze-1.0.0-win-x64-portable/.haze-portable", names)
                self.assertIn("Haze-1.0.0-win-x64-portable/LICENSE", names)
                self.assertIsNone(archive.testzip())

    def test_build_inno_passes_defines_and_optional_signing(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            (root / "crates/ui/app/assets").mkdir(parents=True)
            (root / "crates/ui/app/assets/haze.ico").write_bytes(b"ico")
            (root / "crates/ui/app/assets/haze-desktop.ico").write_bytes(b"dico")
            (root / "LICENSE").write_text("GPL", encoding="utf-8")
            (root / "THIRD-PARTY-NOTICES.txt").write_text("Notices", encoding="utf-8")
            program = root / "haze.exe"
            program.write_bytes(b"MZexe")
            bridge = root / "haze-bridge32.exe"
            bridge.write_bytes(b"MZbridge")
            plugins = root / "plugins"
            for kind in ("VST3", "CLAP"):
                (plugins / kind).mkdir(parents=True)
                (plugins / kind / f"example.{kind.lower()}").write_bytes(b"p")
            packaging = root / "packaging"
            packaging.mkdir()
            (packaging / "haze.iss").write_text("; iss", encoding="utf-8")
            output = root / "dist"
            calls = []

            def fake_iscc(command):
                calls.append(list(map(str, command)))
                if str(command[0]).endswith("ISCC.exe") or "iscc" in str(command[0]).lower():
                    out_dir = Path(next(a.split("=", 1)[1] for a in map(str, command) if a.startswith("/DOutputDir=")))
                    base = next(a.split("=", 1)[1] for a in map(str, command) if a.startswith("/DOutputBase="))
                    (out_dir / f"{base}.exe").write_bytes(b"MZsetup")

            with patch.object(inno, "find_iscc", return_value=Path("C:/Inno/ISCC.exe")), \
                    patch.dict("os.environ", {}, clear=True):
                installer = inno.build_inno(program, "1.0.0", "stable", plugins, output,
                                            bridge32=bridge, run=fake_iscc, packaging=packaging, root=root)
            self.assertEqual(installer.name, "haze-1.0.0-win-x64-setup.exe")
            self.assertEqual(installer.read_bytes(), b"MZsetup")
            self.assertTrue(any("/DDisplayVersion=1.0.0" in arg for arg in calls[0]))
            self.assertFalse(any("/DSignToolSpec=" in arg for arg in calls[0]))

            calls.clear()
            env = {
                "WINDOWS_SIGN_CERT_BASE64": base64.b64encode(b"pfx-bytes").decode("ascii"),
                "WINDOWS_SIGN_CERT_PASSWORD": "secret",
            }
            with patch.object(inno, "find_iscc", return_value=Path("C:/Inno/ISCC.exe")), \
                    patch.object(inno, "find_signtool", return_value=Path("C:/SDK/signtool.exe")), \
                    patch.dict("os.environ", env, clear=True):
                inno.build_inno(program, "1.0.0", "stable", plugins, output,
                                bridge32=bridge, run=fake_iscc, packaging=packaging, root=root)
            self.assertEqual(len(calls), 3)
            self.assertTrue(any("/DSignToolSpec=1" in arg for arg in calls[2]))


if __name__ == "__main__":
    unittest.main()

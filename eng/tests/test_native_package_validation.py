# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import io
import plistlib
import struct
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest.mock import patch

from eng.scripts.package.native_validate import check_windows_plugins, mac_app, pe_machine, windows_programs


def pe(machine=0x8664):
    header = bytearray(128)
    header[:2] = b"MZ"
    struct.pack_into("<I", header, 60, 96)
    header[96:100] = b"PE\0\0"
    struct.pack_into("<H", header, 100, machine)
    return bytes(header)


class NativePackageValidationTests(unittest.TestCase):
    def test_pe_machine_rejects_bad_and_wrong_headers(self):
        self.assertEqual(pe_machine(io.BytesIO(pe())), 0x8664)
        self.assertEqual(pe_machine(io.BytesIO(pe(0x14c))), 0x14c)
        for data in (b"", b"MZ" + bytes(62), bytes(128)):
            with self.subTest(data=data[:2]), self.assertRaises(ValueError):
                pe_machine(io.BytesIO(data))

    def test_windows_plugins_require_matching_architecture(self):
        with tempfile.TemporaryDirectory() as directory, patch(
                "eng.scripts.package.native_validate.plugin_config", return_value={"plugins": [{"name": "Tone"}]}):
            path = Path(directory) / "plugins.zip"
            def archive(machine):
                with zipfile.ZipFile(path, "w") as out:
                    out.writestr("Plugins/VST3/Tone.vst3/Contents/x86_64-win/Tone.vst3", pe())
                    out.writestr("Plugins/CLAP/Tone.clap", pe(machine))
            archive(0x8664)
            check_windows_plugins(path)
            archive(0x14c)
            with self.assertRaisesRegex(ValueError, "x86-64"):
                check_windows_plugins(path)

    def test_windows_installer_and_portable_must_match_release_build(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            downloads, work = root / "dist", root / "work"
            downloads.mkdir()
            work.mkdir()
            portable_zip = downloads / "Haze-1.0.0-win-x64-portable.zip"
            with zipfile.ZipFile(portable_zip, "w") as archive:
                archive.writestr("Haze-1.0.0-win-x64-portable/Haze.exe", pe())
                archive.writestr("Haze-1.0.0-win-x64-portable/.haze-portable", b"portable")
                archive.writestr("Haze-1.0.0-win-x64-portable/LICENSE", b"GPL")
                archive.writestr("Haze-1.0.0-win-x64-portable/THIRD-PARTY-NOTICES.txt", b"Notices")
                archive.writestr("Haze-1.0.0-win-x64-portable/share/haze/haze-kits/essentials/manifest.json", b"{}")
            (downloads / "haze-1.0.0-win-x64-setup.exe").write_bytes(pe())
            names = {
                "portable": "Haze-1.0.0-win-x64-portable.zip",
                "installer": "haze-1.0.0-win-x64-setup.exe",
                "plugins": "plugins.zip",
            }

            with patch("eng.scripts.package.native_validate.check_windows_plugins"), \
                    patch("eng.scripts.package.native_validate.check_installed_kit"):
                self.assertEqual(len(windows_programs(downloads, names, work)), 1)
                bad_ref = root / "different.exe"
                bad_ref.write_bytes(b"different")
                with self.assertRaisesRegex(ValueError, "same executable"):
                    windows_programs(downloads, names, root / "second", reference=bad_ref)

    def test_mac_metadata_and_architecture_are_checked(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            app = root / "Haze.app"
            contents = app / "Contents"
            (contents / "MacOS").mkdir(parents=True)
            (contents / "MacOS/haze").write_bytes(b"binary")
            info = {"CFBundleExecutable": "haze", "CFBundleShortVersionString": "1.0.0",
                    "CFBundleVersion": "1.0.0"}
            (contents / "Info.plist").write_bytes(plistlib.dumps(info))
            with patch("eng.scripts.package.native_validate.checked", return_value="arm64") as checked:
                self.assertEqual(mac_app(app, "1.0.0-rc.2", root), contents / "MacOS/haze")
                self.assertEqual(checked.call_count, 2)
            with patch("eng.scripts.package.native_validate.checked", return_value="x86_64"):
                with self.assertRaisesRegex(ValueError, "arm64"):
                    mac_app(app, "1.0.0-rc.2", root)
            with self.assertRaisesRegex(ValueError, "metadata"):
                mac_app(app, "1.0.1", root)


if __name__ == "__main__":
    unittest.main()

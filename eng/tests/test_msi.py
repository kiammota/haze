# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import tempfile
import unittest
from pathlib import Path

from eng.scripts.package.msi import build_msi, msi_version


class MsiTests(unittest.TestCase):
    def test_versions(self):
        self.assertEqual(msi_version("1.2.3", "stable"), "1.2.399")
        self.assertEqual(msi_version("27.10", "stable"), "27.10.99")
        self.assertEqual(msi_version("27.10-rc.2", "stable"), "27.10.2")
        self.assertEqual(msi_version("2026.11.29.1", "nightly"), "26.11.2901")
        for version in ("2026.11.29.100", "2026.13.1.1", "not-a-version"):
            with self.subTest(version=version), self.assertRaises(ValueError):
                msi_version(version, "nightly")

    def test_release_candidate_ordering_and_legacy_upgrade(self):
        def numeric(version):
            return tuple(map(int, msi_version(version, "stable").split(".")))

        self.assertGreater(numeric("0.1.0"), (0, 1, 0), "upgrade the legacy 0.1.0 installer")
        versions = ["0.1.0", "0.1.1-rc.1", "0.1.1-rc.2", "0.1.1-rc.98", "0.1.1",
                    "0.1.2-rc.1", "0.1.2", "1.0.0-rc.1", "1.0.0", "1.0.1-rc.1", "1.1.0"]
        self.assertEqual(sorted(versions, key=numeric), versions)
        self.assertEqual(numeric("255.255.654"), (255, 255, 65499))
        for version in ("256.0.0", "1.256.0", "1.0.655", "1.0.0-rc.99", "1.0.0-rc.0",
                        "1.2.3-beta+4", "1.2", "invalid"):
            with self.subTest(version=version), self.assertRaises(ValueError):
                numeric(version)

    def test_build_defines_and_cleanup(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            program = root / "haze.exe"
            program.write_bytes(b"exe")
            plugins = root / "plugins"
            for kind in ("VST3", "CLAP"):
                folder = plugins / kind
                folder.mkdir(parents=True)
                (folder / f"example.{kind.lower()}").touch()
            packaging = root / "packaging"
            packaging.mkdir()
            output = root / "dist"
            calls = []

            def wix(command):
                calls.append(command)
                args = list(map(str, command))
                self.assertEqual(args[:6], ["wix", "build", "-arch", "x64", "-ext", "WixToolset.Util.wixext"])
                self.assertIn("MsiVersion=26.11.2901", args)
                self.assertIn("Channel=nightly", args)
                self.assertIn(f"ProgramFile={program}", args)
                self.assertIn("Probe=example.clap", args)
                self.assertEqual(args[-2:], [str(packaging / "Package.wxs"), str(packaging / "UI.wxs")])
                installer = Path(args[args.index("-o") + 1])
                installer.write_bytes(b"msi")
                installer.with_suffix(".wixpdb").write_bytes(b"symbols")

            installer = build_msi(program, "2026.11.29.1", "nightly", plugins, output,
                                  run=wix, packaging=packaging, root=root)
            self.assertEqual(installer.read_bytes(), b"msi")
            self.assertEqual(list(output.iterdir()), [installer])
            self.assertEqual(len(calls), 1)

    def test_missing_plugins_and_failed_wix_preserve_output(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            program = root / "haze.exe"
            program.touch()
            plugins = root / "plugins"
            plugins.mkdir()
            output = root / "dist"
            output.mkdir()
            old = output / "Haze.msi"
            old.write_bytes(b"old")
            with self.assertRaisesRegex(ValueError, "VST3"):
                build_msi(program, "1.2.3", "stable", plugins, output)
            for kind in ("VST3", "CLAP"):
                (plugins / kind).mkdir()
                (plugins / kind / "plugin").touch()

            def fail(_):
                raise RuntimeError("wix failed")

            with self.assertRaisesRegex(RuntimeError, "wix failed"):
                build_msi(program, "1.2.3", "stable", plugins, output, run=fail)
            self.assertEqual(old.read_bytes(), b"old")
            self.assertEqual(list(output.iterdir()), [old])


if __name__ == "__main__":
    unittest.main()

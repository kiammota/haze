# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import tempfile
import unittest
from pathlib import Path

from eng.scripts.assets.macos_icon import generate_icon


class MacIconTests(unittest.TestCase):
    def test_native_tool_pipeline_for_both_channels(self):
        for nightly in (False, True):
            with self.subTest(nightly=nightly), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                assets, work = root / "assets", root / "work"
                (assets / "logo" / ("macOS-nightly.icon" if nightly else "macOS.icon")).mkdir(parents=True)
                work.mkdir()
                calls = []

                def run(command, env):
                    calls.append(command)
                    if command[:2] == ["xcrun", "actool"]:
                        (Path(command[command.index("--compile") + 1]) / "Assets.car").write_bytes(b"car")
                    elif "--export-image" in command:
                        Path(command[command.index("--output-file") + 1]).write_bytes(b"png")
                    elif command[:2] == ["xcrun", "swift"]:
                        self.assertEqual(len(command[3:]), 10)
                        self.assertTrue(all(Path(p).is_file() for p in command[3:]))
                    elif command[0] == "iconutil":
                        Path(command[command.index("-o") + 1]).write_bytes(b"icns")

                car, icns = generate_icon(assets, work, nightly, "ictool", {}, run)
                self.assertEqual(car.name, "haze-nightly.car" if nightly else "haze.car")
                self.assertEqual(car.read_bytes(), b"car")
                self.assertEqual(icns.read_bytes(), b"icns")
                self.assertEqual(len(calls), 13)

    def test_failed_native_tool_does_not_publish_partial_icon(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            assets, work = root / "assets", root / "work"
            (assets / "logo" / "macOS.icon").mkdir(parents=True)
            work.mkdir()
            (assets / "haze.car").write_bytes(b"old")

            def fail(*_):
                raise RuntimeError("tool failed")

            with self.assertRaisesRegex(RuntimeError, "tool failed"):
                generate_icon(assets, work, False, "ictool", {}, fail)
            self.assertEqual((assets / "haze.car").read_bytes(), b"old")
            self.assertFalse((assets / "haze.icns").exists())


if __name__ == "__main__":
    unittest.main()

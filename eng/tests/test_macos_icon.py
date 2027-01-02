# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import tempfile
import unittest
from pathlib import Path

from eng.scripts.assets.macos_icon import generate_icon


class MacIconTests(unittest.TestCase):
    def test_native_iconset_for_both_channels(self):
        for nightly in (False, True):
            with self.subTest(nightly=nightly), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                source, assets, work = root / "source.png", root / "assets", root / "work"
                source.touch()
                assets.mkdir()
                work.mkdir()
                calls = []

                def run(command, **_):
                    calls.append(command)
                    if command[0] == "sips":
                        self.assertEqual(command[4], source)
                        Path(command[-1]).write_bytes(b"png")
                    elif command[0] == "iconutil":
                        self.assertEqual(len(list(Path(command[-1]).glob("*.png"))), 10)
                        Path(command[command.index("-o") + 1]).write_bytes(b"icns")

                icon = generate_icon(source, assets, work, nightly, run)
                self.assertEqual(icon.name, "haze-nightly.icns" if nightly else "haze.icns")
                self.assertEqual(icon.read_bytes(), b"icns")
                self.assertEqual(len(calls), 11)

    def test_failed_native_tool_does_not_publish_partial_icon(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            assets, work = root / "assets", root / "work"
            assets.mkdir()
            work.mkdir()
            (assets / "haze.icns").write_bytes(b"old")

            def fail(*_, **__):
                raise RuntimeError("tool failed")

            with self.assertRaisesRegex(RuntimeError, "tool failed"):
                generate_icon(root / "source.png", assets, work, False, fail)
            self.assertEqual((assets / "haze.icns").read_bytes(), b"old")


if __name__ == "__main__":
    unittest.main()

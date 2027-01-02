# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import struct
import unittest

from eng.scripts.common.process import ROOT

SOURCE = ROOT / "assets/icon"
APP = ROOT / "crates/ui/app/assets"


class AppIconTests(unittest.TestCase):
    def test_windows_and_desktop_icons_use_the_supplied_sources(self):
        for name in ("haze", "haze-nightly", "haze-desktop"):
            with self.subTest(name=name):
                self.assertEqual((APP / f"{name}.ico").read_bytes(), (SOURCE / "haze.ico").read_bytes())
                self.assertEqual(
                    (APP / f"{name}.png").read_bytes(),
                    (SOURCE / "haze-icon-256.png").read_bytes(),
                )

    def test_mac_icons_contain_a_1024_pixel_rendition(self):
        for name in ("haze", "haze-nightly"):
            with self.subTest(name=name):
                data = (APP / f"{name}.icns").read_bytes()
                self.assertEqual(data[:4], b"icns")
                self.assertEqual(struct.unpack(">I", data[4:8])[0], len(data))
                offset = 8
                types = set()
                while offset < len(data):
                    kind, size = struct.unpack(">4sI", data[offset:offset + 8])
                    self.assertGreaterEqual(size, 8)
                    types.add(kind)
                    offset += size
                self.assertEqual(offset, len(data))
                self.assertIn(b"ic10", types)


if __name__ == "__main__":
    unittest.main()

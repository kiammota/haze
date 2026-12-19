# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import shutil
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from eng.scripts.assets import logo, tabler_icons
from eng.scripts.common.process import ROOT


class AssetGeneratorTests(unittest.TestCase):
    def test_svg_commands_are_converted_without_losing_endpoints(self):
        self.assertEqual(tabler_icons.convert("M1 2h3v4z"), [
            ("M", 1, 2), ("L", 4, 2), ("L", 4, 6), ("Z",),
        ])
        commands = tabler_icons.convert("M0 0 A5 5 0 0 1 10 0")
        self.assertTrue(all(c[0] in ("M", "C") for c in commands))
        self.assertAlmostEqual(commands[-1][-2], 10)
        self.assertAlmostEqual(commands[-1][-1], 0)
        self.assertEqual(tabler_icons.fmt(-0.0001), "0")

    def test_tabler_generates_from_svg(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            icon = root / "icons/outline/example.svg"
            icon.parent.mkdir(parents=True)
            icon.write_text('<svg xmlns="http://www.w3.org/2000/svg"><path d="M1 2h3v4z"/></svg>',
                            encoding="utf-8")
            output = root / "tabler.rs"
            with patch.object(tabler_icons, "ICONS", [("EXAMPLE", "example", "outline")]):
                tabler_icons.generate(root, output)
            text = output.read_text(encoding="utf-8")
            self.assertIn('d: "M 1 2 L 4 2 L 4 6 Z"', text)
            self.assertIn("GPL-3.0-or-later AND MIT", text)

    def test_logo_regenerates_rust_from_repository_vectors(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            assets = root / "assets"
            (assets / "logo").mkdir(parents=True)
            for name in ("logo-greyscale-lemon.svg", "logo-colored-lemon.svg", "logo-colored-lemon-nightly.svg"):
                shutil.copy2(ROOT / "crates/ui/app/assets/logo" / name, assets / "logo" / name)
            output = root / "crates/project/session/src/logo.rs"
            output.parent.mkdir(parents=True)
            with patch.object(logo, "ROOT", str(root)), patch.object(logo, "ASSETS", str(assets)):
                logo.write_rs()
            text = output.read_text(encoding="utf-8")
            self.assertIn("pub const VIEW_W", text)
            self.assertIn("pub const NIGHTLY_STARS", text)
            self.assertIn("eng/scripts/assets/logo.py", text)


if __name__ == "__main__":
    unittest.main()

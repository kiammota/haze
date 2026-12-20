# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from eng.scripts.test import bundles


class BundledPluginTests(unittest.TestCase):
    def test_native_module_layouts(self):
        root = Path("bundled")
        plugins = [{"name": "Example"}]
        for system, machine, clap, vst3 in (
            ("Linux", "x86_64", "Example.clap", "Example.vst3/Contents/x86_64-linux/Example.so"),
            ("Linux", "aarch64", "Example.clap", "Example.vst3/Contents/aarch64-linux/Example.so"),
            ("Windows", "AMD64", "Example.clap", "Example.vst3/Contents/x86_64-win/Example.vst3"),
            ("Darwin", "arm64", "Example.clap/Contents/MacOS/Example", "Example.vst3/Contents/MacOS/Example"),
        ):
            with self.subTest(system=system, machine=machine):
                self.assertEqual(bundles.required_modules(root, system=system, machine=machine, plugins=plugins),
                                 [root / clap, root / vst3])

    def test_missing_empty_and_metadata_only_bundles_fail(self):
        with tempfile.TemporaryDirectory() as directory, \
                patch.object(bundles, "plugin_config", return_value={"plugins": [{"name": "Example"}]}):
            root = Path(directory)
            modules = bundles.required_modules(root)
            (root / "Example.vst3/Contents").mkdir(parents=True)
            (root / "Example.vst3/Contents/Info.plist").write_text("metadata", encoding="utf-8")
            self.assertEqual(bundles.missing_modules(root), modules)
            for module in modules:
                module.parent.mkdir(parents=True, exist_ok=True)
                module.touch()
            self.assertEqual(bundles.missing_modules(root), modules)
            for module in modules:
                module.write_bytes(b"not a loadable plugin")
            # File existence is only the preflight. Native loading still checks the binary.
            self.assertEqual(bundles.missing_modules(root), [])


if __name__ == "__main__":
    unittest.main()

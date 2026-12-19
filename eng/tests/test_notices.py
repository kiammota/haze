# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from eng.scripts.validation import notices


class NoticesTests(unittest.TestCase):
    def test_wrapping_and_tidy(self):
        self.assertEqual(notices.wrap("--- MIT License: a 1, b 2, c 3", 24), "--- MIT License: a 1,\n    b 2, c 3")
        self.assertEqual(notices.wrap("--- MIT License: a 1, b 2", 8), "--- MIT License:\n    a 1,\n    b 2")
        self.assertEqual(notices.tidy("a  \r\n\r\n\r\n\r\nb\n--- X: a 1, \n"),
                         "a\n\n\nb\n--- X: a 1\n")

    def test_tree_sources_and_generated_list(self):
        tree = """own v1.0.0 (C:/repo/own)
registry-crate v2.0.0
registry-crate v2.0.0 (*)
git-crate v3.0.0 (https://example.invalid/repo)
local v4.0.0 (/repo/local)
"""
        self.assertEqual(notices.shipped_from_tree(tree), ["git-crate 3.0.0", "registry-crate 2.0.0"])
        section = "  a 1.0 (MIT)\n" + notices.TEXTS + "\n  not a crate (MIT)"
        self.assertEqual(notices.listed(section), ["a 1.0"])

    def test_generation_replaces_only_generated_section(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            path = root / notices.FILE
            path.write_text("Manual text\n\n" + "-" * 79 + "\n" + notices.HEADING + "\nold\n",
                            encoding="utf-8")
            raw = "-" * 79 + "\n" + notices.HEADING + "\n  test 1.0 (MIT)\n" + notices.TEXTS + "\n"
            def generate(args, _root):
                Path(args[args.index("--output-file") + 1]).write_text(raw, encoding="utf-8")

            with patch.object(notices, "cargo_output", side_effect=generate):
                self.assertEqual(notices.generate_notices(root), 1)
            text = path.read_text(encoding="utf-8")
            self.assertTrue(text.startswith("Manual text\n\n" + "-" * 79))
            self.assertNotIn("old", text)
            with patch.object(notices, "cargo_output", side_effect=RuntimeError("failed")):
                with self.assertRaises(RuntimeError):
                    notices.generate_notices(root)
            self.assertEqual(path.read_text(encoding="utf-8"), text)


if __name__ == "__main__":
    unittest.main()

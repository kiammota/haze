# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import unittest
from pathlib import Path

from eng.scripts.validation.readability import candidates, excluded


class ReadabilityInventoryTests(unittest.TestCase):
    def test_identifies_candidates_without_treating_string_contents_as_code(self):
        self.assertIn("compact_statements", candidates("let first = 1; let second = 2;"))
        self.assertIn("method_chain", candidates("value.map(a).filter(b).take(1).collect()"))
        self.assertIn("complex_closure", candidates("items.map(|item| { let next = item + 1; next })"))
        self.assertNotIn("compact_statements", candidates("let values = [0; 5];"))
        self.assertNotIn("complex_closure", candidates("if ready || paused { stop(); }"))
        self.assertNotIn("compact_statements", candidates('let text = "one; two"; // a; b'))
        self.assertIn("long_line", candidates("x" * 101))

    def test_excludes_vendor_and_generated_sources(self):
        self.assertTrue(excluded(Path("crates/vendor/lib.rs"), ""))
        self.assertTrue(excluded(Path("src/generated.rs"), "// @generated"))
        self.assertFalse(excluded(Path("src/lib.rs"), "fn main() {}"))

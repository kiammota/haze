# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import json
import tempfile
import unittest
from pathlib import Path

from eng.scripts.validation import watermark


class WatermarkTests(unittest.TestCase):
    def test_header_styles_and_copyrights(self):
        for style in (("//", "//", None), ("#", "#", None), ("/*", " *", " */")):
            first, other, close = style
            header = (f"{first} Copyright (C) 2026-2027 A Name\n"
                      f"{other} Copyright (C) 2026, 2028-2029 Another Name\n"
                      f"{other} SPDX-License-Identifier: GPL-3.0-or-later\n"
                      f"{other} This file is part of Haze.\n")
            if close:
                header += close + "\n"
            self.assertTrue(watermark.has_header("\ufeff#!/usr/bin/env test\r\n" +
                                                 header.replace("\n", "\r\n") + "\r\ncode", style))
            self.assertFalse(watermark.has_header(header.replace("2026-2027", "26"), style))
            self.assertFalse(watermark.has_header(header + "code", style))

    def test_scan_respects_shared_and_vendored_files(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            config = root / "eng/config"
            config.mkdir(parents=True)
            (config / "watermark.json").write_text(json.dumps({
                "vendored": ["vendor/"], "shared": {"shared.rs": "GPL-3.0-or-later AND MIT"},
            }), encoding="utf-8")
            (root / "vendor").mkdir()
            (root / "vendor/external.rs").write_text("external", encoding="utf-8")
            (root / "shared.rs").write_text(
                "// Copyright (C) 2026 A\n// SPDX-License-Identifier: GPL-3.0-or-later AND MIT\n"
                "// This file is part of Haze.\n// " + watermark.SHARED_NOTE + "\n\nfn main() {}\n",
                encoding="utf-8")
            (root / "bad.rs").write_text("fn main() {}", encoding="utf-8")
            (root / "target").mkdir()
            (root / "target/generated.rs").write_text("generated", encoding="utf-8")
            errors, count = watermark.check(root)
            self.assertEqual(errors, ["bad.rs"])
            self.assertEqual(count, 3)


if __name__ == "__main__":
    unittest.main()

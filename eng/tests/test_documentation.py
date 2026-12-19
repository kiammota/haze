# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Check the structure and local links of Haze's technical documentation."""

import re
import unittest
from pathlib import Path
from urllib.parse import unquote, urlsplit

ROOT = Path(__file__).resolve().parents[2]


def module_readmes():
    return sorted((ROOT / "crates").glob("*/README.md")) + sorted((ROOT / "crates").glob("*/*/README.md"))


def technical_pages():
    return sorted((ROOT / "docs").rglob("*.md")) + [ROOT / "eng/README.md", ROOT / "eng/QA.md"]


def prose(text):
    """Remove fenced code blocks and inline code before checking Markdown links."""
    lines = []
    fence = None
    for line in text.splitlines():
        marker = re.match(r"^\s*(`{3,}|~{3,})", line)
        if marker:
            if fence is None:
                fence = marker.group(1)
            elif marker.group(1).startswith(fence):
                fence = None
            continue
        if fence is None:
            lines.append(re.sub(r"`[^`]*`", "", line))
    return "\n".join(lines)


class DocumentationTests(unittest.TestCase):
    def test_technical_pages_start_with_an_overview(self):
        for path in technical_pages() + module_readmes():
            with self.subTest(path=path.relative_to(ROOT)):
                text = path.read_text(encoding="utf-8-sig")
                headings = re.findall(r"^#{1,2} .+", text, re.MULTILINE)
                self.assertGreaterEqual(len(headings), 2)
                self.assertTrue(headings[0].startswith("# "))
                self.assertEqual(headings[1], "## Overview")
                if path in module_readmes():
                    self.assertTrue("## Responsibilities" in headings or "## Modules" in headings)

    def test_local_markdown_links_resolve(self):
        pages = technical_pages() + module_readmes() + [ROOT / name for name in ("README.md", "CONTRIBUTING.md", "ROADMAP.md")]
        for path in pages:
            for target in re.findall(r"!?\[[^\]\n]*\]\(([^)\n]+)\)", prose(path.read_text(encoding="utf-8-sig"))):
                url = urlsplit(target.strip("<>"))
                if url.scheme or url.netloc or not url.path:
                    continue
                dest = (ROOT / unquote(url.path.lstrip("/"))) if url.path.startswith("/") else path.parent / unquote(url.path)
                with self.subTest(page=path.relative_to(ROOT), target=target):
                    self.assertTrue(dest.exists(), f"Missing local link target: {dest}")


if __name__ == "__main__":
    unittest.main()

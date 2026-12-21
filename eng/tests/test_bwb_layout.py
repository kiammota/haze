# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.
import hashlib
import json
from pathlib import Path
import tempfile
import unittest

from eng.scripts.assets.bwb_layout import build_layout, source_manifest
from eng.scripts.assets.migrate_bwb_layout import apply_layout


def sample(identifier, category, path, title, aliases=()):
    return {
        "id": identifier, "name": "Kick", "category": category, "path": path,
        "aliases": list(aliases), "original_name": "Kick.wav",
        "browse_category": title, "display_name": "Kick 01",
    }


class BwbLayoutTests(unittest.TestCase):
    def setUp(self):
        self.source = {"version": 2, "samples": [
            sample("bass-001", "Bass", "Bass/Kick [001].wav", "Kicks"),
            sample("kicks-001", "Kicks", "Kicks/Kick [001].wav", "Kicks",
                   ["Snares/Old kick [001].wav"]),
        ]}
        self.report = {"categories": {"Bass": 1, "Kicks": 1}}
        self.manifest, self.audit, self.moves = build_layout(self.source, self.report)

    def test_layout_preserves_history_and_contiguous_numbers(self):
        self.assertEqual(source_manifest(self.manifest), self.source)
        rows = self.manifest["samples"]
        self.assertEqual(rows[1]["path"], "Kicks/Kick [001].wav")
        self.assertEqual(rows[0]["path"], "Kicks/Kick [002].wav")
        self.assertIn("Bass/Kick [001].wav", rows[0]["aliases"])
        self.assertIn("Snares/Old kick [001].wav", rows[1]["aliases"])
        self.assertEqual(rows[0]["id"], "bass-001")
        self.assertEqual(self.audit["categories"], {"Kicks": 2})
        self.assertEqual(build_layout(self.source, self.report), (self.manifest, self.audit, self.moves))

    def test_conflicting_historical_paths_are_rejected(self):
        self.source["samples"][0]["aliases"] = ["Snares/Old kick [001].wav"]
        with self.assertRaisesRegex(ValueError, "Ambiguous historical path"):
            build_layout(self.source, self.report)

    def test_move_and_rollback_preserve_bytes_and_indexes(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            contents = {}
            for row in self.source["samples"]:
                path = root / row["path"]
                path.parent.mkdir(parents=True, exist_ok=True)
                contents[row["id"]] = row["id"].encode()
                path.write_bytes(contents[row["id"]])
            (root / "manifest.json").write_text(json.dumps(self.source))
            (root / "audit.json").write_text(json.dumps(self.report))

            def fail(_root):
                raise ValueError("verification failed")

            with self.assertRaisesRegex(ValueError, "verification failed"):
                apply_layout(root, self.manifest, self.audit, self.moves, verify=fail)
            self.assertEqual(json.loads((root / "manifest.json").read_text()), self.source)
            for row in self.source["samples"]:
                self.assertEqual((root / row["path"]).read_bytes(), contents[row["id"]])

            apply_layout(root, self.manifest, self.audit, self.moves, verify=lambda _: None)
            for row in self.manifest["samples"]:
                actual = hashlib.sha256((root / row["path"]).read_bytes()).digest()
                self.assertEqual(actual, hashlib.sha256(contents[row["id"]]).digest())
            self.assertEqual(json.loads((root / "manifest.json").read_text()), self.manifest)


if __name__ == "__main__":
    unittest.main()

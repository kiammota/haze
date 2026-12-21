# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from eng.scripts.assets import audit_bwb


class BwbMigrationTests(unittest.TestCase):
    def test_failed_index_install_restores_wavs_and_both_indexes(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary) / "essentials"
            root.mkdir()
            (root / "Kicks").mkdir()
            a, b = Path("Kicks/A.wav"), Path("Kicks/B.wav")
            (root / a).write_bytes(b"first audio")
            (root / b).write_bytes(b"second audio")
            (root / "manifest.json").write_bytes(b"old manifest")
            (root / "audit.json").write_bytes(b"old audit")
            replace = os.replace

            def fail_audit(source, destination):
                if Path(destination) == root / "audit.json":
                    raise OSError("simulated index failure")
                replace(source, destination)

            with patch.object(audit_bwb.os, "replace", side_effect=fail_audit):
                with self.assertRaisesRegex(OSError, "simulated index failure"):
                    audit_bwb.apply(root, {"new": "manifest"}, {"new": "audit"}, [(a, b), (b, a)])
            self.assertEqual((root / a).read_bytes(), b"first audio")
            self.assertEqual((root / b).read_bytes(), b"second audio")
            self.assertEqual((root / "manifest.json").read_bytes(), b"old manifest")
            self.assertEqual((root / "audit.json").read_bytes(), b"old audit")


if __name__ == "__main__":
    unittest.main()

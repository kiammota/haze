# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from eng.scripts.release import candidate
from eng.scripts.release.command import REQUIRED, verify_report
from eng.scripts.validation import profiles


class CandidateTests(unittest.TestCase):
    def test_release_checks_private_snapshot(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "candidate"
            source.mkdir()
            for name in candidate.downloads("stable", "1.0.0"):
                (source / name).write_bytes(name.encode())
            snapshots = []

            def run(steps, **kwargs):
                integrity = next(step for step in steps if step.name == "artifacts")
                snapshot = Path(integrity.command[integrity.command.index("--directory") + 1])
                self.assertNotEqual(snapshot, source)
                self.assertEqual(kwargs["downloads"], candidate.hashes(snapshot, "stable", "1.0.0"))
                target_name = "haze-1.0.0-win-x64-setup.exe"
                (source / target_name).write_bytes(b"modified original")
                self.assertEqual((snapshot / target_name).read_bytes(), target_name.encode())
                snapshots.append(snapshot)
                return 0

            with patch.object(profiles, "revision", return_value=("abc", False)), \
                    patch.object(profiles, "run_steps", side_effect=run):
                code = profiles.main(["--profile", "release", "--artifacts", str(source),
                                      "--channel", "stable", "--version", "1.0.0"])
            self.assertEqual(code, 0)
            self.assertFalse(snapshots[0].exists())

    def test_stage_and_gate_reject_modified_downloads(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source = root / "candidate"
            source.mkdir()
            for name in candidate.downloads("stable", "1.0.0"):
                (source / name).write_bytes(name.encode())
            report = root / "report.json"
            report.write_text(json.dumps({
                "schema": 1, "profile": "release", "commit": "abc", "dirty": False,
                "context": {"channel": "stable", "version": "1.0.0"},
                "downloads": candidate.hashes(source, "stable", "1.0.0"),
                "steps": [{"name": name, "required": True, "status": "passed"} for name in REQUIRED],
            }), encoding="utf-8")
            output = root / "stage"
            candidate.stage(report, source, output, "abc", "stable", "1.0.0")
            verify_report(output / "release.json", "abc", "stable", "1.0.0", output / "dist")
            target_name = "haze-1.0.0-win-x64-setup.exe"
            (output / "dist" / target_name).write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "differ"):
                verify_report(output / "release.json", "abc", "stable", "1.0.0", output / "dist")
            self.assertEqual((source / target_name).read_bytes(), target_name.encode())
            (source / target_name).write_bytes(b"replaced after validation")
            with self.assertRaisesRegex(ValueError, "differ"):
                candidate.stage(report, source, root / "another-stage", "abc", "stable", "1.0.0")
            self.assertFalse((root / "another-stage").exists())


if __name__ == "__main__":
    unittest.main()

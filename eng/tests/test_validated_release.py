# Copyright (C) 2026 ItsAlphaNeon
# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import json
import tempfile
import unittest
from pathlib import Path

from eng.scripts.release import candidate, validated
from eng.scripts.release.command import REQUIRED, verify_report


SHA = "a" * 40
VERSION = "1.0.0"


class ValidatedReleaseTests(unittest.TestCase):
    def run_record(self, **changes):
        return {"id": 7, "head_sha": SHA, "event": "workflow_dispatch", "status": "completed",
                "conclusion": "success", **changes}

    def request(self, runs=None, expired=False):
        def get(endpoint, **fields):
            if endpoint.endswith("/workflows/eng-validation.yml/runs"):
                self.assertEqual(fields["head_sha"], SHA)
                return {"workflow_runs": runs if runs is not None else [self.run_record()]}
            if endpoint.endswith("/runs/7/artifacts"):
                return {"artifacts": [{"name": "release-validation", "expired": expired}]}
            self.fail(f"Unexpected request {endpoint}")
        return get

    def fetch(self, repo, run_id, directory):
        self.assertEqual((repo, run_id), ("owner/repo", 7))
        dist = directory / "dist"
        dist.mkdir()
        for name in candidate.downloads("stable", VERSION):
            (dist / name).write_bytes(name.encode())
        report = {"schema": 1, "profile": "release", "commit": SHA, "dirty": False,
                  "context": {"channel": "stable", "version": VERSION},
                  "downloads": candidate.hashes(dist, "stable", VERSION),
                  "steps": [{"name": name, "required": True, "status": "passed"} for name in REQUIRED]}
        (directory / "release.json").write_text(json.dumps(report), encoding="utf-8")

    def test_promotes_exact_validated_downloads(self):
        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / "approved"
            self.assertTrue(validated.find_validation("owner/repo", SHA, "stable", VERSION, output=output,
                                                      request=self.request(), fetch=self.fetch))
            verify_report(output / "release.json", SHA, "stable", VERSION, output / "dist")
            target_name = "haze-1.0.0-win-x64-setup.exe"
            self.assertEqual((output / "dist/stable.json.minisig").read_bytes(), b"stable.json.minisig")
            (output / "dist" / target_name).write_bytes(b"modified")
            with self.assertRaisesRegex(ValueError, "differ"):
                verify_report(output / "release.json", SHA, "stable", VERSION, output / "dist")

    def test_rejects_missing_expired_or_wrong_commit_runs(self):
        for request in (self.request([]), self.request(expired=True),
                        self.request([self.run_record(head_sha="b" * 40)]),
                        self.request([self.run_record(conclusion="failure")])):
            with self.subTest(request=request):
                self.assertFalse(validated.find_validation("owner/repo", SHA, "stable", VERSION,
                                                           request=request, fetch=self.fetch))

    def test_corrupt_download_cannot_be_promoted(self):
        def fetch_modified(repo, run_id, directory):
            self.fetch(repo, run_id, directory)
            (directory / "dist/haze-1.0.0-win-x64-setup.exe").write_bytes(b"modified")

        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary) / "approved"
            with self.assertRaisesRegex(ValueError, "differ"):
                validated.find_validation("owner/repo", SHA, "stable", VERSION, output=output,
                                          request=self.request(), fetch=fetch_modified)
            self.assertFalse(output.exists())

    def test_other_version_is_not_promoted_and_existing_output_is_preserved(self):
        self.assertFalse(validated.find_validation("owner/repo", SHA, "stable", "1.0.1",
                                                   request=self.request(), fetch=self.fetch))
        with tempfile.TemporaryDirectory() as temporary:
            output = Path(temporary)
            with self.assertRaisesRegex(ValueError, "already exists"):
                validated.find_validation("owner/repo", SHA, "stable", VERSION, output=output,
                                          request=self.request(), fetch=self.fetch)
            self.assertTrue(output.is_dir())

    def test_workflow_builds_on_tags_generates_checksums_and_supports_promotion(self):
        workflow = (Path(__file__).resolve().parents[2] / ".github/workflows/release.yml").read_text(encoding="utf-8")
        self.assertIn("tags: ['v*.*.*']", workflow)
        self.assertIn("!inputs.promote_validated", workflow)
        self.assertIn("PROMOTE_VALIDATED", workflow)
        self.assertIn("python3 -m eng.scripts.release.validated", workflow)
        self.assertIn("python3 -m eng.scripts.release.ci", workflow)
        self.assertIn("write_sha256sums", workflow)
        self.assertIn("--require-checksums", workflow)
        self.assertIn("Ensure Inno Setup", workflow)
        self.assertIn("cp -a \"$RUNNER_TEMP/validated/dist\" dist", workflow)


if __name__ == "__main__":
    unittest.main()

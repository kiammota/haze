# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import json
import unittest

from eng.scripts.release.rc_evidence import has_validation


SHA = "a" * 40
VERSION = "1.0.0-rc.2"


class RCEvidenceTests(unittest.TestCase):
    def request(self, runs, artifacts=None):
        def get(endpoint, **fields):
            if endpoint.endswith("/workflows/eng-validation.yml/runs"):
                self.assertEqual(fields["head_sha"], SHA)
                return {"workflow_runs": runs}
            if endpoint.endswith("/runs/7/artifacts"):
                return {"artifacts": artifacts if artifacts is not None else [{"name": "release-validation"}]}
            self.fail(f"Unexpected request {endpoint}")
        return get

    def test_missing_or_expired_evidence_is_reported(self):
        run = {"id": 7, "head_sha": SHA, "event": "workflow_dispatch", "status": "completed", "conclusion": "success"}
        self.assertFalse(has_validation("owner/repo", SHA, VERSION, request=self.request([])))
        self.assertFalse(has_validation("owner/repo", SHA, VERSION, request=self.request(
            [run], [{"name": "release-validation", "expired": True}])))

    def test_matching_evidence_is_verified_before_it_is_accepted(self):
        run = {"id": 7, "head_sha": SHA, "event": "workflow_dispatch", "status": "completed", "conclusion": "success"}
        calls = []

        def fetch(repo, run_id, directory):
            (directory / "release.json").write_text(json.dumps({"context": {"channel": "stable", "version": VERSION}}))

        def verify(report, sha, channel, version, dist):
            calls.append((sha, channel, version))
            self.assertEqual(report.parent, dist.parent)

        self.assertTrue(has_validation("owner/repo", SHA, VERSION, request=self.request([run]), fetch=fetch, verify=verify))
        self.assertEqual(calls, [(SHA, "stable", VERSION)])

    def test_corrupt_evidence_fails_closed(self):
        run = {"id": 7, "head_sha": SHA, "event": "workflow_dispatch", "status": "completed", "conclusion": "success"}

        def fetch(repo, run_id, directory):
            (directory / "release.json").write_text(json.dumps({"context": {"channel": "stable", "version": VERSION}}))

        def verify(*args):
            raise ValueError("invalid evidence")

        with self.assertRaisesRegex(ValueError, "invalid evidence"):
            has_validation("owner/repo", SHA, VERSION, request=self.request([run]), fetch=fetch, verify=verify)


if __name__ == "__main__":
    unittest.main()

# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import unittest

from eng.scripts.release.ci import PLATFORMS, verify


SHA = "a" * 40


def run(**overrides):
    return dict(id=17, head_sha=SHA, head_branch="main", event="push", status="completed",
                conclusion="success", **overrides)


def jobs():
    return [{"name": name, "status": "completed", "conclusion": "success"} for name in PLATFORMS]


class ReleaseCITests(unittest.TestCase):
    def request(self, main_sha=SHA, runs=None, checks=None):
        def get(endpoint, **fields):
            if endpoint.endswith("/git/ref/heads/main"):
                return {"object": {"sha": main_sha}}
            if endpoint.endswith("/workflows/ci.yml/runs"):
                self.assertEqual(fields["head_sha"], SHA)
                return {"workflow_runs": runs if runs is not None else [run()]}
            if endpoint.endswith("/runs/17/jobs"):
                return {"jobs": checks if checks is not None else jobs()}
            self.fail(f"Unexpected endpoint {endpoint}")
        return get

    def test_exact_main_and_all_platforms(self):
        self.assertEqual(verify("owner/repo", SHA, self.request()), 17)
        with self.assertRaisesRegex(ValueError, "current main"):
            verify("owner/repo", SHA, self.request(main_sha="b" * 40))
        with self.assertRaisesRegex(ValueError, "No successful"):
            verify("owner/repo", SHA, self.request(checks=jobs()[:-1]))

    def test_rejects_wrong_commit_or_event_or_failed_ci(self):
        for key, value in (("head_sha", "b" * 40), ("head_branch", "other"), ("event", "pull_request"),
                           ("status", "in_progress"), ("conclusion", "failure")):
            candidate = run()
            candidate[key] = value
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "No successful"):
                verify("owner/repo", SHA, self.request(runs=[candidate]))

    def test_rejects_failed_platform(self):
        checks = jobs()
        checks[0]["conclusion"] = "failure"
        with self.assertRaisesRegex(ValueError, "No successful"):
            verify("owner/repo", SHA, self.request(checks=checks))


if __name__ == "__main__":
    unittest.main()

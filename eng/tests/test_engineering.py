# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import argparse
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from eng.scripts.build.command import cargo_command
from eng.scripts.common import runner
from eng.scripts.profiling import gpu_evidence
from eng.scripts.release.command import REQUIRED, verify_report
from eng.scripts.test import command as test_command
from eng.scripts.test.environment import NO_MODAL
from eng.scripts.validation import evidence, profiles


class EngineeringTests(unittest.TestCase):
    def test_cargo_scope_and_flags(self):
        args = argparse.Namespace(jobs=2, timeout=60, workspace=False, packages=["dsp", "hz"], release=True,
                                  target="x86_64-unknown-linux-gnu", all_targets=True, no_default_features=True,
                                  features=["foo", "bar"])
        command = cargo_command("build", args)
        self.assertEqual(command[:8], ["cargo", "build", "--locked", "--jobs", "2", "-p", "dsp", "-p"])
        self.assertIn("--release", command)
        self.assertIn("--target", command)
        args.jobs = 0
        with self.assertRaises(ValueError):
            cargo_command("build", args)

    def test_profiles_do_not_claim_missing_evidence(self):
        args = argparse.Namespace(profile="release", jobs=1, native_window=False, project=[], executable=None,
                                  vst2=None, evidence=None, gpu_report=None, artifacts=None, channel=None, version=None)
        steps = {s.name: s for s in profiles.make_steps(args, system="Linux", commit="abc")}
        for name in ("projects_audio", "runtime_stress", "vst2", "native_evidence", "artifacts", "gpu"):
            self.assertTrue(steps[name].blocked, name)
        self.assertTrue(steps["native_linux"].skip)
        args.native_window = True
        steps = {s.name: s for s in profiles.make_steps(args, system="Linux", commit="abc")}
        self.assertFalse(steps["native_linux"].skip)
        self.assertIn("Xvfb", steps["native_linux"].requires)

    def test_rust_tests_disable_native_plugin_modals_and_clippy_is_strict(self):
        with patch.object(test_command, "run_steps") as run:
            test_command.main(["--suite", "rust", "--no-fail-fast"])
        self.assertEqual(run.call_args.args[0][0].env, NO_MODAL)
        self.assertIn("--no-fail-fast", run.call_args.args[0][0].command)
        args = argparse.Namespace(profile="full", jobs=1, native_window=True)
        steps = {step.name: step for step in profiles.make_steps(args, system="Windows")}
        self.assertEqual(steps["rust_tests"].env, NO_MODAL)
        self.assertEqual(steps["native_windows"].env["HAZE_PLUGIN_NO_MODAL"], "1")
        self.assertEqual(steps["clippy"].command[-5:], ["--", "-D", "warnings", "--force-warn", "clippy::style"])

    def test_runner_distinguishes_failed_blocked_and_not_run(self):
        with tempfile.TemporaryDirectory() as directory:
            with patch.object(runner, "ROOT", Path(directory)), patch.object(runner, "revision", return_value=("abc", False)), \
                    patch.object(runner.shutil, "which", return_value="tool"), \
                    patch.object(runner, "run_logged", return_value=1):
                report = Path(directory) / "result.json"
                result = runner.run_steps([runner.Step("failed", ["tool"]), runner.Step("dependent", ["tool"],
                                          depends=["failed"]), runner.Step("optional", skip="disabled", required=False)],
                                          label="test", timeout=1, report_path=report)
            self.assertEqual(result, 1)
            data = json.loads(report.read_text(encoding="utf-8"))
            self.assertEqual([s["status"] for s in data["steps"]], ["failed", "blocked", "not_run"])

    def test_release_gate_requires_exact_clean_commit_and_all_checks(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "release.json"
            report = {"schema": 1, "profile": "release", "commit": "abc", "dirty": False,
                      "context": {"channel": "stable", "version": "1.0.0"},
                      "steps": [{"name": name, "required": True, "status": "passed"} for name in REQUIRED]}
            path.write_text(json.dumps(report), encoding="utf-8")
            verify_report(path, "abc", "stable", "1.0.0")
            with self.assertRaises(ValueError):
                verify_report(path, "other", "stable", "1.0.0")
            report["steps"][0]["status"] = "blocked"
            path.write_text(json.dumps(report), encoding="utf-8")
            with self.assertRaises(ValueError):
                verify_report(path, "abc", "stable", "1.0.0")

    def test_native_reports_require_all_platforms_and_actual_native_steps(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for index, ((system, machine), native) in enumerate(evidence.REQUIRED.items()):
                report = {"schema": 1, "profile": "full", "commit": "abc", "dirty": False,
                          "system": system, "machine": machine,
                          "steps": [{"name": name, "status": "passed", "required": True}
                                    for name in evidence.CHECKS | {native}]}
                (root / f"{index}.json").write_text(json.dumps(report), encoding="utf-8")
            self.assertTrue(evidence.verify(root, "abc"))
            with self.assertRaises(ValueError):
                evidence.verify(root, "other")
            (root / "0.json").unlink()
            with self.assertRaises(ValueError):
                evidence.verify(root, "abc")

    def test_gpu_evidence_checks_source_and_requires_playing_samples(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            source, report = root / "gpu.csv", root / "gpu.json"
            source.write_text("phase,gpu_utilization,gpu_dedicated_bytes\nbaseline,1,10\nplaying,30,20\n",
                              encoding="utf-8")
            with patch.object(gpu_evidence, "revision", return_value=("abc", False)):
                gpu_evidence.record(source, report)
            gpu_evidence.verify(report, "abc")
            source.write_text("phase,gpu_utilization,gpu_dedicated_bytes\nbaseline,1,10\n", encoding="utf-8")
            with self.assertRaises(ValueError):
                gpu_evidence.verify(report, "abc")


if __name__ == "__main__":
    unittest.main()

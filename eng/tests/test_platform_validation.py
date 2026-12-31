# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import io
import re
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from eng.scripts.common.process import ROOT
from eng.scripts.test import rust_case
from eng.scripts.test import command as test_command
from eng.scripts.test import bundles as test_bundles
from eng.scripts.test.results import failure_details, rust_results
from eng.scripts.test.python_suite import Result
from eng.scripts.validation import ci_summary, native_audio, platform_smoke


def result(stdout="", code=0):
    return subprocess.CompletedProcess(["cargo"], code, stdout, "")


def workflow_steps():
    # The workflow uses one named step per block. These checks need no YAML package.
    workflow = (ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8")
    blocks = re.split(r"(?=^      - name: )", workflow, flags=re.M)
    return {block.splitlines()[0].removeprefix("      - name: "): block for block in blocks
            if block.startswith("      - name: ")}


class PlatformValidationTests(unittest.TestCase):
    def test_tagged_build_uses_the_workspace_version(self):
        tagged = workflow_steps()["Check a tagged release"]
        self.assertIn("HAZE_CHANNEL: stable", tagged)
        self.assertNotIn("HAZE_VERSION:", tagged)

    def test_workflow_selects_native_smokes_and_preserves_shared_tests(self):
        steps = workflow_steps()
        linux = steps["Smoke test X11 and Wayland"]
        self.assertIn("if: runner.os == 'Linux'", linux)
        self.assertIn("eng.scripts.validation.linux_backends", linux)
        for name, os_name, backend in (("Smoke test Windows", "Windows", "windows"),
                                       ("Smoke test macOS", "macOS", "macos")):
            block = steps[name]
            self.assertIn(f"if: runner.os == '{os_name}'", block)
            self.assertIn(f"HAZE_QA_BACKEND: {backend}", block)
            self.assertIn(f"platform_smoke --backend {backend}", block)
            for linux_tool in ("linux_backends", "Xvfb", "Weston", "weston", "X11", "Wayland"):
                self.assertNotIn(linux_tool, block)
        self.assertNotIn("if:", steps["Test"])
        self.assertIn("--suite rust --workspace", steps["Test"])
        self.assertNotIn("if:", steps["Probe native audio capabilities"])
        self.assertIn("if: runner.os == 'Linux'", steps["Install Linux packages"])
        self.assertIn("if: runner.os == 'Linux'", steps["Test Linux virtual audio round trip"])
        order = list(steps)
        for name in ("Validate development scripts", "Smoke test X11 and Wayland", "Smoke test Windows", "Smoke test macOS"):
            self.assertLess(order.index(name), order.index("Build"))

    def test_ci_keeps_full_checks_and_reuses_test_compilation(self):
        steps = workflow_steps()
        self.assertIn("--workspace --timeout", steps["Build"])
        self.assertNotIn("--all-targets", steps["Build"])
        self.assertIn("runner.os == 'Linux'", steps["Check all feature combinations"])
        self.assertIn("workflow_dispatch", steps["Check all feature combinations"])
        self.assertIn("--platform-checks", steps["Check platform-sensitive features"])
        self.assertIn("--no-run", steps["Compile Rust tests"])
        self.assertLess(list(steps).index("Compile Rust tests"), list(steps).index("Test"))
        quick = (ROOT / ".github/workflows/quick.yml").read_text(encoding="utf-8")
        self.assertNotIn("workflow_run:", quick)
        self.assertIn("pull_request:", quick)

    def test_backend_selection_and_native_host_guard(self):
        self.assertEqual(platform_smoke.native_backend("Windows"), "windows")
        self.assertEqual(platform_smoke.native_backend("Darwin"), "macos")
        self.assertIsNone(platform_smoke.native_backend("Linux"))
        with patch.object(platform_smoke.platform, "system", return_value="Linux"), \
             patch.object(platform_smoke, "run_smoke") as smoke:
            with self.assertRaises(SystemExit) as error:
                platform_smoke.main(["--backend", "windows"])
            self.assertEqual(error.exception.code, 2)
            smoke.assert_not_called()

    def test_success_requires_correct_live_backend_marker(self):
        platform_smoke.verify_smoke(result("HAZE_PLATFORM_SMOKE_PASS backend=macos\n"), "macos")
        for output, code in (("", 0), ("HAZE_PLATFORM_SMOKE_PASS backend=x11\n", 0),
                             ("HAZE_TEST_SKIP kind=fixture reason=no_window\n", 0),
                             ("HAZE_PLATFORM_SMOKE_PASS backend=windows\n", 1)):
            with self.subTest(output=output, code=code), self.assertRaises(RuntimeError):
                platform_smoke.verify_smoke(result(output, code), "windows")
        with self.assertRaisesRegex(RuntimeError, "retry"):
            platform_smoke.verify_smoke(result("HAZE_PLATFORM_SMOKE_PASS backend=x11\n"), "x11", require_retry=True)
        platform_smoke.verify_smoke(result("HAZE_X11_FALLBACK_RETRY from=wayland\n"
                                           "HAZE_PLATFORM_SMOKE_PASS backend=x11\n"), "x11", require_retry=True)

    def test_runner_sets_backend_and_noninteractive_environment(self):
        with patch.object(platform_smoke, "capture", return_value=result("HAZE_PLATFORM_SMOKE_PASS backend=x11\n")) as run, \
                patch("sys.stdout", new=io.StringIO()):
            platform_smoke.run_smoke("x11", {"HAZE_QA_BACKEND": "wayland"}, 12)
        command = run.call_args.args[0]
        self.assertIn("platform_smoke", command)
        self.assertEqual(run.call_args.kwargs["env"]["HAZE_QA_BACKEND"], "x11")
        self.assertEqual(run.call_args.kwargs["env"]["HAZE_PLUGIN_NO_MODAL"], "1")
        self.assertEqual(run.call_args.kwargs["timeout"], 12)
        with patch.object(platform_smoke, "capture", side_effect=subprocess.TimeoutExpired("cargo", 1)):
            with self.assertRaises(subprocess.TimeoutExpired):
                platform_smoke.run_smoke("x11", {}, 1)

    def test_audio_enumeration_does_not_claim_physical_io(self):
        output = ("NATIVE_AUDIO_PHYSICAL_IO=HARDWARE_REQUIRED status=SKIP\n"
                  "NATIVE_AUDIO_ENUMERATION=PASS host=WASAPI devices=0 inputs=0 outputs=0\n")
        self.assertEqual(native_audio.verify_probe(result(output))["devices"], 0)
        for invalid in ("", "NATIVE_AUDIO_ENUMERATION=SKIP reason=device_feature_disabled\n", output.splitlines()[1]):
            with self.subTest(invalid=invalid), self.assertRaises(RuntimeError):
                native_audio.verify_probe(result(invalid))
        with self.assertRaises(RuntimeError):
            native_audio.verify_probe(result(output, 1))

    def test_filtered_rust_case_requires_execution_and_success_marker(self):
        summary = "test result: ok. 1 passed; 0 failed; 0 ignored;\n"
        args = ["--package", "clap", "--filter", "hosts_an_effect", "--marker", "hosts_an_effect"]
        for output, expected in ((summary, 1),
                                 (summary + "HAZE_TEST_SKIP kind=fixture reason=missing\n", 1),
                                 (summary + "HAZE_TEST_PASS case=hosts_an_effect\n", 0),
                                 ("test result: ok. 0 passed; 0 failed;\n", 1)):
            with self.subTest(output=output), patch.object(rust_case, "capture", return_value=result(output)), \
                 patch("sys.stdout", new=io.StringIO()), patch("sys.stderr", new=io.StringIO()):
                self.assertEqual(rust_case.main(args), expected)

    def test_bundled_plugin_fixtures_are_required_and_absolute(self):
        with tempfile.TemporaryDirectory() as directory, patch.object(test_command, "target_directory",
                                                                    return_value=Path(directory).resolve()), \
                patch.object(test_bundles, "plugin_config", return_value={"plugins": [{"name": "HazeComp"}]}), \
                patch.object(test_command, "run_steps") as run:
            args = ["--suite", "rust", "--bundled-plugins"]
            with patch("sys.stderr", new=io.StringIO()), self.assertRaises(SystemExit):
                test_command.main(args)
            run.assert_not_called()
            bundle = Path(directory).resolve() / "bundled"
            bundle.mkdir()
            # Bundle directories and metadata alone cannot satisfy the native module check.
            (bundle / "HazeComp.vst3").mkdir()
            (bundle / "HazeComp.vst3/Contents").mkdir()
            with patch("sys.stderr", new=io.StringIO()), self.assertRaises(SystemExit):
                test_command.main(args)
            run.assert_not_called()
            for module in test_bundles.required_modules(bundle):
                module.parent.mkdir(parents=True, exist_ok=True)
                module.write_bytes(b"fixture")
            test_command.main(args)
            env = run.call_args.args[0][0].env
            self.assertEqual(env["OS_CLAP_FX"], str(bundle / "HazeComp.clap"))
            self.assertEqual(env["OS_VST3_PLUGIN"], str(bundle / "HazeComp.vst3"))
            self.assertEqual(env["HAZE_TEST_BUNDLE_DIR"], str(bundle))

    def test_rust_results_count_runtime_skips_and_ignored_tests(self):
        log = """running 4 tests
test device::midi_loopback ... ignored
successes:
---- fixture stdout ----
HAZE_TEST_SKIP kind=fixture reason=missing_corpus
---- gpu stdout ----
HAZE_TEST_SKIP kind=hardware reason=no_adapter
test result: ok. 3 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out;
HAZE_TEST_SKIP kind=fixture reason=HAZE_QA_BACKEND_unset
test result: ok. 2 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out;
"""
        counts = rust_results(log.splitlines())
        self.assertEqual((counts["PASS"], counts["FAIL"], counts["SKIP"], counts["HARDWARE_REQUIRED"]), (3, 1, 2, 2))
        self.assertEqual(counts["hardware_ignored"], ["device::midi_loopback"])
        self.assertEqual(counts["runtime_skips"][0]["test"], "fixture")

    def test_failed_rust_cases_are_visible_in_ci_logs(self):
        log = "successes:\n---- good stdout ----\nnoise\nfailures:\n\n---- bad stdout ----\npanic detail\n" \
              "failures:\n    bad\ntest result: FAILED. 1 passed; 1 failed; 0 ignored;\n"
        details = failure_details(log.splitlines(keepends=True))
        self.assertIn("panic detail", details)
        self.assertNotIn("noise", details)

    def test_summary_marks_missing_evidence_as_skip(self):
        with tempfile.TemporaryDirectory() as directory:
            rows = ci_summary.summarize(Path(directory), "Linux")
        self.assertIn(("x11", "SKIP", "Display test did not run"), rows)
        self.assertTrue(any(name == "Physical audio / loopback" and outcome == "HARDWARE_REQUIRED"
                            for name, outcome, _ in rows))

    def test_python_results_distinguish_skips_and_hardware(self):
        class Cases(unittest.TestCase):
            def test_pass(self):
                pass

            @unittest.skip("fixture unavailable")
            def test_fixture(self):
                pass

            @unittest.skip("hardware: audio loopback")
            def test_hardware(self):
                pass

            def test_failure(self):
                self.fail("expected in this test")

        result = unittest.TextTestRunner(stream=io.StringIO(), resultclass=Result).run(
            unittest.defaultTestLoader.loadTestsFromTestCase(Cases))
        self.assertEqual(result.counts(), {"PASS": 1, "FAIL": 1, "SKIP": 1, "HARDWARE_REQUIRED": 1})


if __name__ == "__main__":
    unittest.main()

# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import contextlib
import io
import json
import os
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest.mock import patch

from eng.scripts.validation import linux_playback_stress as stress


def complete_report():
    return {"outcome": "PASS", "mode": "full", "requested_seconds": 600, "ten_minute_target_met": True,
            "seconds": 600.1, "sample_rate": 48_000, "edits": 2300, "note_edits": 288,
            "monitor_frames": 48_000 * 600, "monitor_peak": 0.2, "underruns": 0, "heard_dropouts": 0,
            "guard_trips": 0, "non_finite_samples": 0, "process_cpu_seconds": 30.0,
            "process_peak_rss_kib_lifetime": 12000, "process_max_observed_threads": 5}


def output(report):
    return "test output\n" + stress.PREFIX + json.dumps(report) + "\n"


class LinuxPlaybackStressTests(unittest.TestCase):
    def test_profiles_are_explicit_and_release_uses_cargo_release(self):
        self.assertEqual(stress.DEFAULT_PROFILE, "audio-dev")
        self.assertIn("audio-dev", stress.test_command("audio-dev"))
        self.assertIn("dev", stress.test_command("dev"))
        self.assertIn("--release", stress.test_command("release"))
        self.assertEqual(stress.test_command("release")[-1], "--nocapture")

    def test_environment_never_inherits_user_audio_or_simulation(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            env = stress.private_environment(root, "haze_probe_0123456789abcdef", {
                "HOME": "/user/home", "PATH": "/bin", "PULSE_SERVER": "unix:/user/server",
                "ALSA_CONFIG_PATH": "/user/alsa.conf", "ALSA_CONFIG_DIR": "/user/alsa",
                "OS_SIM_DEVICE": "256", "AUDIODEV": "hw:0", "JACK_DEFAULT_SERVER": "user",
                "HAZE_USER_DIR": "/user/profile",
            })
            self.assertEqual(env["PULSE_SERVER"], "unix:" + str(root / "native"))
            self.assertEqual(env["ALSA_CONFIG_PATH"], str(root / "alsa.conf"))
            self.assertEqual((root / "alsa.conf").read_text(), stress.ALSA_CONFIG)
            self.assertEqual(env["HAZE_USER_DIR"], str(root / "profile"))
            for key in ("OS_SIM_DEVICE", "AUDIODEV", "ALSA_CONFIG_DIR", "JACK_DEFAULT_SERVER"):
                self.assertNotIn(key, env)

    def test_only_complete_successful_runs_pass(self):
        report = stress.verify_output(0, output(complete_report()))
        self.assertEqual(report["outcome"], "PASS")
        self.assertEqual(report["physical_io"], "HARDWARE_REQUIRED")
        for field, value in (("seconds", 599), ("seconds", float("nan")), ("edits", 1),
                             ("note_edits", 0), ("monitor_frames", 0), ("monitor_peak", 0),
                             ("underruns", 1), ("heard_dropouts", 1), ("guard_trips", 1), ("non_finite_samples", 1),
                             ("process_cpu_seconds", float("inf")), ("process_max_observed_threads", False)):
            with self.subTest(field=field, value=value):
                data = complete_report() | {field: value}
                self.assertEqual(stress.verify_output(0, output(data))["outcome"], "FAIL")
        self.assertEqual(stress.verify_output(1, output(complete_report()))["outcome"], "FAIL")
        for text in ("0 tests ran", output(complete_report()) * 2, stress.PREFIX + "[]"):
            with self.subTest(text=text), self.assertRaises(RuntimeError):
                stress.verify_output(0, text)

    def test_failed_run_preserves_measured_counts(self):
        data = complete_report() | {"outcome": "FAIL", "seconds": 12.0, "heard_dropouts": 3, "reason": "dropout"}
        report = stress.verify_output(1, output(data))
        self.assertEqual(report["outcome"], "FAIL")
        self.assertEqual(report["heard_dropouts"], 3)
        self.assertEqual(report["reason"], "dropout")

    def test_smoke_cannot_satisfy_the_ten_minute_target(self):
        smoke = complete_report() | {"mode": "smoke", "requested_seconds": 15, "ten_minute_target_met": False,
                                     "seconds": 15.1, "edits": 58, "note_edits": 8, "monitor_frames": 48_000 * 15}
        self.assertEqual(stress.verify_output(0, output(smoke), 15)["outcome"], "PASS")
        self.assertEqual(stress.verify_output(0, output(smoke))["outcome"], "FAIL")
        forged = smoke | {"ten_minute_target_met": True}
        self.assertEqual(stress.verify_output(0, output(forged), 15)["outcome"], "FAIL")

    @unittest.skipUnless(sys.platform == "linux", "Linux process groups")
    def test_silent_process_is_timed_out(self):
        with tempfile.TemporaryDirectory() as directory:
            start = time.monotonic()
            with self.assertRaisesRegex(RuntimeError, "timed out"):
                stress.run_test([sys.executable, "-c", "import time; time.sleep(30)"], dict(os.environ),
                                Path(directory), 0.1)
            self.assertLess(time.monotonic() - start, 5)

    @unittest.skipUnless(sys.platform == "linux", "Linux process groups")
    def test_child_has_closed_stdin(self):
        with tempfile.TemporaryDirectory() as directory, contextlib.redirect_stdout(io.StringIO()):
            code, text = stress.run_test([sys.executable, "-c", "import sys; print(repr(sys.stdin.read()))"],
                                         dict(os.environ), Path(directory), 5)
        self.assertEqual(code, 0)
        self.assertEqual(text.strip(), "''")

    def test_no_server_is_a_failure(self):
        with patch.object(stress.sys, "platform", "linux"), patch.object(stress.shutil, "which", return_value=None), \
                contextlib.redirect_stderr(io.StringIO()):
            self.assertEqual(stress.main([]), 1)


if __name__ == "__main__":
    unittest.main()

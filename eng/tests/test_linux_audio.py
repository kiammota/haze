# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from eng.scripts.validation import linux_audio


class LinuxAudioValidationTests(unittest.TestCase):
    def test_environment_is_private_and_drops_user_audio_servers(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            env = linux_audio.private_environment(root, "haze_probe_0123456789abcdef", {
                "HOME": "/user/home", "PATH": "/bin", "PULSE_SERVER": "unix:/user/pulse",
                "PULSE_COOKIE": "/user/cookie", "PIPEWIRE_REMOTE": "user", "JACK_DEFAULT_SERVER": "user",
                "XDG_RUNTIME_DIR": "/user/runtime", "DBUS_SESSION_BUS_ADDRESS": "unix:/user/bus",
            })
            self.assertEqual(env["PULSE_SERVER"], "unix:" + str(root / "native"))
            self.assertEqual(env["HAZE_VIRTUAL_AUDIO_SOCKET"], str(root / "native"))
            self.assertEqual(env["HOME"], str(root / "home"))
            self.assertEqual(env["CARGO_HOME"], str(Path("/user/home") / ".cargo"))
            self.assertNotIn("PIPEWIRE_REMOTE", env)
            self.assertNotIn("JACK_DEFAULT_SERVER", env)
            self.assertNotIn("DBUS_SESSION_BUS_ADDRESS", env)
            if os.name == "posix":
                self.assertEqual((root / "cookie").stat().st_mode & 0o077, 0)

    def test_server_loads_only_null_sink_and_private_socket(self):
        command = linux_audio.server_command("/usr/bin/pulseaudio", Path("/tmp/private"), "haze_probe_0123456789abcdef")
        self.assertIn("-n", command)
        self.assertIn("--daemonize=no", command)
        self.assertIn("--use-pid-file=no", command)
        modules = [part for part in command if part.startswith("--load=")]
        self.assertEqual(len(modules), 2)
        self.assertTrue(modules[0].startswith("--load=module-null-sink "))
        socket = Path("/tmp/private") / "native"
        self.assertTrue(modules[1].startswith(f"--load=module-native-protocol-unix socket={socket} "))
        self.assertNotIn("module-udev", " ".join(command))

    def test_success_requires_real_round_trip_evidence_and_zero_exit(self):
        linux_audio.verify_output(0, "test output\n" + linux_audio.ROUND_TRIP + "\n")
        for code, output in ((1, linux_audio.ROUND_TRIP), (0, "0 tests ran"),
                             (0, "prefix " + linux_audio.ROUND_TRIP)):
            with self.subTest(code=code, output=output), self.assertRaises(RuntimeError):
                linux_audio.verify_output(code, output)

    def test_non_linux_refuses_before_looking_for_a_server(self):
        with patch.object(linux_audio.sys, "platform", "darwin"), \
                patch.object(linux_audio.shutil, "which") as which, \
                patch.object(linux_audio, "validate") as validate:
            self.assertEqual(linux_audio.main([]), 1)
            which.assert_not_called()
            validate.assert_not_called()

    def test_report_keeps_virtual_result_separate_from_physical_io(self):
        with tempfile.TemporaryDirectory() as directory, patch.object(linux_audio.sys, "platform", "linux"), \
                patch.object(linux_audio, "validate") as validate:
            report = Path(directory) / "report.json"
            self.assertEqual(linux_audio.main(["--pulseaudio", "/fake/pulseaudio", "--report", str(report)]), 0)
            data = json.loads(report.read_text(encoding="utf-8"))
            self.assertEqual(data["virtual_audio"]["outcome"], "PASS")
            self.assertEqual(data["physical_io"]["outcome"], "HARDWARE_REQUIRED")
            self.assertEqual(data["physical_io"]["status"], "SKIP")
            validate.side_effect = RuntimeError("failed")
            self.assertEqual(linux_audio.main(["--pulseaudio", "/fake/pulseaudio", "--report", str(report)]), 1)
            data = json.loads(report.read_text(encoding="utf-8"))
            self.assertEqual(data["virtual_audio"], {"outcome": "FAIL", "reason": "failed"})
            self.assertEqual(data["physical_io"]["status"], "SKIP")

    @unittest.skipUnless(sys.platform == "linux", "Linux process-group cleanup")
    def test_test_timeout_terminates_the_process(self):
        with self.assertRaises(subprocess.TimeoutExpired):
            linux_audio.run_test([sys.executable, "-c", "import time; time.sleep(30)"], {}, 0.1)


if __name__ == "__main__":
    unittest.main()

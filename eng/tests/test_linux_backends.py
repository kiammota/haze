# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import os
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

from eng.scripts.validation.linux_backends import display_number, isolated_environment, run_hazeum_editor_smoke, wait_ready


class LinuxBackendTests(unittest.TestCase):
    def test_environment_isolated_from_existing_desktop(self):
        existing = {"DISPLAY": ":0", "WAYLAND_DISPLAY": "wayland-0", "WAYLAND_SOCKET": "4",
                    "XAUTHORITY": "/user/auth", "HAZE_INTERNAL_X11_RETRY": "1", "XDG_SESSION_TYPE": "wayland",
                    "XDG_CURRENT_DESKTOP": "Hyprland", "XDG_SESSION_DESKTOP": "Hyprland",
                    "HYPRLAND_INSTANCE_SIGNATURE": "user-session"}
        with patch.dict(os.environ, existing, clear=True):
            env = isolated_environment(Path("/private"), display=":99", wayland="qa", fail_wayland=True)
            self.assertEqual(env["DISPLAY"], ":99")
            self.assertEqual(env["WAYLAND_DISPLAY"], "qa")
            self.assertNotIn("HAZE_INTERNAL_X11_RETRY", env)
            self.assertEqual(env["HAZE_QA_FAIL_WAYLAND"], "1")
            self.assertNotIn("WAYLAND_SOCKET", env)
            self.assertNotIn("XAUTHORITY", env)
            for name in ("XDG_SESSION_TYPE", "XDG_SESSION_DESKTOP", "XDG_CURRENT_DESKTOP", "HYPRLAND_INSTANCE_SIGNATURE"):
                self.assertNotIn(name, env)
            self.assertNotIn("DISPLAY", isolated_environment(Path("/private"), wayland="qa"))
            self.assertEqual(os.environ["DISPLAY"], ":0")

    def test_display_number_and_early_exit(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "display"
            self.assertIsNone(display_number(path))
            path.write_text("99\n", encoding="utf-8")
            self.assertEqual(display_number(path), ":99")
        process = Mock()
        process.poll.return_value = 7
        with self.assertRaisesRegex(RuntimeError, "7"):
            wait_ready(process, lambda: True, 1)

    def test_linux_harness_never_runs_on_other_hosts(self):
        from eng.scripts.validation import linux_backends

        for host in ("win32", "darwin"):
            with patch.object(linux_backends.sys, "platform", host), \
                 patch.object(linux_backends, "run_displays") as displays:
                with self.assertRaises(SystemExit) as error:
                    linux_backends.main([])
                self.assertEqual(error.exception.code, 2)
                displays.assert_not_called()

    def test_hazeum_smoke_requires_live_editor_evidence(self):
        marker = "HAZE_HAZEUM_EDITOR_SMOKE_PASS backend=x11\n"
        env = {"DISPLAY": ":99"}
        with patch("eng.scripts.validation.linux_backends.capture") as capture, \
             patch("sys.stdout"), patch("sys.stderr"):
            capture.return_value = subprocess.CompletedProcess([], 0, marker, "")
            run_hazeum_editor_smoke(env, 12)
            command = capture.call_args.args[0]
            self.assertEqual(command, ["cargo", "run", "--locked", "-p", "hazeum", "--example", "native_editor_smoke"])
            self.assertEqual(capture.call_args.kwargs["env"]["DISPLAY"], ":99")
            self.assertEqual(capture.call_args.kwargs["env"]["HAZE_PLUGIN_NO_MODAL"], "1")
            self.assertEqual(capture.call_args.kwargs["timeout"], 12)
            for code, output in ((0, ""), (0, "HAZE_HAZEUM_EDITOR_SMOKE_PASS backend=other\n"), (1, marker)):
                capture.return_value = subprocess.CompletedProcess([], code, output, "")
                with self.subTest(code=code, output=output), self.assertRaises(RuntimeError):
                    run_hazeum_editor_smoke(env, 12)
        with self.assertRaises(ValueError):
            run_hazeum_editor_smoke({}, 12)


if __name__ == "__main__":
    unittest.main()

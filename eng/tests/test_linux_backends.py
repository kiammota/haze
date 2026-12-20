# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import os
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

from eng.scripts.validation.linux_backends import display_number, isolated_environment, run_smoke, wait_ready


class LinuxBackendTests(unittest.TestCase):
    def test_environment_isolated_from_existing_desktop(self):
        existing = {"DISPLAY": ":0", "WAYLAND_DISPLAY": "wayland-0", "WAYLAND_SOCKET": "4",
                    "XAUTHORITY": "/user/auth", "HAZE_INTERNAL_X11_RETRY": "1", "XDG_SESSION_TYPE": "wayland",
                    "XDG_CURRENT_DESKTOP": "Hyprland", "XDG_SESSION_DESKTOP": "Hyprland",
                    "HYPRLAND_INSTANCE_SIGNATURE": "user-session"}
        with patch.dict(os.environ, existing, clear=True):
            env = isolated_environment(Path("/private"), display=":99", wayland="qa", retry=True)
            self.assertEqual(env["DISPLAY"], ":99")
            self.assertEqual(env["WAYLAND_DISPLAY"], "qa")
            self.assertEqual(env["HAZE_INTERNAL_X11_RETRY"], "1")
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

    def test_smoke_timeout_cleans_up(self):
        process = Mock()
        process.wait.side_effect = subprocess.TimeoutExpired("cargo", 1)
        with patch("eng.scripts.validation.linux_backends.start_process", return_value=process), \
             patch("eng.scripts.validation.linux_backends.stop_tree") as stop:
            with self.assertRaises(subprocess.TimeoutExpired):
                run_smoke({}, 1)
            stop.assert_called_once_with(process)


if __name__ == "__main__":
    unittest.main()

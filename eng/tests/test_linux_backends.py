# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

from eng.scripts.validation.linux_backends import display_number, isolated_environment, wait_ready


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


if __name__ == "__main__":
    unittest.main()

# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import contextlib
import io
import unittest
from unittest.mock import Mock, patch

from eng.scripts.common.windows_input import WindowsInput
from eng.scripts.validation.wake_ui_automation import interact, main


class InteractiveToolTests(unittest.TestCase):
    def test_requires_explicit_consent(self):
        with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit) as error:
            main(["--executable", "haze", "--output", "output"])
        self.assertEqual(error.exception.code, 2)

    def test_interactions_use_only_requested_device(self):
        device = Mock()
        with patch("eng.scripts.validation.wake_ui_automation.time.sleep"):
            interact(device, 123, "all", 2)
        self.assertEqual(device.key.call_count, 2)
        self.assertEqual(device.scroll.call_count, 4)
        self.assertEqual(device.resize.call_count, 2)
        self.assertEqual(device.move.call_count, 4)
        device.click.assert_not_called()

    def test_focus_loss_aborts_before_input(self):
        device = WindowsInput.__new__(WindowsInput)
        device.user = Mock()
        device.user.GetForegroundWindow.return_value = 42
        with self.assertRaisesRegex(RuntimeError, "lost focus"):
            device.key(123, 0x20)
        device.user.keybd_event.assert_not_called()


if __name__ == "__main__":
    unittest.main()

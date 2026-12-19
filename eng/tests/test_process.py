# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import json
import os
import sys
import tempfile
import time
import unittest
from pathlib import Path

from eng.scripts.common.process import capture, run_logged, start_process, stop_tree, write_json


class ProcessTests(unittest.TestCase):
    @unittest.skipIf(os.name == "nt", "Windows jobs already own detached descendants")
    def test_timeout_cleans_nested_process_groups(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            heartbeat = root / "heartbeat"
            child = ("import pathlib,time; p=pathlib.Path(" + repr(str(heartbeat)) + "); "
                     "exec('while True:\\n p.write_text(str(time.time_ns()))\\n time.sleep(.05)')")
            leader = ("import subprocess,sys,time; subprocess.Popen([sys.executable,'-c'," + repr(child) +
                      "],start_new_session=True); time.sleep(30)")
            code = run_logged([sys.executable, "-c", leader], cwd=root, output=root / "run", timeout=1)
            self.assertEqual(code, 124)
            self.assertTrue(heartbeat.exists())
            time.sleep(.2)
            last = heartbeat.read_text()
            time.sleep(.3)
            self.assertEqual(last, heartbeat.read_text())

    def test_capture_success_failure_and_timeout(self):
        result = capture([sys.executable, "-c", "import sys; print('output'); sys.exit(4)"])
        self.assertEqual(result.returncode, 4)
        self.assertIn("output", result.stdout)
        import subprocess
        with self.assertRaises(subprocess.TimeoutExpired):
            capture([sys.executable, "-c", "import time; time.sleep(30)"], timeout=.2)

    def run_case(self, command, timeout=10):
        with tempfile.TemporaryDirectory() as tmp:
            stem = Path(tmp) / "run"
            code = run_logged(command, cwd=Path(tmp), output=stem, timeout=timeout)
            report = json.loads(stem.with_suffix(".json").read_text())
            return code, report, stem.with_suffix(".stdout.log").read_text()

    def test_children_receive_eof_on_stdin(self):
        result = capture([sys.executable, "-c", "import sys; print(repr(sys.stdin.read()))"], timeout=5)
        self.assertEqual(result.returncode, 0)
        self.assertEqual(result.stdout.strip(), "''")

    def test_success_and_failure_are_reported(self):
        code, report, stdout = self.run_case([sys.executable, "-c", "print('ok')"])
        self.assertEqual(code, 0)
        self.assertIn("ok", stdout)
        self.assertFalse(report["timed_out"])
        code, report, _ = self.run_case([sys.executable, "-c", "raise SystemExit(7)"])
        self.assertEqual(code, 7)
        self.assertEqual(report["exit_code"], 7)

    def test_timeout_stops_owned_process(self):
        code, report, _ = self.run_case([sys.executable, "-c", "import time; time.sleep(30)"], 0.2)
        self.assertEqual(code, 124)
        self.assertTrue(report["timed_out"])
        self.assertLess(report["seconds"], 15)

    def test_missing_executable_is_reported(self):
        code, report, _ = self.run_case(["haze-no-such-executable-7bf2"])
        self.assertEqual(code, 127)
        self.assertTrue(report["error"])

    def test_exited_leader_does_not_leave_children_running(self):
        with tempfile.TemporaryDirectory() as directory:
            heartbeat = Path(directory) / "heartbeat"
            child = (
                "import pathlib,time; p=pathlib.Path(" + repr(str(heartbeat)) + "); "
                "exec('while True:\\n p.write_text(str(time.time_ns()))\\n time.sleep(.05)')"
            )
            leader = "import subprocess,sys; subprocess.Popen([sys.executable, '-c', " + repr(child) + "])"
            process = start_process([sys.executable, "-c", leader])
            try:
                process.wait(timeout=5)
                deadline = time.monotonic() + 5
                while not heartbeat.exists() and time.monotonic() < deadline:
                    time.sleep(.05)
                self.assertTrue(heartbeat.exists())
                stop_tree(process)
                value = heartbeat.read_text()
                time.sleep(.3)
                self.assertEqual(heartbeat.read_text(), value)
            finally:
                stop_tree(process)

    def test_invalid_report_leaves_previous_file_and_no_temporary(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "report.json"
            write_json(path, {"value": 1})
            with self.assertRaises(TypeError):
                write_json(path, {"value": object()})
            self.assertEqual(json.loads(path.read_text()), {"value": 1})
            self.assertEqual(list(Path(directory).iterdir()), [path])

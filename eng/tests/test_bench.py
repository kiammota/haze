# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import json
import os
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

from eng.scripts.benchmark.bench import build_tests, compare, parse_metrics, run_test


def report(value, configuration=None):
    return {"configuration": configuration or {"schema": 1},
            "cases": {"playlist": {"median": {"paint_p95_ms": value}}}}


class BenchmarkTests(unittest.TestCase):
    def test_parse_native_and_playlist_metrics(self):
        output = ("test ... 20k clips, offscreen ms: input p50 0.100 p95 0.200, "
                  "paint p50 1.000 p95 2.000 max 3.000\nQA_METRIC open_loaded_ms 42.125\n")
        metrics = parse_metrics(output)
        self.assertEqual(metrics["input_p95_ms"], 0.2)
        self.assertEqual(metrics["paint_max_ms"], 3.0)
        self.assertEqual(metrics["open_loaded_ms"], 42.125)

    def test_parse_playback_latency_and_underruns(self):
        output = "simulated output, Play-to-signal ms: [9.1, 7.4, 8.2]; underruns 2"
        metrics = parse_metrics(output)
        self.assertEqual(metrics["play_signal_p50_ms"], 8.2)
        self.assertEqual(metrics["play_signal_p95_ms"], 9.1)
        self.assertEqual(metrics["play_underruns"], 2)
        with self.assertRaises(ValueError):
            parse_metrics("Play-to-signal ms: [0.0]; underruns 0")

    def test_build_selects_requested_test_executable(self):
        artifacts = [{"reason": "compiler-artifact", "executable": f"{name}-test",
                      "profile": {"test": True}, "target": {"name": name}}
                     for name in ("app", "session")]
        result = SimpleNamespace(returncode=0, stdout="\n".join(map(json.dumps, artifacts)), stderr="")
        with patch("eng.scripts.benchmark.bench.capture", return_value=result) as capture:
            self.assertEqual(build_tests(30, package="session"), Path("session-test"))
        self.assertIn("session", capture.call_args.args[0])

    def test_comparison_detects_regressions_and_tolerates_noise(self):
        self.assertEqual(compare(report(10.8), report(10), 0.2), [])
        self.assertEqual(len(compare(report(13), report(10), 0.2)), 1)
        self.assertEqual(compare(report(1.5), report(1), 0.2), [])
        current, previous = report(1), report(1)
        current["cases"]["playlist"]["median"]["play_underruns"] = 1
        previous["cases"]["playlist"]["median"]["play_underruns"] = 0
        self.assertEqual(len(compare(current, previous, 0.2)), 1)

    def test_comparison_rejects_different_environments_or_metrics(self):
        with self.assertRaises(ValueError):
            compare(report(10), report(10, {"schema": 2}), 0.2)
        changed = report(10)
        changed["cases"]["playlist"]["median"]["other"] = 1
        with self.assertRaises(ValueError):
            compare(changed, report(10), 0.2)

    def test_process_measurement_and_timeout(self):
        with tempfile.TemporaryDirectory() as directory:
            script = Path(directory) / "sample.py"
            script.write_text("import time\ntime.sleep(0.15)\nprint('QA_METRIC example_ms 2.5')\n"
                              "print('test result: ok. 1 passed')\n", encoding="utf-8")
            metrics = run_test(Path(sys.executable), str(script), os.environ.copy(), 10)
            self.assertEqual(metrics["example_ms"], 2.5)
            self.assertGreaterEqual(metrics["wall_seconds"], 0.15)
            script.write_text("import time\ntime.sleep(60)\n", encoding="utf-8")
            with self.assertRaises(TimeoutError):
                run_test(Path(sys.executable), str(script), os.environ.copy(), 0.1)


if __name__ == "__main__":
    unittest.main()

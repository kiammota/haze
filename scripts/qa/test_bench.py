# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import os
import sys
import tempfile
import unittest
from pathlib import Path

from scripts.qa.bench import compare, parse_metrics, run_test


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

    def test_comparison_detects_regressions_and_tolerates_noise(self):
        self.assertEqual(compare(report(10.8), report(10), 0.2), [])
        self.assertEqual(len(compare(report(13), report(10), 0.2)), 1)
        self.assertEqual(compare(report(1.5), report(1), 0.2), [])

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

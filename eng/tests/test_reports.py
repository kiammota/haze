# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import csv
import tempfile
import unittest
from pathlib import Path

from eng.scripts.common.reports import CsvReport, run_directory
from eng.scripts.benchmark.play_stop import resident_summary, total


class ReportTests(unittest.TestCase):
    def test_output_isolated_and_csv_flushed(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            output = run_directory(root / "run", "test", root)
            with CsvReport(output / "process.csv", ("phase", "bytes")) as report:
                report.write({"phase": "play", "bytes": 42})
                with (output / "process.csv").open(newline="", encoding="utf-8") as file:
                    self.assertEqual(list(csv.DictReader(file)), [{"phase": "play", "bytes": "42"}])
            with self.assertRaises(FileExistsError):
                run_directory(output, "test", root)

    def test_unknown_tree_metric_is_not_reported_as_zero(self):
        self.assertEqual(total([{"bytes": 3}, {"bytes": 4}], "bytes"), 7)
        self.assertIsNone(total([{"bytes": 3}, {"bytes": None}], "bytes"))

    def test_resident_budget_requires_complete_measurements(self):
        mib = 1024 * 1024
        self.assertTrue(resident_summary([mib, 2 * mib], 2)["within_limit"])
        self.assertFalse(resident_summary([mib, 3 * mib], 2)["within_limit"])
        self.assertFalse(resident_summary([mib, None], 2)["within_limit"])
        self.assertIsNone(resident_summary([mib, None], None)["peak_sampled_tree_resident_bytes"])
        self.assertIsNone(resident_summary([], None)["within_limit"])


if __name__ == "__main__":
    unittest.main()

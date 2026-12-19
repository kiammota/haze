# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Integration tests for process metrics on the current operating system."""

import os
import sys
import unittest

from eng.scripts.common.metrics import _parse_gpu_csv, process_tree, sample_tree
from eng.scripts.common.process import start_process, stop_tree


class MetricsTests(unittest.TestCase):
    def test_gpu_csv_ignores_localized_status_and_sums_instances(self):
        csv = (
            'Exiting, please wait...\n'
            '"(PDH-CSV 4.0)","\\host\\GPU(pid_42_a)\\Dedicated Usage",'
            '"\\host\\GPU(pid_42_b)\\Dedicated Usage",'
            '"\\host\\GPU(pid_99_a)\\Dedicated Usage"\n'
            '"time","10","20","50"\n'
            'O comando foi concluído com êxito.\n\n'
        )
        self.assertEqual(_parse_gpu_csv(csv, {42}), {42: {"gpu_dedicated_bytes": 30.0}})

    def test_process_tree_and_sample(self):
        child = start_process([sys.executable, "-c", "import time; time.sleep(30)"])
        try:
            self.assertIn(child.pid, {p.pid for p in process_tree(os.getpid())})
            rows = sample_tree(child.pid, 0.05, gpu=False)
            self.assertEqual(rows[0]["pid"], child.pid)
            self.assertGreater(rows[0]["resident_bytes"], 0)
            self.assertGreaterEqual(rows[0]["cpu_percent_one_core"], 0)
            self.assertIsNone(rows[0]["gpu_dedicated_bytes"])
        finally:
            stop_tree(child)

    def test_invalid_duration_and_missing_process(self):
        with self.assertRaises(ValueError):
            sample_tree(os.getpid(), 0)
        with self.assertRaises(ProcessLookupError):
            process_tree(2147483647)


if __name__ == "__main__":
    unittest.main()

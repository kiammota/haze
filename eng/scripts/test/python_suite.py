# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Run Python tests and report executed, failed and skipped cases separately."""

import argparse
import json
import unittest


class Result(unittest.TextTestResult):
    def __init__(self, *args, **kwargs):
        super().__init__(*args, **kwargs)
        self.outcomes = {}

    def startTest(self, test):
        super().startTest(test)
        self.outcomes[test.id()] = "PASS"

    def record(self, test, outcome):
        test = getattr(test, "test_case", test)
        key = test.id()
        priority = {"PASS": 0, "SKIP": 1, "HARDWARE_REQUIRED": 2, "FAIL": 3}
        if priority[outcome] > priority[self.outcomes.get(key, "PASS")]:
            self.outcomes[key] = outcome

    def addFailure(self, test, err):
        super().addFailure(test, err)
        self.record(test, "FAIL")

    def addError(self, test, err):
        super().addError(test, err)
        self.record(test, "FAIL")

    def addSubTest(self, test, subtest, err):
        super().addSubTest(test, subtest, err)
        if err is not None:
            self.record(test, "FAIL")

    def addSkip(self, test, reason):
        super().addSkip(test, reason)
        self.record(test, "HARDWARE_REQUIRED" if reason.lower().startswith("hardware:") else "SKIP")

    def addExpectedFailure(self, test, err):
        super().addExpectedFailure(test, err)
        self.record(test, "SKIP")

    def addUnexpectedSuccess(self, test):
        super().addUnexpectedSuccess(test)
        self.record(test, "FAIL")

    def counts(self):
        return {name: sum(value == name for value in self.outcomes.values())
                for name in ("PASS", "FAIL", "SKIP", "HARDWARE_REQUIRED")}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--directory", default="eng/tests")
    parser.add_argument("--pattern", default="test_*.py")
    args = parser.parse_args(argv)
    suite = unittest.defaultTestLoader.discover(args.directory, pattern=args.pattern)
    result = unittest.TextTestRunner(resultclass=Result).run(suite)
    counts = result.counts()
    print("HAZE_PYTHON_RESULTS " + json.dumps(counts, sort_keys=True), flush=True)
    return int(not result.wasSuccessful() or not counts["PASS"])


if __name__ == "__main__":
    raise SystemExit(main())

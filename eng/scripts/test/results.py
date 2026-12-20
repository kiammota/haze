# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Summarize libtest output, including tests that returned early for missing inputs.

Run libtest with --show-output so HAZE_TEST_SKIP markers remain visible. Ignored
tests have no runtime result and are reported as SKIP until explicitly executed.
"""

import re

SUMMARY = re.compile(r"^test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored;", re.M)
SECTION = re.compile(r"^---- (.+) stdout ----$")
SKIP = re.compile(r"^HAZE_TEST_SKIP kind=(\w+) reason=(.+)$")
IGNORED = re.compile(r"^test (.+) \.\.\. ignored(?:, .*)?$")
# These tests open devices or require a real MIDI/audio loopback. Other ignored
# tests may be benchmarks, fixture generators, or manual reviews.
HARDWARE_TESTS = frozenset({"render_ahead_on_asio", "master_clock_loopback", "a_system_input_takes_in",
                            "midi_loopback", "linux_modes_and_the_card_given_back", "heals_the_cards_here",
                            "exclusive_mode_plays_and_holds_the_device", "measure_real_output_after_idle"})


def rust_results(lines):
    passed = failed = ignored = 0
    skips = {}
    hardware_ignored = []
    skipped_passes = 0
    current = None
    suites = 0
    for raw in lines:
        line = raw.strip()
        if match := SECTION.fullmatch(line):
            current = match[1]
        elif match := SUMMARY.match(line):
            passed += int(match[1])
            failed += int(match[2])
            ignored += int(match[3])
            suites += 1
            current = None
        elif match := IGNORED.fullmatch(line):
            if match[1].rsplit("::", 1)[-1] in HARDWARE_TESTS:
                hardware_ignored.append(match[1])
        elif match := SKIP.fullmatch(line):
            entry = {"test": current or "process", "kind": match[1], "reason": match[2]}
            key = (suites, current)
            if key not in skips:
                skips[key] = entry
                skipped_passes += int(current is not None)
            elif match[1] == "hardware":
                skips[key] = entry
    skips = list(skips.values())
    hardware = sum(entry["kind"] == "hardware" for entry in skips)
    return {"suites": suites, "PASS": max(0, passed - skipped_passes), "FAIL": failed,
            "SKIP": max(0, ignored - len(hardware_ignored)) + len(skips) - hardware,
            "HARDWARE_REQUIRED": hardware + len(hardware_ignored), "ignored": ignored,
            "hardware_ignored": hardware_ignored, "runtime_skips": skips}


def failure_details(lines, limit=65536):
    """Extract libtest failure sections without dumping successful test output."""
    output = []
    in_failures = False
    length = 0
    for line in lines:
        if line.strip() == "failures:":
            in_failures = not in_failures
            continue
        if SUMMARY.match(line.strip()):
            in_failures = False
        if in_failures and length < limit:
            part = line[:limit - length]
            output.append(part)
            length += len(part)
    return "".join(output).strip()

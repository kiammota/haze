# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import tomllib
import unittest

from eng.scripts.common.process import ROOT
from eng.scripts.validation.features import feature_steps


class FeatureChecksTests(unittest.TestCase):
    def test_each_declared_feature_has_an_independent_locked_check(self):
        with (ROOT / "crates/haze/Cargo.toml").open("rb") as manifest:
            data = tomllib.load(manifest)
        steps = feature_steps(data, 2)
        expected = set(data["features"]) - {"default"}
        actual = {step.command[-1] for step in steps if "--features" in step.command}
        self.assertEqual(actual, expected)
        self.assertEqual(len(steps), len(expected) + 2)
        for step in steps:
            self.assertIn("--locked", step.command)
            self.assertIn("--no-default-features", step.command)
            self.assertIn("--all-targets", step.command)
        self.assertEqual(steps[0].name, "none")
        self.assertIn("--all-features", steps[-1].command)

    def test_new_features_are_discovered(self):
        steps = feature_steps({"features": {"default": [], "new-feature": []}}, 3)
        self.assertEqual([step.name for step in steps], ["none", "feature-new-feature", "all"])
        self.assertEqual(steps[1].command[-2:], ["--features", "new-feature"])

    def test_platform_checks_preserve_backend_features_and_endpoints(self):
        with (ROOT / "crates/haze/Cargo.toml").open("rb") as manifest:
            data = tomllib.load(manifest)
        steps = feature_steps(data, 2, platform_checks=True)
        self.assertEqual(steps[0].name, "none")
        self.assertEqual(steps[-1].name, "all")
        self.assertEqual(
            {step.command[-1] for step in steps if "--features" in step.command},
            {"device", "midi-io", "fl-native", "plugin-windows", "vst2", "vst3"},
        )
        self.assertTrue(all("--locked" in step.command for step in steps))

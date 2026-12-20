# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import plistlib
import shutil
import tempfile
import unittest
from pathlib import Path

from eng.scripts.common.config import target_directory, workspace_version
from eng.scripts.package.app import build_app, identity, info_plist


class AppBundleTests(unittest.TestCase):
    def test_bundle_metadata(self):
        for channel, name, identifier, icon in (
            ("stable", "Haze", "io.github.kiammota.haze", "haze"),
            ("nightly", "Haze Nightly", "io.github.kiammota.haze.nightly", "haze-nightly"),
        ):
            self.assertEqual(identity(channel), (name, identifier, icon))
            info = info_plist(name, identifier, "2026.12.18.2")
            self.assertEqual(info["CFBundleShortVersionString"], "2026.12.18")
            self.assertEqual(info["CFBundleVersion"], "2026.12.18")
            self.assertEqual(info["CFBundleIconFile"], "haze")
            self.assertIn("NSMicrophoneUsageDescription", info)
            self.assertEqual(info["CFBundleDocumentTypes"][0]["CFBundleTypeExtensions"], ["flp"])

    def test_release_candidate_bundle_versions_are_numeric(self):
        info = info_plist("Haze", "io.github.kiammota.haze", "1.0.0-rc.2")
        self.assertEqual(info["CFBundleShortVersionString"], "1.0.0")
        self.assertEqual(info["CFBundleVersion"], "1.0.0")

    def test_native_pipeline_and_install(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            target, home = root / "target", root / "home"
            assets = root / "crates/ui/app/assets"
            assets.mkdir(parents=True)
            (assets / "haze-nightly.icns").write_bytes(b"icon")
            calls = []

            def run(command, **kwargs):
                calls.append(command)
                self.assertEqual(kwargs["cwd"], root)
                if command[1:2] == ["build"]:
                    self.assertEqual(kwargs["env"]["CARGO_TARGET_DIR"], str(target))
                    (target / "release").mkdir(parents=True)
                    (target / "release/haze").write_bytes(b"executable")
                elif command[0] == "ditto":
                    shutil.copytree(command[1], command[2])

            app = build_app(root, target, "nightly", "1.2.3", install=True, home=home, run=run)
            self.assertEqual((app / "Contents/MacOS/haze").read_bytes(), b"executable")
            self.assertEqual((app / "Contents/Resources/haze.icns").read_bytes(), b"icon")
            with (app / "Contents/Info.plist").open("rb") as f:
                self.assertEqual(plistlib.load(f)["CFBundleName"], "Haze Nightly")
            self.assertTrue((home / "Applications/Haze Nightly.app/Contents/PkgInfo").is_file())
            self.assertEqual([c[0] for c in calls][1:], ["codesign", "ditto"])

    def test_workspace_configuration(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "Cargo.toml").write_text('[workspace.package]\nversion = "1.2.3"\n', encoding="utf-8")
            self.assertEqual(workspace_version(root), "1.2.3")
            self.assertEqual(target_directory(root, {"CARGO_TARGET_DIR": "custom"}), root / "custom")


if __name__ == "__main__":
    unittest.main()

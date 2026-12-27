# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import json
import plistlib
import tempfile
import tomllib
import unittest
from pathlib import Path

from eng.scripts.common.process import ROOT
from eng.scripts.package.plugins import build_batches, build_plugins, bundle_layout, plugin_config, plugin_plist


class PluginBundleTests(unittest.TestCase):
    def test_linked_plugins_are_built_separately_for_standalone_exports(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for name, dependencies in (("base", ""), ("host", 'base = { path = "../base", features = ["linked"] }')):
                folder = root / "plugins" / name
                folder.mkdir(parents=True)
                (folder / "Cargo.toml").write_text(
                    f'[package]\nname = "{name}"\n[dependencies]\n{dependencies}\n', encoding="utf-8")
            plugins = [{"package": "base"}, {"package": "host"}, {"package": "other"}]
            self.assertEqual(build_batches(root, plugins), [["host", "other"], ["base"]])

    def test_plugin_libraries_share_one_cargo_build_and_target(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            config = root / "eng/config"
            config.mkdir(parents=True)
            (config / "plugins.json").write_text(json.dumps({
                "plugins": [{"package": "first", "stem": "first", "name": "First"},
                            {"package": "second", "stem": "second", "name": "Second"}],
                "legacy_names": [],
            }), encoding="utf-8")
            (root / "Cargo.toml").write_text('[workspace.package]\nversion = "1.2.3"\n', encoding="utf-8")
            target, calls = root / "target", []

            def run(command, **kwargs):
                calls.append(command)
                self.assertEqual(Path(kwargs["env"]["CARGO_TARGET_DIR"]), target)
                for name in ("first", "second"):
                    library = target / "release" / f"lib{name}.so"
                    library.parent.mkdir(parents=True, exist_ok=True)
                    library.write_bytes(name.encode())

            bundles = build_plugins(root, target, system="Linux", machine="x86_64", env={}, run=run)
            self.assertEqual(len(calls), 1)
            self.assertEqual(calls[0][-4:], ["-p", "first", "-p", "second"])
            self.assertEqual(len(bundles), 4)
            self.assertEqual((target / "bundled/First.clap").read_bytes(), b"first")
            self.assertEqual((target / "bundled/Second.clap").read_bytes(), b"second")
    def test_release_candidate_bundle_versions_are_numeric(self):
        info = plugin_plist("test-plugin", "Test Plugin", "clap", "1.0.0-rc.2")
        self.assertEqual(info["CFBundleShortVersionString"], "1.0.0")
        self.assertEqual(info["CFBundleVersion"], "1.0.0")
        with self.assertRaises(ValueError):
            plugin_plist("test-plugin", "Test Plugin", "clap", "invalid")

    def test_config_covers_all_distributed_plugins(self):
        expected = {}
        for manifest in (ROOT / "plugins").glob("*/Cargo.toml"):
            with manifest.open("rb") as f:
                data = tomllib.load(f)
            lib = data.get("lib", {})
            if "cdylib" in lib.get("crate-type", []):
                package = data["package"]["name"]
                expected[package] = lib.get("name", package.replace("-", "_"))
        configured = {plugin["package"]: plugin["stem"] for plugin in plugin_config()["plugins"]}
        self.assertEqual(configured, expected)

    def test_sampler_bundle_keeps_its_previous_identity(self):
        info = plugin_plist("haze-sampler", "Haze Sampler", "vst3", "1.0.0")
        self.assertEqual(info["CFBundleIdentifier"], "org.lemonstudio.lemon-sampler.vst3")

    def test_native_layouts_and_install_reuse(self):
        cases = (("Linux", "x86_64"), ("Linux", "aarch64"), ("Windows", "AMD64"),
                 ("Windows", "ARM64"), ("Darwin", "arm64"))
        for system, machine in cases:
            with self.subTest(system=system, machine=machine), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                config = root / "eng/config"
                config.mkdir(parents=True)
                (config / "plugins.json").write_text(json.dumps({
                    "plugins": [{"package": "test-plugin", "stem": "test_plugin", "name": "Test Plugin"}],
                    "legacy_names": ["Old Plugin"],
                }), encoding="utf-8")
                (root / "Cargo.toml").write_text('[workspace.package]\nversion = "1.2.3"\n', encoding="utf-8")
                home, target = root / "home", root / "target"
                env = {"LOCALAPPDATA": str(home / "local")}
                arch, suffix, prefix, extension = bundle_layout(system, machine)
                calls = []

                def run(command, **kwargs):
                    calls.append(command)
                    if command[1:2] == ["build"]:
                        lib = Path(kwargs["env"]["CARGO_TARGET_DIR"]) / "release" / (prefix + "test_plugin" + extension)
                        lib.parent.mkdir(parents=True, exist_ok=True)
                        if not lib.exists():
                            lib.write_bytes(b"audio plugin")
                    else:
                        self.assertEqual(command[0], "codesign")
                        self.assertEqual(system, "Darwin")

                bundles = build_plugins(root, target, install=True, system=system, machine=machine, env=env,
                                        home=home, run=run)
                self.assertEqual(len(bundles), 2)
                vst, clap = bundles
                self.assertEqual((vst / "Contents" / arch / ("Test Plugin" + suffix)).read_bytes(), b"audio plugin")
                if system == "Darwin":
                    with (clap / "Contents/Info.plist").open("rb") as f:
                        self.assertEqual(plistlib.load(f)["CFBundleIdentifier"], "org.lemonstudio.test-plugin.clap")
                    installed = home / "Library/Audio/Plug-Ins/VST3/Test Plugin.vst3"
                elif system == "Windows":
                    self.assertEqual(clap.read_bytes(), b"audio plugin")
                    installed = home / "local/Programs/Common/VST3/Test Plugin.vst3"
                else:
                    self.assertEqual(clap.read_bytes(), b"audio plugin")
                    installed = home / ".vst3/Test Plugin.vst3"
                marker = installed / "keep"
                marker.write_text("unchanged", encoding="utf-8")
                legacy = installed.parent / "Old Plugin.vst3"
                legacy.mkdir()
                build_plugins(root, target, install=True, system=system, machine=machine, env=env, home=home, run=run)
                self.assertTrue(marker.exists(), "An unchanged install should be kept")
                self.assertFalse(legacy.exists(), "Legacy plugins should be removed")
                self.assertEqual(sum(c[0] == "codesign" for c in calls), 4 if system == "Darwin" else 0)

    def test_unknown_plugin_and_platform_are_rejected(self):
        with self.assertRaisesRegex(RuntimeError, "Unsupported"):
            bundle_layout("Other", "x86_64")
        with self.assertRaisesRegex(ValueError, "Unknown plugin"):
            build_plugins(ROOT, packages=["not-a-plugin"], system="Linux")


if __name__ == "__main__":
    unittest.main()

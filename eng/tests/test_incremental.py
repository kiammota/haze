# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

from pathlib import Path
import subprocess
import tempfile
import unittest

from eng.scripts.test.environment import NO_MODAL
from eng.scripts.validation.incremental import affected_packages, changed_files, commands


class IncrementalTests(unittest.TestCase):
    def test_reverse_dependencies_include_optional_and_dev_dependencies(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            def package(name, *dependencies):
                return {"name": name, "manifest_path": str(root / name / "Cargo.toml"),
                        "dependencies": [{"path": str(root / dependency)} for dependency in dependencies]}

            packages = [package("dsp"), package("synth", "dsp"), package("app", "synth"), package("other")]
            self.assertEqual(affected_packages(packages, {"dsp/src/a b.rs"}, root=root), ["app", "dsp", "synth"])
            self.assertEqual(affected_packages(packages, {"synth/src/lib.rs"}, root=root), ["app", "synth"])
            self.assertEqual(affected_packages(packages, set(), root=root, requested=["other"]), ["other"])
            self.assertIsNone(affected_packages(packages, {"Cargo.lock"}, root=root))
            self.assertEqual(affected_packages(packages, {"eng/scripts/test.py"}, root=root), [])
            with self.assertRaisesRegex(ValueError, "Unknown"):
                affected_packages(packages, set(), root=root, requested=["missing"])

    def test_nested_members_choose_the_deepest_owner(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            packages = [{"name": name, "manifest_path": str(root / path / "Cargo.toml"), "dependencies": []}
                        for name, path in (("outer", "crates/outer"), ("inner", "crates/outer/inner"))]
            self.assertEqual(affected_packages(packages, {"crates/outer/inner/src/lib.rs"}, root=root), ["inner"])

    def test_registry_dependencies_patched_to_workspace_members_are_followed(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "Cargo.toml").write_text('[patch.crates-io]\npatched = { path = "vendor/patched" }\n',
                                              encoding="utf-8")
            packages = [
                {"name": "patched", "manifest_path": str(root / "vendor/patched/Cargo.toml"), "dependencies": []},
                {"name": "app", "manifest_path": str(root / "app/Cargo.toml"),
                 "dependencies": [{"name": "patched", "source": "registry+https://example.invalid"}]},
            ]
            self.assertEqual(affected_packages(packages, {"vendor/patched/src/lib.rs"}, root=root), ["app", "patched"])

    def test_git_changes_include_untracked_and_deleted_paths(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            def git(*args):
                return subprocess.run(["git", *args], cwd=root, stdin=subprocess.DEVNULL, capture_output=True,
                                      check=True, timeout=30)

            git("init", "-q")
            git("config", "user.email", "test@example.invalid")
            git("config", "user.name", "Test")
            (root / "old file.rs").write_text("old", encoding="utf-8")
            git("add", ".")
            git("commit", "-qm", "test: initial")
            (root / "old file.rs").unlink()
            (root / "new [001].rs").write_text("new", encoding="utf-8")
            self.assertEqual(changed_files(root=root), {"old file.rs", "new [001].rs"})

    def test_commands_keep_strict_clippy_locked_tests_and_no_modals(self):
        steps = dict((name, (command, env)) for name, command, env in commands(["dsp"], build=True, jobs=2))
        self.assertEqual(steps["clippy"][0][-5:], ["--", "-D", "warnings", "--force-warn", "clippy::style"])
        self.assertIn("--locked", steps["test"][0])
        self.assertIn("--no-fail-fast", steps["test"][0])
        self.assertEqual(steps["test"][1], NO_MODAL)
        self.assertEqual(steps["test"][0][-2:], ["--", "--show-output"])
        self.assertIn("build", steps["build"][0])
        self.assertNotIn("clippy", dict((name, command) for name, command, _ in commands([])))
        self.assertIn("--workspace", dict((name, command) for name, command, _ in commands(None))["test"])


if __name__ == "__main__":
    unittest.main()

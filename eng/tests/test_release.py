# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Exercise release planning and manifests with isolated Git repositories and files."""

import hashlib
import json
import os
import sys
import tempfile
import unittest
from datetime import datetime, timezone
from pathlib import Path
from unittest.mock import patch

from eng.scripts.common.process import ROOT, capture
from eng.scripts.release.names import built
from eng.scripts.release import manifest, notes
from eng.scripts.release.plan import PlanError, make_plan

NOW = datetime(2026, 1, 1, tzinfo=timezone.utc)
MAIN = {"GITHUB_REF": "refs/heads/main", "GITHUB_REF_NAME": "main"}
TAG = {"GITHUB_REF": "refs/tags/v27.1", "GITHUB_REF_NAME": "v27.1"}


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        # Do not inherit Git configuration injected by the host or another repository.
        env = {key: value for key, value in os.environ.items() if not key.startswith("GIT_")}
        env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull, GIT_TERMINAL_PROMPT="0")
        environment = patch.dict(os.environ, env, clear=True)
        environment.start()
        self.addCleanup(environment.stop)
        self.temporary = tempfile.TemporaryDirectory(prefix="haze-release-test-")
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        self.repo = self.root / "repo"
        self.repo.mkdir()
        self.git("init", "-q", "-b", "main")
        self.git("config", "user.name", "test")
        self.git("config", "user.email", "test@example.invalid")
        self.git("config", "commit.gpgsign", "false")
        self.git("config", "tag.gpgsign", "false")
        self.git("config", "core.hooksPath", str(self.root / "no-hooks"))
        (self.repo / "Cargo.toml").write_text('[workspace]\nmembers = []\n[workspace.package]\nversion = "27.1.0"\n'
                                             'edition = "2024"\n[workspace.dependencies]\n', encoding="utf-8")
        self.git("add", "Cargo.toml")
        self.git("commit", "-qm", "one")
        self.git("update-ref", "refs/remotes/origin/main", "HEAD")

    def git(self, *args):
        result = capture(["git", *args], cwd=self.repo)
        self.assertEqual(result.returncode, 0, result.stderr)
        return result.stdout.strip()

    def plan(self, env):
        return make_plan(env, self.repo, NOW)

    def test_nightly_and_rehearsal(self):
        first = self.plan(MAIN)
        self.assertEqual((first["channel"], first["version"], first["previous"], first["skip"]),
                         ("nightly", "2026.1.1.1", "", "false"))
        with self.assertRaises(PlanError):
            self.plan({"GITHUB_REF": "refs/heads/other"})
        self.assertEqual(self.plan({"GITHUB_REF": "refs/heads/other", "DRY_RUN": "true"})["skip"], "false")
        self.git("tag", "nightly-2026.1.1.1")
        self.assertEqual(self.plan(MAIN)["skip"], "true")
        self.assertEqual(self.plan({**MAIN, "FORCE": "true"})["skip"], "false")
        self.assertEqual(self.plan({**MAIN, "DRY_RUN": "true"})["skip"], "false")
        self.git("commit", "-q", "--allow-empty", "-m", "two")
        moved = self.plan(MAIN)
        self.assertEqual((moved["version"], moved["previous"], moved["skip"]),
                         ("2026.1.1.2", "nightly-2026.1.1.1", "false"))

    def test_stable_tags_and_branch_protection(self):
        self.assertEqual(self.plan(TAG)["version"], "27.1")
        for tag in ("v27.2", "v27.1-alpha.1", "v0.1"):
            with self.subTest(tag=tag), self.assertRaises(PlanError):
                self.plan({"GITHUB_REF": "refs/tags/" + tag, "GITHUB_REF_NAME": tag})
        self.git("tag", "v26.9")
        self.git("tag", "v27.1")
        self.assertEqual(self.plan(TAG)["previous"], "v26.9")
        self.assertEqual(self.plan({**MAIN, "DRY_RUN": "true", "REHEARSE_TAG": "v27.1"})["channel"], "stable")
        with self.assertRaises(PlanError):
            self.plan({**MAIN, "REHEARSE_TAG": "v27.1"})
        self.git("switch", "-q", "-c", "elsewhere")
        self.git("commit", "-q", "--allow-empty", "-m", "three")
        with self.assertRaises(PlanError):
            self.plan(TAG)
        self.assertEqual(self.plan({**TAG, "DRY_RUN": "true"})["channel"], "stable")

    def test_previous_release_uses_numeric_order(self):
        self.git("tag", "v27.2")
        self.git("tag", "v27.10")
        self.git("tag", "v28.1")
        manifest = self.repo / "Cargo.toml"
        manifest.write_text(manifest.read_text(encoding="utf-8").replace("27.1.0", "27.11.0"), encoding="utf-8")
        self.git("add", "Cargo.toml")
        self.git("commit", "-qm", "next release")
        self.git("update-ref", "refs/remotes/origin/main", "HEAD")
        plan = self.plan({"GITHUB_REF": "refs/tags/v27.11", "GITHUB_REF_NAME": "v27.11"})
        self.assertEqual(plan["previous"], "v27.10")

    def test_release_candidate_tags_match_workspace_and_previous_rc(self):
        manifest = self.repo / "Cargo.toml"
        manifest.write_text(manifest.read_text(encoding="utf-8").replace("27.1.0", "28.1.0-rc.2"), encoding="utf-8")
        self.git("add", "Cargo.toml")
        self.git("commit", "-qm", "candidate version")
        self.git("update-ref", "refs/remotes/origin/main", "HEAD")
        self.git("tag", "v27.1")
        self.git("tag", "v28.1-rc.1")
        self.git("tag", "v28.1-rc.2")
        env = {"GITHUB_REF": "refs/tags/v28.1-rc.2", "GITHUB_REF_NAME": "v28.1-rc.2"}
        plan = self.plan(env)
        self.assertEqual((plan["channel"], plan["version"], plan["previous"]),
                         ("stable", "28.1-rc.2", "v28.1-rc.1"))
        with self.assertRaises(PlanError):
            self.plan({"GITHUB_REF": "refs/tags/v28.1-rc.0", "GITHUB_REF_NAME": "v28.1-rc.0"})

    def test_cli_writes_github_output(self):
        output = self.root / "output"
        env = dict(os.environ, **MAIN, PYTHONPATH=str(ROOT), GITHUB_OUTPUT=str(output))
        for key in ("FORCE", "DRY_RUN", "REHEARSE_TAG"):
            env.pop(key, None)
        result = capture([sys.executable, "-m", "eng.scripts.release.plan"], cwd=self.repo, env=env)
        self.assertEqual(result.returncode, 0, result.stderr)
        fields = dict(line.split("=", 1) for line in output.read_text(encoding="utf-8").splitlines())
        self.assertEqual(fields["sha"], self.git("rev-parse", "HEAD"))
        self.assertEqual(fields["channel"], "nightly")

    def test_categorized_notes_include_direct_commits_and_pr_links(self):
        self.git("tag", "v27.1")
        self.git("commit", "-q", "--allow-empty", "-m", "feat(audio): add monitoring (#42)")
        self.git("commit", "-q", "--allow-empty", "-m", "fix(plugins): restore state")
        self.git("commit", "-q", "--allow-empty", "-m", "perf(engine)!: change buffer contract")
        entries = notes.commits("HEAD", "v27.1", self.repo)
        self.assertEqual(len(entries), 3)
        rendered = notes.render(entries, "owner/haze")
        for heading in notes.HEADINGS:
            self.assertIn(f"### {heading}", rendered)
        self.assertIn("https://github.com/owner/haze/pull/42", rendered)
        self.assertIn(f"https://github.com/owner/haze/commit/{entries[0][0]}", rendered)
        self.assertIn("### Breaking changes\n\n- change buffer contract", rendered)
        self.assertEqual(manifest.notes(notes.manifest_notes(entries)),
                         ["change buffer contract", "restore state", "add monitoring"])
        self.assertEqual(len(notes.commits("HEAD", cwd=self.repo)), 1)

    def test_note_classification_handles_merge_and_breaking_footer(self):
        entry = ("a" * 40, "Merge pull request #7 from owner/branch",
                 "fix(vst3): restore state\n\nBREAKING CHANGE: old format removed")
        _, title, pr, categories = notes.describe(entry)
        self.assertEqual((title, pr), ("restore state", "7"))
        self.assertEqual(categories, {"Fixes", "Plugins", "Breaking changes"})
        with self.assertRaises(ValueError):
            notes.render([entry], "invalid repo")

    def test_names_and_manifests(self):
        notes = self.root / "notes.md"
        notes.write_text("## What's Changed\n* Mixer: a fix by @someone in https://github.com/o/r/pull/1\n"
                         "* Another\n\n## New Contributors\n* @someone made their first contribution\n", encoding="utf-8")
        for channel, version in (("stable", "27.1"), ("nightly", "2026.1.1.1")):
            with self.subTest(channel=channel):
                dist = self.root / channel
                dist.mkdir()
                files = {name for platform in built(channel, version).values()
                         for name in platform.values() if name} | {"LICENSE", "THIRD-PARTY-NOTICES.txt"}
                for name in files:
                    (dist / name).write_bytes(b"fixture")
                result = capture([sys.executable, "-m", "eng.scripts.release.names",
                                  "rename", str(dist), channel, version])
                self.assertEqual(result.returncode, 0, result.stderr)
                out = self.root / f"{channel}.json"
                tag = f"v{version}" if channel == "stable" else f"nightly-{version}"
                result = capture([sys.executable, "-m", "eng.scripts.release.manifest", "--channel", channel,
                                  "--version", version, "--commit", "abc", "--repo", "o/r", "--tag", tag,
                                  "--notes", str(notes), "--dist", str(dist), "--out", str(out)])
                self.assertEqual(result.returncode, 0, result.stderr)
                manifest = json.loads(out.read_text(encoding="utf-8"))
                self.assertEqual(set(manifest["assets"]), {"windows-x86_64", "linux-x86_64", "macos-aarch64"})
                self.assertEqual(manifest["notes"], ["Mixer: a fix", "Another"])
                self.assertEqual(manifest["page"], f"https://github.com/o/r/releases/tag/{tag}")
                for asset in manifest["assets"].values():
                    self.assertEqual(asset["sha256"], hashlib.sha256(b"fixture").hexdigest())
                    self.assertEqual(asset["size"], 7)
                if channel == "nightly":
                    self.assertTrue((dist / "Haze-Nightly-macOS-arm64.zip").exists())
                    self.assertTrue((dist / "Haze-Nightly-Plugins-Windows-x64.zip").exists())
        notes.write_text("The first build on this channel.", encoding="utf-8")
        out = self.root / "first.json"
        result = capture([sys.executable, "-m", "eng.scripts.release.manifest", "--channel", "stable",
                          "--version", "27.1", "--commit", "abc", "--repo", "o/r", "--tag", "v27.1",
                          "--notes", str(notes), "--dist", str(self.root / "stable"), "--out", str(out)])
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(json.loads(out.read_text(encoding="utf-8"))["notes"], [])


if __name__ == "__main__":
    unittest.main()

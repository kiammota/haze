# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import hashlib
import json
from pathlib import Path
import struct
import tempfile
import unittest
import wave
from unittest.mock import patch

from eng.scripts.assets import import_bwb, validate_bwb
from eng.scripts.package.linux_validate import kit_examples, make_project
from eng.scripts.package.native_validate import check_installed_kit


class BwbKitTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.addCleanup(self.temp.cleanup)
        samples = []
        for i, category in enumerate(validate_bwb.CATEGORIES, 1):
            directory = self.root / category
            directory.mkdir()
            name = f"Sound {i}"
            path = f"{category}/{name} [001].wav"
            file = self.root / path
            with wave.open(str(file), "wb") as audio:
                audio.setparams((1, 2, 44100, 0, "NONE", "not compressed"))
                audio.writeframes(struct.pack("<hhhh", i, -i, 2 * i, 0))
            samples.append({"id": f"{category.lower().replace(' ', '-')}-001", "name": name,
                            "original_name": f"Source {i}.wav", "category": category, "path": path,
                            "origin": "BWB", "license": validate_bwb.LICENSE,
                            "sha256": hashlib.sha256(file.read_bytes()).hexdigest(),
                            "duration": round(4 / 44100, 6), "sample_rate": 44100})
        self.manifest = {"version": 1, "samples": samples}
        self.write_manifest()

    def write_manifest(self):
        (self.root / "manifest.json").write_text(json.dumps(self.manifest), encoding="utf-8")

    def test_valid_kit_and_changed_hash(self):
        self.assertEqual(validate_bwb.validate(self.root), len(validate_bwb.CATEGORIES))
        self.manifest["samples"][0]["sha256"] = "0" * 64
        self.write_manifest()
        with self.assertRaisesRegex(ValueError, "Hash mismatch"):
            validate_bwb.validate(self.root)

    def test_unsafe_paths_and_duplicate_ids_are_rejected(self):
        first = self.manifest["samples"][0]
        original = first["path"]
        for path in ("../outside.wav", "Kicks/../outside.wav", r"Kicks\bad.wav"):
            first["path"] = path
            self.write_manifest()
            with self.subTest(path=path), self.assertRaisesRegex(ValueError, "Invalid path"):
                validate_bwb.validate(self.root)
        first["path"] = original
        self.manifest["samples"].append(first.copy())
        self.write_manifest()
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            validate_bwb.validate(self.root)

    def test_import_name_and_archive_path_safety(self):
        self.assertEqual(import_bwb.clean_name("BWB_Kick_Dark copy 03.wav", "Kicks"), "Kick dark")
        self.assertFalse(import_bwb.safe_member("../outside.wav"))
        self.assertFalse(import_bwb.safe_member(r"C:\\outside.wav"))
        self.assertTrue(import_bwb.safe_member("Kicks/Kick dark [001].wav"))

    def test_package_examples_and_paths_with_brackets(self):
        for item in self.manifest["samples"]:
            with wave.open(str(self.root / item["path"]), "wb") as audio:
                audio.setparams((1, 2, 44100, 0, "NONE", "not compressed"))
                audio.writeframes(struct.pack("<h", 12000) * 4410)
            item["duration"] = 0.1
        self.write_manifest()
        examples = kit_examples(self.root)
        self.assertEqual(set(examples), set(validate_bwb.CATEGORIES))
        project = make_project(self.root / "project", examples["Kicks"])
        self.assertIn((str(examples["Kicks"].resolve()) + "\0").encode("utf-16le"), project.read_bytes())

    def test_installed_kit_is_checked_against_the_source(self):
        source = self.root / "assets/haze-kits/essentials"
        source.mkdir(parents=True)
        (source / "manifest.json").write_text("{}", encoding="utf-8")
        installed = self.root / "installed"
        target = installed / "haze-kits/essentials"
        target.mkdir(parents=True)
        (target / "manifest.json").write_text("{}", encoding="utf-8")
        with patch("eng.scripts.package.native_validate.ROOT", self.root):
            check_installed_kit(installed)
            (target / "manifest.json").write_text("changed", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "changed packaged resource"):
                check_installed_kit(installed)


if __name__ == "__main__":
    unittest.main()

# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import json
from pathlib import Path
import tempfile
import unittest
import wave

from eng.scripts.package.linux_validate import audible_kit_sample, kit_category_groups, kit_examples


class KitExamplesTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)

    def write_sample(self, path, *, audible=True, width=2):
        file = self.root / path
        file.parent.mkdir(parents=True, exist_ok=True)
        scale = 1 << (8 * width - 1)
        silent = bytes([128]) if width == 1 else bytes(width)
        value = (255 if width == 1 else scale // 2).to_bytes(width, "little", signed=width != 1)
        with wave.open(str(file), "wb") as audio:
            audio.setparams((1, width, 44100, 0, "NONE", "not compressed"))
            audio.writeframes(silent * 100 + (value if audible else silent) * 100)
        return file

    def manifest(self, samples):
        (self.root / "manifest.json").write_text(json.dumps({"version": 2, "samples": samples}))

    def test_virtual_and_physical_categories_include_vocals_and_loops(self):
        for physical_layout in (False, True):
            with self.subTest(physical_layout=physical_layout):
                samples = []
                for category in ("Kicks", "Vocals", "Loops"):
                    stored = category if physical_layout else "Percussion"
                    path = f"{stored}/{category} [001].wav"
                    self.write_sample(path)
                    samples.append({"category": stored, "browse_category": category, "path": path})
                self.manifest(samples)
                groups = kit_category_groups(self.root)
                self.assertEqual({name for name, paths in groups.items() if paths}, {"Kicks", "Vocals", "Loops"})
                self.assertEqual(groups["Textures"], [])
                self.assertEqual(set(kit_examples(self.root)), {"Kicks", "Vocals", "Loops"})

    def test_legacy_categories_fall_back_and_silent_categories_fail(self):
        silent = "Kicks/Silent [001].wav"
        loud = "Kicks/Loud [002].wav"
        self.write_sample(silent, audible=False)
        self.write_sample(loud)
        self.manifest([{"category": "Kicks", "path": silent}, {"category": "Kicks", "path": loud}])
        self.assertEqual(kit_examples(self.root)["Kicks"], self.root / loud)
        self.manifest([{"category": "Kicks", "path": silent}])
        with self.assertRaisesRegex(ValueError, "No audible kit example.*Kicks"):
            kit_examples(self.root)

    def test_empty_or_unknown_categories_do_not_pass_vacuously(self):
        self.manifest([])
        with self.assertRaisesRegex(ValueError, "no samples"):
            kit_examples(self.root)
        self.manifest([{"category": "Unknown", "path": "Unknown/Test [001].wav"}])
        with self.assertRaisesRegex(ValueError, "Unknown kit category"):
            kit_examples(self.root)

    def test_renamed_on_disk_kit_samples_are_discovered(self):
        sample = self.write_sample("Kicks/Kick 001.wav")
        self.manifest([{"category": "Kicks", "browse_category": "Kicks", "path": "Kicks/Legacy [001].wav"}])
        groups = kit_category_groups(self.root)
        self.assertEqual(groups["Kicks"], [sample])
        self.assertEqual(kit_examples(self.root)["Kicks"], sample)

    def test_pcm_widths_and_late_transients(self):
        for width in (1, 2, 3, 4):
            with self.subTest(width=width):
                self.assertTrue(audible_kit_sample(self.write_sample(f"Sound/{width}.wav", width=width)))
                self.assertFalse(audible_kit_sample(
                    self.write_sample(f"Sound/{width}-silent.wav", width=width, audible=False)
                ))


if __name__ == "__main__":
    unittest.main()

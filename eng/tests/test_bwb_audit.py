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

from eng.scripts.assets import audit_bwb, bwb_audio, bwb_catalog, validate_bwb


class BwbAuditTests(unittest.TestCase):
    def test_explicit_descriptions_override_misleading_bass_folders(self):
        cases = {
            "BWB 5 MB Bass Drum (1).wav": "Kicks",
            "BWB 5 MB Bass Drum (2).wav": "Kicks",
            "BWB 5 Sounds  Eletric Bass Slide.wav": "Bass",
            "BWB FX FALL (7) (BASS DROP).wav": "FX",
            "BWB FX FALL (12) (HAUNTED BASS).WAV": "FX",
            "BWB FX RISE (24) (BASS QUAKE).wav": "FX",
            "BWB KIT 3 Bass (5).wav": "Bass",
        }
        for name, expected in cases.items():
            with self.subTest(name=name):
                category, rule = bwb_catalog.category_for(name, "BWB/Bass/" + name, "Bass")
                self.assertEqual((category, rule), (expected, "name:" + expected))
        self.assertEqual(bwb_catalog.describe_name("5 sounds eletric bass slide"), "5 electric bass slide")
        self.assertEqual(bwb_catalog.describe_name("Big wjite snare"), "Big white snare")

    def test_loop_evidence_does_not_invent_tempo_or_certainty(self):
        signal = {"regular_attacks": True, "attack_windows": 4, "duration": 2.0}
        self.assertEqual(bwb_catalog.kind_for("Hi-hat loop.wav", "Kit/Hi-hat loop.wav", "Hi-hats", signal),
                         ("loop", "name:loop"))
        self.assertEqual(bwb_catalog.kind_for("Hit.wav", "Kit/Hit.wav", "FX", signal),
                         ("uncertain", "signal:repeated-attacks"))
        signal["regular_attacks"] = False
        self.assertEqual(bwb_catalog.kind_for("Kick.wav", "Kit/Kick.wav", "Kicks", signal),
                         ("one-shot", "category:isolated-sound"))

    def test_measurement_and_migration_preserve_audio_identity(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / "Bass").mkdir()
            (root / "FX").mkdir()
            samples = []
            for number, original, name in (
                (1, "BWB 5 Sounds  Eletric Bass Slide.wav", "5 sounds eletric bass slide"),
                (2, "BWB FX FALL (7) (BASS DROP).wav", "Fx fall bass drop"),
            ):
                relative = f"Bass/{name} [{number:03}].wav"
                path = root / relative
                with wave.open(str(path), "wb") as audio:
                    audio.setparams((1, 2, 44100, 0, "NONE", "not compressed"))
                    audio.writeframes(struct.pack("<hhhh", number * 5000, -9000, 3000, 0) * 100)
                data = path.read_bytes()
                measured = bwb_audio.measure(path)
                self.assertEqual(measured["sha256"], hashlib.sha256(data).hexdigest())
                samples.append({
                    "id": f"bass-{number:03}", "name": name, "original_name": original,
                    "original_path": "BWB/" + original, "category": "Bass", "path": relative,
                    "origin": "BWB", "license": validate_bwb.LICENSE, "sha256": measured["sha256"],
                    "duration": measured["duration"], "sample_rate": measured["sample_rate"],
                })
            (root / "manifest.json").write_text(json.dumps({"version": 1, "samples": samples}), encoding="utf-8")
            manifest, report, moves = audit_bwb.plan(root)
            audit_bwb.apply(root, manifest, report, moves)
            migrated = json.loads((root / "manifest.json").read_text(encoding="utf-8"))["samples"]
            self.assertEqual(migrated[1]["id"], "bass-002")
            self.assertEqual(migrated[1]["category"], "FX")
            self.assertEqual(migrated[1]["aliases"], [samples[1]["path"]])
            for item, old in zip(migrated, samples):
                self.assertEqual(hashlib.sha256((root / item["path"]).read_bytes()).hexdigest(), old["sha256"])
            again, next_report, next_moves = audit_bwb.plan(root)
            self.assertEqual(next_moves, [])
            self.assertEqual(manifest, again)
            self.assertEqual(report, next_report)


if __name__ == "__main__":
    unittest.main()

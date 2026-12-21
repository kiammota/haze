# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import unittest

from eng.scripts.assets import bwb_catalog, bwb_review


def sample(name, source, category="Percussion", rule="previous:review", kind="one-shot"):
    return {"id": "percussion-001", "name": name, "original_name": name + ".wav",
            "original_path": source + "/" + name + ".wav", "category": category, "kind": kind,
            "path": "Percussion/Original [001].wav", "classification": {"category_rule": rule}}


class BwbReviewTests(unittest.TestCase):
    def test_vocals_loops_and_producer_tags_use_separate_browse_categories(self):
        cases = [
            (sample("Vox hey", "BWB/VOX'S"), ("Vocals", "name:vocal", False)),
            (sample("Hey", "BWB/CHANTS"), ("Vocals", "source:vocal", False)),
            (sample("Loop beat", "BWB/Loops", kind="loop"), ("Loops", "name:loop", False)),
            (sample("Tag presentation", "BWB/TAGS"), ("FX", "source:producer-tag", False)),
        ]
        for item, expected in cases:
            with self.subTest(item=item["name"]):
                self.assertEqual(bwb_review.browse_category(item), expected)

    def test_specific_instrument_and_drum_evidence_override_legacy_fallback(self):
        self.assertEqual(bwb_review.browse_category(sample("Brass stabs", "BWB/ORCRESTRAL COLLECTION", "Synths")),
                         ("Instruments", "source:orchestral+name:acoustic", False))
        self.assertEqual(bwb_review.browse_category(sample("Clp003", "BWB/Unknown")),
                         ("Claps", "name:drum-abbreviation", False))
        self.assertEqual(bwb_review.browse_category(sample("5 MB Quad", "BWB/Marching Band Drum's")),
                         ("Percussion", "source:marching-band+name:instrument", False))
        self.assertEqual(bwb_review.browse_category(sample("Unidentified", "BWB/Unknown", "FX")),
                         ("FX", "previous:review", True))

    def test_explicit_effect_stays_fx_and_display_edits_preserve_identity(self):
        item = sample("FX fall bass drop", "BWB/Bass", "FX", "name:FX")
        self.assertEqual(bwb_review.browse_category(item), ("FX", "name:FX", False))
        item = sample("5 bouns chant", "BWB/CHANTS")
        original = {key: item[key] for key in ("id", "path", "name", "original_name")}
        bwb_review.annotate(item)
        self.assertEqual({key: item[key] for key in original}, original)
        bwb_review.assign_display_names([item])
        self.assertEqual(item["display_name"], "5 Bounce Chant 01")
        self.assertEqual(item["browse_category"], "Vocals")
        self.assertFalse(item["classification"]["browse_needs_review"])

    def test_display_names_number_variations_within_titles(self):
        first = sample("5 electric bass slide", "BWB/Bass", "Bass", "name:Bass")
        first["original_name"] = "BWB 5 Sounds Eletric Bass Slide.wav"
        second = dict(first, id="bass-002")
        first["id"] = "bass-001"
        drop = sample("FX fall bass drop", "BWB/FX", "FX", "name:FX")
        drop["id"] = "fx-001"
        for item in (first, second, drop):
            bwb_review.annotate(item)
        bwb_review.assign_display_names([second, drop, first])
        self.assertEqual(first["display_name"], "Electric Bass Slide 01")
        self.assertEqual(second["display_name"], "Electric Bass Slide 02")
        self.assertEqual(drop["display_name"], "Bass Drop FX 01")

    def test_decaying_single_event_is_not_confused_with_a_repeated_loop(self):
        signal = {"duration": 3.0, "attack_windows": 1, "regular_attacks": False, "tail_peak_ratio": 0.05}
        self.assertEqual(bwb_catalog.kind_for("Long sound.wav", "BWB/Unknown", "Textures", signal),
                         ("one-shot", "signal:decaying-single-event"))
        signal["attack_windows"] = 4
        signal["regular_attacks"] = True
        self.assertEqual(bwb_catalog.kind_for("Long sound.wav", "BWB/Unknown", "Textures", signal),
                         ("uncertain", "signal:repeated-attacks"))
        self.assertEqual(bwb_catalog.kind_for("Sound loop.wav", "BWB/Unknown", "Textures", signal),
                         ("loop", "name:loop"))


if __name__ == "__main__":
    unittest.main()

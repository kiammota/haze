# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.
"""Conservative BWB naming and classification rules.

Explicit file descriptions take precedence over source folders. A fallback to
the original category remains visible in the audit for manual review.
"""

from pathlib import PurePosixPath
import re
import unicodedata

CATEGORIES = ("Kicks", "Snares", "Claps", "Hi-hats", "Percussion", "808s", "Bass",
              "Keys", "Synths", "Instruments", "FX", "Textures")
SPELLINGS = {
    "wjite": "white", "wite": "white", "whte": "white", "eletric": "electric",
    "percusion": "percussion", "percusssion": "percussion", "cymbol": "cymbal",
    "cymbols": "cymbals", "brazz": "brass", "stringz": "strings", "snaar": "snare",
    "famious": "famous", "magnificant": "magnificent", "hihat": "hi-hat",
    "cordz": "chords",
}
RULES = (
    ("FX", r"\b(?:fx|sfx|effects?|risers?|rises?|falls?|sweeps?|downlifters?|uplifters?|whoosh(?:es)?|transitions?)\b"),
    ("Kicks", r"\b(?:bass drums?|kick(?:s|z)?|kik(?:s|z)?|bd)\b"),
    ("Snares", r"\b(?:snare(?:s|z)?|snr)\b"),
    ("Claps", r"\b(?:clap(?:s|z)?|clpz|snap(?:s|z)?)\b"),
    ("Hi-hats", r"\b(?:hi[ -]?hats?|hats?|hihat|hh|cymbals?|crash(?:es)?|rides?)\b"),
    ("808s", r"\b808s?\b"),
    ("Bass", r"\b(?:bass(?:es)?|subbass|bassline)\b"),
    ("Keys", r"\b(?:pianos?|keys?|rhodes|organs?|wurlitzer|clavs?|celesta|harpsichord)\b"),
    ("Synths", r"\b(?:synths?|synthesizers?|synthesisers?|leads?|arps?|pads?)\b"),
    ("Instruments", r"\b(?:brass|strings?|orchestral|orch|orc|guitars?|flutes?|horns?|violins?|choirs?)\b"),
    ("Textures", r"\b(?:textures?|ambient|ambience|atmosphere|drones?|foley|vinyl)\b"),
    ("Percussion", r"\b(?:percussion|percs?|toms?|rims?|shakers?|tambourines?|congas?|bongos?|cowbells?|bells?)\b"),
)
RULES = tuple((category, re.compile(pattern, re.I)) for category, pattern in RULES)


def normalized(text):
    text = unicodedata.normalize("NFKC", text).casefold()
    return re.sub(r"\b[a-z]+\b", lambda m: SPELLINGS.get(m[0], m[0]), text.replace("_", " "))


def describe_name(name):
    """Correct known spelling errors while preserving descriptive content."""
    text = unicodedata.normalize("NFKC", name).replace("_", " ")
    text = re.sub(r"\s+", " ", text).strip()
    text = re.sub(r"\b[A-Za-z]+\b", lambda m: SPELLINGS.get(m[0].lower(), m[0]), text)
    text = re.sub(r"\b(?:fx|sfx)\b", lambda m: m[0].upper(), text, flags=re.I)
    text = re.sub(r"\b808\s+s\b", "808", text, flags=re.I)
    text = re.sub(r"\b5 mb bass drum\b", "5 marching band bass drum", text, flags=re.I)
    text = re.sub(r"\b5 sounds electric bass slide\b", "5 electric bass slide", text, flags=re.I)
    text = re.sub(r"\bhi-hat\b", "hi-hat", text, flags=re.I)
    return text[:1].upper() + text[1:]


def category_for(original_name, original_path, previous):
    stem = PurePosixPath(original_name.replace("\\", "/")).stem
    source = PurePosixPath(original_path.replace("\\", "/")).parent.parts
    for location, text in [("name", stem), *(("source", part) for part in reversed(source))]:
        text = normalized(text)
        for category, pattern in RULES:
            if pattern.search(text):
                if (category == "Instruments" and previous in ("Synths", "FX", "Percussion")
                        and re.search(r"\b(?:stabs?|hits?|bell)\b", text)):
                    return previous, "previous:ambiguous-timbre"
                return category, f"{location}:{category}"
    return previous, "previous:review"


def kind_for(original_name, original_path, category, signal):
    text = normalized(original_name)
    if re.search(r"\b(?:loops?|looped)\b", text):
        return "loop", "name:loop"
    if re.search(r"\b(?:loops?|looped)\b", normalized(str(PurePosixPath(original_path).parent))):
        return "uncertain", "source:loop"
    # Repeated attacks do not establish a musical loop by themselves.
    if signal["regular_attacks"] and signal["attack_windows"] >= 3:
        return "uncertain", "signal:repeated-attacks"
    # A single attack followed by a quiet tail is evidence of a triggered
    # event even when its decay lasts several seconds. Repeated syllables or
    # notes remain uncertain unless the source explicitly calls it a loop.
    if (signal["attack_windows"] == 1 and signal["duration"] >= 2
            and signal.get("tail_peak_ratio", 1.0) <= 0.1):
        return "one-shot", "signal:decaying-single-event"
    if category in ("Kicks", "Snares", "Claps", "Hi-hats", "Percussion", "808s", "FX", "Bass"):
        return "one-shot", "category:isolated-sound"
    if signal["attack_windows"] <= 2 and signal["duration"] < 2:
        return "one-shot", "signal:short-isolated"
    return "uncertain", "signal:review"

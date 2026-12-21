# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Browse categories for the BWB catalog without changing stored sample paths.

The original folder and name are evidence of intended use. Signal measurements
are screening evidence only, and cannot identify an instrument or prove a loop.
Uncertain cases keep their previous category and are listed for review.
"""

from collections import defaultdict
import re

from .bwb_catalog import CATEGORIES, normalized

BROWSE_CATEGORIES = (*CATEGORIES, "Vocals", "Loops")

_VOCAL = re.compile(r"\b(?:vox|vocals?|chants?|voices?|speech|choirs?|chior|acapellas?|a cappellas?)\b")
_ORCHESTRAL = re.compile(r"\b(?:orchestral|orcrestral)\b")
_ACOUSTIC = re.compile(r"\b(?:brass|strings?|pizzi|pizzicato|violins?|woodwinds?|horns?|flutes?)\b")
_TAGS = re.compile(r"\b(?:producer tags?|tags?)\b")
_MARCHING = re.compile(r"\bmarching band drums?\b")
_DRUM_ABBREVIATION = (
    ("Claps", re.compile(r"\b(?:clp|clpz)\d*\b")),
    ("Hi-hats", re.compile(r"\b(?:openhh|closedhh|hh|ohh|chh)\d*\b")),
    ("Kicks", re.compile(r"\b(?:kick|kik|bd)\d+\b")),
    ("Percussion", re.compile(r"\b(?:triangle|timp|timpani|tamb|shaker)\d*\b")),
)


def browse_category(sample):
    """Return the display category, evidence and whether human review is needed."""
    name = normalized(sample["original_name"])
    source = normalized(sample["original_path"].replace("\\", "/"))
    previous = sample["category"]
    rule = sample["classification"]["category_rule"]
    if sample["kind"] == "loop":
        return "Loops", "name:loop", False
    # An explicit FX description takes precedence over a vocal source.
    if rule == "name:FX":
        return "FX", rule, False
    if _VOCAL.search(name):
        return "Vocals", "name:vocal", False
    if _VOCAL.search(source) and rule.startswith("previous:"):
        return "Vocals", "source:vocal", False
    for category, pattern in _DRUM_ABBREVIATION:
        if pattern.search(name):
            return category, "name:drum-abbreviation", False
    if _MARCHING.search(source) and re.search(r"\bmb (?:click|quad|whistle)\b", name):
        category = "Instruments" if "whistle" in name else "Percussion"
        return category, "source:marching-band+name:instrument", False
    if _ORCHESTRAL.search(source) and _ACOUSTIC.search(name):
        return "Instruments", "source:orchestral+name:acoustic", False
    if _TAGS.search(source) and rule.startswith("previous:"):
        # Producer tags may contain speech or music, so keep them in FX.
        return "FX", "source:producer-tag", False
    if re.search(r"\brhodes?\b", name):
        return "Keys", "name:rhodes", False
    if rule.startswith("previous:") and re.search(r"\bpluck\b", name):
        # A pluck can be acoustic or synthesized. Keep it visible in Synths
        # while explicitly requesting a timbre review.
        return "Synths", "name:pluck", True
    if rule.startswith("previous:"):
        return previous, rule, True
    return previous, rule, False


def display_name(name):
    """Correct unambiguous spelling errors without changing a file or its ID."""
    replacements = {
        "eletric": "electric", "bouns": "bounce", "stero": "stereo",
        "chior": "choir", "orcrestral": "orchestral", "hitz": "hits",
        "cymbol": "cymbal", "cymbols": "cymbals",
    }
    def replace(match):
        word = match[0]
        replacement = replacements.get(word.lower(), word)
        return replacement.capitalize() if word[:1].isupper() and replacement != word else replacement

    name = re.sub(r"\b[A-Za-z]+\b", replace, name)
    name = re.sub(r"\bHits s\b", "Hits", name, flags=re.I)
    return re.sub(r"\bclp(\d+)\b", r"clap \1", name, flags=re.I)


def display_title(sample):
    """Format a musical label while keeping source information in the manifest."""
    name = display_name(sample["name"])
    source = sample["original_name"]
    # BWB's leading single-digit pack number is retained in original_name.
    pack = re.match(r"^BWB\s+([1-9])\s+", source, flags=re.I)
    if pack:
        name = re.sub(rf"^{pack[1]}\s+", "", name, count=1)
    transition = re.fullmatch(r"fx (fall|rise) (.+)", name, flags=re.I)
    if transition:
        direction, subject = transition.groups()
        if direction.lower() == "fall" and re.search(r"\bdrop\b", subject, flags=re.I):
            name = f"{subject} FX"
        else:
            name = f"{subject} {direction} FX"
    acronyms = {"fx": "FX", "sfx": "SFX", "rnb": "R&B", "mb": "MB", "808": "808"}
    return re.sub(r"\b\w+\b", lambda word: acronyms.get(word[0].lower(), word[0].capitalize()), name)


def assign_display_names(samples):
    """Number variations within each category and title, not across the catalog."""
    groups = defaultdict(list)
    for sample in samples:
        title = display_title(sample)
        groups[(sample["browse_category"], title.casefold())].append((sample, title))
    for group in groups.values():
        for number, (sample, title) in enumerate(sorted(group, key=lambda pair: pair[0]["id"]), start=1):
            sample["display_name"] = f"{title} {number:02}"


def annotate(sample):
    """Add optional, backwards-compatible browsing metadata to a manifest row."""
    category, rule, needs_review = browse_category(sample)
    sample["browse_category"] = category
    sample["classification"]["browse_rule"] = rule
    sample["classification"]["browse_needs_review"] = needs_review
    return category, needs_review

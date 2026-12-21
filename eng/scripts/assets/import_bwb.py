#!/usr/bin/env python3
# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.
"""Copy BWB audio into a deterministic, indexed Haze kit. Originals are read only."""
import argparse
import array
import collections
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import subprocess
import tempfile
import unicodedata
import wave

CATEGORIES = ("Kicks", "Snares", "Claps", "Hi-hats", "Percussion", "808s", "Bass", "Keys", "Synths", "Instruments", "FX", "Textures")
SINGULAR = dict(zip(CATEGORIES, ("Kick", "Snare", "Clap", "Hi-hat", "Percussion", "808", "Bass", "Keys", "Synth", "Instrument", "Fx", "Texture")))
EXTENSIONS = {".wav", ".mp3", ".flac", ".aif", ".aiff", ".ogg", ".m4a"}
ARCHIVES = {".zip", ".rar", ".7z"}
LICENSE = "unspecified (user-declared redistributable)"
RULES = (
    ("808s", r"\b808(?:s)?\b"),
    ("Kicks", r"\b(?:kicks?|kiks?|kikz|kickz|bd)\b"),
    ("Snares", r"\b(?:snares?|snarez|snr|snaar)\b"),
    ("Claps", r"\b(?:claps?|clpz|clp|snap(?:s|z)?)\b"),
    ("Hi-hats", r"\b(?:hi[ -]?hats?|hats?|hihat|hatsz|hh|cymbals?|cymbals?z|cy[mb]+ols?|cymbols?|crash(?:es)?|rides?|shakers?)\b"),
    ("Bass", r"\b(?:bass(?:es)?|subs?|subbass|bassline)\b"),
    ("Keys", r"\b(?:pianos?|keys?|rhodes|organs?|wurlitzer|clavs?|celesta|harpsichord)\b"),
    ("Synths", r"\b(?:synths?|synthesizer|synthesiser|leads?|arps?|pads?|stabs?)\b"),
    ("Textures", r"\b(?:textures?|ambien(?:t|ce|cez)|atmos(?:phere|pheric)?|drones?|foley|noise|vinyl)\b"),
    ("FX", r"\b(?:fx|sfx|effects?|risers?|rises?|sweeps?|impacts?|transitions?|downlifters?|uplifters?|whoosh(?:es)?|hits?|sounds?)\b"),
    ("Percussion", r"\b(?:perc(?:ussion|usions|us?ion|s)?|pers|toms?|rims?|shakers?|tamb(?:ourine|s)?|congas?|bongos?|cowbells?|blocks?|bells?|chants?|vox|vocal(?:s)?|konga|drums?)\b"),
    ("Instruments", r"\b(?:strings?|brass|brazz|guitars?|flutes?|orchestr(?:a|al|alzz)|orcrestral|horns?|violins?|pizz|choirs?)\b"),
)
COMPILED = [(c, re.compile(p, re.I)) for c, p in RULES]

def digest(path):
    h = hashlib.sha256()
    with path.open("rb") as f:
        for part in iter(lambda: f.read(1024 * 1024), b""):
            h.update(part)
    return h.hexdigest()

def safe_member(name):
    name = name.replace("\\", "/")
    p = PurePosixPath(name)
    return bool(name and not p.is_absolute() and not any(x in ("..", "") or ":" in x for x in p.parts))

def run(args, timeout=300):
    return subprocess.run(args, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                          timeout=timeout, check=True)

def extract(archive, destination):
    listing = run(["7z", "l", "-slt", "--", str(archive)]).stdout.decode("utf-8", "strict")
    if "\n----------\n" not in listing:
        raise ValueError(f"cannot inspect archive {archive}")
    entries = listing.split("\n----------\n", 1)[1].strip().split("\n\n")
    for entry in entries:
        fields = dict(line.split(" = ", 1) for line in entry.splitlines() if " = " in line)
        if not safe_member(fields.get("Path", "")) or any("Link" in k for k in fields):
            raise ValueError(f"unsafe archive member in {archive}: {fields.get('Path')}")
        attributes = fields.get("Attributes", "")
        if re.search(r"(?:^| )l[rwx-]{9}", attributes):
            raise ValueError(f"archive contains a symlink: {archive}")
    destination.mkdir()
    run(["7z", "x", "-y", "-bd", "-o" + str(destination), "--", str(archive)], timeout=900)
    for p in destination.rglob("*"):
        if p.is_symlink() or not p.resolve().is_relative_to(destination.resolve()):
            raise ValueError(f"unsafe extracted member {p}")

def candidates(source, work):
    found = []
    serial = 0
    def visit(directory, prefix="", depth=0):
        nonlocal serial
        for p in sorted(directory.rglob("*"), key=lambda q: (q.as_posix().casefold(), q.as_posix())):
            if not p.is_file() or p.is_symlink() or "__MACOSX" in p.parts or p.name.startswith("._"):
                continue
            rel = prefix + p.relative_to(directory).as_posix()
            ext = p.suffix.lower()
            if ext in EXTENSIONS:
                found.append((rel, p))
            elif ext in ARCHIVES:
                if depth >= 3:
                    raise ValueError(f"nested archive exceeds limit: {rel}")
                serial += 1
                dest = work / f"archive-{serial:03}"
                extract(p, dest)
                visit(dest, rel + "!/", depth + 1)
    visit(source)
    return sorted(found, key=lambda x: (x[0].casefold(), x[0]))

def inspect_wav(path):
    with wave.open(str(path), "rb") as w:
        channels, width, rate, frames = w.getnchannels(), w.getsampwidth(), w.getframerate(), w.getnframes()
        if channels < 1 or channels > 32 or width not in (1, 2, 3, 4) or rate < 8000 or frames <= 0:
            raise ValueError("invalid PCM format")
        size, audible, sample = 0, False, b""
        while data := w.readframes(65536):
            size += len(data)
            if len(sample) < 16384:
                sample += data[:16384 - len(sample)]
            audible |= (any(b != 128 for b in data) if width == 1 else any(data))
        if size != frames * channels * width:
            raise ValueError("truncated PCM")
        if not audible:
            return None
        # A rough zero-crossing rate is used only to classify unnamed short sounds.
        values = []
        for i in range(0, len(sample) - width * channels + 1, width * channels):
            b = sample[i:i + width]
            values.append((b[0] - 128) if width == 1 else int.from_bytes(b, "little", signed=True))
        crossings = sum((a < 0) != (b < 0) for a, b in zip(values, values[1:]))
        frequency = crossings * rate / max(2, len(values)) / 2
        return rate, frames / rate, frequency

def convert(source, target):
    # Some BWB .wav files contain an Ogg/Vorbis stream inside a RIFF data
    # chunk. FFmpeg cannot decode this legacy WAVE tag directly.
    with source.open("rb") as f:
        header = f.read(1024 * 1024)
    at = header.find(b"OggS") if header[:4] == b"RIFF" else -1
    if at >= 0:
        ogg = target.with_suffix(".ogg")
        with source.open("rb") as src, ogg.open("wb") as out:
            src.seek(at)
            shutil.copyfileobj(src, out)
        source = ogg
    run(["ffmpeg", "-nostdin", "-v", "error", "-y", "-i", str(source), "-map", "0:a:0",
         "-map_metadata", "-1", "-c:a", "pcm_s24le", str(target)], timeout=300)

def words(s):
    return re.sub(r"[^\w]+|_+", " ", unicodedata.normalize("NFKC", s)).strip()

def classify(rel, duration, frequency):
    # Prefer the file name, then the nearest descriptive folder.
    parts = rel.replace("!/", "/").split("/")
    for text in [Path(parts[-1]).stem, *reversed(parts[:-1])]:
        text = words(text)
        for category, pattern in COMPILED:
            if pattern.search(text):
                return category
    if duration < 0.65:
        return "Kicks" if frequency < 150 else "Hi-hats" if frequency > 3000 else "Percussion"
    return "Textures" if duration >= 3 else "Instruments"

def clean_name(original, category):
    s = unicodedata.normalize("NFKC", Path(original).stem)
    s = re.sub(r"(?i)\.(?:wav|mp3|aif|flac)$", "", s)
    s = re.sub(r"(?i)\b(?:copy|copied)\b", "", s)
    s = re.sub(r"\(\s*\d+\s*\)", " ", s)
    s = re.sub(r"(?i)^(?:big\s*white\s*beatz|bigwhite(?:beatz)?|bwb)\s*", "", s)
    s = re.sub(r"[_\-]+", " ", s)
    s = re.sub(r"[^\w\s#]+", " ", s, flags=re.UNICODE)
    s = re.sub(r"\s+\d+$", "", s.strip())
    s = " ".join(s.split()).strip(" #")
    if not s:
        return SINGULAR[category]
    # Retain useful musical key and tempo spelling.
    keys = re.findall(r"\b[A-G](?:#|b)?(?:m|maj|min)\b", s)
    s = s.lower()
    for key in keys:
        s = re.sub(r"\b" + re.escape(key.lower()) + r"\b", key, s)
    s = s[:1].upper() + s[1:]
    return s[:110].rstrip()

def build(source, output):
    if output.exists() and any(output.iterdir()):
        raise ValueError(f"output is not empty: {output}")
    output.mkdir(parents=True, exist_ok=True)
    records, seen, skipped = [], set(), collections.Counter()
    with tempfile.TemporaryDirectory(prefix="haze-bwb-") as temporary:
        work = Path(temporary)
        files = candidates(source, work)
        for rel, path in files:
            source_hash = digest(path)
            if source_hash in seen:
                skipped["duplicate"] += 1
                continue
            seen.add(source_hash)
            audio = path
            try:
                if path.suffix.lower() != ".wav":
                    raise wave.Error("convert")
                info = inspect_wav(audio)
            except (wave.Error, EOFError, ValueError):
                audio = work / "converted.wav"
                try:
                    convert(path, audio)
                    info = inspect_wav(audio)
                except (subprocess.SubprocessError, wave.Error, EOFError, ValueError) as e:
                    skipped["corrupt"] += 1
                    print(f"Corrupt: {rel}: {e}", flush=True)
                    continue
            if info is None:
                skipped["silent"] += 1
                continue
            rate, duration, frequency = info
            category = classify(rel, duration, frequency)
            # Keep converted data before the temporary directory is removed.
            staged = work / f"sample-{len(records):05}.wav"
            shutil.copyfile(audio, staged)
            records.append((category, rel, staged, rate, duration))
        manifest = []
        for category in CATEGORIES:
            group = sorted((r for r in records if r[0] == category), key=lambda r: (words(Path(r[1].replace("!/", "/")).stem).casefold(), r[1].casefold(), r[1]))
            if len(group) > 999:
                raise ValueError(f"{category} exceeds 999 samples")
            folder = output / category
            folder.mkdir()
            for n, (_, rel, staged, rate, duration) in enumerate(group, 1):
                name = clean_name(Path(rel.replace("!/", "/")).name, category)
                filename = f"{name} [{n:03}].wav"
                dest = folder / filename
                shutil.copyfile(staged, dest)
                if dest.stat().st_size > 50 * 1024 * 1024:
                    raise ValueError(f"sample exceeds Git size budget: {rel}")
                manifest.append({"id": f"{category.lower().replace(' ', '-')}-{n:03}", "name": name,
                    "original_name": Path(rel.replace("!/", "/")).name, "original_path": rel,
                    "category": category, "path": f"{category}/{filename}", "origin": "BWB", "license": LICENSE,
                    "sha256": digest(dest), "duration": round(duration, 6), "sample_rate": rate})
        (output / "manifest.json").write_text(json.dumps({"version": 1, "samples": manifest}, ensure_ascii=False,
                                                        indent=2) + "\n", encoding="utf-8")
    print(json.dumps({"samples": len(manifest), "categories": dict(collections.Counter(x["category"] for x in manifest)),
                      "skipped": dict(skipped)}, indent=2))

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    build(args.source.resolve(strict=True), args.output.resolve())

if __name__ == "__main__":
    main()

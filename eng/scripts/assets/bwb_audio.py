# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.
"""Bounded, deterministic measurements of bundled PCM WAV files.

The envelope is sampled at approximately 2 kHz using the high byte of each
channel. It is a screening aid for repeated attacks, not a tempo detector or a
substitute for listening. The SHA-256 covers the entire original file.
"""

from array import array
import hashlib
import math
import wave


def measure(path):
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    with wave.open(str(path), "rb") as source:
        channels = source.getnchannels()
        width = source.getsampwidth()
        rate = source.getframerate()
        frames = source.getnframes()
        if not 1 <= channels <= 32 or width not in (1, 2, 3, 4) or rate < 8000 or frames < 1:
            raise ValueError(f"Invalid PCM format: {path}")
        stride = max(1, round(rate / 2000))
        sampled_rate = rate / stride
        window = max(1, round(sampled_rate * 0.02))
        envelope = []
        peak = square_sum = count = size = 0
        window_peak = window_count = 0
        for block in iter(lambda: source.readframes(stride * 2048), b""):
            size += len(block)
            # The most significant byte works for 8-bit unsigned and wider
            # signed little-endian PCM. Include every channel in the envelope.
            lanes = []
            for channel in range(channels):
                lane = block[channel * width + width - 1::channels * width * stride]
                lanes.append(lane if width == 1 else array("b", lane))
            for values in zip(*lanes):
                if width == 1:
                    values = tuple(value - 128 for value in values)
                magnitude = max(abs(value) for value in values)
                peak = max(peak, magnitude)
                square_sum += sum(value * value for value in values)
                count += channels
                window_peak = max(window_peak, magnitude)
                window_count += 1
                if window_count == window:
                    envelope.append(window_peak)
                    window_peak = window_count = 0
        if window_count:
            envelope.append(window_peak)
        if size != frames * channels * width:
            raise ValueError(f"Truncated PCM: {path}")

    threshold = max(4, peak * 0.18)
    onsets = []
    previous = 0
    for i, level in enumerate(envelope):
        if level >= threshold and (previous < threshold or level >= previous * 1.8):
            if not onsets or i - onsets[-1] >= 4:
                onsets.append(i)
        previous = level
    intervals = [(b - a) * window / sampled_rate for a, b in zip(onsets, onsets[1:])]
    regular = False
    if len(intervals) >= 2:
        ordered = sorted(intervals)
        median = ordered[len(ordered) // 2]
        regular = 0.1 <= median <= 2 and sum(abs(x - median) <= median * 0.2 for x in intervals) >= 2
    # Compare the final tenth of the envelope with the peak. A short,
    # decaying tail helps distinguish a single triggered hit from a loop.
    tail_windows = max(1, math.ceil(len(envelope) / 10))
    tail_peak = max(envelope[-tail_windows:], default=0)
    def db(value):
        return round(20 * math.log10(value / 128), 1) if value > 0 else None

    return {
        "sha256": digest.hexdigest(), "duration": round(frames / rate, 6), "sample_rate": rate,
        "channels": channels, "sample_width": width,
        "screen_peak_dbfs": db(peak), "screen_rms_dbfs": db(math.sqrt(square_sum / count)) if count else None,
        "attack_windows": len(onsets), "regular_attacks": regular,
        "tail_peak_ratio": round(tail_peak / peak, 4) if peak else 0.0,
    }

# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import io
import math
import os
import struct
import tarfile
import tempfile
import unittest
import wave
from pathlib import Path

from eng.scripts.package.appimage import stage_desktop
from eng.scripts.package.linux_validate import (
    check_desktop, check_licenses, check_reference_tone, check_runtime_assets, compare_audio, extract_archive, files_equal,
    make_project, read_float_wave,
)


def float_wave(path, values):
    samples = struct.pack("<" + "f" * len(values), *values)
    fmt = struct.pack("<HHIIHH", 3, 2, 44100, 44100 * 8, 8, 32)
    chunks = (b"JUNK" + struct.pack("<I", 1) + b"x\0"
              + b"fmt " + struct.pack("<I", len(fmt)) + fmt
              + b"data" + struct.pack("<I", len(samples)) + samples)
    path.write_bytes(b"RIFF" + struct.pack("<I", len(chunks) + 4) + b"WAVE" + chunks)


class LinuxPackageValidationTests(unittest.TestCase):
    def test_file_comparison_checks_current_bytes_even_with_identical_metadata(self):
        with tempfile.TemporaryDirectory() as temporary:
            first, second = Path(temporary) / "first", Path(temporary) / "second"
            content = b"x" * (1024 * 1024) + b"a"
            first.write_bytes(content)
            second.write_bytes(content)
            self.assertTrue(files_equal(first, second))
            before = second.stat()
            second.write_bytes(content[:-1] + b"b")
            os.utime(second, ns=(before.st_atime_ns, before.st_mtime_ns))
            self.assertFalse(files_equal(first, second))

    def test_project_contains_original_pcm_and_flp(self):
        with tempfile.TemporaryDirectory() as temporary:
            project = make_project(Path(temporary))
            self.assertEqual(project.read_bytes()[:4], b"FLhd")
            with wave.open(str(project.parent / "tone.wav"), "rb") as sample:
                self.assertEqual((sample.getnchannels(), sample.getsampwidth(), sample.getframerate()), (1, 2, 44100))
                self.assertEqual(sample.getnframes(), 22050)

    def test_audio_comparison_checks_format_values_and_silence(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            reference, candidate = root / "reference.wav", root / "candidate.wav"
            float_wave(reference, [0.1, -0.1, 0.2, -0.2])
            float_wave(candidate, [0.1, -0.1, 0.2, -0.2])
            self.assertEqual(compare_audio(reference, candidate), 0)
            float_wave(candidate, [0.1, -0.1, 0.3, -0.2])
            with self.assertRaisesRegex(ValueError, "differs"):
                compare_audio(reference, candidate)
            float_wave(candidate, [math.nan, 0])
            with self.assertRaisesRegex(ValueError, "non-finite"):
                read_float_wave(candidate)
            float_wave(reference, [0, 0])
            float_wave(candidate, [0, 0])
            with self.assertRaisesRegex(ValueError, "silent"):
                compare_audio(reference, candidate)

    def test_archive_rejects_traversal_and_links(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            for name, kind in (("../outside", tarfile.REGTYPE), ("Haze/../../outside", tarfile.REGTYPE),
                               ("/outside", tarfile.REGTYPE), ("//server/share", tarfile.REGTYPE),
                               ("C:/outside", tarfile.REGTYPE), ("C:outside", tarfile.REGTYPE),
                               (r"C:\outside", tarfile.REGTYPE), (r"..\outside", tarfile.REGTYPE),
                               (r"Haze\..\outside", tarfile.REGTYPE), (r"\\server\share", tarfile.REGTYPE),
                               ("Haze/file:stream", tarfile.REGTYPE), ("Haze/.. /outside", tarfile.REGTYPE),
                               ("Haze/NUL", tarfile.REGTYPE), ("link", tarfile.SYMTYPE),
                               ("hardlink", tarfile.LNKTYPE), ("pipe", tarfile.FIFOTYPE)):
                with self.subTest(name=name):
                    archive = root / "test.tar.gz"
                    with tarfile.open(archive, "w:gz") as stream:
                        entry = tarfile.TarInfo(name)
                        entry.type = kind
                        entry.linkname = "../outside"
                        stream.addfile(entry, io.BytesIO())
                    with self.assertRaisesRegex(ValueError, "Unsafe"):
                        extract_archive(archive, root / "extract")
            self.assertFalse((root / "outside").exists())

    @unittest.skipIf(os.name == "nt", "Creating symlinks can require Windows privileges")
    def test_archive_cannot_follow_existing_destination_symlinks(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            outside, destination = root / "outside", root / "extract"
            outside.mkdir()
            destination.mkdir()
            (destination / "Haze").symlink_to(outside, target_is_directory=True)
            archive = root / "test.tar.gz"
            with tarfile.open(archive, "w:gz") as stream:
                entry = tarfile.TarInfo("Haze/bin/haze")
                stream.addfile(entry, io.BytesIO())
            with self.assertRaisesRegex(ValueError, "Unsafe"):
                extract_archive(archive, destination)
            self.assertEqual(list(outside.iterdir()), [])

    def test_reference_tone_checks_both_channels(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            make_project(root)
            with wave.open(str(root / "tone.wav"), "rb") as sample:
                pcm = [x[0] / 32768 for x in struct.iter_unpack("<h", sample.readframes(sample.getnframes()))]
            output = root / "output.wav"
            float_wave(output, [v * 0.4 for v in pcm for _ in range(2)])
            check_reference_tone(output, root / "tone.wav")
            float_wave(output, [v * gain for v in pcm for gain in (0.4, -0.4)])
            with self.assertRaisesRegex(ValueError, "channel 1"):
                check_reference_tone(output, root / "tone.wav")

    def test_archive_extracts_application(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            archive = root / "test.tar.gz"
            with tarfile.open(archive, "w:gz") as stream:
                entry = tarfile.TarInfo("Haze/bin/haze")
                entry.size = 3
                entry.mode = 0o755
                stream.addfile(entry, io.BytesIO(b"app"))
            binary = extract_archive(archive, root / "extract")
            self.assertEqual(binary.read_bytes(), b"app")

    def test_desktop_and_runtime_resources_are_checked(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source = root / "source"
            source.mkdir()
            (source / "haze.desktop").write_text("[Desktop Entry]\nName=Haze\nIcon=haze\nStartupWMClass=haze\n")
            (source / "haze-desktop.png").write_bytes(b"\x89PNG\r\n\x1a\nimage")
            prefix = root / "prefix"
            icon, desktop = stage_desktop(prefix, "1.0.0", "nightly", source)
            appdir = root / "app"
            appdir.mkdir()
            (appdir / f"{icon}.desktop").write_text(desktop)
            for name in (f"{icon}.png", ".DirIcon"):
                (appdir / name).write_bytes((source / "haze-desktop.png").read_bytes())
            check_desktop(prefix, source, "1.0.0", "nightly", appdir=appdir)
            (appdir / ".DirIcon").write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "AppImage icon"):
                check_desktop(prefix, source, "1.0.0", "nightly", appdir=appdir)

            resources = root / "resources"
            (resources / "nested").mkdir(parents=True)
            (resources / "nested/Resource [001].bin").write_bytes(b"data")
            packaged = root / "packaged"
            (packaged / "nested").mkdir(parents=True)
            with self.assertRaisesRegex(ValueError, "packaged resource"):
                check_runtime_assets(resources, packaged)
            (packaged / "nested/Resource [001].bin").write_bytes(b"data")
            check_runtime_assets(resources, packaged)
            resource = packaged / "nested/Resource [001].bin"
            before = resource.stat()
            resource.write_bytes(b"evil")
            os.utime(resource, ns=(before.st_atime_ns, before.st_mtime_ns))
            with self.assertRaisesRegex(ValueError, "packaged resource"):
                check_runtime_assets(resources, packaged)

    def test_licenses_must_match(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            source, packaged = root / "source", root / "packaged"
            source.mkdir()
            packaged.mkdir()
            for name in ("LICENSE", "THIRD-PARTY-NOTICES.txt"):
                (source / name).write_text(name)
                (packaged / name).write_text(name)
            check_licenses(source, packaged)
            license_file = packaged / "LICENSE"
            before = license_file.stat()
            license_file.write_text("changed")
            os.utime(license_file, ns=(before.st_atime_ns, before.st_mtime_ns))
            with self.assertRaisesRegex(ValueError, "packaged license"):
                check_licenses(source, packaged)


if __name__ == "__main__":
    unittest.main()

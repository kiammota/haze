# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import plistlib
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from eng.scripts.package.dmg import build_dmg


class DmgTools:
    def __init__(self, root, failure=None):
        self.root = root
        self.failure = failure
        self.calls = []
        self.mount = root / "mounted"
        self.image = None

    def __call__(self, command, *, quiet=False, check=True, timeout=1800):
        command = [str(arg) for arg in command]
        self.calls.append(command)
        if self.failure == "sync" and command[0] == "sync":
            raise RuntimeError("sync failed")
        if self.failure == "convert" and command[:2] == ["hdiutil", "convert"]:
            raise RuntimeError("convert failed")
        stdout, stderr, code = "", "", 0
        if command[0] == "ditto":
            shutil.copytree(command[1], command[2])
        elif command[0] == "tiffutil":
            Path(command[-1]).write_bytes(b"tiff")
        elif command[0] == "du":
            stdout = "12\tstage\n"
        elif command[:2] == ["hdiutil", "create"]:
            self.image = Path(command[-1])
            self.image.write_bytes(b"rw")
        elif command[:2] == ["hdiutil", "attach"]:
            self.mount.mkdir()
            (self.mount / ".DS_Store").touch()
            stdout = "bad plist" if self.failure == "plist" else plistlib.dumps({
                "system-entities": [{"mount-point": str(self.mount)}]}).decode()
        elif command[:2] == ["hdiutil", "info"]:
            stdout = plistlib.dumps({"images": [{"image-path": str(self.image),
                "system-entities": [{"mount-point": str(self.mount)}]}]}).decode()
        elif command[0] == "osascript" and self.failure == "layout":
            code, stderr = 1, "Finder unavailable"
        elif command[:2] == ["hdiutil", "convert"]:
            Path(command[-1]).write_bytes(b"compressed")
        return subprocess.CompletedProcess(command, code, stdout, stderr)


class DmgTests(unittest.TestCase):
    def prepare(self, root):
        app = root / "Haze Nightly.app"
        resources = app / "Contents/Resources"
        resources.mkdir(parents=True)
        (resources / "app.icns").write_bytes(b"icon")
        packaging = root / "packaging"
        art = packaging / "art/nightly"
        art.mkdir(parents=True)
        (art / "background.png").write_bytes(b"1x")
        (art / "background@2x.png").write_bytes(b"2x")
        return app, packaging

    @patch("eng.scripts.package.dmg.shutil.which", return_value=None)
    @patch.object(Path, "symlink_to", autospec=True)
    def test_build_and_layout_fallback(self, _link, _which):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            app, packaging = self.prepare(root)
            tool = DmgTools(root, "layout")
            output = root / "release.dmg"
            self.assertEqual(build_dmg(app, output, "nightly", run=tool, here=packaging), output)
            self.assertEqual(output.read_bytes(), b"compressed")
            self.assertIn(["hdiutil", "detach", str(tool.mount), "-quiet"], tool.calls)
            self.assertTrue(any(c[0] == "osascript" and c[-2:] == ["Haze Nightly.app", "Haze Nightly"]
                                for c in tool.calls))

    @patch("eng.scripts.package.dmg.shutil.which", return_value=None)
    @patch.object(Path, "symlink_to", autospec=True)
    def test_cleanup_after_failure_and_preserve_previous_output(self, _link, _which):
        for failure in ("sync", "plist", "convert"):
            with self.subTest(failure=failure), tempfile.TemporaryDirectory() as directory:
                root = Path(directory).resolve()
                app, packaging = self.prepare(root)
                output = root / "release.dmg"
                output.write_bytes(b"previous")
                tool = DmgTools(root, failure)
                with self.assertRaises((RuntimeError, ValueError, plistlib.InvalidFileException)):
                    build_dmg(app, output, "nightly", run=tool, here=packaging)
                self.assertEqual(output.read_bytes(), b"previous")
                self.assertTrue(any(c[:2] == ["hdiutil", "detach"] for c in tool.calls))


if __name__ == "__main__":
    unittest.main()

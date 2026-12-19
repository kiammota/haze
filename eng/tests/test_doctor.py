# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from eng.scripts.build import doctor, windows_sdk


class DoctorTests(unittest.TestCase):
    def test_msvc_and_sdk_discovery_ignores_unrelated_linker(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            compiler = root / "vc/bin/Hostx64/x64"
            compiler.mkdir(parents=True)
            for name in ("cl.exe", "link.exe"):
                (compiler / name).touch()
            sdk = root / "sdk"
            for name in ("Include/10.0.1/um/Windows.h", "Lib/10.0.1/um/x64/kernel32.lib",
                         "Lib/10.0.1/ucrt/x64/ucrt.lib", "Include/10.0.2/um/Windows.h"):
                path = sdk / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.touch()
            env = {"VCToolsInstallDir": str(root / "vc"), "WindowsSdkDir": str(sdk),
                   "ProgramFiles(x86)": str(root / "missing")}
            found = windows_sdk.discover(env, find=lambda name: str(root / "coreutils/link.exe") if name == "link" else None)
            self.assertEqual(found["cl"], str(compiler / "cl.exe"))
            self.assertEqual(found["link"], str(compiler / "link.exe"))
            self.assertEqual(found["sdk"]["version"], "10.0.1")
            (compiler / "link.exe").unlink()
            self.assertIsNone(windows_sdk.discover(env, find=lambda _: None)["link"])

    def test_macos_sdk_and_compiler_are_reported(self):
        def run(command, **kwargs):
            values = {("xcrun", "--show-sdk-path"): "/SDK", ("xcrun", "--find", "clang"): "/clang"}
            return subprocess.CompletedProcess(command, 0, values.get(tuple(command), "tool"), "")

        with patch.object(doctor.platform, "system", return_value="Darwin"), \
                patch.object(doctor.shutil, "which", side_effect=lambda name: "/bin/" + name), \
                patch.object(doctor, "capture", side_effect=run):
            report = doctor.inspect()
        self.assertEqual(report["native_libraries"]["macos_sdk"], "/SDK")
        self.assertEqual(report["tools"]["clang"], "/clang")
        self.assertFalse(report["missing_native"])


if __name__ == "__main__":
    unittest.main()

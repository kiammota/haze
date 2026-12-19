# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import csv
import os
import subprocess
import sys
import tempfile
import time
import types
import unittest
from pathlib import Path
from unittest.mock import patch

from eng.scripts.validation import runtime_stress
from eng.scripts.common.process import start_process


class StressTests(unittest.TestCase):
    def test_runs_control_queries_and_cleans_up_process(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            project = root / "test.hz"
            project.write_bytes(b"fixture")
            server = root / "server.py"
            server.write_text("""
import json, os, pathlib, socket, sys
port = int(sys.argv[sys.argv.index('--serve') + 1])
with socket.socket() as listener:
    listener.bind(('127.0.0.1', port))
    listener.listen()
    pathlib.Path(os.environ['HAZE_FAKE_READY']).touch()
    while True:
        received = False
        with listener.accept()[0] as conn, conn.makefile('rwb') as stream:
            conn.settimeout(5)
            try:
                for line in stream:
                    request = json.loads(line)
                    received = True
                    stream.write(json.dumps({'id': request['id'], 'result': {'file': None if sys.argv[-1].endswith('invalid.hz') else sys.argv[-1]}}).encode() + b'\\n')
                    stream.flush()
            except (OSError, ValueError):
                pass
        if received:
            break
""", encoding="utf-8")
            import socket
            with socket.socket() as sock:
                sock.bind(("127.0.0.1", 0))
                port = sock.getsockname()[1]
            processes = []
            profiles = []

            def launch(command, **kwargs):
                ready = root / f"ready-{len(processes)}"
                profile = Path(kwargs.pop("env")["HAZE_USER_DIR"])
                self.assertTrue(profile.is_dir())
                profiles.append(profile)
                process = start_process([sys.executable, str(server), *command[1:]],
                                        env=dict(os.environ, HAZE_USER_DIR=str(profile), HAZE_FAKE_READY=str(ready)), **kwargs)
                processes.append(process)
                deadline = time.monotonic() + 5
                while not ready.exists() and process.poll() is None and time.monotonic() < deadline:
                    time.sleep(.01)
                if not ready.exists():
                    from eng.scripts.common.process import stop_tree
                    stop_tree(process)
                    raise RuntimeError("Test control server failed to bind")
                return process

            fake = types.SimpleNamespace(Popen=launch, STDOUT=subprocess.STDOUT)
            output = root / "stress.csv"
            with patch.object(runtime_stress, "subprocess", fake), patch.object(runtime_stress, "start_process", launch):
                result = runtime_stress.main([
                    "--executable", sys.executable, "--project", str(project), "--iterations", "1",
                    "--queries", "2", "--base-port", str(port), "--output", str(output),
                ])
            self.assertEqual(result, 0)
            self.assertTrue(all(p.poll() is not None for p in processes))
            self.assertTrue(all(not profile.exists() for profile in profiles))
            with output.open(newline="", encoding="utf-8") as f:
                self.assertEqual(list(csv.DictReader(f))[0]["result"], "ok")

            invalid = root / "invalid.hz"
            invalid.write_bytes(b"invalid")
            with socket.socket() as sock:
                sock.bind(("127.0.0.1", 0))
                port = sock.getsockname()[1]
            output = root / "invalid.csv"
            with patch.object(runtime_stress, "subprocess", fake), patch.object(runtime_stress, "start_process", launch):
                result = runtime_stress.main([
                    "--executable", sys.executable, "--project", str(invalid), "--iterations", "1",
                    "--queries", "1", "--base-port", str(port), "--output", str(output),
                ])
            self.assertEqual(result, 1)
            self.assertTrue(all(p.poll() is not None for p in processes))
            self.assertEqual(len(set(profiles)), len(profiles))
            self.assertTrue(all(not profile.exists() for profile in profiles))
            with output.open(newline="", encoding="utf-8") as f:
                self.assertIn("was not opened", list(csv.DictReader(f))[0]["result"])

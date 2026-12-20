# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

import json
import socket
import subprocess
import sys
import threading
import unittest

from eng.scripts.common.control import Control


class ControlTests(unittest.TestCase):
    def test_rpc_success_error_and_id(self):
        listener = socket.socket()
        listener.bind(("127.0.0.1", 0))
        listener.listen()
        self.addCleanup(listener.close)
        port = listener.getsockname()[1]

        def serve():
            with listener.accept()[0] as connection, connection.makefile("rwb") as stream:
                for response in ({"id": 1, "result": "ready"}, {"id": 2, "error": {"message": "failed"}}, {"id": 99}):
                    stream.readline()
                    stream.write(json.dumps(response).encode() + b"\n")
                    stream.flush()

        thread = threading.Thread(target=serve, daemon=True)
        thread.start()
        with Control.connect(ProcessAlive(), port, 2, 2) as control:
            self.assertEqual(control.call(1, "hello"), "ready")
            with self.assertRaisesRegex(RuntimeError, "failed"):
                control.call(2, "fail")
            with self.assertRaisesRegex(RuntimeError, "Unexpected"):
                control.call(3, "state")
        thread.join(timeout=2)
        self.assertFalse(thread.is_alive())

    def test_unavailable_port_times_out(self):
        with socket.socket() as listener:
            listener.bind(("127.0.0.1", 0))
            port = listener.getsockname()[1]
        with self.assertRaises(TimeoutError):
            Control.connect(ProcessAlive(), port, 0.2, 1)

    def test_exited_process_is_reported(self):
        process = subprocess.Popen([sys.executable, "-c", "raise SystemExit(3)"], stdin=subprocess.DEVNULL)
        process.wait(timeout=5)
        with self.assertRaisesRegex(RuntimeError, "exited"):
            Control.connect(process, 1, 1, 1)


class ProcessAlive:
    def poll(self):
        return None

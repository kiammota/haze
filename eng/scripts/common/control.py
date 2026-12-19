# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Time-bounded JSON-RPC access to a Haze process started by a tool."""

import json
import socket
import subprocess
import time


class Control:
    def __init__(self, sock: socket.socket):
        self.socket = sock
        self.stream = sock.makefile("rwb")

    @classmethod
    def connect(cls, process: subprocess.Popen, port: int, timeout: float = 30, rpc_timeout: float = 15):
        if timeout <= 0 or rpc_timeout <= 0 or not 1 <= port <= 65535:
            raise ValueError("invalid control port or timeout")
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            code = process.poll()
            if code is not None:
                raise RuntimeError(f"Haze exited before control opened ({code})")
            try:
                sock = socket.create_connection(("127.0.0.1", port), timeout=min(0.5, max(0.01, deadline - time.monotonic())))
            except OSError:
                time.sleep(min(0.1, max(0, deadline - time.monotonic())))
                continue
            sock.settimeout(rpc_timeout)
            return cls(sock)
        raise TimeoutError(f"Control port {port} did not open within {timeout}s")

    def call(self, request_id: int, method: str, **params):
        request = {"jsonrpc": "2.0", "id": request_id, "method": method, "params": params}
        self.stream.write(json.dumps(request).encode("utf-8") + b"\n")
        self.stream.flush()
        line = self.stream.readline(1024 * 1024)
        if not line or not line.endswith(b"\n"):
            raise RuntimeError(f"Control connection closed or oversized response for {method}")
        reply = json.loads(line)
        if reply.get("id") != request_id:
            raise RuntimeError(f"Unexpected control response for {method}")
        if reply.get("error"):
            raise RuntimeError(f"Control {method} failed: {reply['error']}")
        return reply.get("result")

    def close(self):
        try:
            self.stream.close()
        finally:
            self.socket.close()

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()

# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Validate a stereo stream through a private PulseAudio null sink on Linux.

The null sink and its monitor exercise software I/O only. Hosted runners do not
prove physical playback, recording, latency, or sound quality on hardware.
"""

import argparse
import math
import os
import secrets
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from eng.scripts.common.process import ROOT, write_json

ROUND_TRIP = "VIRTUAL_AUDIO_ROUND_TRIP=PASS rate=48000 channels=2 frequency=1000"
PHYSICAL = "NATIVE_AUDIO_PHYSICAL_IO=HARDWARE_REQUIRED status=SKIP"
TEST_COMMAND = ["cargo", "test", "--locked", "-p", "session", "--test", "virtual_audio", "--",
                "--ignored", "--exact", "virtual_null_sink_round_trip", "--nocapture"]


def private_environment(root, sink, inherited):
    """Keep Cargo usable while directing every audio-related path to our private directory."""
    root = Path(root)
    for name in ("home", "runtime", "config", "state"):
        (root / name).mkdir(mode=0o700)
    cookie = root / "cookie"
    cookie.write_bytes(os.urandom(256))
    cookie.chmod(0o600)
    (root / "config" / "client.conf").write_text("autospawn = no\n", encoding="utf-8")
    env = {k: v for k, v in inherited.items()
           if not k.startswith(("PULSE_", "PIPEWIRE_", "JACK_", "XDG_", "DBUS_"))
           and k not in ("DISPLAY", "WAYLAND_DISPLAY", "SSH_AUTH_SOCK")}
    home = Path(inherited.get("HOME", str(Path.home())))
    env.setdefault("CARGO_HOME", str(home / ".cargo"))
    env.setdefault("RUSTUP_HOME", str(home / ".rustup"))
    env.update(HOME=str(root / "home"), XDG_RUNTIME_DIR=str(root / "runtime"),
               XDG_CONFIG_HOME=str(root / "config"), XDG_STATE_HOME=str(root / "state"),
               PULSE_RUNTIME_PATH=str(root / "runtime"), PULSE_STATE_PATH=str(root / "state"),
               PULSE_CONFIG_PATH=str(root / "config"), PULSE_COOKIE=str(cookie),
               PULSE_SERVER="unix:" + str(root / "native"),
               HAZE_VIRTUAL_AUDIO_SOCKET=str(root / "native"), HAZE_VIRTUAL_AUDIO_SINK=sink,
               HAZE_PLUGIN_NO_MODAL="1", LEMONSAMPLER_NO_MODAL="1")
    return env


def server_command(executable, root, sink, module_path=None):
    command = [str(executable), "-n", "--daemonize=no", "--use-pid-file=no", "--exit-idle-time=-1",
               "--disable-shm=yes", "--high-priority=no", "--realtime=no", "--fail=yes", "--log-target=stderr"]
    if module_path:
        command.append("--dl-search-path=" + str(module_path))
    # Loading the socket last makes it a readiness signal. No hardware-discovery modules are loaded.
    command += ["--load=module-null-sink sink_name=" + sink + " rate=48000 channels=2",
                "--load=module-native-protocol-unix socket=" + str(Path(root) / "native") +
                " auth-anonymous=1 auth-cookie=" + str(Path(root) / "cookie")]
    return command


def stop_group(process):
    """Terminate descendants as well as the process on timeout or interruption."""
    try:
        os.killpg(process.pid, signal.SIGTERM)
    except ProcessLookupError:
        return
    try:
        process.wait(timeout=3)
    except subprocess.TimeoutExpired:
        pass
    try:
        os.killpg(process.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    process.wait()


def wait_for_socket(process, path, timeout):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError(f"private PulseAudio exited with {process.returncode}")
        try:
            with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as connection:
                connection.settimeout(0.2)
                connection.connect(str(path))
                return
        except OSError:
            time.sleep(0.05)
    raise RuntimeError("private PulseAudio socket did not become ready")


def run_test(command, env, timeout):
    process = subprocess.Popen(command, cwd=ROOT, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                               stderr=subprocess.STDOUT, text=True, start_new_session=True)
    try:
        output, _ = process.communicate(timeout=timeout)
        return process.returncode, output
    finally:
        # Cargo may have exited while a descendant still owns the process group.
        stop_group(process)
        if process.stdout:
            process.stdout.close()


def verify_output(code, output):
    if code != 0 or ROUND_TRIP not in (line.strip() for line in output.splitlines()):
        raise RuntimeError(f"virtual audio round trip failed (exit {code})")


def validate(executable, module_path, timeout):
    with tempfile.TemporaryDirectory(prefix="haze-audio-", dir="/tmp") as directory:
        root = Path(directory)
        sink = "haze_probe_" + secrets.token_hex(8)
        env = private_environment(root, sink, os.environ)
        # The server sees only private configuration, no user session bus or audio variables.
        server_env = {k: env[k] for k in ("PATH", "HOME", "XDG_RUNTIME_DIR", "XDG_CONFIG_HOME", "XDG_STATE_HOME",
                                          "PULSE_RUNTIME_PATH", "PULSE_STATE_PATH", "PULSE_CONFIG_PATH", "PULSE_COOKIE")
                      if k in env}
        if "LD_LIBRARY_PATH" in env:
            server_env["LD_LIBRARY_PATH"] = env["LD_LIBRARY_PATH"]
        with (root / "server.log").open("w+", encoding="utf-8") as log:
            server = subprocess.Popen(server_command(executable, root, sink, module_path), env=server_env,
                                      stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT,
                                      start_new_session=True)
            try:
                wait_for_socket(server, root / "native", min(15, timeout))
                code, output = run_test(TEST_COMMAND, env, timeout)
                print(output, end="", flush=True)
                verify_output(code, output)
            except (OSError, RuntimeError, subprocess.TimeoutExpired):
                log.flush()
                log.seek(0)
                print("Private PulseAudio log:\n" + log.read()[-8000:], file=sys.stderr)
                raise
            finally:
                stop_group(server)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pulseaudio", help="Path to a PulseAudio daemon executable")
    parser.add_argument("--module-path", help="Optional PulseAudio module directory")
    parser.add_argument("--timeout", type=float, default=1800, help="Maximum seconds for the Rust test, including build")
    parser.add_argument("--report", type=Path, help="Write a JSON report")
    args = parser.parse_args(argv)
    if not math.isfinite(args.timeout) or args.timeout <= 0:
        parser.error("timeout must be finite and positive")
    started = time.monotonic()
    report = {"virtual_audio": {"outcome": "FAIL"}, "physical_io": {
        "outcome": "HARDWARE_REQUIRED", "status": "SKIP", "reason": "Physical devices require a hardware session"}}
    print(PHYSICAL, flush=True)
    try:
        if sys.platform != "linux":
            raise RuntimeError("linux_required")
        executable = args.pulseaudio or shutil.which("pulseaudio")
        if not executable:
            raise RuntimeError("pulseaudio_missing")
        validate(executable, args.module_path, args.timeout)
    except (OSError, RuntimeError, subprocess.TimeoutExpired, KeyboardInterrupt) as error:
        reason = "interrupted" if isinstance(error, KeyboardInterrupt) else str(error)
        report["virtual_audio"]["reason"] = reason
        print(f"VIRTUAL_AUDIO_VALIDATION=FAIL reason={reason}", file=sys.stderr)
    else:
        report["virtual_audio"] = {"outcome": "PASS", "rate": 48000, "channels": 2, "frequency": 1000}
        print("VIRTUAL_AUDIO_VALIDATION=PASS")
    finally:
        report["seconds"] = round(time.monotonic() - started, 3)
        if args.report:
            write_json(args.report, report)
    return int(report["virtual_audio"]["outcome"] != "PASS")


if __name__ == "__main__":
    # Route termination through the cleanup blocks as well as Ctrl-C.
    def interrupt(_signum, _frame):
        raise KeyboardInterrupt

    signal.signal(signal.SIGTERM, interrupt)
    raise SystemExit(main())

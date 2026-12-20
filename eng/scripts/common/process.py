# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Bounded execution of subprocesses owned by development tools."""

from __future__ import annotations

import json
import logging
import os
import signal
import subprocess
import tempfile
import time
from pathlib import Path
from typing import Sequence

LOG = logging.getLogger(__name__)
ROOT = Path(__file__).resolve().parents[3]


def spawn_options() -> dict:
    """Give each child its own process group for safe tree cleanup."""
    if os.name == "nt":
        return {"creationflags": subprocess.CREATE_NEW_PROCESS_GROUP | subprocess.CREATE_NO_WINDOW}
    return {"start_new_session": True}


def _windows_job(process: subprocess.Popen):
    """Attach the child to a Windows job that also owns its descendants."""
    import ctypes
    from ctypes import wintypes as w

    kernel = ctypes.WinDLL("kernel32", use_last_error=True)

    class BasicLimits(ctypes.Structure):
        _fields_ = [
            ("process_time", ctypes.c_longlong), ("job_time", ctypes.c_longlong),
            ("flags", w.DWORD), ("min_working_set", ctypes.c_size_t),
            ("max_working_set", ctypes.c_size_t), ("active_processes", w.DWORD),
            ("affinity", ctypes.c_size_t), ("priority", w.DWORD), ("scheduling", w.DWORD),
        ]

    class IoCounters(ctypes.Structure):
        _fields_ = [(name, ctypes.c_ulonglong) for name in
                    ("read_ops", "write_ops", "other_ops", "read_bytes", "write_bytes", "other_bytes")]

    class ExtendedLimits(ctypes.Structure):
        _fields_ = [("basic", BasicLimits), ("io", IoCounters),
                    ("process_memory", ctypes.c_size_t), ("job_memory", ctypes.c_size_t),
                    ("peak_process_memory", ctypes.c_size_t), ("peak_job_memory", ctypes.c_size_t)]

    kernel.CreateJobObjectW.argtypes = [ctypes.c_void_p, w.LPCWSTR]
    kernel.CreateJobObjectW.restype = w.HANDLE
    kernel.SetInformationJobObject.argtypes = [w.HANDLE, ctypes.c_int, ctypes.c_void_p, w.DWORD]
    kernel.AssignProcessToJobObject.argtypes = [w.HANDLE, w.HANDLE]
    kernel.CloseHandle.argtypes = [w.HANDLE]
    job = kernel.CreateJobObjectW(None, None)
    if not job:
        raise ctypes.WinError(ctypes.get_last_error())
    limits = ExtendedLimits()
    limits.basic.flags = 0x2000  # JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
    if not kernel.SetInformationJobObject(job, 9, ctypes.byref(limits), ctypes.sizeof(limits)):
        error = ctypes.WinError(ctypes.get_last_error())
        kernel.CloseHandle(job)
        raise error
    # Popen keeps the process handle open until the process object is released.
    if not kernel.AssignProcessToJobObject(job, int(process._handle)):
        error = ctypes.WinError(ctypes.get_last_error())
        kernel.CloseHandle(job)
        raise error

    def close():
        kernel.CloseHandle(job)
    return close


def _resume_windows(process: subprocess.Popen) -> None:
    """Resume the initial thread after assigning the process to its job."""
    import ctypes
    from ctypes import wintypes as w

    kernel = ctypes.WinDLL("kernel32", use_last_error=True)

    class ThreadEntry(ctypes.Structure):
        _fields_ = [("size", w.DWORD), ("usage", w.DWORD), ("tid", w.DWORD),
                    ("pid", w.DWORD), ("base_priority", w.LONG), ("delta_priority", w.LONG),
                    ("flags", w.DWORD)]

    kernel.CreateToolhelp32Snapshot.argtypes = [w.DWORD, w.DWORD]
    kernel.CreateToolhelp32Snapshot.restype = w.HANDLE
    kernel.Thread32First.argtypes = kernel.Thread32Next.argtypes = [w.HANDLE, ctypes.POINTER(ThreadEntry)]
    kernel.OpenThread.argtypes = [w.DWORD, w.BOOL, w.DWORD]
    kernel.OpenThread.restype = w.HANDLE
    kernel.ResumeThread.argtypes = [w.HANDLE]
    kernel.ResumeThread.restype = w.DWORD
    kernel.CloseHandle.argtypes = [w.HANDLE]
    snapshot = kernel.CreateToolhelp32Snapshot(4, 0)
    if snapshot == ctypes.c_void_p(-1).value:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        entry = ThreadEntry()
        entry.size = ctypes.sizeof(entry)
        ok = kernel.Thread32First(snapshot, ctypes.byref(entry))
        while ok:
            if entry.pid == process.pid:
                thread = kernel.OpenThread(2, False, entry.tid)
                if not thread:
                    raise ctypes.WinError(ctypes.get_last_error())
                try:
                    if kernel.ResumeThread(thread) == 0xFFFFFFFF:
                        raise ctypes.WinError(ctypes.get_last_error())
                    return
                finally:
                    kernel.CloseHandle(thread)
            ok = kernel.Thread32Next(snapshot, ctypes.byref(entry))
        raise OSError("Could not find the suspended process thread")
    finally:
        kernel.CloseHandle(snapshot)


def start_process(command: Sequence[str], **kwargs) -> subprocess.Popen:
    """Start a process group and retain its cleanup handle even after its leader exits."""
    options = spawn_options()
    kwargs.setdefault("stdin", subprocess.DEVNULL)
    if os.name == "nt":
        # Assign the job before the child can start further processes.
        options["creationflags"] |= 0x00000004  # CREATE_SUSPENDED
    process = subprocess.Popen(command, **options, **kwargs)
    process._haze_close_job = None
    process._haze_stopped = False
    if os.name == "nt":
        try:
            process._haze_close_job = _windows_job(process)
            _resume_windows(process)
        except OSError:
            if process._haze_close_job:
                process._haze_close_job()
                process._haze_close_job = None
            else:
                process.kill()
            process.wait()
            raise
    return process


def _posix_descendants(pid):
    """Find nested tool groups before terminating their owning process."""
    try:
        result = subprocess.run(["ps", "-A", "-o", "pid=,ppid="], stdin=subprocess.DEVNULL,
                                capture_output=True, text=True, timeout=2)
        pairs = [tuple(map(int, line.split())) for line in result.stdout.splitlines() if len(line.split()) == 2]
    except (OSError, ValueError, subprocess.TimeoutExpired):
        return []
    descendants, parents = [], {pid}
    while parents:
        children = {child for child, parent in pairs if parent in parents} - set(descendants)
        descendants.extend(children)
        parents = children
    return descendants


def _posix_group_exists(pgid):
    """Return whether the group exists, or None if the process list cannot be read."""
    try:
        result = subprocess.run(["ps", "-A", "-o", "pgid="], stdin=subprocess.DEVNULL,
                                capture_output=True, text=True, timeout=2)
        if result.returncode:
            return None
        groups = {int(line.strip()) for line in result.stdout.splitlines() if line.strip()}
        if not groups:
            return None
    except (OSError, ValueError, subprocess.TimeoutExpired):
        return None
    return pgid in groups


def _signal_posix_group(process, sig):
    """Signal an owned group, tolerating a confirmed empty group on macOS."""
    try:
        os.killpg(process.pid, sig)
        return True
    except ProcessLookupError:
        return False
    except PermissionError:
        # macOS can report EPERM after the group has already disappeared.
        # A live leader, surviving group, or unavailable process list is an error.
        if process.poll() is not None and _posix_group_exists(process.pid) is False:
            return False
        raise


def stop_tree(process: subprocess.Popen, grace: float = 3.0) -> None:
    """Stop the whole owned group, including descendants of an exited leader."""
    if getattr(process, "_haze_stopped", False):
        return
    if os.name == "nt":
        close = getattr(process, "_haze_close_job", None)
        if close:
            close()
            process._haze_close_job = None
        elif process.poll() is None:
            process.kill()
    else:
        descendants = _posix_descendants(process.pid) if process.poll() is None else []
        for pid in reversed(descendants):
            try:
                os.kill(pid, signal.SIGTERM)
            except (ProcessLookupError, PermissionError):
                pass
        signalled = _signal_posix_group(process, signal.SIGTERM)
        try:
            process.wait(timeout=grace)
        except subprocess.TimeoutExpired:
            pass
        if signalled:
            _signal_posix_group(process, signal.SIGKILL)
        for pid in reversed(descendants):
            try:
                os.kill(pid, signal.SIGKILL)
            except (ProcessLookupError, PermissionError):
                pass
    try:
        process.wait(timeout=grace + 2)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=grace + 2)
    process._haze_stopped = True


def write_json(path: Path, data: dict) -> None:
    """Replace reports atomically so interrupted runs leave no partial JSON."""
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = None
    try:
        with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", dir=path.parent, delete=False) as f:
            temporary = Path(f.name)
            json.dump(data, f, indent=2)
            f.write("\n")
        os.replace(temporary, path)
    finally:
        if temporary is not None:
            temporary.unlink(missing_ok=True)


def capture(command: Sequence[str], *, cwd: Path = ROOT, timeout: float = 30, env=None) -> subprocess.CompletedProcess:
    """Capture a bounded command and clean up its descendants on every exit."""
    if timeout <= 0:
        raise ValueError("timeout must be positive")
    process = start_process(command, cwd=cwd, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                            text=True, encoding="utf-8", errors="replace")
    try:
        try:
            stdout, stderr = process.communicate(timeout=timeout)
        except subprocess.TimeoutExpired:
            stop_tree(process)
            process.communicate()
            raise
        return subprocess.CompletedProcess(command, process.returncode, stdout, stderr)
    finally:
        stop_tree(process)
        process.stdout.close()
        process.stderr.close()


def run_logged(command: Sequence[str], *, cwd: Path, output: Path, timeout: float, env=None) -> int:
    """Run one command with bounded output collection and an atomic report."""
    if timeout <= 0:
        raise ValueError("timeout must be positive")
    output.parent.mkdir(parents=True, exist_ok=True)
    stdout = output.with_suffix(".stdout.log")
    stderr = output.with_suffix(".stderr.log")
    report = output.with_suffix(".json")
    started = time.monotonic()
    code, timed_out, error = 127, False, None
    process = None
    try:
        with stdout.open("wb") as out, stderr.open("wb") as err:
            process = start_process(command, cwd=cwd, env=env, stdout=out, stderr=err)
            try:
                code = process.wait(timeout=timeout)
            except subprocess.TimeoutExpired:
                timed_out, code = True, 124
                stop_tree(process)
    except OSError as exc:
        error = str(exc)
        LOG.error("Could not run %s: %s", command[0], exc)
    finally:
        if process is not None:
            stop_tree(process)
        write_json(report, {
            "command": list(command), "exit_code": code, "timed_out": timed_out,
            "seconds": round(time.monotonic() - started, 3), "error": error,
            "stdout": str(stdout), "stderr": str(stderr),
        })
    LOG.info("Exit %s. Report: %s", code, report)
    return code

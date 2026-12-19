# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Read process-tree metrics without external Python dependencies."""

from __future__ import annotations

import csv
import os
import re
import subprocess
import sys
import time
from dataclasses import dataclass
from pathlib import Path


@dataclass
class ProcessMetrics:
    pid: int
    parent: int
    name: str
    cpu_seconds: float | None = None
    resident_bytes: int | None = None
    private_bytes: int | None = None
    peak_resident_bytes: int | None = None
    virtual_bytes: int | None = None
    threads: int | None = None
    handles: int | None = None


def _windows_processes() -> dict[int, ProcessMetrics]:
    import ctypes as c
    from ctypes import wintypes as w

    k = c.WinDLL("kernel32", use_last_error=True)
    ps = c.WinDLL("psapi", use_last_error=True)

    class Entry(c.Structure):
        _fields_ = [
            ("size", w.DWORD), ("usage", w.DWORD), ("pid", w.DWORD),
            ("heap", c.c_size_t), ("module", w.DWORD), ("threads", w.DWORD),
            ("parent", w.DWORD), ("priority", w.LONG), ("flags", w.DWORD),
            ("name", w.WCHAR * 260),
        ]

    class Memory(c.Structure):
        _fields_ = [("size", w.DWORD), ("faults", w.DWORD)] + [
            (name, c.c_size_t) for name in (
                "peak_resident", "resident", "peak_paged", "paged", "peak_nonpaged",
                "nonpaged", "pagefile", "peak_pagefile", "private",
            )
        ]

    class VmCounters(c.Structure):
        _fields_ = [
            ("peak_virtual", c.c_size_t), ("virtual", c.c_size_t), ("faults", w.ULONG),
        ] + [(name, c.c_size_t) for name in (
            "peak_working", "working", "peak_paged", "paged", "peak_nonpaged",
            "nonpaged", "pagefile", "peak_pagefile", "private",
        )]

    k.CreateToolhelp32Snapshot.argtypes = [w.DWORD, w.DWORD]
    k.CreateToolhelp32Snapshot.restype = w.HANDLE
    k.Process32FirstW.argtypes = k.Process32NextW.argtypes = [w.HANDLE, c.POINTER(Entry)]
    k.OpenProcess.argtypes = [w.DWORD, w.BOOL, w.DWORD]
    k.OpenProcess.restype = w.HANDLE
    k.CloseHandle.argtypes = [w.HANDLE]
    k.GetProcessTimes.argtypes = [w.HANDLE] + [c.POINTER(w.FILETIME)] * 4
    k.GetProcessHandleCount.argtypes = [w.HANDLE, c.POINTER(w.DWORD)]
    ps.GetProcessMemoryInfo.argtypes = [w.HANDLE, c.POINTER(Memory), w.DWORD]
    nt = c.WinDLL("ntdll")
    nt.NtQueryInformationProcess.argtypes = [w.HANDLE, c.c_int, c.c_void_p, w.ULONG, c.c_void_p]
    snapshot = k.CreateToolhelp32Snapshot(2, 0)
    if snapshot == c.c_void_p(-1).value:
        raise c.WinError(c.get_last_error())
    result = {}
    try:
        entry = Entry()
        entry.size = c.sizeof(entry)
        ok = k.Process32FirstW(snapshot, c.byref(entry))
        while ok:
            result[entry.pid] = ProcessMetrics(entry.pid, entry.parent, entry.name, threads=entry.threads)
            ok = k.Process32NextW(snapshot, c.byref(entry))
    finally:
        k.CloseHandle(snapshot)

    # Defer opening handles until the caller has selected the relevant tree.
    def enrich(item: ProcessMetrics):
        handle = k.OpenProcess(0x0400 | 0x0010, False, item.pid)
        if not handle:
            return
        try:
            memory = Memory()
            memory.size = c.sizeof(memory)
            if ps.GetProcessMemoryInfo(handle, c.byref(memory), memory.size):
                item.resident_bytes = memory.resident
                item.private_bytes = memory.private
                item.peak_resident_bytes = memory.peak_resident
            vm = VmCounters()
            if nt.NtQueryInformationProcess(handle, 3, c.byref(vm), c.sizeof(vm), None) == 0:
                item.virtual_bytes = vm.virtual
            times = [w.FILETIME() for _ in range(4)]
            if k.GetProcessTimes(handle, *(c.byref(t) for t in times)):
                item.cpu_seconds = sum((t.dwHighDateTime << 32) | t.dwLowDateTime for t in times[2:]) / 1e7
            count = w.DWORD()
            if k.GetProcessHandleCount(handle, c.byref(count)):
                item.handles = count.value
        finally:
            k.CloseHandle(handle)

    return result, enrich


def _linux_processes():
    result = {}
    ticks = os.sysconf("SC_CLK_TCK")
    page = os.sysconf("SC_PAGE_SIZE")
    for path in Path("/proc").iterdir():
        if not path.name.isdigit():
            continue
        try:
            raw = (path / "stat").read_text()
            end = raw.rindex(")")
            name = raw[raw.index("(") + 1:end]
            fields = raw[end + 2:].split()
            item = ProcessMetrics(
                int(path.name), int(fields[1]), name,
                (int(fields[11]) + int(fields[12])) / ticks,
                int(fields[21]) * page, virtual_bytes=int(fields[20]), threads=int(fields[17]),
            )
            result[item.pid] = item
        except (OSError, ValueError, IndexError):
            continue

    def enrich(item):
        try:
            for line in (Path("/proc") / str(item.pid) / "status").read_text().splitlines():
                key, _, value = line.partition(":")
                if key == "VmHWM":
                    item.peak_resident_bytes = int(value.split()[0]) * 1024
            item.handles = len(list((Path("/proc") / str(item.pid) / "fd").iterdir()))
        except (OSError, ValueError, IndexError):
            pass

    return result, enrich


def _macos_processes():
    output = subprocess.run(
        ["ps", "-axo", "pid=,ppid=,rss=,vsz=,time=,comm="],
        stdin=subprocess.DEVNULL, capture_output=True, text=True, check=True, timeout=10,
    ).stdout
    result = {}
    for line in output.splitlines():
        try:
            pid, parent, rss, virtual, cpu, name = line.split(None, 5)
            days, separator, clock = cpu.partition("-")
            if not separator:
                clock, days = days, "0"
            seconds = float(days) * 86400
            for scale, value in zip((1, 60, 3600), reversed(clock.split(":"))):
                seconds += float(value) * scale
            item = ProcessMetrics(int(pid), int(parent), name, seconds, int(rss) * 1024,
                                  virtual_bytes=int(virtual) * 1024)
            result[item.pid] = item
        except (ValueError, IndexError):
            continue
    return result, lambda _: None


def process_tree(pid: int) -> list[ProcessMetrics]:
    """Return the root first, followed by its descendants. Missing metrics are None."""
    if os.name == "nt":
        processes, enrich = _windows_processes()
    elif sys.platform.startswith("linux"):
        processes, enrich = _linux_processes()
    elif sys.platform == "darwin":
        processes, enrich = _macos_processes()
    else:
        raise NotImplementedError(f"Process metrics are unavailable on {sys.platform}")
    if pid not in processes:
        raise ProcessLookupError(f"Process {pid} has exited or is inaccessible")
    selected = [pid]
    seen = {pid}
    for parent in selected:
        for child in processes.values():
            if child.parent == parent and child.pid not in seen:
                selected.append(child.pid)
                seen.add(child.pid)
    items = [processes[p] for p in selected]
    for item in items:
        enrich(item)
    return items


def gpu_metrics(pids: set[int]) -> dict[int, dict[str, float]]:
    """Read Windows GPU performance counters when available; otherwise return no values."""
    if os.name != "nt":
        return {}
    counters = [
        r"\GPU Process Memory(*)\Dedicated Usage",
        r"\GPU Process Memory(*)\Shared Usage",
        r"\GPU Engine(*)\Utilization Percentage",
    ]
    try:
        proc = subprocess.run(["typeperf", *counters, "-sc", "2", "-si", "1"],
                              stdin=subprocess.DEVNULL, capture_output=True, text=True, errors="replace", timeout=15)
        if proc.returncode:
            return {}
        return _parse_gpu_csv(proc.stdout, pids)
    except (OSError, subprocess.TimeoutExpired):
        return {}


def _parse_gpu_csv(output: str, pids: set[int]) -> dict[int, dict[str, float]]:
    """Ignore typeperf status text and use the last complete counter sample."""
    rows = list(csv.reader(output.splitlines()))
    header_index = next((i for i, row in enumerate(rows)
                         if any(re.search(r"\(pid_\d+_", col, re.IGNORECASE) for col in row)), None)
    if header_index is None:
        return {}
    header = rows[header_index]
    values = next((row for row in reversed(rows[header_index + 1:]) if len(row) == len(header)), None)
    if values is None:
        return {}
    result: dict[int, dict[str, float]] = {}
    for column, value in zip(header, values):
        match = re.search(r"\(pid_(\d+)_", column, re.IGNORECASE)
        if not match or int(match.group(1)) not in pids:
            continue
        suffix = column.rsplit("\\", 1)[-1].lower()
        key = {"dedicated usage": "gpu_dedicated_bytes", "shared usage": "gpu_shared_bytes",
               "utilization percentage": "gpu_utilization"}.get(suffix)
        if key:
            try:
                number = float(value)
                result.setdefault(int(match.group(1)), {}).setdefault(key, 0.0)
                result[int(match.group(1))][key] += number
            except ValueError:
                continue
    return result


def sample_tree(pid: int, seconds: float, *, gpu: bool = True) -> list[dict]:
    """Sample CPU over a wall-clock interval and collect the final memory snapshot."""
    if seconds <= 0:
        raise ValueError("sample duration must be positive")
    start = time.monotonic()
    before = {p.pid: p.cpu_seconds for p in process_tree(pid)}
    time.sleep(seconds)
    after = process_tree(pid)
    elapsed = time.monotonic() - start
    graphics = gpu_metrics({p.pid for p in after}) if gpu else {}
    rows = []
    for process in after:
        delta = None
        if process.cpu_seconds is not None and before.get(process.pid) is not None:
            delta = max(0.0, process.cpu_seconds - before[process.pid]) / elapsed * 100
        rows.append({
            "pid": process.pid, "parent": process.parent, "name": process.name,
            "cpu_percent_one_core": delta, "resident_bytes": process.resident_bytes,
            "private_bytes": process.private_bytes, "peak_resident_bytes": process.peak_resident_bytes,
            "virtual_bytes": process.virtual_bytes, "threads": process.threads, "handles": process.handles,
            "gpu_dedicated_bytes": graphics.get(process.pid, {}).get("gpu_dedicated_bytes"),
            "gpu_shared_bytes": graphics.get(process.pid, {}).get("gpu_shared_bytes"),
            "gpu_utilization": graphics.get(process.pid, {}).get("gpu_utilization"),
        })
    return rows

# Copyright (C) 2026 Kiam Mota
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Validate Linux release downloads in temporary profiles and an isolated X server."""

import argparse
import array
import ctypes
import math
import os
import shutil
import socket
import struct
import subprocess
import sys
import tarfile
import tempfile
import time
import wave
from pathlib import Path, PurePosixPath

from eng.scripts.common.control import Control
from eng.scripts.common.process import ROOT, capture, start_process, stop_tree
from eng.scripts.package.appimage import desktop_entry, is_excluded_library
from eng.scripts.release.names import published


def make_project(directory, sample=None):
    """Make a small FLP with a supplied sample or a deterministic reference tone."""
    directory.mkdir(parents=True, exist_ok=True)
    if sample is None:
        sample = directory / "tone.wav"
        with wave.open(str(sample), "wb") as output:
            output.setparams((1, 2, 44100, 0, "NONE", "not compressed"))
            output.writeframes(b"".join(struct.pack("<h", round(12000 * math.sin(2 * math.pi * 440 * i / 44100)))
                                        for i in range(22050)))
    elif not sample.is_file():
        raise ValueError(f"Sample does not exist: {sample}")

    def u8(event, value):
        return bytes([event, value])

    def u16(event, value):
        return bytes([event]) + struct.pack("<H", value)

    def u32(event, value):
        return bytes([event]) + struct.pack("<I", value)

    def variable(event, data):
        size = len(data)
        prefix = bytearray([event])
        while size >= 128:
            prefix.append((size & 127) | 128)
            size >>= 7
        prefix.append(size)
        return bytes(prefix) + data

    note = bytearray(24)
    struct.pack_into("<IHHIIHH", note, 0, 0, 0x4000, 0, 48, 60, 0, 0)
    note[16:24] = bytes([120, 0, 64, 0, 64, 100, 128, 128])
    clip = bytearray(88)
    struct.pack_into("<IHHIHH", clip, 0, 0, 0x5000, 0x5001, 96, 499, 0)
    struct.pack_into("<II", clip, 24, 0xffffffff, 0xffffffff)
    path = (str(sample.resolve()) + "\0").encode("utf-16le")
    events = (variable(199, b"26.2.0.1000\0") + u32(156, 120000) + u16(67, 1) + u8(9, 1)
              + u16(65, 1) + variable(224, note) + u16(64, 0) + u8(21, 0) + u8(0, 1)
              + variable(196, path) + u8(51, 0) + u16(99, 0) + variable(233, clip) + u8(47, 0))
    project = directory / "fixture.flp"
    project.write_bytes(b"FLhd" + struct.pack("<IHHH", 6, 0, 1, 96)
                        + b"FLdt" + struct.pack("<I", len(events)) + events)
    return project.resolve()


_WINDOWS_DEVICES = {"CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"} | {
    prefix + number for prefix in ("COM", "LPT") for number in "123456789¹²³"
}


def _archive_path(name):
    """Return a portable tar path, or None for an unsafe member name."""
    path = PurePosixPath(name)
    if not path.parts or path.is_absolute() or ".." in path.parts:
        return None
    for part in path.parts:
        if (part.endswith((".", " ")) or part.split(".", 1)[0].rstrip(" ").upper() in _WINDOWS_DEVICES
                or any(ord(char) < 32 or char in '\\:<>"|?*' for char in part)):
            return None
    return path


def files_equal(first, second):
    """Compare current file contents without caching filesystem metadata."""
    if first.stat().st_size != second.stat().st_size:
        return False
    with first.open("rb") as a, second.open("rb") as b:
        while True:
            chunk = a.read(1024 * 1024)
            if chunk != b.read(1024 * 1024):
                return False
            if not chunk:
                return True


def extract_archive(archive, destination):
    """Extract only regular files and directories inside the destination."""
    destination.mkdir(parents=True, exist_ok=True)
    root = destination.resolve()
    with tarfile.open(archive, "r:gz") as stream:
        members = stream.getmembers()
        for member in members:
            # Tar names always use POSIX syntax, including when checked on Windows.
            path = _archive_path(member.name)
            if (path is None or not (member.isfile() or member.isdir())
                    or not root.joinpath(*path.parts).resolve().is_relative_to(root)):
                raise ValueError(f"Unsafe archive entry: {member.name}")
        stream.extractall(destination, members=members)
    binaries = list(destination.glob("*/bin/haze"))
    if len(binaries) != 1 or not binaries[0].is_file():
        raise ValueError("Expected one bin/haze in the Linux archive")
    return binaries[0]


def read_float_wave(path):
    """Read Haze's little-endian stereo IEEE float WAV, including unknown chunks."""
    data = Path(path).read_bytes()
    if len(data) < 12 or data[:4] != b"RIFF" or data[8:12] != b"WAVE":
        raise ValueError(f"Invalid WAV: {path}")
    fmt = samples = None
    offset = 12
    while offset + 8 <= len(data):
        kind, size = struct.unpack_from("<4sI", data, offset)
        offset += 8
        if offset + size > len(data):
            raise ValueError(f"Truncated WAV chunk in {path}")
        chunk = data[offset:offset + size]
        if kind == b"fmt ":
            if size < 16:
                raise ValueError(f"Invalid WAV format in {path}")
            fmt = struct.unpack_from("<HHIIHH", chunk)
        elif kind == b"data":
            samples = chunk
        offset += size + (size & 1)
    if not fmt or fmt[:3] != (3, 2, 44100) or fmt[5] != 32 or samples is None or len(samples) % 8:
        raise ValueError(f"Expected stereo 44.1 kHz float32 WAV in {path}, got {fmt}")
    values = array.array("f")
    values.frombytes(samples)
    if sys.byteorder != "little":
        values.byteswap()
    if not values or not all(math.isfinite(value) for value in values):
        raise ValueError(f"Empty or non-finite audio in {path}")
    return values


def compare_audio(reference, candidate, tolerance=1e-6):
    expected, actual = read_float_wave(reference), read_float_wave(candidate)
    if len(expected) != len(actual):
        raise ValueError(f"Audio length differs: {len(expected)} vs {len(actual)} samples")
    peak = max(abs(value) for value in expected)
    if peak < 0.01:
        raise ValueError(f"Reference audio is silent or too quiet (peak {peak:g})")
    error = max(abs(a - b) for a, b in zip(expected, actual))
    if error > tolerance:
        raise ValueError(f"Audio differs from reference (max error {error:g}, limit {tolerance:g})")
    return error


def check_reference_tone(rendered, sample):
    """Check the dry render against the known source PCM, independently of Haze."""
    output = read_float_wave(rendered)
    with wave.open(str(sample), "rb") as source:
        if (source.getnchannels(), source.getsampwidth(), source.getframerate()) != (1, 2, 44100):
            raise ValueError("Unexpected reference tone format")
        pcm = array.array("h")
        pcm.frombytes(source.readframes(source.getnframes()))
        if sys.byteorder != "little":
            pcm.byteswap()
    end = min(len(pcm), len(output) // 2, 20000)
    if end < 16000:
        raise ValueError("The reference render is too short")
    # Exclude the clip edges, where the sampler may apply a short fade.
    for channel in range(2):
        x = [pcm[i] / 32768 for i in range(1024, end)]
        y = [output[2 * i + channel] for i in range(1024, end)]
        xx = sum(v * v for v in x)
        yy = sum(v * v for v in y)
        xy = sum(a * b for a, b in zip(x, y))
        if not xx:
            raise ValueError("The reference tone is silent")
        gain = xy / xx
        correlation = xy / math.sqrt(xx * yy) if yy else 0
        if not 0.1 <= gain <= 1.5 or correlation < 0.995:
            raise ValueError(f"Reference channel {channel} differs from the source tone "
                             f"(gain {gain:g}, correlation {correlation:g})")


def isolated_env(directory):
    directory.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ)
    for name in ("DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY", "DBUS_SESSION_BUS_ADDRESS", "PULSE_SERVER",
                 "PIPEWIRE_REMOTE", "JACK_DEFAULT_SERVER", "ALSA_CONFIG_PATH", "HAZE_FACTORY", "HAZE_GPU_ADAPTER",
                 "HAZE_GPU_BACKEND", "VK_DRIVER_FILES", "VK_ICD_FILENAMES", "VK_LAYER_PATH", "LD_PRELOAD",
                 "LD_LIBRARY_PATH"):
        env.pop(name, None)
    for name, folder in (("HOME", "home"), ("XDG_CONFIG_HOME", "config"), ("XDG_CACHE_HOME", "cache"),
                         ("XDG_RUNTIME_DIR", "runtime"), ("HAZE_USER_DIR", "profile"), ("TMPDIR", "tmp")):
        path = directory / folder
        path.mkdir(mode=0o700, exist_ok=True)
        env[name] = str(path.resolve())
    return env


def checked(command, *, cwd, env=None, timeout=120):
    result = capture([str(arg) for arg in command], cwd=cwd, env=env, timeout=timeout)
    if result.returncode:
        detail = (result.stderr + "\n" + result.stdout)[-6000:]
        raise RuntimeError(f"{command[0]} exited {result.returncode}: {detail}")
    return result.stdout + result.stderr


def check_ldd(binary, directory):
    output = checked(["ldd", binary], cwd=directory)
    if "not found" in output:
        raise RuntimeError(f"Unresolved dependencies for {binary}:\n{output}")


def check_appimage_libs(appdir):
    """Ensure system GPU drivers and core ABI libraries are never bundled inside the AppImage."""
    lib_dir = appdir / "usr/lib"
    if not lib_dir.is_dir():
        return
    forbidden = [path.name for path in sorted(lib_dir.iterdir()) if is_excluded_library(path.name)]
    if forbidden:
        raise ValueError(f"AppImage bundled excluded system or driver libraries: {', '.join(forbidden)}")


def check_runtime_assets(source, destination):
    """Verify every runtime resource survived packaging at its relative path."""
    source, destination = Path(source), Path(destination)
    if not destination.is_dir():
        raise ValueError(f"Runtime resource directory missing: {destination}")
    if not source.exists():
        return
    if not source.is_dir():
        raise ValueError(f"Runtime resource directory missing or invalid: {source} -> {destination}")
    for original in source.rglob("*"):
        relative = original.relative_to(source)
        packaged = destination / relative
        if original.is_dir() and not packaged.is_dir():
            raise ValueError(f"Missing packaged resource directory: {relative}")
        if original.is_file() and (not packaged.is_file() or not files_equal(original, packaged)):
            raise ValueError(f"Missing or changed packaged resource: {relative}")


def kit_category_groups(source):
    """Group playable paths by browser category, including empty categories."""
    import json
    from eng.scripts.assets.bwb_review import BROWSE_CATEGORIES

    manifest = json.loads((source / "manifest.json").read_text(encoding="utf-8"))
    groups = {category: [] for category in BROWSE_CATEGORIES}
    any_manifest_file = False
    for item in manifest["samples"]:
        category = item.get("browse_category", item["category"])
        if category not in groups or item["category"] not in groups:
            raise ValueError(f"Unknown kit category: {category}")
        candidate = source / item["path"]
        if candidate.is_file():
            any_manifest_file = True
            groups[category].append(candidate)
    if manifest["samples"] and not any_manifest_file:
        for category in BROWSE_CATEGORIES:
            folder = source / category
            if folder.is_dir():
                groups[category].extend(sorted(folder.glob("*.wav")))
    return groups


def audible_kit_sample(path):
    """Check for a playback-test level in any PCM frame."""
    with wave.open(str(path), "rb") as audio:
        width = audio.getsampwidth()
        if width not in (1, 2, 3, 4):
            raise ValueError(f"Unsupported kit sample width: {path}")
        scale = 1 << (8 * width - 1)
        for frames in iter(lambda: audio.readframes(8192), b""):
            if width == 1:
                if any(abs(value - 128) / scale >= 0.1 for value in frames):
                    return True
            elif any(abs(int.from_bytes(frames[i:i + width], "little", signed=True)) / scale >= 0.1
                     for i in range(0, len(frames), width)):
                return True
    return False


def kit_examples(source, groups=None):
    """Choose an audible PCM example for every populated browser category."""
    groups = kit_category_groups(source) if groups is None else groups
    if not any(groups.values()):
        raise ValueError("Kit contains no samples")
    examples = {}
    for category, paths in groups.items():
        for path in paths:
            if audible_kit_sample(path):
                examples[category] = path
                break
    missing = [category for category, paths in groups.items() if paths and category not in examples]
    if missing:
        raise ValueError(f"No audible kit example for {missing}")
    return examples


def check_kit_audio(reference, packages, work):
    """Render each category from the installed resources and compare with the source."""
    source = ROOT / "assets/haze-kits/essentials"
    groups = kit_category_groups(source)
    examples = kit_examples(source, groups)
    empty = [category for category, paths in groups.items() if not paths]
    if empty:
        print(f"SKIP empty kit categories: {', '.join(empty)}", flush=True)
    for category, sample in examples.items():
        folder = work / category
        project = make_project(folder / "source", sample)
        expected = folder / "reference.wav"
        render(reference, project, expected, folder / "reference-env")
        for label, binary, resources, appimage in packages:
            installed = resources / sample.relative_to(source)
            project = make_project(folder / label, installed)
            output = folder / f"{label}.wav"
            render(binary, project, output, folder / f"{label}-env", appimage=appimage)
            compare_audio(expected, output)
    print(f"Haze Kits Essentials: {len(examples)} categories rendered from each package", flush=True)


def check_desktop(prefix, source, version, channel, *, appdir=None):
    """Check the desktop launcher and icon at the paths used by Linux desktops."""
    icon, name = ("haze-nightly", "Haze Nightly") if channel == "nightly" else ("haze", "Haze")
    expected = desktop_entry((source / "haze.desktop").read_text(encoding="utf-8"), version, name, icon)
    desktop = prefix / f"share/applications/{icon}.desktop"
    image = prefix / f"share/icons/hicolor/256x256/apps/{icon}.png"
    original = source / "haze-desktop.png"
    if not desktop.is_file() or desktop.read_text(encoding="utf-8") != expected:
        raise ValueError(f"Missing or changed desktop entry: {desktop}")
    if not image.is_file() or not files_equal(original, image):
        raise ValueError(f"Missing or changed desktop icon: {image}")
    if not image.read_bytes().startswith(b"\x89PNG\r\n\x1a\n"):
        raise ValueError(f"Invalid desktop icon: {image}")
    if appdir:
        root_entry, root_icon, dir_icon = appdir / f"{icon}.desktop", appdir / f"{icon}.png", appdir / ".DirIcon"
        if not root_entry.is_file() or root_entry.read_text(encoding="utf-8") != expected:
            raise ValueError(f"Missing or changed AppImage desktop entry: {root_entry}")
        for path in (root_icon, dir_icon):
            if not path.is_file() or not files_equal(original, path):
                raise ValueError(f"Missing or changed AppImage icon: {path}")


def check_licenses(source, destination):
    for name in ("LICENSE", "THIRD-PARTY-NOTICES.txt"):
        packaged = destination / name
        if not packaged.is_file() or not files_equal(source / name, packaged):
            raise ValueError(f"Missing or changed packaged license: {packaged}")


def render(binary, project, output, directory, *, appimage=False):
    env = isolated_env(directory)
    if appimage:
        env["APPIMAGE_EXTRACT_AND_RUN"] = "1"
    checked([binary, "--render", project, output, "--builtin-only", "--seconds", "1"],
            cwd=directory, env=env, timeout=180)
    if not output.is_file():
        raise RuntimeError(f"Render did not produce {output}")


def save_native_project(binary, project, directory):
    """Save the imported fixture as a native project for a clean graphical close."""
    env = isolated_env(directory)
    sock_path = directory / "control.sock"
    target = directory / "fixture.hz"
    with (directory / "convert.log").open("w+") as log:
        process = start_process([str(binary), "--serve", str(sock_path), str(project)], cwd=directory,
                                env=env, stdout=log, stderr=subprocess.STDOUT)
        try:
            deadline = time.monotonic() + 60
            while time.monotonic() < deadline:
                if process.poll() is not None:
                    raise RuntimeError(f"Project conversion exited with {process.returncode}")
                try:
                    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as sock:
                        sock.settimeout(min(5, max(0.1, deadline - time.monotonic())))
                        sock.connect(str(sock_path))
                        with Control(sock) as control:
                            control.call(1, "hello", name="package validation")
                            state = control.call(2, "state")
                            if state.get("file") and Path(state["file"]).resolve() == project.resolve():
                                control.call(3, "save", path=str(target))
                                if not target.is_file():
                                    raise RuntimeError("Native project was not saved")
                                return target
                except (FileNotFoundError, ConnectionRefusedError):
                    pass
                time.sleep(0.2)
            raise TimeoutError("Imported project was not ready for saving")
        except (OSError, RuntimeError, TimeoutError) as error:
            log.flush()
            log.seek(0)
            raise RuntimeError(f"{error}\n{log.read()[-6000:]}") from error
        finally:
            # --serve runs until stopped; this is the test's own conversion process.
            stop_tree(process)


# Xlib is used only against the private display created by xvfb-run.
def close_haze_window():
    x = ctypes.CDLL("libX11.so.6")
    ptr, xid = ctypes.c_void_p, ctypes.c_ulong
    x.XOpenDisplay.argtypes, x.XOpenDisplay.restype = [ctypes.c_char_p], ptr
    x.XDefaultRootWindow.argtypes, x.XDefaultRootWindow.restype = [ptr], xid
    x.XQueryTree.argtypes = [ptr, xid, ctypes.POINTER(xid), ctypes.POINTER(xid),
                             ctypes.POINTER(ctypes.POINTER(xid)), ctypes.POINTER(ctypes.c_uint)]
    x.XFetchName.argtypes = [ptr, xid, ctypes.POINTER(ctypes.c_char_p)]
    x.XGetGeometry.argtypes = [ptr, xid, ctypes.POINTER(xid), ctypes.POINTER(ctypes.c_int),
                               ctypes.POINTER(ctypes.c_int), ctypes.POINTER(ctypes.c_uint),
                               ctypes.POINTER(ctypes.c_uint), ctypes.POINTER(ctypes.c_uint),
                               ctypes.POINTER(ctypes.c_uint)]
    x.XFree.argtypes = [ptr]
    x.XInternAtom.argtypes, x.XInternAtom.restype = [ptr, ctypes.c_char_p, ctypes.c_int], xid
    x.XSendEvent.argtypes = [ptr, xid, ctypes.c_int, ctypes.c_long, ptr]
    x.XFlush.argtypes = [ptr]
    x.XCloseDisplay.argtypes = [ptr]

    class ClientData(ctypes.Union):
        _fields_ = [("b", ctypes.c_char * 20), ("s", ctypes.c_short * 10), ("l", ctypes.c_long * 5)]

    class ClientMessage(ctypes.Structure):
        _fields_ = [("type", ctypes.c_int), ("serial", xid), ("send_event", ctypes.c_int),
                    ("display", ptr), ("window", xid), ("message_type", xid),
                    ("format", ctypes.c_int), ("data", ClientData)]

    class Event(ctypes.Union):
        _fields_ = [("client", ClientMessage), ("pad", ctypes.c_long * 24)]

    display = x.XOpenDisplay(None)
    if not display:
        raise RuntimeError("Cannot open the isolated X display")
    try:
        root, parent, count = xid(), xid(), ctypes.c_uint()
        children = ctypes.POINTER(xid)()
        if not x.XQueryTree(display, x.XDefaultRootWindow(display), ctypes.byref(root), ctypes.byref(parent),
                            ctypes.byref(children), ctypes.byref(count)):
            raise RuntimeError("Cannot query the isolated X display")
        try:
            candidates = []
            for i in range(count.value):
                window = children[i]
                name = ctypes.c_char_p()
                if x.XFetchName(display, window, ctypes.byref(name)) and name.value:
                    title = name.value.decode("utf-8", "replace")
                    x.XFree(ctypes.cast(name, ptr))
                    if title == "Haze" or title.startswith("Haze "):
                        geo_root, pos_x, pos_y = xid(), ctypes.c_int(), ctypes.c_int()
                        width, height, border, depth = (ctypes.c_uint() for _ in range(4))
                        if x.XGetGeometry(display, window, ctypes.byref(geo_root), ctypes.byref(pos_x),
                                          ctypes.byref(pos_y), ctypes.byref(width), ctypes.byref(height),
                                          ctypes.byref(border), ctypes.byref(depth)):
                            candidates.append((width.value * height.value, window))
            if candidates:
                _, window = max(candidates)
                event = Event()
                event.client.type = 33  # ClientMessage
                event.client.display = display
                event.client.window = window
                event.client.message_type = x.XInternAtom(display, b"WM_PROTOCOLS", 0)
                event.client.format = 32
                event.client.data.l[0] = x.XInternAtom(display, b"WM_DELETE_WINDOW", 0)
                x.XSendEvent(display, window, 0, 0, ctypes.byref(event))
                x.XFlush(display)
                return
        finally:
            if children:
                x.XFree(children)
        raise RuntimeError("No Haze main window appeared on the isolated display")
    finally:
        x.XCloseDisplay(display)


def window_check(binary, project, directory, appimage):
    """Run inside xvfb-run, verify the project in the UI, and request a normal window close."""
    directory.mkdir(parents=True, exist_ok=True)
    display = os.environ.get("DISPLAY")
    authority = os.environ.get("XAUTHORITY")
    env = isolated_env(directory)
    if not display:
        raise RuntimeError("Window check requires an isolated X display")
    env["DISPLAY"] = display
    if authority:
        env["XAUTHORITY"] = authority
    env["WINIT_UNIX_BACKEND"] = "x11"
    env["LIBGL_ALWAYS_SOFTWARE"] = "1"
    drivers = sorted(Path("/usr/share/vulkan/icd.d").glob("lvp_icd*.json"))
    if not drivers:
        raise RuntimeError("Mesa's software Vulkan driver is required for the isolated window check")
    env["VK_DRIVER_FILES"] = str(drivers[0])
    env["VK_ICD_FILENAMES"] = str(drivers[0])
    env["HAZE_GPU_BACKEND"] = "vulkan"
    if appimage:
        env["APPIMAGE_EXTRACT_AND_RUN"] = "1"
    sock_path = directory / "control.sock"
    with (directory / "window.log").open("w+") as log:
        process = start_process([str(binary), "--control", str(sock_path), "--control-level", "read", str(project)],
                                cwd=directory, env=env, stdout=log, stderr=subprocess.STDOUT)
        try:
            deadline = time.monotonic() + 90
            state = None
            while time.monotonic() < deadline:
                if process.poll() is not None:
                    raise RuntimeError(f"Window exited early ({process.returncode})")
                try:
                    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as sock:
                        sock.settimeout(min(5, max(0.1, deadline - time.monotonic())))
                        sock.connect(str(sock_path))
                        # Control owns and closes the connected socket.
                        with Control(sock) as control:
                            control.call(1, "hello", name="package validation")
                            state = control.call(2, "state")
                    if state and state.get("file") and Path(state["file"]).resolve() == project.resolve():
                        break
                except (FileNotFoundError, ConnectionRefusedError):
                    pass
                time.sleep(0.2)
            else:
                raise TimeoutError(f"Project was not opened in the graphical application: {state}")
            close_haze_window()
            if process.wait(timeout=20) != 0:
                raise RuntimeError(f"Window exited with {process.returncode}")
        except (OSError, RuntimeError, TimeoutError, subprocess.TimeoutExpired) as error:
            log.flush()
            log.seek(0)
            raise RuntimeError(f"{error}\n{log.read()[-6000:]}") from error
        finally:
            # Also clean up an owned child if the AppImage wrapper exited early.
            stop_tree(process)


def validate(directory, version, channel, reference):
    names = published(channel, version)["linux-x86_64"]
    directory = directory.resolve(strict=True)
    reference = reference.resolve(strict=True)
    image = directory / names["program"]
    archive = directory / names["archive"]
    for path in (image, archive):
        if not path.is_file():
            raise ValueError(f"Missing Linux package: {path}")
    for tool in ("ldd", "xvfb-run"):
        if not shutil.which(tool):
            raise RuntimeError(f"Required Linux validation tool not found: {tool}")

    with tempfile.TemporaryDirectory(prefix="hz-validate-") as temporary:
        work = Path(temporary)
        imported = make_project(work / "project")
        project = save_native_project(reference, imported, work / "convert-env")
        image_copy = work / "package.AppImage"
        shutil.copy2(image, image_copy)
        image_copy.chmod(0o755)
        extraction = work / "image"
        extraction.mkdir()
        checked([image_copy, "--appimage-extract"], cwd=extraction, env=isolated_env(work / "extract-env"), timeout=180)
        image_binary = extraction / "squashfs-root/usr/bin/haze"
        if not image_binary.is_file() or not (extraction / "squashfs-root/AppRun").exists():
            raise ValueError("AppImage did not contain usr/bin/haze and AppRun")
        tar_binary = extract_archive(archive, work / "tar")
        for binary in (reference, image_binary, tar_binary):
            check_ldd(binary, work)
        appdir = extraction / "squashfs-root"
        check_appimage_libs(appdir)
        if not (appdir / "usr/lib").is_dir():
            if not files_equal(reference, image_binary):
                raise ValueError(f"Packaged binary differs from the release build: {image_binary}")
        if not files_equal(reference, tar_binary):
            raise ValueError(f"Packaged binary differs from the release build: {tar_binary}")
        prefix = tar_binary.parent.parent
        desktop_source = ROOT / "crates/ui/app/assets"
        check_desktop(appdir / "usr", desktop_source, version, channel, appdir=appdir)
        check_desktop(prefix, desktop_source, version, channel)
        check_licenses(ROOT, appdir / "usr/share/licenses/haze")
        check_licenses(ROOT, prefix)
        check_runtime_assets(ROOT / "assets", appdir / "usr/share/haze")
        check_runtime_assets(ROOT / "assets", prefix / "share/haze")
        check_kit_audio(reference, [
            ("appimage", image_copy, appdir / "usr/share/haze/haze-kits/essentials", True),
            ("tar", tar_binary, prefix / "share/haze/haze-kits/essentials", False),
        ], work / "kit-audio")
        reference_wav = work / "reference.wav"
        render(reference, project, reference_wav, work / "reference-env")
        check_reference_tone(reference_wav, imported.parent / "tone.wav")
        for label, binary, is_image in (("appimage", image_copy, True), ("tar", tar_binary, False)):
            output = work / f"{label}.wav"
            render(binary, project, output, work / f"{label}-render-env", appimage=is_image)
            error = compare_audio(reference_wav, output)
            print(f"{label}: extracted, dependencies resolved, audio max error {error:g}", flush=True)
            # Each invocation receives a fresh X server and a fresh application profile.
            env = dict(os.environ)
            for key in ("DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY"):
                env.pop(key, None)
            command = ["xvfb-run", "-a", "-s", "-screen 0 1280x800x24", sys.executable,
                       "-m", "eng.scripts.package.linux_validate", "--window-check",
                       str(binary), str(project), str(work / f"{label}-window-env"), str(int(is_image))]
            checked(command, cwd=ROOT, env=env, timeout=150)
            print(f"{label}: project opened and window closed under Xvfb", flush=True)


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--window-check", nargs=4, metavar=("BINARY", "PROJECT", "DIRECTORY", "APPIMAGE"),
                        help=argparse.SUPPRESS)
    parser.add_argument("--directory", type=Path)
    parser.add_argument("--version")
    parser.add_argument("--channel", choices=("stable", "nightly"))
    parser.add_argument("--reference", type=Path)
    args = parser.parse_args(argv)
    try:
        if args.window_check:
            binary, project, directory, image = args.window_check
            window_check(Path(binary), Path(project), Path(directory), image == "1")
        else:
            if not all((args.directory, args.version, args.channel, args.reference)):
                parser.error("--directory, --version, --channel and --reference are required")
            validate(args.directory, args.version, args.channel, args.reference)
        return 0
    except (OSError, ValueError, RuntimeError, TimeoutError, subprocess.TimeoutExpired, tarfile.TarError) as error:
        print(f"Linux package validation failed: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())

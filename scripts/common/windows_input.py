# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
# This file is part of Haze.

"""Windows-only input for an explicitly authorized, dedicated test desktop."""

import os
import time


class WindowsInput:
    def __init__(self):
        if os.name != "nt":
            raise OSError("Interactive input is available only on Windows")
        import ctypes as c
        from ctypes import wintypes as w

        self.c, self.w = c, w
        self.user = c.WinDLL("user32", use_last_error=True)
        u = self.user
        self.callback = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
        u.EnumWindows.argtypes = [self.callback, w.LPARAM]
        u.GetWindowThreadProcessId.argtypes = [w.HWND, c.POINTER(w.DWORD)]
        u.GetWindowTextW.argtypes = [w.HWND, w.LPWSTR, c.c_int]
        u.GetWindowRect.argtypes = [w.HWND, c.POINTER(w.RECT)]
        u.IsWindowVisible.argtypes = [w.HWND]
        u.GetForegroundWindow.restype = w.HWND
        u.SetForegroundWindow.argtypes = [w.HWND]
        u.SetWindowPos.argtypes = [w.HWND, w.HWND, c.c_int, c.c_int, c.c_int, c.c_int, w.UINT]
        u.ClientToScreen.argtypes = [w.HWND, c.POINTER(w.POINT)]
        u.SetCursorPos.argtypes = [c.c_int, c.c_int]
        u.GetCursorPos.argtypes = [c.POINTER(w.POINT)]
        u.WindowFromPoint.argtypes = [w.POINT]
        u.WindowFromPoint.restype = w.HWND
        u.GetAncestor.argtypes = [w.HWND, w.UINT]
        u.GetAncestor.restype = w.HWND
        u.keybd_event.argtypes = [w.BYTE, w.BYTE, w.DWORD, c.c_size_t]
        u.mouse_event.argtypes = [w.DWORD, w.DWORD, w.DWORD, w.DWORD, c.c_size_t]

    def windows(self, pid):
        c, w, u = self.c, self.w, self.user
        found = []

        @self.callback
        def visit(hwnd, _):
            owner = w.DWORD()
            u.GetWindowThreadProcessId(hwnd, c.byref(owner))
            if owner.value == pid and u.IsWindowVisible(hwnd):
                title = c.create_unicode_buffer(512)
                u.GetWindowTextW(hwnd, title, len(title))
                rect = w.RECT()
                if u.GetWindowRect(hwnd, c.byref(rect)):
                    found.append({"handle": hwnd, "title": title.value,
                                  "area": max(0, rect.right - rect.left) * max(0, rect.bottom - rect.top)})
            return True

        if not u.EnumWindows(visit, 0):
            raise c.WinError(c.get_last_error())
        return found

    def wait_for_window(self, pid, process, timeout=15):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if process.poll() is not None:
                raise RuntimeError("Haze exited before its window was created")
            windows = self.windows(pid)
            if windows:
                return max(windows, key=lambda window: window["area"])["handle"], windows
            time.sleep(.1)
        raise TimeoutError("Haze did not create a visible window")

    def activate(self, hwnd):
        self.user.SetForegroundWindow(hwnd)
        self.ensure_focus(hwnd)

    def ensure_focus(self, hwnd):
        if self.user.GetForegroundWindow() != hwnd:
            raise RuntimeError("Haze lost focus. Stopping interactive input")

    def ensure_pointer(self, hwnd):
        self.ensure_focus(hwnd)
        point = self.w.POINT()
        if not self.user.GetCursorPos(self.c.byref(point)):
            raise self.c.WinError(self.c.get_last_error())
        if self.user.GetAncestor(self.user.WindowFromPoint(point), 2) != hwnd:
            raise RuntimeError("Pointer left Haze. Stopping interactive input")

    def resize(self, hwnd, x, y, width, height):
        self.ensure_focus(hwnd)
        if not self.user.SetWindowPos(hwnd, None, x, y, width, height, 0x0040):
            raise self.c.WinError(self.c.get_last_error())

    def move(self, hwnd, x, y):
        self.ensure_focus(hwnd)
        point = self.w.POINT(x, y)
        if not self.user.ClientToScreen(hwnd, self.c.byref(point)):
            raise self.c.WinError(self.c.get_last_error())
        at = self.user.WindowFromPoint(point)
        if self.user.GetAncestor(at, 2) != hwnd:
            raise RuntimeError("Target position is covered by another window")
        if not self.user.SetCursorPos(point.x, point.y):
            raise self.c.WinError(self.c.get_last_error())

    def key(self, hwnd, key):
        self.ensure_focus(hwnd)
        self.user.keybd_event(key, 0, 0, 0)
        try:
            pass
        finally:
            self.user.keybd_event(key, 0, 2, 0)

    def click(self, hwnd):
        self.ensure_pointer(hwnd)
        self.user.mouse_event(2, 0, 0, 0, 0)
        try:
            pass
        finally:
            self.user.mouse_event(4, 0, 0, 0, 0)

    def scroll(self, hwnd, control=False):
        self.ensure_pointer(hwnd)
        if control:
            self.user.keybd_event(0x11, 0, 0, 0)
        try:
            self.user.mouse_event(0x0800, 0, 0, 120, 0)
        finally:
            if control:
                self.user.keybd_event(0x11, 0, 2, 0)

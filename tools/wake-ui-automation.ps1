# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later

[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Executable,
    [string]$Project,
    [string]$Output = 'wake-ui-automation',
    [int]$DurationSeconds = 12,
    [ValidateSet('keyboard','mouse','scroll','resize','all')]
    [string]$Scenario = 'all'
)

$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath $Executable).Path
$argument = $null
if ($Project) {
    $argument = @("`"$(Resolve-Path -LiteralPath $Project).Path`"")
}
$root = New-Item -ItemType Directory -Path $Output -Force
$frames = Join-Path $root.FullName 'frames.log'

Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Collections.Generic;
public static class HazeAutomation {
    public sealed class WindowInfo {
        public long Handle { get; set; }
        public string Title { get; set; }
    }
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hWnd, IntPtr hWndInsertAfter, int X, int Y, int cx, int cy, uint uFlags);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int X, int Y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint dwFlags, int dx, int dy, uint dwData, UIntPtr dwExtraInfo);
    [DllImport("user32.dll")] public static extern void keybd_event(byte bVk, byte bScan, uint dwFlags, UIntPtr dwExtraInfo);
    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);
    [DllImport("user32.dll")] public static extern int GetWindowText(IntPtr hWnd, System.Text.StringBuilder lpString, int nMaxCount);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);
    public static WindowInfo[] FindWindows(uint processId) {
        var windows = new List<WindowInfo>();
        EnumWindows(delegate(IntPtr hWnd, IntPtr lParam) {
            uint owner;
            GetWindowThreadProcessId(hWnd, out owner);
            if (owner == processId) {
                var title = new System.Text.StringBuilder(512);
                GetWindowText(hWnd, title, title.Capacity);
                windows.Add(new WindowInfo { Handle = hWnd.ToInt64(), Title = title.ToString() });
            }
            return true;
        }, IntPtr.Zero);
        return windows.ToArray();
    }
}
'@

$oldFrames = $env:OS_FRAMES
$env:OS_FRAMES = $frames
$process = if ($argument) {
    Start-Process -FilePath $exe -ArgumentList $argument -PassThru
} else {
    Start-Process -FilePath $exe -PassThru
}
try {
    Start-Sleep -Seconds 5
    $hwnd = $process.MainWindowHandle
    if ($hwnd -eq [IntPtr]::Zero) { throw 'Haze main window was not created' }
    [void][HazeAutomation]::SetForegroundWindow($hwnd)
    $ownedWindows = [HazeAutomation]::FindWindows([uint32]$process.Id)
    $ownedWindows | Export-Csv -LiteralPath (Join-Path $root.FullName 'windows.csv')
    [void][HazeAutomation]::SetWindowPos($hwnd, [IntPtr]::Zero, 80, 80, 1280, 800, 0x0040)
    Start-Sleep -Milliseconds 300
    if ($Scenario -in @('keyboard','all')) {
        [HazeAutomation]::keybd_event(0x20, 0, 0, [UIntPtr]::Zero)
        [HazeAutomation]::keybd_event(0x20, 0, 0x0002, [UIntPtr]::Zero)
    }
    if ($Scenario -in @('mouse','all')) {
        [HazeAutomation]::SetCursorPos(420, 300)
        [HazeAutomation]::mouse_event(0x0002, 0, 0, 0, [UIntPtr]::Zero)
        [HazeAutomation]::mouse_event(0x0004, 0, 0, 0, [UIntPtr]::Zero)
    }
    if ($Scenario -in @('scroll','all')) {
        [HazeAutomation]::SetCursorPos(420, 300)
        [HazeAutomation]::mouse_event(0x0800, 0, 0, 120, [UIntPtr]::Zero)
    }
    if ($Scenario -in @('resize','all')) {
        [void][HazeAutomation]::SetWindowPos($hwnd, [IntPtr]::Zero, 100, 100, 1100, 720, 0x0040)
        Start-Sleep -Milliseconds 300
        [void][HazeAutomation]::SetWindowPos($hwnd, [IntPtr]::Zero, 80, 80, 1280, 800, 0x0040)
    }
    Start-Sleep -Seconds $DurationSeconds
} finally {
    if (-not $process.HasExited) {
        $process.CloseMainWindow() | Out-Null
        if (-not $process.WaitForExit(5000)) { Stop-Process -Id $process.Id -Force }
    }
    $env:OS_FRAMES = $oldFrames
}

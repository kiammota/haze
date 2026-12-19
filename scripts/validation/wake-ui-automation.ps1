# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
#requires -Version 7.0

[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Executable,
    [string]$Project,
    [string]$Output = 'wake-ui-automation',
    [int]$DurationSeconds = 12,
    [ValidateRange(1, 10000)][int]$Repetitions = 1,
    [ValidateSet('keyboard','mouse','scroll','resize','all')]
    [string]$Scenario = 'all'
)

. (Join-Path $PSScriptRoot '../common/process.ps1')
$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath $Executable).Path
$argument = $null
if ($Project) {
    $argument = @("`"$(Resolve-Path -LiteralPath $Project).Path`"")
}
$root = New-Item -ItemType Directory -Path $Output -Force
$frames = Join-Path $root.FullName 'frames.log'
$profile = New-Item -ItemType Directory -Path (Join-Path $root.FullName 'profile') -Force
$memory = Join-Path $root.FullName 'memory.csv'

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
$oldProfile = $env:HAZE_USER_DIR
$env:OS_FRAMES = $frames
$env:HAZE_USER_DIR = $profile.FullName
$process = $null
try {
    $process = if ($argument) {
        Start-Process -FilePath $exe -ArgumentList $argument -PassThru
    } else {
        Start-Process -FilePath $exe -PassThru
    }
    Start-Sleep -Seconds 5
    $hwnd = $process.MainWindowHandle
    if ($hwnd -eq [IntPtr]::Zero) { throw 'Haze main window was not created' }
    [void][HazeAutomation]::SetForegroundWindow($hwnd)
    $ownedWindows = [HazeAutomation]::FindWindows([uint32]$process.Id)
    $ownedWindows | Export-Csv -LiteralPath (Join-Path $root.FullName 'windows.csv')
    [void][HazeAutomation]::SetWindowPos($hwnd, [IntPtr]::Zero, 80, 80, 1280, 800, 0x0040)
    if ($Repetitions -eq 1) {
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
    } else {
        $process.Refresh()
        [pscustomobject]@{
            Phase = 'before_interactions'; Repetitions = $Repetitions; WorkingSetBytes = $process.WorkingSet64
            PrivateBytes = $process.PrivateMemorySize64; PeakWorkingSetBytes = $process.PeakWorkingSet64
            Threads = $process.Threads.Count; Handles = $process.HandleCount
        } | Export-Csv -LiteralPath $memory -NoTypeInformation
        for ($i = 0; $i -lt $Repetitions; $i++) {
            if ($Scenario -in @('keyboard','all')) {
                [HazeAutomation]::keybd_event(0x1B, 0, 0, [UIntPtr]::Zero)
                [HazeAutomation]::keybd_event(0x1B, 0, 0x0002, [UIntPtr]::Zero)
            }
            if ($Scenario -in @('mouse','all')) {
                [HazeAutomation]::SetCursorPos(360 + ($i % 80), 260 + ($i % 80))
            }
            if ($Scenario -in @('scroll','all')) {
                [HazeAutomation]::SetCursorPos(420, 300)
                [HazeAutomation]::mouse_event(0x0800, 0, 0, 120, [UIntPtr]::Zero)
                [HazeAutomation]::keybd_event(0x11, 0, 0, [UIntPtr]::Zero)
                [HazeAutomation]::mouse_event(0x0800, 0, 0, 120, [UIntPtr]::Zero)
                [HazeAutomation]::keybd_event(0x11, 0, 0x0002, [UIntPtr]::Zero)
            }
            if ($Scenario -in @('resize','all')) {
                if (($i % 2) -eq 0) {
                    [void][HazeAutomation]::SetWindowPos($hwnd, [IntPtr]::Zero, 100, 100, 1100, 720, 0x0040)
                } else {
                    [void][HazeAutomation]::SetWindowPos($hwnd, [IntPtr]::Zero, 80, 80, 1280, 800, 0x0040)
                }
            }
        }
        $process.Refresh()
        [pscustomobject]@{
            Phase = 'after_interactions'; Repetitions = $Repetitions; WorkingSetBytes = $process.WorkingSet64
            PrivateBytes = $process.PrivateMemorySize64; PeakWorkingSetBytes = $process.PeakWorkingSet64
            Threads = $process.Threads.Count; Handles = $process.HandleCount
        } | Export-Csv -LiteralPath $memory -NoTypeInformation -Append
        $checkpoints = @(10, 30, 60, 120)
        $elapsed = 0
        foreach ($checkpoint in $checkpoints) {
            if ($checkpoint -gt $DurationSeconds) { break }
            Start-Sleep -Seconds ($checkpoint - $elapsed)
            $elapsed = $checkpoint
            if ($process.HasExited) { throw "Haze exited before the ${checkpoint}s idle checkpoint" }
            $process.Refresh()
            [pscustomobject]@{
                Phase = "idle_${checkpoint}s"; Repetitions = $Repetitions; WorkingSetBytes = $process.WorkingSet64
                PrivateBytes = $process.PrivateMemorySize64; PeakWorkingSetBytes = $process.PeakWorkingSet64
                Threads = $process.Threads.Count; Handles = $process.HandleCount
            } | Export-Csv -LiteralPath $memory -NoTypeInformation -Append
        }
        if ($DurationSeconds -gt $elapsed) { Start-Sleep -Seconds ($DurationSeconds - $elapsed) }
    }
} finally {
    try { Stop-HazeProcess $process } finally {
        $env:OS_FRAMES = $oldFrames
        $env:HAZE_USER_DIR = $oldProfile
    }
}

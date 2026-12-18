# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later

[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Executable,
    [Parameter(Mandatory)][string]$Output,
    [string]$Project,
    [string]$SettingsSource,
    [int]$SettleSeconds = 90,
    [int]$IdleSeconds = 300,
    [int]$SampleSeconds = 10
)

function Get-Descendants {
    param([int]$ParentId)
    $children = @(Get-CimInstance Win32_Process -Filter "ParentProcessId = $ParentId" -ErrorAction SilentlyContinue)
    foreach ($child in $children) {
        $child.ProcessId
        Get-Descendants $child.ProcessId
    }
}

$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath $Executable).Path
$root = New-Item -ItemType Directory -Path $Output
$profile = New-Item -ItemType Directory -Path (Join-Path $root.FullName 'profile')
$oldProfile = $env:HAZE_USER_DIR
$oldFrames = $env:OS_FRAMES
$capture = Join-Path $root.FullName 'process.csv'
$gpuCounters = @(
    '\GPU Process Memory(*)\Dedicated Usage',
    '\GPU Process Memory(*)\Shared Usage',
    '\GPU Engine(*)\Utilization Percentage'
)

function Read-GpuCounter {
    param([object[]]$Snapshot, [string]$Suffix, [int]$ProcessId)
    $samples = @($Snapshot | Where-Object {
        $_.InstanceName.StartsWith("pid_${ProcessId}_") -and $_.Path.EndsWith($Suffix)
    })
    if ($samples.Count) { ($samples | Measure-Object CookedValue -Sum).Sum }
}

function Record-Process {
    param([System.Diagnostics.Process]$Process, [string]$Phase, [string]$Role = 'main')
    $Process.Refresh()
    $age = [DateTime]::Now - $Process.StartTime
    $start = $Process.TotalProcessorTime
    $elapsed = [System.Diagnostics.Stopwatch]::StartNew()
    $samples = @(
        Get-Counter -Counter $gpuCounters -SampleInterval ([Math]::Max(1, $SampleSeconds - 1)) -MaxSamples 2 -ErrorAction SilentlyContinue |
            Select-Object -Last 1 -ExpandProperty CounterSamples
    )
    if ($elapsed.Elapsed.TotalSeconds -lt $SampleSeconds) {
        Start-Sleep -Milliseconds ([Math]::Max(0, 1000 * $SampleSeconds - $elapsed.ElapsedMilliseconds))
    }
    $Process.Refresh()
    $cpu = ($Process.TotalProcessorTime - $start).TotalSeconds / $elapsed.Elapsed.TotalSeconds * 100
    [pscustomobject]@{
        Phase = $Phase
        Role = $Role
        ProcessName = $Process.ProcessName
        ProcessId = $Process.Id
        SecondsSinceLaunch = $age.TotalSeconds
        ResidentBytes = $Process.WorkingSet64
        PrivateCommitBytes = $Process.PrivateMemorySize64
        PeakResidentBytes = $Process.PeakWorkingSet64
        VirtualAddressBytes = $Process.VirtualMemorySize64
        CpuPercentOfOneCore = $cpu
        GpuProcessDedicatedBytes = Read-GpuCounter $samples '\dedicated usage' $Process.Id
        GpuProcessSharedBytes = Read-GpuCounter $samples '\shared usage' $Process.Id
        GpuEngineUtilizationSum = Read-GpuCounter $samples '\utilization percentage' $Process.Id
        Threads = $Process.Threads.Count
        Handles = $Process.HandleCount
    } | Export-Csv -LiteralPath $capture -NoTypeInformation -Append
}

function Record-Tree {
    param([System.Diagnostics.Process]$MainProcess, [string]$Phase)
    Record-Process -Process $MainProcess -Phase $Phase -Role 'main'
    foreach ($childId in @(Get-Descendants $MainProcess.Id)) {
        $child = Get-Process -Id $childId -ErrorAction SilentlyContinue
        if ($child) {
            Record-Process -Process $child -Phase $Phase -Role 'child'
        }
    }
}

$process = $null
try {
    if ($SettingsSource) {
        foreach ($name in 'settings.txt', 'plugin_cache.json') {
            $file = Join-Path $SettingsSource $name
            if (Test-Path -LiteralPath $file) { Copy-Item -LiteralPath $file -Destination $profile.FullName }
        }
    }
    $env:HAZE_USER_DIR = $profile.FullName
    $env:OS_FRAMES = Join-Path $root.FullName 'frames.log'
    if ($Project) {
        $argument = '"' + (Resolve-Path -LiteralPath $Project).Path + '"'
        $process = Start-Process -FilePath $exe -ArgumentList $argument -WindowStyle Hidden -PassThru
    } else {
        $process = Start-Process -FilePath $exe -WindowStyle Hidden -PassThru
    }
    Start-Sleep -Seconds $SettleSeconds
    Record-Tree $process 'settled'
    Start-Sleep -Seconds $IdleSeconds
    Record-Tree $process 'after_idle'
} finally {
    if ($process -and -not $process.HasExited) {
        $null = $process.CloseMainWindow()
        if (-not $process.WaitForExit(5000)) { $process.Kill() }
    }
    $env:HAZE_USER_DIR = $oldProfile
    $env:OS_FRAMES = $oldFrames
}

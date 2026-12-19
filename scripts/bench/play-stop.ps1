# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later

[CmdletBinding()]
param(
    [string]$Executable = (Join-Path $PSScriptRoot '..\..\target\release\haze.exe'),
    [string]$Output = (Join-Path $PSScriptRoot '..\..\artifacts\memory-play-stop'),
    [int]$Port = 17891,
    [int]$SettleSeconds = 5,
    [int]$PlayingSeconds = 10,
    [int]$AfterStopSeconds = 10,
    [int]$LongIdleSeconds = 60,
    [int]$StressIterations = 0
)

$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath $Executable).Path
$out = New-Item -ItemType Directory -Force -Path $Output
$csv = Join-Path $out.FullName 'process.csv'
$profile = New-Item -ItemType Directory -Force -Path (Join-Path $out.FullName 'profile')
$oldProfile = $env:HAZE_USER_DIR

function Get-Descendants([int]$ParentId) {
    foreach ($child in @(Get-CimInstance Win32_Process -Filter "ParentProcessId = $ParentId" -ErrorAction SilentlyContinue)) {
        $child.ProcessId
        Get-Descendants $child.ProcessId
    }
}

function Invoke-Rpc([System.IO.StreamWriter]$Writer, [System.IO.StreamReader]$Reader, [int]$Id, [string]$Method, [hashtable]$Params = @{}) {
    $request = @{ jsonrpc = '2.0'; id = $Id; method = $Method; params = $Params } | ConvertTo-Json -Compress
    $Writer.WriteLine($request)
    $Writer.Flush()
    $line = $Reader.ReadLine()
    if ($null -eq $line) { throw "control connection closed while calling $Method" }
    $reply = $line | ConvertFrom-Json
    if ($reply.error) { throw "control $Method failed: $($reply.error.message)" }
    $reply.result
}

function Get-GpuBytes([int]$ProcessId, [string]$Suffix) {
    try {
        $samples = @(Get-Counter -Counter "\GPU Process Memory(*)\$Suffix" -MaxSamples 1 -ErrorAction Stop).CounterSamples |
            Where-Object { $_.InstanceName.StartsWith("pid_${ProcessId}_") }
        if ($samples) { return [int64](($samples | Measure-Object CookedValue -Sum).Sum) }
    } catch { }
    return $null
}

function Record-Phase([System.Diagnostics.Process]$Process, [string]$Phase) {
    $Process.Refresh()
    $children = @(Get-Descendants $Process.Id)
    $childPrivate = [int64]0
    $childWorking = [int64]0
    foreach ($id in $children) {
        $child = Get-Process -Id $id -ErrorAction SilentlyContinue
        if ($child) {
            $child.Refresh()
            $childPrivate += $child.PrivateMemorySize64
            $childWorking += $child.WorkingSet64
        }
    }
    [pscustomobject]@{
        Timestamp = [DateTime]::UtcNow.ToString('o')
        Phase = $Phase
        ProcessId = $Process.Id
        PrivateBytes = $Process.PrivateMemorySize64
        WorkingSetBytes = $Process.WorkingSet64
        Threads = $Process.Threads.Count
        Handles = $Process.HandleCount
        ChildProcesses = $children.Count
        ChildPrivateBytes = $childPrivate
        ChildWorkingSetBytes = $childWorking
        TreePrivateBytes = $Process.PrivateMemorySize64 + $childPrivate
        TreeWorkingSetBytes = $Process.WorkingSet64 + $childWorking
        GpuDedicatedBytes = Get-GpuBytes $Process.Id 'Dedicated Usage'
        GpuSharedBytes = Get-GpuBytes $Process.Id 'Shared Usage'
    } | Export-Csv -LiteralPath $csv -NoTypeInformation -Append
}

$process = $null
$client = $null
$writer = $null
$reader = $null
try {
    $env:HAZE_USER_DIR = $profile.FullName
    $process = Start-Process -FilePath $exe -ArgumentList @('--serve', $Port, '--control-token', 'haze-memory-bench', '--control-level', 'edit') -WindowStyle Hidden -PassThru
    $deadline = [DateTime]::UtcNow.AddSeconds(30)
    do {
        if ($process.HasExited) { throw "Haze exited before control port opened ($($process.ExitCode))" }
        try { $client = [System.Net.Sockets.TcpClient]::new('127.0.0.1', $Port); break } catch { Start-Sleep -Milliseconds 100 }
    } while ([DateTime]::UtcNow -lt $deadline)
    if ($null -eq $client) { throw "control port $Port did not open" }
    $stream = $client.GetStream()
    $writer = [System.IO.StreamWriter]::new($stream)
    $writer.NewLine = "`n"
    $reader = [System.IO.StreamReader]::new($stream)
    Invoke-Rpc $writer $reader 1 'hello' @{ name = 'memory benchmark'; token = 'haze-memory-bench' } | Out-Null

    Start-Sleep -Seconds $SettleSeconds
    Record-Phase $process 'baseline'
    Invoke-Rpc $writer $reader 2 'play' | Out-Null
    Record-Phase $process 'play'
    Start-Sleep -Seconds $PlayingSeconds
    Record-Phase $process 'playing_10s'
    Invoke-Rpc $writer $reader 3 'stop' | Out-Null
    Record-Phase $process 'stop'
    Start-Sleep -Seconds $AfterStopSeconds
    Record-Phase $process 'after_stop_10s'
    Start-Sleep -Seconds $LongIdleSeconds
    Record-Phase $process 'after_stop_60s'
    if ($StressIterations -gt 0) {
        for ($i = 1; $i -le $StressIterations; $i++) {
            Invoke-Rpc $writer $reader (10 + $i * 2) 'play' | Out-Null
            Start-Sleep -Milliseconds 100
            Invoke-Rpc $writer $reader (11 + $i * 2) 'stop' | Out-Null
            Start-Sleep -Milliseconds 100
        }
        Record-Phase $process "after_stress_${StressIterations}x"
        $diagnostics = Invoke-Rpc $writer $reader 999 'diagnostics'
        Write-Output ("stress diagnostics: " + ($diagnostics | ConvertTo-Json -Compress))
    }
    Invoke-Rpc $writer $reader 4 'close_device' | Out-Null
    Start-Sleep -Seconds 2
    Record-Phase $process 'after_close_device_2s'
    Invoke-Rpc $writer $reader 5 'trim_memory' | Out-Null
    Start-Sleep -Seconds 2
    Record-Phase $process 'after_trim_2s'
    Import-Csv $csv | Format-Table Phase, PrivateBytes, WorkingSetBytes, Threads, Handles, ChildProcesses, TreePrivateBytes, GpuDedicatedBytes -AutoSize
} finally {
    if ($writer) { $writer.Dispose() }
    if ($reader) { $reader.Dispose() }
    if ($client) { $client.Dispose() }
    if ($process -and -not $process.HasExited) {
        $process.CloseMainWindow() | Out-Null
        if (-not $process.WaitForExit(5000)) { $process.Kill() }
    }
    $env:HAZE_USER_DIR = $oldProfile
}

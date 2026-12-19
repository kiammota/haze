# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
#requires -Version 7.0

# Helpers for processes started by the development scripts. Requires PowerShell 7.
function Connect-HazeControl {
    param(
        [Parameter(Mandatory)][System.Diagnostics.Process]$Process,
        [Parameter(Mandatory)][ValidateRange(1, 65535)][int]$Port,
        [ValidateRange(1, 3600)][int]$TimeoutSeconds = 30,
        [ValidateRange(1, 3600)][int]$RpcTimeoutSeconds = 15
    )
    $timer = [System.Diagnostics.Stopwatch]::StartNew()
    while ($timer.Elapsed.TotalSeconds -lt $TimeoutSeconds) {
        if ($Process.HasExited) { throw "Haze exited before control port opened ($($Process.ExitCode))" }
        $client = [System.Net.Sockets.TcpClient]::new()
        try {
            $remaining = [Math]::Max(1, [int](1000 * $TimeoutSeconds - $timer.ElapsedMilliseconds))
            if ($client.ConnectAsync('127.0.0.1', $Port).Wait([Math]::Min(500, $remaining))) {
                $stream = $client.GetStream()
                $stream.ReadTimeout = $RpcTimeoutSeconds * 1000
                $stream.WriteTimeout = $RpcTimeoutSeconds * 1000
                $writer = [System.IO.StreamWriter]::new($stream)
                $writer.NewLine = "`n"
                return @{ Client = $client; Writer = $writer; Reader = [System.IO.StreamReader]::new($stream) }
            }
        } catch [System.AggregateException] {
            # The server may still be starting.
        }
        $client.Dispose()
        Start-Sleep -Milliseconds 100
    }
    throw "Control port $Port did not open within $TimeoutSeconds seconds"
}

function Invoke-HazeControl {
    param(
        [Parameter(Mandatory)][System.IO.StreamWriter]$Writer,
        [Parameter(Mandatory)][System.IO.StreamReader]$Reader,
        [Parameter(Mandatory)][int]$Id,
        [Parameter(Mandatory)][string]$Method,
        [hashtable]$Params = @{}
    )
    $request = @{ jsonrpc = '2.0'; id = $Id; method = $Method; params = $Params } | ConvertTo-Json -Compress -Depth 10
    $Writer.WriteLine($request)
    $Writer.Flush()
    $line = $Reader.ReadLine()
    if ($null -eq $line) { throw "Control connection closed while calling $Method" }
    $reply = $line | ConvertFrom-Json
    if ($reply.error) { throw "Control $Method failed: $($reply.error.message)" }
    if ($reply.id -ne $Id) { throw "Unexpected control response for $Method" }
    return $reply.result
}

function Stop-HazeProcess {
    param([System.Diagnostics.Process]$Process)
    if ($null -eq $Process) { return }
    $Process.Refresh()
    if ($Process.HasExited) { return }
    try { $null = $Process.CloseMainWindow() } catch { }
    if (-not $Process.WaitForExit(5000)) {
        # Kill only the process tree started by the caller.
        $Process.Kill($true)
        if (-not $Process.WaitForExit(5000)) { throw "Could not stop Haze process $($Process.Id)" }
    }
}

function Close-HazeControl {
    param($Control)
    if ($null -eq $Control) { return }
    if ($Control.Writer) { $Control.Writer.Dispose() }
    if ($Control.Reader) { $Control.Reader.Dispose() }
    if ($Control.Client) { $Control.Client.Dispose() }
}

# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
#requires -Version 7.0

# Run with pwsh -NoProfile -File scripts/test/process.Tests.ps1
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot '../common/process.ps1')

function Assert-True([bool]$Condition, [string]$Message) {
    if (-not $Condition) { throw $Message }
}

$listener = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 0)
$listener.Start()
$port = $listener.LocalEndpoint.Port
$listener.Stop()
$job = Start-Job -ScriptBlock {
    param($Port)
    $server = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, $Port)
    $server.Start()
    try {
        $connection = $server.AcceptTcpClient()
        try {
            $stream = $connection.GetStream()
            $reader = [System.IO.StreamReader]::new($stream)
            $writer = [System.IO.StreamWriter]::new($stream)
            $writer.AutoFlush = $true
            for ($i = 0; $i -lt 2; $i++) {
                $request = $reader.ReadLine() | ConvertFrom-Json
                if ($i -eq 0) {
                    $writer.WriteLine((@{ jsonrpc = '2.0'; id = $request.id; result = 'ready' } | ConvertTo-Json -Compress))
                } else {
                    $writer.WriteLine((@{ jsonrpc = '2.0'; id = $request.id; error = @{ message = 'test failure' } } | ConvertTo-Json -Compress))
                }
            }
        } finally { $connection.Dispose() }
    } finally { $server.Stop() }
} -ArgumentList $port
$control = $null
try {
    $control = Connect-HazeControl -Process (Get-Process -Id $PID) -Port $port -TimeoutSeconds 15 -RpcTimeoutSeconds 3
    $result = Invoke-HazeControl $control.Writer $control.Reader 1 'hello'
    Assert-True ($result -eq 'ready') 'RPC response was not returned'
    $failed = $false
    try { Invoke-HazeControl $control.Writer $control.Reader 2 'fail' | Out-Null }
    catch { $failed = $_.Exception.Message -match 'test failure' }
    Assert-True $failed 'RPC errors must propagate'
} finally {
    Close-HazeControl $control
    $null = Wait-Job $job -Timeout 5
    Stop-Job $job
    Remove-Job $job
}

$listener = [System.Net.Sockets.TcpListener]::new([System.Net.IPAddress]::Loopback, 0)
$listener.Start()
$unusedPort = $listener.LocalEndpoint.Port
$listener.Stop()
$timedOut = $false
try { Connect-HazeControl -Process (Get-Process -Id $PID) -Port $unusedPort -TimeoutSeconds 1 | Out-Null }
catch { $timedOut = $_.Exception.Message -match 'did not open' }
Assert-True $timedOut 'Unavailable control port must time out'

$start = [System.Diagnostics.ProcessStartInfo]::new((Get-Process -Id $PID).Path)
$start.UseShellExecute = $false
$start.CreateNoWindow = $true
$start.ArgumentList.Add('-NoProfile')
$start.ArgumentList.Add('-Command')
$start.ArgumentList.Add('Start-Sleep -Seconds 60')
$child = [System.Diagnostics.Process]::Start($start)
try {
    Stop-HazeProcess $child
    Assert-True $child.HasExited 'Owned process was not stopped'
} finally { $child.Dispose() }
Write-Output 'Process helper tests passed'

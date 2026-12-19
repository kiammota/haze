# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later

[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Executable,
    [Parameter(Mandatory)][string[]]$Projects,
    [int]$Iterations = 5,
    [int]$QueriesPerRun = 20,
    [int]$BasePort = 17777,
    [string]$Output = 'runtime-stress'
)

$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath $Executable).Path
$root = New-Item -ItemType Directory -Path $Output -Force
$log = Join-Path $root.FullName 'runtime-stress.csv'

function Invoke-Control {
    param([System.IO.StreamWriter]$Writer, [System.IO.StreamReader]$Reader, [int]$Id, [string]$Method, [hashtable]$Params)
    $request = [ordered]@{
        jsonrpc = '2.0'
        id = $Id
        method = $Method
        params = $Params
    } | ConvertTo-Json -Compress -Depth 10
    $Writer.WriteLine($request)
    $Writer.Flush()
    $response = $Reader.ReadLine()
    if ($null -eq $response) { throw "control connection closed while calling $Method" }
    $decoded = $response | ConvertFrom-Json
    if ($decoded.error) { throw "control $Method failed: $($decoded.error.message)" }
    return $decoded.result
}

$id = 0
foreach ($project in $Projects) {
    $projectPath = (Resolve-Path -LiteralPath $project).Path
    for ($iteration = 1; $iteration -le $Iterations; $iteration++) {
        $port = $BasePort + $id
        $id++
        $process = Start-Process -FilePath $exe -ArgumentList @(
            '--serve', "$port",
            '--control-token', 'haze-runtime-stress',
            '--control-level', 'edit',
            "`"$projectPath`""
        ) -PassThru -WindowStyle Hidden
        $client = $null
        $writer = $null
        $reader = $null
        try {
            $deadline = [DateTime]::UtcNow.AddSeconds(30)
            do {
                if ($process.HasExited) { throw "Haze exited before control port opened ($($process.ExitCode))" }
                try {
                    $client = [System.Net.Sockets.TcpClient]::new('127.0.0.1', $port)
                    break
                } catch {
                    Start-Sleep -Milliseconds 100
                }
            } while ([DateTime]::UtcNow -lt $deadline)
            if ($null -eq $client) { throw "control port $port did not open" }

            $stream = $client.GetStream()
            $writer = [System.IO.StreamWriter]::new($stream)
            $writer.NewLine = "`n"
            $writer.AutoFlush = $false
            $reader = [System.IO.StreamReader]::new($stream)
            Invoke-Control $writer $reader 1 hello @{ name = 'runtime stress'; token = 'haze-runtime-stress' } | Out-Null
            for ($query = 1; $query -le $QueriesPerRun; $query++) {
                Invoke-Control $writer $reader ($query + 1) state @{} | Out-Null
            }
            [pscustomobject]@{
                Project = $projectPath
                Iteration = $iteration
                Port = $port
                Queries = $QueriesPerRun
                ExitCode = $null
                Result = 'ok'
            } | Export-Csv -LiteralPath $log -NoTypeInformation -Append
        } catch {
            [pscustomobject]@{
                Project = $projectPath
                Iteration = $iteration
                Port = $port
                Queries = $QueriesPerRun
                ExitCode = if ($process.HasExited) { $process.ExitCode } else { $null }
                Result = $_.Exception.Message
            } | Export-Csv -LiteralPath $log -NoTypeInformation -Append
            throw
        } finally {
            $writer.Dispose()
            $reader.Dispose()
            $client.Dispose()
            if (-not $process.HasExited) {
                $process.CloseMainWindow() | Out-Null
                if (-not $process.WaitForExit(5000)) {
                    Stop-Process -Id $process.Id
                }
            }
        }
    }
}

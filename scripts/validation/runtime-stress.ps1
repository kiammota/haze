# Copyright (C) 2026 ItsAlphaNeon
# SPDX-License-Identifier: GPL-3.0-or-later
#requires -Version 7.0

[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Executable,
    [Parameter(Mandatory)][string[]]$Projects,
    [int]$Iterations = 5,
    [int]$QueriesPerRun = 20,
    [int]$BasePort = 17777,
    [string]$Output = 'runtime-stress',
    [ValidateRange(1, 3600)][int]$ControlTimeoutSeconds = 30,
    [ValidateRange(1, 3600)][int]$RpcTimeoutSeconds = 15
)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot '../common/process.ps1')
$exe = (Resolve-Path -LiteralPath $Executable).Path
$root = New-Item -ItemType Directory -Path $Output -Force
$log = Join-Path $root.FullName 'runtime-stress.csv'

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
        $control = $null
        try {
            $control = Connect-HazeControl -Process $process -Port $port -TimeoutSeconds $ControlTimeoutSeconds -RpcTimeoutSeconds $RpcTimeoutSeconds
            $writer = $control.Writer
            $reader = $control.Reader
            Invoke-HazeControl $writer $reader 1 hello @{ name = 'runtime stress'; token = 'haze-runtime-stress' } | Out-Null
            for ($query = 1; $query -le $QueriesPerRun; $query++) {
                Invoke-HazeControl $writer $reader ($query + 1) state @{} | Out-Null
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
            try { Close-HazeControl $control } finally { Stop-HazeProcess $process }
        }
    }
}
